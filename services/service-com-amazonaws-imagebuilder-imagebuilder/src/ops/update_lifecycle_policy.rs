// SPDX-License-Identifier: CC0-1.0

//! @op UpdateLifecyclePolicy
//! Replace mutable rules while preserving the original identity, resource type and tags.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UpdateLifecyclePolicyError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-imagebuilder-imagebuilder.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateLifecyclePolicyError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.imagebuilder#UpdateLifecyclePolicy")]
#[derive(Debug)]
pub enum UpdateLifecyclePolicyErrorModeled {
    CallRateLimitExceededException(CallRateLimitExceededException),
    ClientException(ClientException),
    ForbiddenException(ForbiddenException),
    IdempotentParameterMismatchException(IdempotentParameterMismatchException),
    InvalidParameterCombinationException(InvalidParameterCombinationException),
    InvalidRequestException(InvalidRequestException),
    ResourceInUseException(ResourceInUseException),
    ServiceException(ServiceException),
    ServiceUnavailableException(ServiceUnavailableException),
}

/// Modeled responses for this operation.
pub type UpdateLifecyclePolicyError =
    crate::scaffolded::Scaffolded<UpdateLifecyclePolicyErrorModeled>;

impl From<UpdateLifecyclePolicyErrorModeled> for UpdateLifecyclePolicyError {
    fn from(modeled: UpdateLifecyclePolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateLifecyclePolicy` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateLifecyclePolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateLifecyclePolicy<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateLifecyclePolicy<Eng>
{
    type Input = UpdateLifecyclePolicyInput;
    type Output = UpdateLifecyclePolicyOutput;
    type Error = UpdateLifecyclePolicyError;

    const NAME: &'static str = "UpdateLifecyclePolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_LIFECYCLE_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_LIFECYCLE_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state as s;
        use UpdateLifecyclePolicyErrorModeled as E;
        let state = s::service_state(&*self.engine).ok_or_else(|| {
            E::ServiceException(ServiceException {
                message: Some(s::store_unavailable_message()),
            })
        })?;
        let region = s::request_region(ctx.parts());
        let rules = s::LifecycleRules {
            description: input.description,
            status: input.status,
            execution_role: input.execution_role,
            resource_type: input.resource_type,
            details: input.policy_details,
            selection: input.resource_selection,
        };
        rules.validate().map_err(|why| {
            E::InvalidRequestException(InvalidRequestException {
                message: Some(why.into()),
            })
        })?;

        let fingerprint = rules.fingerprint(&input.lifecycle_policy_arn, None, false);
        let mut store = state.lock();
        if let Some(prior) = store.create_receipt(Self::NAME, &region, &input.client_token) {
            if prior.fingerprint != fingerprint {
                return Err(E::IdempotentParameterMismatchException(
                    IdempotentParameterMismatchException {
                        message: Some(s::idempotent_parameter_mismatch_message()),
                    },
                )
                .into());
            }
            return Ok(UpdateLifecyclePolicyOutput {
                lifecycle_policy_arn: Some(prior.arn.clone()),
            });
        }
        let arn = input.lifecycle_policy_arn;
        let missing = || {
            E::InvalidRequestException(InvalidRequestException {
                message: Some(s::resource_arn_not_found_message(&arn)),
            })
        };
        let record = store
            .lifecycle_policies
            .get_mut(&arn)
            .filter(|r| r.region == region)
            .ok_or_else(missing)?;
        if record.rules.resource_type != rules.resource_type {
            return Err(E::InvalidParameterCombinationException(
                InvalidParameterCombinationException {
                    message: Some("The resource type cannot change after creation.".into()),
                },
            )
            .into());
        }
        record.rules = rules;
        record.updated = Some(std::time::SystemTime::now().into());
        store.file_create_receipt(
            Self::NAME,
            &region,
            &input.client_token,
            fingerprint,
            s::new_request_id(),
            arn.clone(),
        );
        Ok(UpdateLifecyclePolicyOutput {
            lifecycle_policy_arn: Some(arn),
        })
    }
}
