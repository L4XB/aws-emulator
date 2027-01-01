// SPDX-License-Identifier: CC0-1.0

//! @op AttachPolicy
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[derive(Debug, Clone, Default)]
pub struct AttachPolicyOutput;

impl AttachPolicyOutput {
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    );
}

pub static ATTACH_POLICY_OUTPUT_SCHEMA: &::aws_smithy_schema::Schema = &AttachPolicyOutput::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for AttachPolicyOutput {
    fn serialize_members(
        &self,
        _s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
        Ok(())
    }
}

#[smithy_macros::operation_error("com.amazonaws.organizations#AttachPolicy")]
#[derive(Debug)]
pub enum AttachPolicyErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    ConstraintViolationException(ConstraintViolationException),
    DuplicatePolicyAttachmentException(DuplicatePolicyAttachmentException),
    InvalidInputException(InvalidInputException),
    PolicyChangesInProgressException(PolicyChangesInProgressException),
    PolicyNotFoundException(PolicyNotFoundException),
    PolicyTypeNotEnabledException(PolicyTypeNotEnabledException),
    ServiceException(ServiceException),
    TargetNotFoundException(TargetNotFoundException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type AttachPolicyError = crate::scaffolded::Scaffolded<AttachPolicyErrorModeled>;

impl From<AttachPolicyErrorModeled> for AttachPolicyError {
    fn from(modeled: AttachPolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct AttachPolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> AttachPolicy<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for AttachPolicy<Eng>
{
    type Input = AttachPolicyInput;
    type Output = AttachPolicyOutput;
    type Error = AttachPolicyError;

    const NAME: &'static str = "AttachPolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::ATTACH_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = ATTACH_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use AttachPolicyErrorModeled as E;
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
        if !store.type_enabled(&record.kind) {
            return Err(
                E::PolicyTypeNotEnabledException(PolicyTypeNotEnabledException {
                    message: Some("Enable the policy type first.".into()),
                })
                .into(),
            );
        }
        if record.attached(&input.target_id) {
            return Err(E::DuplicatePolicyAttachmentException(
                DuplicatePolicyAttachmentException {
                    message: Some("Policy already attached.".into()),
                },
            )
            .into());
        }
        let quota = if record.kind == p::SCP { 10 } else { 5 };
        if store
            .matching_ids(&record.kind, Some(&input.target_id))
            .len()
            >= quota
        {
            return Err(E::ConstraintViolationException(p::limit(
                "MAX_POLICY_TYPE_ATTACHMENT_LIMIT_EXCEEDED",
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
        Ok(AttachPolicyOutput)
    }
}
