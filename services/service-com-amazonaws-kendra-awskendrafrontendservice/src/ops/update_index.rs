// SPDX-License-Identifier: CC0-1.0

//! @op UpdateIndex
//! Updates explicit document metadata and basic index identity settings.
//! Search execution, extra capacity and user context settings have independent semantics.
//!
//! # Modeled contract for `UpdateIndex`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kendra-awskendrafrontendservice/smithy-model/com-amazonaws-kendra-awskendrafrontendservice.json")
//! ```
//!
//! Updates an Amazon Kendra index.
//!
//! ## Input
//!
//! * `CapacityUnits` (CapacityUnitsConfiguration) — Sets the number of additional document
//!   storage and query capacity units that should be used by the index. You can change the
//!   capacity of the index up to 5 times per day, or make 5 API calls. If you are using extra
//!   storage units, you can't reduce the storage capacity below what is required to meet the
//!   storage needs for your index.
//! * `Description` (Description, len 0..1000, pattern ^\P{C}*$) — A new description for the
//!   index.
//! * `DocumentMetadataConfigurationUpdates` (DocumentMetadataConfigurationList, len 0..500) —
//!   The document metadata configuration you want to update for the index. Document metadata
//!   are fields or attributes associated with your documents. For example, the company
//!   department name associated with each document.
//! * `Id` (IndexId, len 36..36, pattern ^[a-zA-Z0-9][a-zA-Z0-9-]*$) **required** — The
//!   identifier of the index you want to update.
//! * `Name` (IndexName, len 1..1000, pattern ^[a-zA-Z0-9][a-zA-Z0-9_-]*$) — A new name for
//!   the index.
//! * `RoleArn` (RoleArn, len 0..1284, pattern
//!   ^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$)
//!   — An Identity and Access Management (IAM) role that gives Amazon Kendra permission to
//!   access Amazon CloudWatch logs and metrics.
//! * `UserContextPolicy` (UserContextPolicy, one of: ATTRIBUTE_FILTER | USER_TOKEN) — The
//!   user context policy. If you're using an Amazon Kendra Gen AI Enterprise Edition index,
//!   you can only use ATTRIBUTE_FILTER to filter search results by user context. If you're
//!   using an Amazon Kendra Gen AI Enterprise Edition index and you try to use USER_TOKEN to
//!   configure user context policy, Amazon Kendra returns a ValidationException error.
//! * `UserGroupResolutionConfiguration` (UserGroupResolutionConfiguration) — Gets users and
//!   groups from IAM Identity Center identity source. To configure this, see
//!   UserGroupResolutionConfiguration. This is useful for user context filtering, where
//!   search results are filtered based on the user or their group access to documents. If
//!   you're using an Amazon Kendra Gen AI Enterprise Edition index,
//!   UserGroupResolutionConfiguration isn't supported.
//! * `UserTokenConfigurations` (UserTokenConfigurationList, len 0..1) — The user token
//!   configuration. If you're using an Amazon Kendra Gen AI Enterprise Edition index and you
//!   try to use UserTokenConfigurations to configure user context policy, Amazon Kendra
//!   returns a ValidationException error.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You don't have sufficient access to perform this
//!   action. Please ensure you have the required permission policies and user accounts and
//!   try again.
//! * `ConflictException` (HTTP 409) — A conflict occurred with the request. Please fix any
//!   inconsistences with your resources and try again.
//! * `InternalServerException` (HTTP 500) — An issue occurred with the internal server used
//!   for your Amazon Kendra service. Please wait a few minutes and try again, or contact
//!   Support for help.
//! * `ResourceNotFoundException` (HTTP 404) — The resource you want to use doesn’t exist.
//!   Please check you have provided the correct resource and try again.
//! * `ServiceQuotaExceededException` (HTTP 402) — You have exceeded the set limits for your
//!   Amazon Kendra service. Please see Quotas for more information, or contact Support to
//!   inquire about an increase of limits.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.
//!   Please reduce the number of requests and try again.
//! * `ValidationException` (HTTP 400) — The input fails to satisfy the constraints set by the
//!   Amazon Kendra service. Please provide the correct input and try again.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UpdateIndexError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kendra-awskendrafrontendservice.json");

#[derive(Debug, Clone, Default)]
pub struct UpdateIndexOutput;

impl UpdateIndexOutput {
    // `with_http` carries this operation's modelled response status. Remove it and
    // the status falls back to the protocol default, so a modelled 204 answers 200.
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    );
}

pub static UPDATE_INDEX_OUTPUT_SCHEMA: &::aws_smithy_schema::Schema = &UpdateIndexOutput::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for UpdateIndexOutput {
    fn serialize_members(
        &self,
        _s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
        Ok(())
    }
}

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateIndexError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kendra#UpdateIndex")]
#[derive(Debug)]
pub enum UpdateIndexErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_index::UpdateIndexError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateIndexError = crate::scaffolded::Scaffolded<UpdateIndexErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateIndexErrorModeled> for UpdateIndexError {
    fn from(modeled: UpdateIndexErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateIndex` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateIndex<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateIndex<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateIndex<Eng>
{
    type Input = UpdateIndexInput;
    type Output = UpdateIndexOutput;
    type Error = UpdateIndexError;

    const NAME: &'static str = "UpdateIndex";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_INDEX_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = UPDATE_INDEX_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        _ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state::{service_state, STATUS_ACTIVE};

        if input.capacity_units.is_some()
            || input.user_token_configurations.is_some()
            || input.user_context_policy.is_some()
        {
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "UpdateIndex capacity or user context configuration",
            ));
        }

        let store = service_state(&*self.engine).ok_or_else(|| {
            UpdateIndexErrorModeled::InternalServerException(InternalServerException {
                message: Some("Kendra state unavailable".into()),
            })
        })?;
        let mut state = store.lock();
        let now = std::time::SystemTime::now();
        state.materialize_due_transitions(now);
        let index = state.index(&input.id).ok_or_else(|| {
            UpdateIndexErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                message: Some(format!("Index {} does not exist", input.id)),
            })
        })?;
        if index.status != STATUS_ACTIVE {
            return Err(
                UpdateIndexErrorModeled::ConflictException(ConflictException {
                    message: Some(format!("Index {} is not ACTIVE", input.id)),
                })
                .into(),
            );
        }

        // UpdateIndex does not accept a group-resolution configuration on Gen AI Enterprise.
        // On the other editions this stores only the requested mode, like CreateIndex.
        if index.edition == "GEN_AI_ENTERPRISE_EDITION"
            && input.user_group_resolution_configuration.is_some()
        {
            return Err(validation(
                "UserGroupResolutionConfiguration is not supported for a GEN_AI_ENTERPRISE_EDITION index"
                    .to_string(),
            ));
        }

        let rename = input.name.filter(|name| *name != index.name);
        if let Some(name) = &rename {
            if state.index_ids_by_name.contains_key(name) {
                return Err(
                    UpdateIndexErrorModeled::ConflictException(ConflictException {
                        message: Some(format!("An index named {name} already exists")),
                    })
                    .into(),
                );
            }
        }

        let updates = input
            .document_metadata_configuration_updates
            .unwrap_or_default();
        let mut names = std::collections::HashSet::with_capacity(updates.len());
        for field in &updates {
            let previous = index.document_metadata.get(&field.name);
            if !names.insert(&field.name) {
                return Err(validation(format!(
                    "Duplicate document metadata field {}",
                    field.name
                )));
            }
            if previous.is_some_and(|previous| previous.r#type != field.r#type) {
                return Err(validation(format!(
                    "Document metadata field {} already has a different type",
                    field.name
                )));
            }
        }

        if updates.is_empty()
            && rename.is_none()
            && input.role_arn.is_none()
            && input.description.is_none()
            && input.user_group_resolution_configuration.is_none()
        {
            return Ok(UpdateIndexOutput);
        }

        // All request checks precede any configuration writes under this lock.
        let index = state
            .index_mut(&input.id)
            .expect("index validated under the same lock");
        if let Some(role_arn) = input.role_arn {
            index.role_arn = role_arn;
        }
        if let Some(description) = input.description {
            index.description = Some(description);
        }
        if let Some(configuration) = input.user_group_resolution_configuration {
            index.user_group_resolution_configuration = Some(configuration);
        }
        for field in updates {
            match index.document_metadata.entry(field.name.clone()) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(field);
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let previous = entry.get_mut();
                    if let Some(search) = field.search {
                        previous.search = Some(search);
                    }
                    if let Some(relevance) = field.relevance {
                        let current = previous.relevance.get_or_insert_with(Default::default);
                        current.freshness = relevance.freshness.or(current.freshness);
                        current.importance = relevance.importance.or(current.importance);
                        current.duration = relevance.duration.or_else(|| current.duration.take());
                        current.rank_order =
                            relevance.rank_order.or_else(|| current.rank_order.take());
                        current.value_importance_map = relevance
                            .value_importance_map
                            .or_else(|| current.value_importance_map.take());
                    }
                }
            }
        }
        index.updated_at = now;

        if let Some(name) = rename {
            let old_name = std::mem::replace(&mut index.name, name.clone());
            state.index_ids_by_name.remove(&old_name);
            state.index_ids_by_name.insert(name, input.id);
        }
        Ok(UpdateIndexOutput)
    }
}

fn validation(message: String) -> UpdateIndexError {
    UpdateIndexErrorModeled::ValidationException(ValidationException {
        message: Some(message),
    })
    .into()
}
