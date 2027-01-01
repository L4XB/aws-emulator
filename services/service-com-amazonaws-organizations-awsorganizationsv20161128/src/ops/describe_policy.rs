// SPDX-License-Identifier: CC0-1.0

//! @op DescribePolicy
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#DescribePolicy")]
#[derive(Debug)]
pub enum DescribePolicyErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    InvalidInputException(InvalidInputException),
    PolicyNotFoundException(PolicyNotFoundException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type DescribePolicyError = crate::scaffolded::Scaffolded<DescribePolicyErrorModeled>;

impl From<DescribePolicyErrorModeled> for DescribePolicyError {
    fn from(modeled: DescribePolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct DescribePolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribePolicy<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribePolicy<Eng>
{
    type Input = DescribePolicyInput;
    type Output = DescribePolicyOutput;
    type Error = DescribePolicyError;

    const NAME: &'static str = "DescribePolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use DescribePolicyErrorModeled as E;
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(crate::state::state_unavailable)?;
        let store = state.lock();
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
        Ok(DescribePolicyOutput {
            policy: Some(record.model()),
        })
    }
}
