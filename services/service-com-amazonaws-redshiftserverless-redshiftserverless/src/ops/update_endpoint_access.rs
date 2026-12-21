// SPDX-License-Identifier: CC0-1.0

//! @op UpdateEndpointAccess
//! Same-account client endpoints backed by Amazon EC2 interface endpoints.
//!
//! # Modeled contract for `UpdateEndpointAccess`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-redshiftserverless-redshiftserverless/smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json")
//! ```
//!
//! Updates an Amazon Redshift Serverless managed endpoint.
//!
//! ## Input
//!
//! * `endpointName` (String) **required** — The name of the VPC endpoint to update.
//! * `vpcSecurityGroupIds` (VpcSecurityGroupIdList) — The list of VPC security groups
//!   associated with the endpoint after the endpoint is modified.
//!
//! ## Output
//!
//! * `endpoint` (EndpointAccess) — The updated VPC endpoint.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `ConflictException` (HTTP 409) — The submitted action has conflicts.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception or failure.
//! * `ResourceNotFoundException` (HTTP 404) — The resource could not be found.
//! * `ValidationException` (HTTP 400) — The input failed to satisfy the constraints specified
//!   by an Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UpdateEndpointAccessError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateEndpointAccessError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.redshiftserverless#UpdateEndpointAccess")]
#[derive(Debug)]
pub enum UpdateEndpointAccessErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_endpoint_access::UpdateEndpointAccessError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateEndpointAccessError =
    crate::scaffolded::Scaffolded<UpdateEndpointAccessErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateEndpointAccessErrorModeled> for UpdateEndpointAccessError {
    fn from(modeled: UpdateEndpointAccessErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateEndpointAccess` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateEndpointAccess<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateEndpointAccess<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateEndpointAccess<Eng>
{
    type Input = UpdateEndpointAccessInput;
    type Output = UpdateEndpointAccessOutput;
    type Error = UpdateEndpointAccessError;

    const NAME: &'static str = "UpdateEndpointAccess";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_ENDPOINT_ACCESS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_ENDPOINT_ACCESS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use UpdateEndpointAccessErrorModeled as Error;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            Error::InternalServerException(InternalServerException {
                message: "The redshift-serverless store is unreachable.".into(),
            })
        })?;
        let region = crate::state::request_region(ctx);
        let writer = state.lock().endpoint_writer.clone();
        let _guard = writer.lock().await;
        let mut endpoint = state
            .lock()
            .endpoints
            .get(&input.endpoint_name)
            .cloned()
            .ok_or_else(|| {
                Error::ResourceNotFoundException(crate::state::missing_endpoint(
                    &input.endpoint_name,
                ))
            })?;
        let id = endpoint
            .vpc_endpoint
            .as_ref()
            .and_then(|ep| ep.vpc_endpoint_id.as_deref())
            .ok_or_else(|| {
                Error::InternalServerException(InternalServerException {
                    message: "Missing EC2 endpoint id.".into(),
                })
            })?;
        if let Some(groups) = input.vpc_security_group_ids {
            if crate::state::managed_vpc_endpoint::replace_groups(ctx, &region, id, &groups)
                .await
                .is_none()
            {
                return Err(crate::scaffolded::Scaffolded::validation(
                    "Invalid VPC security groups",
                ));
            }
            endpoint.vpc_security_groups = Some(crate::state::endpoint_memberships(&groups));
            state
                .lock()
                .endpoints
                .insert(input.endpoint_name, endpoint.clone());
        }
        Ok(UpdateEndpointAccessOutput {
            endpoint: Some(endpoint),
        })
    }
}
