// SPDX-License-Identifier: CC0-1.0

//! @op DeleteEndpointAccess
//! Same-account client endpoints backed by Amazon EC2 interface endpoints.
//!
//! # Modeled contract for `DeleteEndpointAccess`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-redshiftserverless-redshiftserverless/smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json")
//! ```
//!
//! Deletes an Amazon Redshift Serverless managed VPC endpoint.
//!
//! ## Input
//!
//! * `endpointName` (String) **required** — The name of the VPC endpoint to delete.
//!
//! ## Output
//!
//! * `endpoint` (EndpointAccess) — The deleted VPC endpoint.
//!
//! ## Errors
//!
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
// `DeleteEndpointAccessError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteEndpointAccessError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.redshiftserverless#DeleteEndpointAccess")]
#[derive(Debug)]
pub enum DeleteEndpointAccessErrorModeled {
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_endpoint_access::DeleteEndpointAccessError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteEndpointAccessError =
    crate::scaffolded::Scaffolded<DeleteEndpointAccessErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteEndpointAccessErrorModeled> for DeleteEndpointAccessError {
    fn from(modeled: DeleteEndpointAccessErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteEndpointAccess` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteEndpointAccess<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteEndpointAccess<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteEndpointAccess<Eng>
{
    type Input = DeleteEndpointAccessInput;
    type Output = DeleteEndpointAccessOutput;
    type Error = DeleteEndpointAccessError;

    const NAME: &'static str = "DeleteEndpointAccess";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_ENDPOINT_ACCESS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_ENDPOINT_ACCESS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use DeleteEndpointAccessErrorModeled as Error;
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
        if !crate::state::managed_vpc_endpoint::remove(ctx, &region, id).await {
            return Err(Error::InternalServerException(InternalServerException {
                message: "Unable to delete managed VPC endpoint.".into(),
            })
            .into());
        }
        state.lock().endpoints.remove(&input.endpoint_name);
        endpoint.endpoint_status = Some("deleting".into());
        Ok(DeleteEndpointAccessOutput {
            endpoint: Some(endpoint),
        })
    }
}
