// SPDX-License-Identifier: CC0-1.0

//! @op UpdatePolicy
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#UpdatePolicy")]
#[derive(Debug)]
pub enum UpdatePolicyErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    ConstraintViolationException(ConstraintViolationException),
    DuplicatePolicyException(DuplicatePolicyException),
    InvalidInputException(InvalidInputException),
    MalformedPolicyDocumentException(MalformedPolicyDocumentException),
    PolicyChangesInProgressException(PolicyChangesInProgressException),
    PolicyNotFoundException(PolicyNotFoundException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type UpdatePolicyError = crate::scaffolded::Scaffolded<UpdatePolicyErrorModeled>;

impl From<UpdatePolicyErrorModeled> for UpdatePolicyError {
    fn from(modeled: UpdatePolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct UpdatePolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdatePolicy<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdatePolicy<Eng>
{
    type Input = UpdatePolicyInput;
    type Output = UpdatePolicyOutput;
    type Error = UpdatePolicyError;

    const NAME: &'static str = "UpdatePolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::UPDATE_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use UpdatePolicyErrorModeled as E;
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
        if record.managed {
            return Err(E::InvalidInputException(p::immutable()).into());
        }
        if input.content.is_none() && input.description.is_none() && input.name.is_none() {
            return Err(E::InvalidInputException(p::invalid(
                "INVALID_SYNTAX_POLICY",
                "Supply a policy property to update.",
            ))
            .into());
        }
        let kind = record.kind.clone();
        let name = input.name.unwrap_or_else(|| record.name.clone());
        if store
            .policy_records
            .values()
            .any(|r| r.kind == kind && r.id != input.policy_id && r.name == name)
        {
            return Err(E::DuplicatePolicyException(p::duplicate()).into());
        }
        let content = input.content.unwrap_or_else(|| record.content.clone());
        if content.chars().count() > if kind == p::SCP { 10_240 } else { 5_120 } {
            return Err(
                E::ConstraintViolationException(p::limit("POLICY_CONTENT_LIMIT_EXCEEDED")).into(),
            );
        }
        if !p::document(&kind, &content) {
            return Err(E::MalformedPolicyDocumentException(p::malformed()).into());
        }
        let policy = store
            .policy_records
            .get_mut(&input.policy_id)
            .ok_or_else(|| E::PolicyNotFoundException(p::missing()))?;
        policy.name = name;
        policy.content = content;
        if let Some(description) = input.description {
            policy.description = description;
        }
        Ok(UpdatePolicyOutput {
            policy: Some(policy.model()),
        })
    }
}
