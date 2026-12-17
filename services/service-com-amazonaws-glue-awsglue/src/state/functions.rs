// SPDX-License-Identifier: CC0-1.0

//! Persistent Hive function metadata. No URI is opened and no class is loaded.
//! Records belong to the database so deletion also removes its functions.

use super::{catalog_encryption, lake_formation, CatalogRefusal, ComAmazonawsGlueAwsglueState};
use crate::ops::types::{UserDefinedFunction, UserDefinedFunctionInput};
use smithy_server_runtime::OperationContext;

// Local memory guardrails, not AWS service quotas.
const MAX_FUNCTIONS: usize = 4096;
const MAX_URI_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub definition: UserDefinedFunction,
    pub encryption: Option<catalog_encryption::ObjectEncryption>,
}

pub(crate) enum Fault {
    Invalid(String),
    Missing(String),
    Denied(String),
    Unavailable,
}

// These errors are common to all five operations. Keep write-only errors in
// the handlers that can report them.
macro_rules! function_errors {
    ($error:ident, $modeled:ident) => {
        impl From<$crate::state::functions::Fault> for $error {
            fn from(fault: $crate::state::functions::Fault) -> Self {
                use $crate::state::functions::Fault;
                match fault {
                    Fault::Invalid(message) => {
                        $modeled::InvalidInputException(InvalidInputException {
                            message: Some(message),
                            from_federation_source: None,
                        })
                    }
                    Fault::Missing(message) => {
                        $modeled::EntityNotFoundException(EntityNotFoundException {
                            message: Some(message),
                            from_federation_source: None,
                        })
                    }
                    Fault::Denied(message) => {
                        $modeled::AccessDeniedException(AccessDeniedException {
                            message: Some(message),
                        })
                    }
                    Fault::Unavailable => {
                        $modeled::InternalServiceException(InternalServiceException {
                            message: Some("The Glue Data Catalog store is unavailable".into()),
                        })
                    }
                }
                .into()
            }
        }
    };
}
pub(crate) use function_errors;

pub(crate) struct Scope {
    pub state: ::engine::ServiceState<ComAmazonawsGlueAwsglueState>,
    pub catalog: String,
    pub region: String,
    permissions: Option<lake_formation::CatalogPermissions>,
}

impl Scope {
    pub async fn open<Eng: Send + Sync + 'static>(
        engine: &Eng,
        ctx: &OperationContext<'_>,
        operation: &str,
        catalog: Option<&String>,
        database: Option<&str>,
        function: Option<&str>,
    ) -> Result<Self, Fault> {
        let state = super::service_state(engine).ok_or(Fault::Unavailable)?;
        let region = super::request_region(ctx.parts());
        let catalog = super::resolve_catalog_id(catalog);
        if let Some(refusal) = super::catalog_refusal(&state.lock(), &catalog, &region, operation) {
            return Err(match refusal {
                CatalogRefusal::Invalid(message) => Fault::Invalid(message),
                CatalogRefusal::NotFound(message) => Fault::Missing(message),
                CatalogRefusal::NotAuthorized(message) => Fault::Denied(message),
            });
        }
        let arn = match (database, function) {
            (Some(db), Some(name)) => super::lookups::glue_arn_for_account(
                &region,
                &catalog,
                &format!(
                    "userDefinedFunction/{}/{}",
                    super::fold_name(db),
                    super::fold_name(name)
                ),
            ),
            (Some(db), None) => super::database_arn(&region, &catalog, db),
            _ => super::catalog_arn(&region, &catalog),
        };
        if let Some(message) = super::identity_refusal(engine, ctx, operation, &arn) {
            return Err(Fault::Denied(message));
        }
        let permissions = lake_formation::catalog_permissions(engine, ctx, &region, &catalog).await;
        let scope = Self {
            state,
            region,
            catalog,
            permissions,
        };
        if let Some(db) = database {
            if !scope.visible(db) {
                return Err(Fault::Denied(format!(
                    "Insufficient Lake Formation permission on {db}"
                )));
            }
            if scope
                .state
                .lock()
                .database(&scope.region, &scope.catalog, db)
                .is_none()
            {
                return Err(missing_database(db));
            }
        }
        Ok(scope)
    }

    pub fn visible(&self, database: &str) -> bool {
        self.permissions
            .as_ref()
            .is_none_or(|p| p.may_describe_database(database))
    }

    pub async fn seal(
        &self,
        ctx: &OperationContext<'_>,
    ) -> Result<Option<catalog_encryption::ObjectEncryption>, String> {
        let key = catalog_encryption::write_key(&self.state.lock(), &self.catalog);
        catalog_encryption::seal(ctx, &self.region, key.as_deref()).await
    }
}

pub(crate) fn missing_database(name: &str) -> Fault {
    Fault::Missing(super::messages::database_not_found(name))
}

pub(crate) fn missing_function(name: &str) -> Fault {
    Fault::Missing(format!("Function {name} not found."))
}

pub(crate) fn full(store: &ComAmazonawsGlueAwsglueState) -> bool {
    store.stored_in_catalogs(|c| c.databases_everywhere().map(|d| d.functions.len()).sum())
        >= MAX_FUNCTIONS
}

pub(crate) fn definition(
    input: UserDefinedFunctionInput,
    target: Option<&str>,
    database: &str,
    catalog: &str,
) -> Result<UserDefinedFunction, Fault> {
    let name = input
        .function_name
        .as_deref()
        .or(target)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Fault::Invalid("FunctionName is required".into()))?;
    if target.is_some_and(|s| !s.eq_ignore_ascii_case(name)) {
        return Err(Fault::Invalid("Function renames are not supported".into()));
    }
    if input
        .class_name
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        return Err(Fault::Invalid(
            "ClassName is required for a Hive function".into(),
        ));
    }
    if !matches!(
        input.function_type.as_deref(),
        None | Some("REGULAR_FUNCTION" | "AGGREGATE_FUNCTION")
    ) || !matches!(input.governance_mode.as_deref(), None | Some("IAM_ONLY"))
    {
        return Err(Fault::Invalid(
            "Only IAM-governed Hive functions are supported".into(),
        ));
    }
    let mut bytes = 0;
    for resource in input.resource_uris.iter().flatten() {
        let uri = resource.uri.as_deref().unwrap_or_default();
        bytes += uri.len();
        if uri.trim().is_empty()
            || bytes > MAX_URI_BYTES
            || !matches!(
                resource.resource_type.as_deref(),
                Some("JAR" | "FILE" | "ARCHIVE")
            )
        {
            return Err(Fault::Invalid(
                "Invalid function resource URI, type or total size".into(),
            ));
        }
    }
    Ok(UserDefinedFunction {
        function_name: Some(super::fold_name(name)),
        database_name: Some(super::fold_name(database)),
        catalog_id: Some(catalog.to_string()),
        class_name: input.class_name,
        owner_name: input.owner_name,
        owner_type: input.owner_type,
        function_type: input.function_type,
        resource_uris: input.resource_uris,
        artifact_location: input.artifact_location,
        governance_mode: input.governance_mode,
        create_time: None,
    })
}
