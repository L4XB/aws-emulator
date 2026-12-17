// SPDX-License-Identifier: CC0-1.0

//! @op ListLifecycleExecutions
//! Report the empty history of registered policies and images. No lifecycle scheduler runs here.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListLifecycleExecutionsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-imagebuilder-imagebuilder.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListLifecycleExecutionsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.imagebuilder#ListLifecycleExecutions")]
#[derive(Debug)]
pub enum ListLifecycleExecutionsErrorModeled {
    CallRateLimitExceededException(CallRateLimitExceededException),
    ClientException(ClientException),
    ForbiddenException(ForbiddenException),
    InvalidPaginationTokenException(InvalidPaginationTokenException),
    InvalidRequestException(InvalidRequestException),
    ServiceException(ServiceException),
    ServiceUnavailableException(ServiceUnavailableException),
}

/// Modeled responses for this operation.
pub type ListLifecycleExecutionsError =
    crate::scaffolded::Scaffolded<ListLifecycleExecutionsErrorModeled>;

impl From<ListLifecycleExecutionsErrorModeled> for ListLifecycleExecutionsError {
    fn from(modeled: ListLifecycleExecutionsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListLifecycleExecutions` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListLifecycleExecutions<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListLifecycleExecutions<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListLifecycleExecutions<Eng>
{
    type Input = ListLifecycleExecutionsInput;
    type Output = ListLifecycleExecutionsOutput;
    type Error = ListLifecycleExecutionsError;

    const NAME: &'static str = "ListLifecycleExecutions";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_LIFECYCLE_EXECUTIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_LIFECYCLE_EXECUTIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state as s;
        use ListLifecycleExecutionsErrorModeled as E;
        let state = s::service_state(&*self.engine).ok_or_else(|| {
            E::ServiceException(ServiceException {
                message: Some(s::store_unavailable_message()),
            })
        })?;
        let region = s::request_region(ctx.parts());
        let arn = input.resource_arn;
        let store = state.lock();
        if !store
            .lifecycle_policies
            .get(&arn)
            .is_some_and(|r| r.region == region)
            && store.image(&arn, &region).is_none()
        {
            return Err(E::InvalidRequestException(InvalidRequestException {
                message: Some(s::resource_arn_not_found_message(&arn)),
            })
            .into());
        }
        if input.next_token.is_some() {
            return Err(
                E::InvalidPaginationTokenException(InvalidPaginationTokenException {
                    message: Some(s::invalid_pagination_token_message()),
                })
                .into(),
            );
        }
        Ok(ListLifecycleExecutionsOutput {
            lifecycle_executions: Some(Vec::new()),
            next_token: None,
        })
    }
}
