// SPDX-License-Identifier: CC0-1.0

//! @op ListAccountsForParent
//! Synthetic account membership and request tracking on the shared local hierarchy.

#[allow(unused_imports)]
use super::types::*;
use crate::state::policies as p;
use crate::state::ManagementAccountRefusal;

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#ListAccountsForParent")]
#[derive(Debug)]
pub enum ListAccountsForParentErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    InvalidInputException(InvalidInputException),
    ParentNotFoundException(ParentNotFoundException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
}

pub type ListAccountsForParentError =
    crate::scaffolded::Scaffolded<ListAccountsForParentErrorModeled>;

impl From<ListAccountsForParentErrorModeled> for ListAccountsForParentError {
    fn from(modeled: ListAccountsForParentErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct ListAccountsForParent<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListAccountsForParent<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListAccountsForParent<Eng>
{
    type Input = ListAccountsForParentInput;
    type Output = ListAccountsForParentOutput;
    type Error = ListAccountsForParentError;

    const NAME: &'static str = "ListAccountsForParent";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_ACCOUNTS_FOR_PARENT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_ACCOUNTS_FOR_PARENT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use ListAccountsForParentErrorModeled as E;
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
        if !store.parent_exists(&input.parent_id) {
            return Err(E::ParentNotFoundException(ParentNotFoundException {
                message: Some("Parent not found.".into()),
            })
            .into());
        }
        let scope = format!("members/{}", input.parent_id);
        let mut ids = store
            .account_children(&input.parent_id)
            .map(str::to_owned)
            .collect::<Vec<_>>();
        ids.sort();
        let page = p::page(&scope, &ids, input.next_token.as_deref(), input.max_results)
            .ok_or_else(|| E::InvalidInputException(p::cursor_error()))?;
        let accounts = page
            .ids
            .iter()
            .map(|id| {
                store
                    .accounts
                    .get(id)
                    .map(|a| a.to_modelled(store.account_paths(id)))
                    .ok_or_else(crate::state::state_unavailable)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ListAccountsForParentOutput {
            accounts: Some(accounts),
            next_token: page.next_token,
        })
    }
}
