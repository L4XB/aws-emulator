// SPDX-License-Identifier: CC0-1.0

//! @op DetachPolicy
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[derive(Debug, Clone, Default)]
pub struct DetachPolicyOutput;

impl DetachPolicyOutput {
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    );
}

pub static DETACH_POLICY_OUTPUT_SCHEMA: &::aws_smithy_schema::Schema = &DetachPolicyOutput::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for DetachPolicyOutput {
    fn serialize_members(
        &self,
        _s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
        Ok(())
    }
}

#[smithy_macros::operation_error("com.amazonaws.organizations#DetachPolicy")]
#[derive(Debug)]
pub enum DetachPolicyErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    ConstraintViolationException(ConstraintViolationException),
    InvalidInputException(InvalidInputException),
    PolicyChangesInProgressException(PolicyChangesInProgressException),
    PolicyNotAttachedException(PolicyNotAttachedException),
    PolicyNotFoundException(PolicyNotFoundException),
    ServiceException(ServiceException),
    TargetNotFoundException(TargetNotFoundException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type DetachPolicyError = crate::scaffolded::Scaffolded<DetachPolicyErrorModeled>;

impl From<DetachPolicyErrorModeled> for DetachPolicyError {
    fn from(modeled: DetachPolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct DetachPolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DetachPolicy<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DetachPolicy<Eng>
{
    type Input = DetachPolicyInput;
    type Output = DetachPolicyOutput;
    type Error = DetachPolicyError;

    const NAME: &'static str = "DetachPolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DETACH_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = DETACH_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use DetachPolicyErrorModeled as E;
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(crate::state::state_unavailable)?;
        let mut store = state.lock();
        if let Some(refusal) = store.management_account_refusal() {
            return Err(match refusal {
                ManagementAccountRefusal::NotInUse(e) => E::AWSOrganizationsNotInUseException(e),
                ManagementAccountRefusal::AccessDenied(e) => E::AccessDeniedException(e),
            }
            .into());
        }
        let record = store
            .policy_records
            .get(&input.policy_id)
            .ok_or_else(|| E::PolicyNotFoundException(p::missing()))?;
        if store.policy_target(&input.target_id).is_none() {
            return Err(E::TargetNotFoundException(p::no_target()).into());
        }
        if !record.attached(&input.target_id) {
            return Err(E::PolicyNotAttachedException(PolicyNotAttachedException {
                message: Some("Policy is not directly attached.".into()),
            })
            .into());
        }
        if record.managed && record.kind == p::RCP {
            return Err(E::InvalidInputException(p::invalid(
                "NON_DETACHABLE_POLICY",
                "The default RCP cannot be detached.",
            ))
            .into());
        }
        if store
            .matching_ids(&record.kind, Some(&input.target_id))
            .len()
            <= 1
        {
            return Err(E::ConstraintViolationException(p::limit(
                "MIN_POLICY_TYPE_ATTACHMENT_LIMIT_EXCEEDED",
            ))
            .into());
        }
        let policy = store
            .policy_records
            .get_mut(&input.policy_id)
            .ok_or_else(|| E::PolicyNotFoundException(p::missing()))?;
        if !policy.overrides.remove(&input.target_id) {
            policy.overrides.insert(input.target_id);
        }
        Ok(DetachPolicyOutput)
    }
}
