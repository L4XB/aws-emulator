// SPDX-License-Identifier: CC0-1.0

//! @op ListCreateAccountStatus
//! Synthetic account membership and request tracking on the shared local hierarchy.

#[allow(unused_imports)]
use super::types::*;
use crate::state::policies as p;
use crate::state::ManagementAccountRefusal;

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#ListCreateAccountStatus")]
#[derive(Debug)]
pub enum ListCreateAccountStatusErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    InvalidInputException(InvalidInputException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type ListCreateAccountStatusError =
    crate::scaffolded::Scaffolded<ListCreateAccountStatusErrorModeled>;

impl From<ListCreateAccountStatusErrorModeled> for ListCreateAccountStatusError {
    fn from(modeled: ListCreateAccountStatusErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct ListCreateAccountStatus<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListCreateAccountStatus<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListCreateAccountStatus<Eng>
{
    type Input = ListCreateAccountStatusInput;
    type Output = ListCreateAccountStatusOutput;
    type Error = ListCreateAccountStatusError;

    const NAME: &'static str = "ListCreateAccountStatus";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_CREATE_ACCOUNT_STATUS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_CREATE_ACCOUNT_STATUS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use ListCreateAccountStatusErrorModeled as E;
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
        let mut states = input.states.unwrap_or_default();
        states.sort();
        states.dedup();
        let scope = format!("requests/{}", states.join(","));
        let selected: std::collections::BTreeMap<_, _> = store
            .creation_requests
            .iter()
            .filter(|s| {
                states.is_empty() || s.state.as_ref().is_some_and(|state| states.contains(state))
            })
            .filter_map(|s| Some((s.id.as_ref()?, s)))
            .collect();
        let ids = store
            .creation_requests
            .iter()
            .rev()
            .filter_map(|s| s.id.as_ref())
            .filter(|id| selected.contains_key(*id))
            .cloned()
            .collect::<Vec<_>>();
        let page = p::page(&scope, &ids, input.next_token.as_deref(), input.max_results)
            .ok_or_else(|| E::InvalidInputException(p::cursor_error()))?;
        let statuses = page.ids.iter().map(|id| selected[id].clone()).collect();
        Ok(ListCreateAccountStatusOutput {
            create_account_statuses: Some(statuses),
            next_token: page.next_token,
        })
    }
}
