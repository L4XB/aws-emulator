// SPDX-License-Identifier: CC0-1.0

//! @op MoveAccount
//! Synthetic account membership and request tracking on the shared local hierarchy.

#[allow(unused_imports)]
use super::types::*;
use crate::state::policies as p;
use crate::state::ManagementAccountRefusal;

smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-organizations-awsorganizationsv20161128.json"
);

#[derive(Debug, Clone, Default)]
pub struct MoveAccountOutput;

impl MoveAccountOutput {
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    );
}

pub static MOVE_ACCOUNT_OUTPUT_SCHEMA: &::aws_smithy_schema::Schema = &MoveAccountOutput::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for MoveAccountOutput {
    fn serialize_members(
        &self,
        _s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
        Ok(())
    }
}

#[smithy_macros::operation_error("com.amazonaws.organizations#MoveAccount")]
#[derive(Debug)]
pub enum MoveAccountErrorModeled {
    AccessDeniedException(AccessDeniedException),
    AccountNotFoundException(AccountNotFoundException),
    AWSOrganizationsNotInUseException(AWSOrganizationsNotInUseException),
    ConcurrentModificationException(ConcurrentModificationException),
    DestinationParentNotFoundException(DestinationParentNotFoundException),
    DuplicateAccountException(DuplicateAccountException),
    InvalidInputException(InvalidInputException),
    ServiceException(ServiceException),
    SourceParentNotFoundException(SourceParentNotFoundException),
    TooManyRequestsException(TooManyRequestsException),
}

pub type MoveAccountError = crate::scaffolded::Scaffolded<MoveAccountErrorModeled>;

impl From<MoveAccountErrorModeled> for MoveAccountError {
    fn from(modeled: MoveAccountErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

pub struct MoveAccount<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> MoveAccount<Eng> {
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for MoveAccount<Eng>
{
    type Input = MoveAccountInput;
    type Output = MoveAccountOutput;
    type Error = MoveAccountError;

    const NAME: &'static str = "MoveAccount";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::MOVE_ACCOUNT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = MOVE_ACCOUNT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use MoveAccountErrorModeled as E;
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
        let account = &input.account_id;
        let source = &input.source_parent_id;
        let destination = &input.destination_parent_id;
        if !store.accounts.contains_key(account) {
            return Err(E::AccountNotFoundException(AccountNotFoundException {
                message: Some("Unknown account.".into()),
            })
            .into());
        }
        if store
            .organization
            .as_ref()
            .is_some_and(|org| org.master_account_id == *account)
        {
            return Err(E::InvalidInputException(p::invalid(
                "INVALID_PATTERN_TARGET_ID",
                "The management account stays at the root.",
            ))
            .into());
        }
        if !store.parent_exists(source) {
            return Err(
                E::SourceParentNotFoundException(SourceParentNotFoundException {
                    message: Some("Unknown source.".into()),
                })
                .into(),
            );
        }
        if !store.parent_exists(destination) {
            return Err(E::DestinationParentNotFoundException(
                DestinationParentNotFoundException {
                    message: Some("Unknown destination.".into()),
                },
            )
            .into());
        }
        if store.account_children(destination).any(|id| id == account) {
            return Err(E::DuplicateAccountException(DuplicateAccountException {
                message: Some("Already at destination.".into()),
            })
            .into());
        }
        if !store.transfer_member(account, source, input.destination_parent_id) {
            return Err(E::AccountNotFoundException(AccountNotFoundException {
                message: Some("Account does not belong to source.".into()),
            })
            .into());
        }
        Ok(MoveAccountOutput)
    }
}
