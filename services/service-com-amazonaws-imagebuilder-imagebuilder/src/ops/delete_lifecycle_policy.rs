// SPDX-License-Identifier: CC0-1.0

//! @op DeleteLifecyclePolicy
//! Remove only an existing lifecycle policy in the addressed Region.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DeleteLifecyclePolicyError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-imagebuilder-imagebuilder.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteLifecyclePolicyError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.imagebuilder#DeleteLifecyclePolicy")]
#[derive(Debug)]
pub enum DeleteLifecyclePolicyErrorModeled {
    CallRateLimitExceededException(CallRateLimitExceededException),
    ClientException(ClientException),
    ForbiddenException(ForbiddenException),
    InvalidRequestException(InvalidRequestException),
    ResourceDependencyException(ResourceDependencyException),
    ServiceException(ServiceException),
    ServiceUnavailableException(ServiceUnavailableException),
}

/// Modeled responses for this operation.
pub type DeleteLifecyclePolicyError =
    crate::scaffolded::Scaffolded<DeleteLifecyclePolicyErrorModeled>;

impl From<DeleteLifecyclePolicyErrorModeled> for DeleteLifecyclePolicyError {
    fn from(modeled: DeleteLifecyclePolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteLifecyclePolicy` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteLifecyclePolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteLifecyclePolicy<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteLifecyclePolicy<Eng>
{
    type Input = DeleteLifecyclePolicyInput;
    type Output = DeleteLifecyclePolicyOutput;
    type Error = DeleteLifecyclePolicyError;

    const NAME: &'static str = "DeleteLifecyclePolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_LIFECYCLE_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_LIFECYCLE_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state as s;
        use DeleteLifecyclePolicyErrorModeled as E;
        let state = s::service_state(&*self.engine).ok_or_else(|| {
            E::ServiceException(ServiceException {
                message: Some(s::store_unavailable_message()),
            })
        })?;
        let region = s::request_region(ctx.parts());
        let arn = input.lifecycle_policy_arn;
        let missing = || {
            E::InvalidRequestException(InvalidRequestException {
                message: Some(s::resource_arn_not_found_message(&arn)),
            })
        };
        let mut store = state.lock();
        store
            .lifecycle_policies
            .get(&arn)
            .filter(|r| r.region == region)
            .ok_or_else(missing)?;
        store.lifecycle_policies.remove(&arn);
        Ok(DeleteLifecyclePolicyOutput {
            lifecycle_policy_arn: Some(arn),
        })
    }
}
