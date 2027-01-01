// SPDX-License-Identifier: CC0-1.0

//! @op ListParents
//! Return the stored direct parents of an OU or member account.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#ListParents")]
#[derive(Debug)]
pub enum ListParentsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ChildNotFoundException(ChildNotFoundException),
    InvalidInputException(InvalidInputException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
}

pub type ListParentsError = crate::scaffolded::Scaffolded<ListParentsErrorModeled>;

impl From<ListParentsErrorModeled> for ListParentsError {
    fn from(modeled: ListParentsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct ListParents<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListParents<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListParents<Eng>
{
    type Input = ListParentsInput;
    type Output = ListParentsOutput;
    type Error = ListParentsError;

    const NAME: &'static str = "ListParents";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_PARENTS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_PARENTS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use ListParentsErrorModeled as E;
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
        let ids: Vec<_> = store
            .children
            .iter()
            .filter(|(_, cs)| cs.iter().any(|child| child.id == input.child_id))
            .map(|(id, _)| id.clone())
            .collect();
        if ids.is_empty() {
            return Err(E::ChildNotFoundException(ChildNotFoundException {
                message: Some("Child not found.".into()),
            })
            .into());
        }
        let scope = format!("parents/{}", input.child_id);
        let page = p::page(&scope, &ids, input.next_token.as_deref(), input.max_results)
            .ok_or_else(|| E::InvalidInputException(p::cursor_error()))?;
        let parents = page
            .ids
            .into_iter()
            .map(|id| Parent {
                r#type: Some(
                    if store.organizational_units.contains_key(&id) {
                        "ORGANIZATIONAL_UNIT"
                    } else {
                        "ROOT"
                    }
                    .into(),
                ),
                id: Some(id),
            })
            .collect();
        Ok(ListParentsOutput {
            parents: Some(parents),
            next_token: page.next_token,
        })
    }
}
