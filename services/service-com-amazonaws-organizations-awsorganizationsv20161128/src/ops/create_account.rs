// SPDX-License-Identifier: CC0-1.0

//! @op CreateAccount
//! Synthetic account membership and request tracking on the shared local hierarchy.

use crate::state::ManagementAccountRefusal;

#[allow(unused_imports)]
use super::types::*;

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#CreateAccount")]
#[derive(Debug)]
pub enum CreateAccountErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    ConstraintViolationException(ConstraintViolationException),
    FinalizingOrganizationException(FinalizingOrganizationException),
    InvalidInputException(InvalidInputException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type CreateAccountError = crate::scaffolded::Scaffolded<CreateAccountErrorModeled>;

impl From<CreateAccountErrorModeled> for CreateAccountError {
    fn from(modeled: CreateAccountErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct CreateAccount<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateAccount<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateAccount<Eng>
{
    type Input = CreateAccountInput;
    type Output = CreateAccountOutput;
    type Error = CreateAccountError;

    const NAME: &'static str = "CreateAccount";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_ACCOUNT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_ACCOUNT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use CreateAccountErrorModeled as E;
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
        if input.role_name.is_some()
            || input.iam_user_access_to_billing.is_some()
            || input.tags.as_ref().is_some_and(|tags| !tags.is_empty())
        {
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "CreateAccount with role, billing or tag options",
            ));
        }
        let status = store
            .create_member(input.email, input.account_name)
            .ok_or_else(crate::state::state_unavailable)?;
        Ok(CreateAccountOutput {
            create_account_status: Some(status),
        })
    }
}
