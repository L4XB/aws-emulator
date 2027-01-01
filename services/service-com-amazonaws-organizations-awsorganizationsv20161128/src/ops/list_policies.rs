// SPDX-License-Identifier: CC0-1.0

//! @op ListPolicies
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#ListPolicies")]
#[derive(Debug)]
pub enum ListPoliciesErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    InvalidInputException(InvalidInputException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type ListPoliciesError = crate::scaffolded::Scaffolded<ListPoliciesErrorModeled>;

impl From<ListPoliciesErrorModeled> for ListPoliciesError {
    fn from(modeled: ListPoliciesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct ListPolicies<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListPolicies<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListPolicies<Eng>
{
    type Input = ListPoliciesInput;
    type Output = ListPoliciesOutput;
    type Error = ListPoliciesError;

    const NAME: &'static str = "ListPolicies";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_POLICIES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_POLICIES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use ListPoliciesErrorModeled as E;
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
        let target: Option<&str> = None;
        let kind = input.filter;
        if !matches!(kind.as_str(), p::SCP | p::RCP) {
            return Err(crate::scaffolded::Scaffolded::not_implemented(Self::NAME));
        }
        let ids = store.matching_ids(&kind, target);
        let scope = format!("{}:{}:{}", Self::NAME, kind, target.unwrap_or(""));
        let page = p::page(&scope, &ids, input.next_token.as_deref(), input.max_results)
            .ok_or_else(|| E::InvalidInputException(p::cursor_error()))?;
        let policies = page
            .ids
            .iter()
            .map(|id| store.policy_records[id].summary())
            .collect();
        Ok(ListPoliciesOutput {
            policies: Some(policies),
            next_token: page.next_token,
        })
    }
}
