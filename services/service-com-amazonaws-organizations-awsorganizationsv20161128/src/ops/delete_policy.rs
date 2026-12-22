// SPDX-License-Identifier: CC0-1.0

//! @op DeletePolicy
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[derive(Debug, Clone, Default)]
pub struct DeletePolicyOutput;

impl DeletePolicyOutput {
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    );
}

pub static DELETE_POLICY_OUTPUT_SCHEMA: &::aws_smithy_schema::Schema = &DeletePolicyOutput::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for DeletePolicyOutput {
    fn serialize_members(
        &self,
        _s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
        Ok(())
    }
}

#[smithy_macros::operation_error("com.amazonaws.organizations#DeletePolicy")]
#[derive(Debug)]
pub enum DeletePolicyErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    InvalidInputException(InvalidInputException),
    PolicyInUseException(PolicyInUseException),
    PolicyNotFoundException(PolicyNotFoundException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type DeletePolicyError = crate::scaffolded::Scaffolded<DeletePolicyErrorModeled>;

impl From<DeletePolicyErrorModeled> for DeletePolicyError {
    fn from(modeled: DeletePolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct DeletePolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeletePolicy<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeletePolicy<Eng>
{
    type Input = DeletePolicyInput;
    type Output = DeletePolicyOutput;
    type Error = DeletePolicyError;

    const NAME: &'static str = "DeletePolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = DELETE_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use DeletePolicyErrorModeled as E;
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
        if !record.overrides.is_empty() {
            return Err(E::PolicyInUseException(PolicyInUseException {
                message: Some("Detach the policy before deleting it.".into()),
            })
            .into());
        }
        store.policy_records.remove(&input.policy_id);
        Ok(DeletePolicyOutput)
    }
}
