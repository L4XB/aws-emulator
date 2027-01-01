// SPDX-License-Identifier: CC0-1.0

//! @op DescribeCreateAccountStatus
//! Synthetic account membership and request tracking on the shared local hierarchy.

use crate::state::ManagementAccountRefusal;

#[allow(unused_imports)]
use super::types::*;

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#DescribeCreateAccountStatus")]
#[derive(Debug)]
pub enum DescribeCreateAccountStatusErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    CreateAccountStatusNotFoundException(CreateAccountStatusNotFoundException),
    InvalidInputException(InvalidInputException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type DescribeCreateAccountStatusError =
    crate::scaffolded::Scaffolded<DescribeCreateAccountStatusErrorModeled>;

impl From<DescribeCreateAccountStatusErrorModeled> for DescribeCreateAccountStatusError {
    fn from(modeled: DescribeCreateAccountStatusErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct DescribeCreateAccountStatus<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeCreateAccountStatus<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeCreateAccountStatus<Eng>
{
    type Input = DescribeCreateAccountStatusInput;
    type Output = DescribeCreateAccountStatusOutput;
    type Error = DescribeCreateAccountStatusError;

    const NAME: &'static str = "DescribeCreateAccountStatus";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_CREATE_ACCOUNT_STATUS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_CREATE_ACCOUNT_STATUS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use DescribeCreateAccountStatusErrorModeled as E;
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
        let status = store
            .creation_requests
            .iter()
            .find(|r| r.id.as_deref() == Some(input.create_account_request_id.as_str()))
            .ok_or_else(|| {
                E::CreateAccountStatusNotFoundException(CreateAccountStatusNotFoundException {
                    message: Some("Unknown account request.".into()),
                })
            })?;
        Ok(DescribeCreateAccountStatusOutput {
            create_account_status: Some(status.clone()),
        })
    }
}
