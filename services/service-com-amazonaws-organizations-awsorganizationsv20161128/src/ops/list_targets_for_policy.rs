// SPDX-License-Identifier: CC0-1.0

//! @op ListTargetsForPolicy
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#ListTargetsForPolicy")]
#[derive(Debug)]
pub enum ListTargetsForPolicyErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    InvalidInputException(InvalidInputException),
    PolicyNotFoundException(PolicyNotFoundException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type ListTargetsForPolicyError =
    crate::scaffolded::Scaffolded<ListTargetsForPolicyErrorModeled>;

impl From<ListTargetsForPolicyErrorModeled> for ListTargetsForPolicyError {
    fn from(modeled: ListTargetsForPolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct ListTargetsForPolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListTargetsForPolicy<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListTargetsForPolicy<Eng>
{
    type Input = ListTargetsForPolicyInput;
    type Output = ListTargetsForPolicyOutput;
    type Error = ListTargetsForPolicyError;

    const NAME: &'static str = "ListTargetsForPolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_TARGETS_FOR_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_TARGETS_FOR_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use ListTargetsForPolicyErrorModeled as E;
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
        let ids = store.direct_targets(record);
        let scope = format!("targets/{}", input.policy_id);
        let page = p::page(&scope, &ids, input.next_token.as_deref(), input.max_results)
            .ok_or_else(|| E::InvalidInputException(p::cursor_error()))?;
        let targets = page
            .ids
            .iter()
            .filter_map(|id| store.policy_target(id))
            .collect();
        Ok(ListTargetsForPolicyOutput {
            targets: Some(targets),
            next_token: page.next_token,
        })
    }
}
