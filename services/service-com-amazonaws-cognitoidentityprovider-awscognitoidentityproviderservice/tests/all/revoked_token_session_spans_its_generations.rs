// SPDX-License-Identifier: CC0-1.0

//! The SELF-SERVICE revocation read over the GENERATIONS of a session's tokens, over the
//! wire (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.RevokeUserSession`).
//!
//! RULE: a token session is the sign-in LINEAGE its id names, so the self-service
//! revocation resolves both the caller's own session and the session it ends by that
//! lineage rather than by the token value presented — "You can't revoke the session that
//! the calling access token belongs to" holds for every generation of that session's
//! tokens, and ending another session of the same user "revokes all refresh and access
//! tokens that are associated with the session and deletes the session record"
//! (`RevokeUserSession` / `AdminRevokeUserSession` in this service's model), so every
//! generation of the ended session's access tokens and its refresh credential stop
//! authorizing while the caller's own session, and each of ITS generations, stays in
//! force. `RevokeAssociatedSessions` reaches "the directly linked session or sessions"
//! (`smithy_query(query="shape",shape="RevokeAssociatedSessionsType")`), and a token
//! session records no parent SSO session it came through — which is why a listing reports
//! no `OriginSessionId` for one — so `LINKED` reaches exactly what `NONE` and an absent
//! member reach.
//!
//! The rows span what the rule generalises over, so no row is the rule: the GENERATION of
//! the calling session's tokens the call presents (the one the sign-in minted and the one a
//! refresh minted into the same lineage), WHICH session the id names (the caller's own and
//! another session of the same user), and the value of `RevokeAssociatedSessions` (absent,
//! `NONE` and `LINKED`, the two the enum admits).
//!
//! Every pool, app client, user, token and session here is real: they come from
//! `CreateUserPool`, `CreateUserPoolClient`, `SetUserPoolSessionConfiguration`,
//! `AdminCreateUser`, `AdminSetUserPassword`, `InitiateAuth` (the password flow and the
//! refresh flow), and every session id comes from the `sid` claim of the token its sign-in
//! minted.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::auth_event_feedback_refusal_masking::{dispatch, ok_anonymous};
use crate::error_wire::{error_code, router, REFUSED};
use crate::token_session_id_claim::{
    first_sign_in, minted, password_sign_in, pool_with_client, session_of, SignIn,
    SESSION_TRACKING_ENABLED,
};
// The sentence the calling session is refused with, and the readings of an answer this
// rule is asked through, come from the sibling suite asserting WHICH session a revocation
// ends, so both suites read one copy of each.
use crate::user_session_revocation::{
    listed_sessions, message_of, token_still_authorizes, CURRENT_SESSION,
};

/// The message a refresh token this service has revoked is refused with.
const REFRESH_TOKEN_REVOKED: &str = "Refresh Token has been revoked";

/// Which generation of the CALLING session's tokens the revocation presents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Generation {
    /// The access token the sign-in itself minted.
    SignedIn,
    /// The access token a refresh minted into the same lineage.
    Refreshed,
}

/// Which session a row's `SessionId` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The session the presented access token belongs to.
    TheCallingSession,
    /// Another session of the same user.
    AnotherSessionOfTheUser,
}

/// What a row asks of the associated sessions: the member absent, or one of the two values
/// `RevokeAssociatedSessionsType` admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Associated {
    Absent,
    None,
    Linked,
}

impl Associated {
    /// The `RevokeAssociatedSessions` member this row sends, and `None` for the row that
    /// sends none at all.
    const fn member(self) -> Option<&'static str> {
        match self {
            Self::Absent => Option::None,
            Self::None => Some("NONE"),
            Self::Linked => Some("LINKED"),
        }
    }
}

/// One row: which generation calls, which session it names, and what it asks of the
/// sessions linked to that one.
struct Row {
    case: &'static str,
    generation: Generation,
    target: Target,
    associated: Associated,
}

/// The access token a refresh of `refresh_token` mints, which joins the session the
/// sign-in opened rather than opening one.
async fn refreshed_access_token(
    router: &MultiServiceRouter,
    client_id: &str,
    refresh_token: &str,
    case: &str,
) -> String {
    let refreshed = ok_anonymous(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "AuthParameters": { "REFRESH_TOKEN": refresh_token },
        }),
    )
    .await;
    let result = refreshed["AuthenticationResult"].clone();
    minted(case, &result, "AccessToken").to_string()
}

#[tokio::test]
async fn a_self_service_revocation_reads_the_session_a_token_belongs_to_not_the_token() {
    let rows: &[Row] = &[
        Row {
            case: "the signed-in generation names its own session",
            generation: Generation::SignedIn,
            target: Target::TheCallingSession,
            associated: Associated::Absent,
        },
        Row {
            case: "the refreshed generation names its own session",
            generation: Generation::Refreshed,
            target: Target::TheCallingSession,
            associated: Associated::None,
        },
        Row {
            case: "the refreshed generation names its own session and the linked ones",
            generation: Generation::Refreshed,
            target: Target::TheCallingSession,
            associated: Associated::Linked,
        },
        Row {
            case: "the signed-in generation ends the user's other session",
            generation: Generation::SignedIn,
            target: Target::AnotherSessionOfTheUser,
            associated: Associated::Absent,
        },
        Row {
            case: "the refreshed generation ends the user's other session",
            generation: Generation::Refreshed,
            target: Target::AnotherSessionOfTheUser,
            associated: Associated::None,
        },
        Row {
            case: "the refreshed generation ends the user's other session and the linked ones",
            generation: Generation::Refreshed,
            target: Target::AnotherSessionOfTheUser,
            associated: Associated::Linked,
        },
    ];

    let router = router();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (user_pool_id, client_id) = pool_with_client(
            &router,
            &format!("session-generations-{index}"),
            SESSION_TRACKING_ENABLED,
        )
        .await;
        let holder = format!("holder-{index}");

        // Two sessions of ONE user, each refreshed once, so each holds two generations of
        // access tokens beside the refresh credential its sign-in minted.
        let calling = first_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &holder,
            case,
            SignIn::SelfService,
        )
        .await;
        let calling_signed_in = minted(case, &calling, "AccessToken").to_string();
        let calling_refresh = minted(case, &calling, "RefreshToken").to_string();
        let calling_refreshed =
            refreshed_access_token(&router, &client_id, &calling_refresh, case).await;

        let other = password_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &holder,
            SignIn::SelfService,
        )
        .await;
        let other_signed_in = minted(case, &other, "AccessToken").to_string();
        let other_refresh = minted(case, &other, "RefreshToken").to_string();
        let other_refreshed =
            refreshed_access_token(&router, &client_id, &other_refresh, case).await;

        let calling_session = session_of(case, "the calling access token", &calling_signed_in);
        let other_session = session_of(case, "the other access token", &other_signed_in);
        // The refreshed generation belongs to the SAME session, which is what makes a row
        // presenting it a different generation of one session rather than a third session.
        for (kind, token, belongs_to) in [
            (
                "the calling session's refreshed token",
                &calling_refreshed,
                &calling_session,
            ),
            (
                "the other session's refreshed token",
                &other_refreshed,
                &other_session,
            ),
        ] {
            let stated = session_of(case, kind, token);
            assert_eq!(
                &stated, belongs_to,
                "case {case:?}: expected {kind} to belong to {belongs_to:?}, got {stated:?}"
            );
        }

        let caller = match row.generation {
            Generation::SignedIn => calling_signed_in.clone(),
            Generation::Refreshed => calling_refreshed.clone(),
        };
        let target = match row.target {
            Target::TheCallingSession => calling_session.clone(),
            Target::AnotherSessionOfTheUser => other_session.clone(),
        };
        let mut body = json!({ "AccessToken": &caller, "SessionId": &target });
        if let Some(associated) = row.associated.member() {
            body["RevokeAssociatedSessions"] = json!(associated);
        }
        let answered = dispatch(&router, "RevokeUserSession", &body, false).await;
        let code = error_code(&answered.payload).to_string();
        let message = message_of(&answered.payload).to_string();

        match row.target {
            Target::TheCallingSession => {
                // The session the presented token belongs to is refused whichever
                // generation of that session's tokens named it.
                assert_eq!(
                    (answered.status, code.as_str(), message.as_str()),
                    (REFUSED, "ForbiddenException", CURRENT_SESSION),
                    "case {case:?}: expected the calling session's own revocation to be refused \
                     {REFUSED} ForbiddenException {CURRENT_SESSION:?}, got {}",
                    answered.payload
                );
                // And a refused revocation ends nothing: every generation of both sessions
                // still authorizes its user, and both sessions are still reported.
                for (kind, token) in [
                    ("the calling session's signed-in token", &calling_signed_in),
                    ("the calling session's refreshed token", &calling_refreshed),
                    ("the other session's signed-in token", &other_signed_in),
                    ("the other session's refreshed token", &other_refreshed),
                ] {
                    let kept = token_still_authorizes(&router, token).await;
                    assert_eq!(
                        kept.0, 200,
                        "case {case:?}: expected {kind} to still authorize its user, got {kept:?}"
                    );
                }
                let mut expected = vec![calling_session.clone(), other_session.clone()];
                expected.sort();
                let remaining = listed_sessions(&router, &user_pool_id, &holder, case).await;
                assert_eq!(
                    remaining, expected,
                    "case {case:?}: expected the refusal to end no session, got {remaining:?}"
                );
            }
            Target::AnotherSessionOfTheUser => {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: expected the other session's revocation to succeed, got {} \
                     with {code} {message:?}",
                    answered.status
                );
                // Every token associated with the ended session stops authorizing: both
                // generations of its access tokens, and the refresh credential that would
                // mint another generation into it.
                for (kind, token) in [
                    ("the ended session's signed-in token", &other_signed_in),
                    ("the ended session's refreshed token", &other_refreshed),
                ] {
                    let refused = token_still_authorizes(&router, token).await;
                    assert_eq!(
                        refused,
                        (REFUSED, "NotAuthorizedException".to_string()),
                        "case {case:?}: expected {kind} to authorize nothing, got {refused:?}"
                    );
                }
                let refresh = dispatch(
                    &router,
                    "InitiateAuth",
                    &json!({
                        "ClientId": &client_id,
                        "AuthFlow": "REFRESH_TOKEN_AUTH",
                        "AuthParameters": { "REFRESH_TOKEN": &other_refresh },
                    }),
                    false,
                )
                .await;
                assert_eq!(
                    (
                        refresh.status,
                        error_code(&refresh.payload),
                        message_of(&refresh.payload),
                    ),
                    (REFUSED, "NotAuthorizedException", REFRESH_TOKEN_REVOKED),
                    "case {case:?}: expected the ended session's refresh credential to be refused \
                     {REFUSED} NotAuthorizedException {REFRESH_TOKEN_REVOKED:?}, got {}",
                    refresh.payload
                );
                // The caller's own session is untouched, in both of its generations, and is
                // the only session the user holds now.
                for (kind, token) in [
                    ("the calling session's signed-in token", &calling_signed_in),
                    ("the calling session's refreshed token", &calling_refreshed),
                ] {
                    let kept = token_still_authorizes(&router, token).await;
                    assert_eq!(
                        kept.0, 200,
                        "case {case:?}: expected {kind} to still authorize its user, got {kept:?}"
                    );
                }
                let remaining = listed_sessions(&router, &user_pool_id, &holder, case).await;
                assert_eq!(
                    remaining,
                    vec![calling_session.clone()],
                    "case {case:?}: expected only {calling_session:?} to survive the revocation \
                     of {target:?}, got {remaining:?}"
                );
            }
        }
    }
}
