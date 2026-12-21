// SPDX-License-Identifier: CC0-1.0

//! @op ListEndpointAccess
//! Same-account client endpoints backed by Amazon EC2 interface endpoints.
//!
//! # Modeled contract for `ListEndpointAccess`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-redshiftserverless-redshiftserverless/smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json")
//! ```
//!
//! Returns an array of EndpointAccess objects and relevant information.
//!
//! ## Input
//!
//! * `maxResults` (Integer) — An optional parameter that specifies the maximum number of
//!   results to return. You can use nextToken to display the next page of results.
//! * `nextToken` (String) — If your initial ListEndpointAccess operation returns a nextToken,
//!   you can include the returned nextToken in following ListEndpointAccess operations, which
//!   returns results in the next page.
//! * `ownerAccount` (OwnerAccount, len 1..12, pattern (\d{12})) — The owner Amazon Web
//!   Services account for the Amazon Redshift Serverless workgroup.
//! * `vpcId` (String) — The unique identifier of the virtual private cloud with access to
//!   Amazon Redshift Serverless.
//! * `workgroupName` (String) — The name of the workgroup associated with the VPC endpoint to
//!   return.
//!
//! ## Output
//!
//! * `endpoints` (EndpointAccessList) **required** — The returned VPC endpoints.
//! * `nextToken` (String) — When nextToken is returned, there are more results available. The
//!   value of nextToken is a unique pagination token for each page. Make the call again using
//!   the returned token to retrieve the next page.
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
// `ListEndpointAccessError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListEndpointAccessError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.redshiftserverless#ListEndpointAccess")]
#[derive(Debug)]
pub enum ListEndpointAccessErrorModeled {
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_endpoint_access::ListEndpointAccessError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListEndpointAccessError = crate::scaffolded::Scaffolded<ListEndpointAccessErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListEndpointAccessErrorModeled> for ListEndpointAccessError {
    fn from(modeled: ListEndpointAccessErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListEndpointAccess` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListEndpointAccess<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListEndpointAccess<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListEndpointAccess<Eng>
{
    type Input = ListEndpointAccessInput;
    type Output = ListEndpointAccessOutput;
    type Error = ListEndpointAccessError;

    const NAME: &'static str = "ListEndpointAccess";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_ENDPOINT_ACCESS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_ENDPOINT_ACCESS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use ListEndpointAccessErrorModeled as Error;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            Error::InternalServerException(InternalServerException {
                message: "The redshift-serverless store is unreachable.".into(),
            })
        })?;
        let _ = ctx;
        let store = state.lock();
        let page = crate::state::page_matching(
            &store.endpoints,
            |ep| {
                input
                    .owner_account
                    .as_deref()
                    .is_none_or(|a| a == ::engine::emulator_account_id())
                    && input
                        .workgroup_name
                        .as_ref()
                        .is_none_or(|w| ep.workgroup_name.as_ref() == Some(w))
                    && input.vpc_id.as_ref().is_none_or(|v| {
                        ep.vpc_endpoint.as_ref().and_then(|e| e.vpc_id.as_ref()) == Some(v)
                    })
            },
            input.next_token.as_deref(),
            input.max_results,
        )
        .map_err(|message| Error::ValidationException(ValidationException { message }))?;
        Ok(ListEndpointAccessOutput {
            endpoints: page.items.into_iter().cloned().collect(),
            next_token: page.next_token,
        })
    }
}
