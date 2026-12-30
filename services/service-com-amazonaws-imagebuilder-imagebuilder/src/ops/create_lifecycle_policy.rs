// SPDX-License-Identifier: CC0-1.0

//! @op CreateLifecyclePolicy
//! Register a regional lifecycle policy, with atomic name reservation and idempotent retries.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateLifecyclePolicyError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-imagebuilder-imagebuilder.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateLifecyclePolicyError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.imagebuilder#CreateLifecyclePolicy")]
#[derive(Debug)]
pub enum CreateLifecyclePolicyErrorModeled {
    CallRateLimitExceededException(CallRateLimitExceededException),
    ClientException(ClientException),
    DryRunOperationException(DryRunOperationException),
    ForbiddenException(ForbiddenException),
    IdempotentParameterMismatchException(IdempotentParameterMismatchException),
    InvalidRequestException(InvalidRequestException),
    ResourceAlreadyExistsException(ResourceAlreadyExistsException),
    ResourceInUseException(ResourceInUseException),
    ServiceException(ServiceException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ServiceUnavailableException(ServiceUnavailableException),
}

/// Modeled responses for this operation.
pub type CreateLifecyclePolicyError =
    crate::scaffolded::Scaffolded<CreateLifecyclePolicyErrorModeled>;

impl From<CreateLifecyclePolicyErrorModeled> for CreateLifecyclePolicyError {
    fn from(modeled: CreateLifecyclePolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateLifecyclePolicy` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateLifecyclePolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateLifecyclePolicy<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateLifecyclePolicy<Eng>
{
    type Input = CreateLifecyclePolicyInput;
    type Output = CreateLifecyclePolicyOutput;
    type Error = CreateLifecyclePolicyError;

    const NAME: &'static str = "CreateLifecyclePolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_LIFECYCLE_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_LIFECYCLE_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state as s;
        use CreateLifecyclePolicyErrorModeled as E;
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
        let tags = input.tags.map(s::into_ordered_tags);
        let fingerprint = rules.fingerprint(&input.name, tags.as_ref(), input.dry_run);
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
            return Ok(CreateLifecyclePolicyOutput {
                client_token: Some(prior.client_token.clone()),
                lifecycle_policy_arn: Some(prior.arn.clone()),
            });
        }
        let arn = s::lifecycle_arn(&region, &input.name);
        if store.lifecycle_policies.contains_key(&arn) {
            return Err(
                E::ResourceAlreadyExistsException(ResourceAlreadyExistsException {
                    message: Some(s::resource_already_exists_message(&arn)),
                })
                .into(),
            );
        }
        if store.lifecycle_policies.len() >= s::MAX_LIFECYCLE_POLICIES {
            return Err(
                E::ServiceQuotaExceededException(ServiceQuotaExceededException {
                    message: Some("Lifecycle policy capacity reached.".into()),
                })
                .into(),
            );
        }
        if input.dry_run {
            return Err(E::DryRunOperationException(DryRunOperationException {
                message: Some(s::dry_run_message()),
            })
            .into());
        }
        store.lifecycle_policies.insert(
            arn.clone(),
            s::LifecycleRecord {
                region: region.clone(),
                arn: arn.clone(),
                name: input.name,
                rules,
                tags,
                created: std::time::SystemTime::now().into(),
                updated: None,
            },
        );
        store.file_create_receipt(
            Self::NAME,
            &region,
            &input.client_token,
            fingerprint,
            s::new_request_id(),
            arn.clone(),
        );
        Ok(CreateLifecyclePolicyOutput {
            client_token: Some(input.client_token),
            lifecycle_policy_arn: Some(arn),
        })
    }
}
