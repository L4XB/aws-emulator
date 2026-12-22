// SPDX-License-Identifier: CC0-1.0

//! @op CreatePolicy
//! Control-plane operations on local SCP and RCP documents and direct attachments.

#[allow(unused_imports)]
use super::types::*;
use crate::state::{policies as p, ManagementAccountRefusal};

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[smithy_macros::operation_error("com.amazonaws.organizations#CreatePolicy")]
#[derive(Debug)]
pub enum CreatePolicyErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    ConstraintViolationException(ConstraintViolationException),
    DuplicatePolicyException(DuplicatePolicyException),
    InvalidInputException(InvalidInputException),
    MalformedPolicyDocumentException(MalformedPolicyDocumentException),
    PolicyTypeNotAvailableForOrganizationException(PolicyTypeNotAvailableForOrganizationException),
    ServiceException(ServiceException),
    TooManyRequestsException(TooManyRequestsException),
    UnsupportedAPIEndpointException(UnsupportedAPIEndpointException),
}

pub type CreatePolicyError = crate::scaffolded::Scaffolded<CreatePolicyErrorModeled>;

impl From<CreatePolicyErrorModeled> for CreatePolicyError {
    fn from(modeled: CreatePolicyErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct CreatePolicy<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreatePolicy<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreatePolicy<Eng>
{
    type Input = CreatePolicyInput;
    type Output = CreatePolicyOutput;
    type Error = CreatePolicyError;

    const NAME: &'static str = "CreatePolicy";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_POLICY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_POLICY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use CreatePolicyErrorModeled as E;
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
        let kind = input.r#type;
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
        if input.tags.as_ref().is_some_and(|tags| !tags.is_empty()) {
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "CreatePolicy with tags",
            ));
        }
        let content = input.content;
        if content.chars().count() > if kind == p::SCP { 10_240 } else { 5_120 } {
            return Err(
                E::ConstraintViolationException(p::limit("POLICY_CONTENT_LIMIT_EXCEEDED")).into(),
            );
        }
        if !p::document(&kind, &content) {
            return Err(E::MalformedPolicyDocumentException(p::malformed()).into());
        }
        if store
            .policy_records
            .values()
            .any(|r| r.kind == kind && r.name == input.name)
        {
            return Err(E::DuplicatePolicyException(p::duplicate()).into());
        }
        if store
            .policy_records
            .values()
            .filter(|r| r.kind == kind && !r.managed)
            .count()
            >= if kind == p::SCP { 10_000 } else { 2_000 }
        {
            return Err(
                E::ConstraintViolationException(p::limit("POLICY_NUMBER_LIMIT_EXCEEDED")).into(),
            );
        }
        let organization = org.id.clone();
        let id = format!("p-{}", store.mint_suffix(8));
        let arn = ::engine::emulator_arn(
            crate::state::ARN_SERVICE,
            crate::state::ARN_REGION,
            &format!("policy/{organization}/{}/{id}", kind.to_ascii_lowercase()),
        );
        let record = p::Record {
            id: id.clone(),
            arn,
            name: input.name,
            description: input.description,
            kind,
            content,
            managed: false,
            overrides: Default::default(),
        };
        let policy = record.model();
        store.policy_records.insert(id, record);
        Ok(CreatePolicyOutput {
            policy: Some(policy),
        })
    }
}
