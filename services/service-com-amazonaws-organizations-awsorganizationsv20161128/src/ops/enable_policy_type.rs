// SPDX-License-Identifier: CC0-1.0

//! @op EnablePolicyType
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#EnablePolicyType")]
#[derive(Debug)]
pub enum EnablePolicyTypeErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    ConstraintViolationException(ConstraintViolationException),
    InvalidInputException(InvalidInputException),
    PolicyChangesInProgressException(PolicyChangesInProgressException),
    PolicyTypeAlreadyEnabledException(PolicyTypeAlreadyEnabledException),
    PolicyTypeNotAvailableForOrganizationException(PolicyTypeNotAvailableForOrganizationException),
    RootNotFoundException(RootNotFoundException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type EnablePolicyTypeError = crate::scaffolded::Scaffolded<EnablePolicyTypeErrorModeled>;

impl From<EnablePolicyTypeErrorModeled> for EnablePolicyTypeError {
    fn from(modeled: EnablePolicyTypeErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct EnablePolicyType<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> EnablePolicyType<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for EnablePolicyType<Eng>
{
    type Input = EnablePolicyTypeInput;
    type Output = EnablePolicyTypeOutput;
    type Error = EnablePolicyTypeError;

    const NAME: &'static str = "EnablePolicyType";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::ENABLE_POLICY_TYPE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::ENABLE_POLICY_TYPE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use EnablePolicyTypeErrorModeled as E;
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
        let kind = input.policy_type;
        if !matches!(kind.as_str(), p::SCP | p::RCP) {
            return Err(crate::scaffolded::Scaffolded::not_implemented(Self::NAME));
        }
        let org = store
            .organization
            .as_ref()
            .ok_or_else(crate::state::state_unavailable)?;
        if org.feature_set != crate::state::DEFAULT_FEATURE_SET {
            return Err(E::PolicyTypeNotAvailableForOrganizationException(
                PolicyTypeNotAvailableForOrganizationException {
                    message: Some("Enable all features first.".into()),
                },
            )
            .into());
        }
        if store.root().is_none_or(|r| r.id != input.root_id) {
            return Err(E::RootNotFoundException(RootNotFoundException {
                message: Some("Root not found.".into()),
            })
            .into());
        }
        if store.type_enabled(&kind) {
            return Err(
                E::PolicyTypeAlreadyEnabledException(PolicyTypeAlreadyEnabledException {
                    message: Some("Policy type is already enabled.".into()),
                })
                .into(),
            );
        }
        store.enable_type(kind);
        Ok(EnablePolicyTypeOutput {
            root: store.root().map(|r| r.to_modelled()),
        })
    }
}
