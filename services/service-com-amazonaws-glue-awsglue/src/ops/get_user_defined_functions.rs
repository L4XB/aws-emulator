// SPDX-License-Identifier: CC0-1.0

//! @op GetUserDefinedFunctions
//! List Hive function metadata by database, pattern and function type.
//!
//! # Modeled contract for `GetUserDefinedFunctions`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")
//! ```
//!
//! Retrieves multiple function definitions from the Data Catalog.
//!
//! ## Input
//!
//! * `CatalogId` (CatalogIdString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) — The ID of the Data Catalog
//!   where the functions to be retrieved are located. If none is provided, the Amazon Web
//!   Services account ID is used by default.
//! * `DatabaseName` (NameString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) — The name of the catalog
//!   database where the functions are located. If none is provided, functions from all the
//!   databases across the catalog will be returned.
//! * `FunctionType` (FunctionType, one of: AGGREGATE_FUNCTION | REGULAR_FUNCTION |
//!   STORED_PROCEDURE) — An optional function-type pattern string that filters the function
//!   definitions returned from Amazon Redshift Federated Permissions Catalog. Specify a value
//!   of REGULAR_FUNCTION or STORED_PROCEDURE. The STORED_PROCEDURE function type is only
//!   compatible with Amazon Redshift Federated Permissions Catalog.
//! * `MaxResults` (CatalogGetterPageSize, range 1..100) — The maximum number of functions to
//!   return in one response.
//! * `NextToken` (Token) — A continuation token, if this is a continuation call.
//! * `Pattern` (NameString, len 1..255, pattern
//!   ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$) **required** — An optional
//!   function-name pattern string that filters the function definitions returned.
//!
//! ## Output
//!
//! * `NextToken` (Token) — A continuation token, if the list of functions returned does not
//!   include the last requested function.
//! * `UserDefinedFunctions` (UserDefinedFunctionList) — A list of requested function
//!   definitions.
//!
//! ## Errors
//!
//! * `EntityNotFoundException` (HTTP 400) — A specified entity does not exist
//! * `GlueEncryptionException` (HTTP 400) — An encryption operation failed.
//! * `InternalServiceException` (HTTP 500) — An internal service error occurred.
//! * `InvalidInputException` (HTTP 400) — The input provided was not valid.
//! * `OperationTimeoutException` (HTTP 400) — The operation timed out.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetUserDefinedFunctionsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-glue-awsglue.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetUserDefinedFunctionsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.glue#GetUserDefinedFunctions", extra_errors = ["AccessDeniedException"])]
#[derive(Debug)]
pub enum GetUserDefinedFunctionsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    EntityNotFoundException(EntityNotFoundException),
    GlueEncryptionException(GlueEncryptionException),
    InternalServiceException(InternalServiceException),
    InvalidInputException(InvalidInputException),
    OperationTimeoutException(OperationTimeoutException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_user_defined_functions::GetUserDefinedFunctionsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetUserDefinedFunctionsError =
    crate::scaffolded::Scaffolded<GetUserDefinedFunctionsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetUserDefinedFunctionsErrorModeled> for GetUserDefinedFunctionsError {
    fn from(modeled: GetUserDefinedFunctionsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

crate::state::functions::function_errors!(
    GetUserDefinedFunctionsError,
    GetUserDefinedFunctionsErrorModeled
);

/// The `GetUserDefinedFunctions` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetUserDefinedFunctions<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetUserDefinedFunctions<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetUserDefinedFunctions<Eng>
{
    type Input = GetUserDefinedFunctionsInput;
    type Output = GetUserDefinedFunctionsOutput;
    type Error = GetUserDefinedFunctionsError;

    const NAME: &'static str = "GetUserDefinedFunctions";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_USER_DEFINED_FUNCTIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_USER_DEFINED_FUNCTIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::{self, functions as udf};
        let scope = udf::Scope::open(
            &*self.engine,
            ctx,
            Self::NAME,
            input.catalog_id.as_ref(),
            input.database_name.as_deref(),
            None,
        )
        .await?;
        let limit = input.max_results.unwrap_or(100);
        if !(1..=100).contains(&limit) {
            return Err(udf::Fault::Invalid("MaxResults must be between 1 and 100".into()).into());
        }
        let pattern = state::compile_name_pattern(&input.pattern)
            .map_err(|_| udf::Fault::Invalid("Invalid function pattern".into()))?;
        let database = input.database_name.as_deref().map(state::fold_name);
        let token_scope = serde_json::json!([
            Self::NAME,
            scope.catalog,
            scope.region,
            database,
            input.pattern,
            input.function_type
        ])
        .to_string();
        let (definitions, encryption, next_token) = {
            let store = scope.state.lock();
            let after = input
                .next_token
                .as_deref()
                .map(|token| {
                    state::decode_page_token(&store.page_tokens, &token_scope, token)
                        .ok_or_else(|| udf::Fault::Invalid("Invalid NextToken".into()))
                })
                .transpose()?;
            let mut databases: Vec<_> = store
                .catalogs
                .get(&scope.catalog)
                .into_iter()
                .flat_map(|c| c.databases_in(&scope.region).values())
                .filter(|db| {
                    database.as_ref().is_none_or(|name| name == &db.name) && scope.visible(&db.name)
                })
                .collect();
            databases.sort_unstable_by_key(|db| &db.name);
            let mut rows = Vec::new();
            let mut keys = Vec::new();
            let mut last = String::new();
            let mut next = None;
            'page: for db in databases {
                for (name, entry) in &db.functions {
                    let category = entry
                        .definition
                        .function_type
                        .as_deref()
                        .unwrap_or("REGULAR_FUNCTION");
                    if input
                        .function_type
                        .as_deref()
                        .is_some_and(|kind| kind != category)
                        || !pattern.is_match(name)
                    {
                        continue;
                    }
                    let cursor = format!("{}\0{}", db.name, name);
                    if after.as_ref().is_some_and(|key| &cursor <= key) {
                        continue;
                    }
                    if rows.len() == limit as usize {
                        next = Some(state::encode_page_token(
                            &store.page_tokens,
                            &token_scope,
                            &last,
                        ));
                        break 'page;
                    }
                    last = cursor;
                    rows.push(entry.definition.clone());
                    keys.extend(entry.encryption.clone());
                }
            }
            (rows, keys, next)
        };
        state::catalog_encryption::unseal_all(ctx, &scope.region, &encryption)
            .await
            .map_err(|message| {
                GetUserDefinedFunctionsErrorModeled::GlueEncryptionException(
                    GlueEncryptionException {
                        message: Some(message),
                    },
                )
            })?;
        Ok(GetUserDefinedFunctionsOutput {
            user_defined_functions: Some(definitions),
            next_token,
        })
    }
}
