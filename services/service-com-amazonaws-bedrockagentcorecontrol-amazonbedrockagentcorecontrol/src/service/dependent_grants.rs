// SPDX-License-Identifier: CC0-1.0

//! The grants a request needs BESIDE this endpoint's own action, and how a request that holds
//! one of them is refused.
//!
//! # Why a create is decided twice
//!
//! [`super::authorization`] decides the one action the request itself is
//! (`bedrock-agentcore:<OperationName>`) before any handler runs. Some of these operations go
//! on to do something a SECOND grant is needed for, and that grant is a fact about a principal
//! rather than about the request line, so it is decided where the handler knows what the
//! request asked for:
//!
//! * a create that HANDS this service a caller-supplied IAM role to run as performs the
//!   hand-over IAM calls `iam:PassRole` on the role being passed ([`PASS_ROLE`]) — "to pass a
//!   role to an AWS service, a user must have permissions to pass the role to the service", so
//!   a caller whose documents do not allow it on that role may not create the resource at all;
//! * a create that READS another service's resource in the caller's name — the Lambda function
//!   a code-based evaluator would invoke, resolved through that service's own
//!   `GetFunction` ([`LAMBDA_GET_FUNCTION`]) — performs that read as the caller, so the
//!   caller's own grant of it decides whether the read may be made;
//! * a create that MINTS a dependent resource as the role it was handed — the workload identity
//!   the PAYMENTS plane's manager runs under, which that plane mints as "the IAM role that the
//!   payment manager assumes to access resources on your behalf" — performs that mint as that
//!   ROLE, so the permissions in force on the role decide it, exactly as every other call this
//!   service makes as one of its resources' roles is decided
//!   ([`super::authorization::role_withheld`]) and as that plane already decides the key its
//!   material is wrapped under.
//!
//! Each is refused before anything is written: the pass and the mint as the modelled
//! `AccessDeniedException` naming the principal that would have performed the action and the
//! action itself, in the tree's own sentence for an unauthorized request
//! ([`::service_common::iam_authorization`]), and the read of another service's resource as the
//! refusal its own family words for a value it could not resolve.
//!
//! # What cannot be shown refuses nothing
//!
//! Every decision here answers `None` — refuse nothing — wherever nothing can be SHOWN about
//! the principal: a caller carrying no readable document, the account's own published
//! credential, a role this emulator's IAM holds no record of, or an attachment whose document
//! it cannot read. Refusing on those would deny calls AWS permits; they are the same readings
//! [`super::authorization::refusal`] and [`super::authorization::role_withheld`] take.
//!
//! A role of ANOTHER account is outside the pass decision altogether: `iam:PassRole` is granted
//! by the account that HOLDS the role, so no document of the calling account can grant or
//! withhold it.
//!
//! Every decision is taken with no guard of this service's own store held, and writes nothing
//! to the stores it reads.

use smithy_server_runtime::OperationContext;

use crate::ops::types::AccessDeniedException;

/// The IAM action a principal performs by handing a service a role that service then acts
/// under. It is an action of IAM on the ROLE being passed, not of this endpoint.
pub const PASS_ROLE: &str = "iam:PassRole";

/// The action a read of a Lambda function's configuration is performed under, in the namespace
/// that service publishes its own actions in.
pub const LAMBDA_GET_FUNCTION: &str = "lambda:GetFunction";

/// The operation the mint of a workload identity is, whose action this endpoint publishes under
/// its own namespace ([`super::authorization::action_for`]): the identity a create mints for
/// the resource it is creating is the same resource a caller's own `CreateWorkloadIdentity`
/// would mint.
const CREATE_WORKLOAD_IDENTITY: &str = "CreateWorkloadIdentity";

/// The refusal a request that hands this service the role `role_arn` earns when the calling
/// principal's IAM documents do not allow the pass, and `None` when nothing withholds it.
#[must_use]
pub fn pass_role_denied<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    role_arn: &str,
) -> Option<AccessDeniedException> {
    // `iam:PassRole` is granted by the account that HOLDS the role, so a value naming another
    // account's role is not a pass this account's documents decide.
    if !names_this_account(role_arn) {
        return None;
    }
    caller_denied(engine, ctx, PASS_ROLE, role_arn)
}

/// The refusal a request earns when the calling principal's IAM documents do not allow `action`
/// on `resource` — the action this service performs in the caller's name while it serves the
/// request — and `None` when nothing withholds it.
#[must_use]
pub fn caller_denied<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    action: &str,
    resource: &str,
) -> Option<AccessDeniedException> {
    super::authorization::caller_denial(engine, ctx, action, resource)
        .map(|message| AccessDeniedException {
            message: Some(message),
        })
}

/// Whether the calling principal's IAM documents withhold `action` on `resource` — the same
/// question [`caller_denied`] answers, for a family that words the refusal as a class of its OWN
/// rather than as the access denial: a read the caller may not make resolves nothing, so the
/// VALUE the request carried is what that family refuses.
#[must_use]
pub fn caller_withholds<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    action: &str,
    resource: &str,
) -> bool {
    super::authorization::caller_withheld(engine, ctx, action, resource).is_some()
}

/// The refusal a create that would mint the workload identity `name` as the role `role_arn`
/// earns when the permissions in force on that role do not allow the mint, and `None` when
/// nothing withholds it.
///
/// The identity the create would mint does not exist yet, so the question put to the role's
/// documents is the one IAM states for a decision taken without a resource to match
/// ([`super::authorization::role_withheld_anywhere`]): a role holding no `Allow` of the mint at
/// all may not mint, and one that holds the grant may, whichever identities its statement is
/// scoped to.
///
/// The SENTENCE is the payments plane's, in the two parts the recorded refusal of this create
/// carries: it opens with the act that was denied ([`IDENTITY_MINT_DENIED`]) rather than with
/// the principal, and it NAMES the workload identity the create would have minted, which is the
/// one thing about the mint a caller cannot otherwise learn. Between them is the tree's own
/// sentence for a principal that may not perform an action
/// ([`super::authorization::not_authorized`] and the rule that withheld the grant), so this
/// plane words no second version of it. Every value in it comes from the request and from what
/// IAM answered: the role the request handed over, the action this endpoint publishes for the
/// mint, and the identity's own name.
#[must_use]
pub fn identity_mint_denied<Eng: Send + Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
    name: &str,
) -> Option<AccessDeniedException> {
    let action = super::authorization::action_for(CREATE_WORKLOAD_IDENTITY);
    let withheld = super::authorization::role_withheld_anywhere(engine, role_arn, &action)?;
    Some(AccessDeniedException {
        message: Some(format!(
            "{IDENTITY_MINT_DENIED} {} {withheld} for workload identity '{name}'.",
            super::authorization::not_authorized(role_arn, &action)
        )),
    })
}

/// What a refusal of the MINT opens with, as the recorded refusal of this create words it: the
/// payments plane states the act that was denied before it states who was not authorized to
/// perform it, so a client reads which step of the create failed.
const IDENTITY_MINT_DENIED: &str = "Access denied while creating workload identity.";

/// Whether `role_arn` names a role of the account this emulator publishes, which is the only
/// account whose documents can decide a pass of it.
///
/// `RoleArn` admits an EMPTY account field (`^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`), and
/// a value that carries none names no other account, so it is this one's.
fn names_this_account(role_arn: &str) -> bool {
    ::service_common::arn::parse(role_arn).is_some_and(|arn| {
        arn.account.is_empty() || arn.account == ::engine::emulator_account_id()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a pass is decided only for a role of the account this emulator publishes, since
    /// `iam:PassRole` is granted by the account that holds the role.
    #[test]
    fn only_this_accounts_roles_are_passed_under_this_accounts_documents() {
        let account = ::engine::emulator_account_id();
        // (case, the value handed over, whether this account's documents decide the pass)
        let rows: [(&str, String, bool); 5] = [
            (
                "a role of this account",
                format!("arn:aws:iam::{account}:role/Handed"),
                true,
            ),
            (
                "a role of this account under a path",
                format!("arn:aws:iam::{account}:role/service-role/Handed"),
                true,
            ),
            (
                "a role ARN carrying no account at all",
                "arn:aws:iam:::role/Handed".to_string(),
                true,
            ),
            (
                "a role of another account",
                "arn:aws:iam::123456789012:role/Handed".to_string(),
                false,
            ),
            (
                "a value that is no ARN",
                "Handed".to_string(),
                false,
            ),
        ];

        for (case, value, decided) in rows {
            let actual = names_this_account(&value);
            assert_eq!(
                actual, decided,
                "case {case:?}: expected the pass to be decided here {decided:?}, got {actual:?}"
            );
        }
    }
}
