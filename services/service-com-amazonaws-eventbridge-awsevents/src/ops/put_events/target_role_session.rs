// SPDX-License-Identifier: CC0-1.0

//! The SESSION of a target's role one delivery's call is made as.
//!
//! `Target$RoleArn` is "the Amazon Resource Name (ARN) of the IAM role to be used for this
//! target when the rule is triggered", and EventBridge makes that target's call ACTING AS the
//! role: a role is never acted as directly but through a SESSION of it, so the call is signed
//! with the credential of a session of that role. That is what the CALLED service then
//! resolves as the caller — which is what makes it record the work it did under the principal
//! that asked for it (an automation execution's `ExecutedBy`, an OpsItem's `CreatedBy`) rather
//! than under this emulator's own identity.
//!
//! The session is minted through the token service's OWN mint
//! ([`sts_store::mint_role_session`]), so a session this service opens speaks for its role
//! exactly as an assumed one does, and it is named for the rule target it was opened for
//! ([`crate::state::target_role_session_name`]) — the same name an authorization refusal of
//! that delivery blames, so the two cannot disagree. It lives for the ONE call and is
//! forgotten on every path out of it ([`forget`]): a credential nothing holds can sign
//! nothing.
//!
//! `None` from [`open`] is a session that could not be minted at all — a target naming no
//! role, a role this emulator holds no IAM record of, no token service to mint with, no
//! credential store to mint in (a firing made by this service's own clock, which serves no
//! request), or a mint the registry refused. The call is then signed with the credential the
//! framework hands this emulator's handlers, which is what every other in-process call
//! between two of its services presents: refusing a delivery because the session could not be
//! opened would withhold one AWS makes.
//!
//! Nothing here constructs an access key id, a secret or a session token, and none of them is
//! ever reported to a caller, written to a file or logged.

use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

use super::*;

/// How long the session one delivery's call is made with lasts. `sts:AssumeRole` documents
/// 3600 seconds as the default duration of a role session ("`DurationSeconds` … Default: 3600
/// seconds"); one delivery is made well inside it.
const SESSION_SECONDS: i32 = 3600;

/// The range `Role$MaxSessionDuration` may carry: "Minimum value of 3600. Maximum value of
/// 43200" (`UpdateRole`). A stored value outside it is not a maximum AWS could have recorded,
/// so it caps nothing and the default duration stands.
const MAX_SESSION_DURATION_RANGE: ::std::ops::RangeInclusive<i32> = 3600..=43_200;

/// The credential one delivery's call presents, and the session it speaks for.
///
/// Its `Debug` form carries no secret: the id names the credential, which is what the session
/// is forgotten by.
#[derive(Clone)]
pub(super) struct TargetRoleSession {
    access_key_id: String,
    secret_access_key: String,
    session_token: String,
}

impl ::std::fmt::Debug for TargetRoleSession {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("TargetRoleSession")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

impl TargetRoleSession {
    /// This session's credential, as an SDK client signs with it.
    pub(super) fn credentials(&self) -> ::aws_sdk_ssm::config::Credentials {
        ::aws_sdk_ssm::config::Credentials::new(
            self.access_key_id.clone(),
            self.secret_access_key.clone(),
            Some(self.session_token.clone()),
            None,
            SESSION_PROVIDER_NAME,
        )
    }
}

/// What the SDK records as the source of the credential a delivery signs with: this service,
/// which is what opened the session.
const SESSION_PROVIDER_NAME: &str = "EventBridgeTargetRole";

/// Open the session the delivery of `handover` makes its call as, for the role the target
/// names — or `None` for the reasons the module docs give, in which case the call is made with
/// the emulator's own credential.
pub(super) fn open(
    stores: &Stores<'_>,
    handover: &Handover<'_>,
    role_arn: Option<&str>,
) -> Option<TargetRoleSession> {
    let role_arn = role_arn.filter(|arn| !arn.is_empty())?;
    let engine = stores.engine?;
    let credentials = stores.credentials?;
    let account = ::service_common::arn::parse(role_arn)?.account.to_string();
    // The role as IAM holds it: a `RoleArn` this account has no record of is a role nothing
    // can be shown about, so no session of it is opened.
    let (role_arn, role_id, max_session_duration) = {
        let iam = stores.iam?;
        let held = iam.lock();
        let role = held.roles.values().find(|role| role.arn == role_arn)?;
        (
            role.arn.clone(),
            role.role_id.clone(),
            role.max_session_duration
                .filter(|duration| MAX_SESSION_DURATION_RANGE.contains(duration))
                .unwrap_or(SESSION_SECONDS),
        )
    };
    let registry = sts_store::service_state(engine)?;
    let session_name =
        crate::state::target_role_session_name(handover.rule, &handover.target.id);
    let identity = sts_store::Identity {
        user_id: format!("{role_id}:{session_name}"),
        account,
        // The session ARN the called service resolves and a refusal of the call names, shaped
        // by the tree's one reading of an assumed-role session's principal.
        arn: ::service_common::iam_role::assumed_role_session_arn(&role_arn, &session_name),
    };
    let request = sts_store::NewSession {
        role_arn: Some(role_arn),
        role_id: Some(role_id),
        ..sts_store::NewSession::new(
            identity,
            sts_store::SessionKind::AssumedRole,
            SESSION_SECONDS.min(max_session_duration),
        )
    };
    let minted = sts_store::mint_role_session(
        engine,
        credentials,
        &registry,
        ::std::time::SystemTime::now(),
        request,
    )
    .ok()?;
    Some(TargetRoleSession {
        access_key_id: minted.credentials.access_key_id,
        secret_access_key: minted.credentials.secret_access_key,
        session_token: minted.credentials.session_token,
    })
}

/// Forget the session one delivery was minted, in both stores that held it: the credential
/// store (so a request presenting it no longer verifies) and the token service's own registry
/// (so it names no identity either).
pub(super) fn forget(stores: &Stores<'_>, session: Option<TargetRoleSession>) {
    let Some(session) = session else {
        return;
    };
    let Some(credentials) = stores.credentials else {
        return;
    };
    if let Some(engine) = stores.engine {
        sts_store::forget_audited_session(engine, &session.access_key_id);
        if let Some(registry) = sts_store::service_state(engine) {
            registry
                .lock()
                .discard(&session.access_key_id, credentials);
            return;
        }
    }
    let _ = credentials.delete(&session.access_key_id);
}

/// The Systems Manager client ONE delivery makes its call with, signed as `session`.
///
/// Built per call rather than kept with the request's other clients ([`Clients`]): the
/// identity is the TARGET's, so two targets of one rule naming two roles are two identities,
/// and the session is forgotten as soon as its call is over. The hop itself is the tree's ONE
/// construction of an in-process Systems Manager client
/// ([`::service_common::ssm_client::ssm_client_signed_as`]), so this delivery's call is
/// configured exactly as every other service's call to that service is.
pub(super) fn ssm_signed_as(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    session: &TargetRoleSession,
) -> ::aws_sdk_ssm::Client {
    ::service_common::ssm_client::ssm_client_signed_as(callback, region, session.credentials())
}
