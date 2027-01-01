// SPDX-License-Identifier: CC0-1.0

//! Ending ONE session of a user, over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: a revocation names one session of one user by the id that session is reported
//! and claimed under, and ends exactly that session — "Amazon Cognito revokes all refresh
//! and access tokens that are associated with the session and deletes the session record"
//! (`AdminRevokeUserSession` in this service's model) — leaving every other session of
//! that user and its tokens alone. An id that resolves to no active session of the user
//! the call is for, another user's and an already-revoked one included, is refused as a
//! session that cannot be found; the self-service call additionally refuses the session
//! the calling access token belongs to, because "You can't revoke the session that the
//! calling access token belongs to" (`RevokeUserSession`, the same model); and a pool that
//! does not track its users' sessions server-side revokes nothing at all, the refusal its
//! listings give.
//!
//! The rows span what the rule generalises over: the SURFACE the revocation is made
//! through (the administrative `AdminRevokeUserSession` and the self-service
//! `RevokeUserSession`) and WHICH session the id names (another session of the same user,
//! the one the calling token belongs to, another user's, and one already revoked).
//!
//! The pools, app clients, users, tokens and sessions are real, and every session id comes
//! from the `sid` claim of the token its sign-in minted (`crate::token_session_id_claim`,
//! whose harness this suite drives).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::auth_event_feedback_refusal_masking::dispatch;
use crate::error_wire::{call, error_code, ok, router, REFUSED};
use crate::token_session_id_claim::{
    first_sign_in, minted, password_sign_in, pool_with_client, session_of, SignIn,
    SESSION_TRACKING_DISABLED, SESSION_TRACKING_ENABLED,
};

/// A session id nothing opened, in the form `SessionIdType` fixes
/// (`^(tkn|sso)[a-z0-9]{25}$`, length 28, from
/// `smithy_query(query="shape",shape="SessionIdType")`): the value a revocation on an
/// untracked pool carries, so the call is refused for the pool's configuration rather than
/// for a malformed id. Spelled from that pattern's own parts, so it cannot drift off it.
fn unopened_session_id() -> String {
    format!("tkn{}", "0".repeat(25))
}

/// Which surface a row's revocation is made through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Revoker {
    /// `AdminRevokeUserSession`, which names the pool and the user.
    Administrator,
    /// `RevokeUserSession`, which names the user by the access token of one of its
    /// sessions.
    TheUser,
}

/// Which session a row's `SessionId` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// Another session of the same user: the "sign out my other device" case.
    AnotherSessionOfTheUser,
    /// The session the calling access token belongs to.
    TheCallingSession,
    /// A session of a DIFFERENT user of the same pool.
    AnotherUsersSession,
    /// A session of the same user that an earlier call already revoked.
    AnAlreadyRevokedSession,
}

/// What a row's revocation must answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The session is ended.
    Revoked,
    /// The call is refused with this status, error shape and message.
    Refused {
        status: u16,
        code: &'static str,
        message: &'static str,
    },
}

/// The message a revocation naming a session the user holds none of is refused with.
const SESSION_NOT_FOUND: &str = "Session not found.";

/// The message the self-service revocation refuses the calling session with.
///
/// The sentence and the three readings below are `pub(crate)` so the sibling suite
/// asserting the SAME rule over the GENERATIONS of one session's tokens
/// (`crate::revoked_token_session_spans_its_generations`) drives them rather than a second
/// copy of them.
pub(crate) const CURRENT_SESSION: &str =
    "The current session cannot be revoked with RevokeUserSession.";

/// The message a revocation on a pool that tracks no session is refused with, the one its
/// listings give.
const TRACKING_NOT_ENABLED: &str = "Session Tracking is not enabled for this pool";

/// One row: who revokes, which session the id names, and what the call must answer.
struct Row {
    case: &'static str,
    revoker: Revoker,
    target: Target,
    outcome: Outcome,
}

/// The `message` of an error body.
pub(crate) fn message_of(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The ids of the sessions `AdminListUserSessions` reports for `username`.
pub(crate) async fn listed_sessions(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    case: &str,
) -> Vec<String> {
    let listed = ok(
        router,
        "AdminListUserSessions",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    let mut ids: Vec<String> = listed["Sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing carries Sessions, got {listed}"))
        .iter()
        .filter_map(|session| session["SessionId"].as_str().map(ToString::to_string))
        .collect();
    ids.sort();
    ids
}

/// Whether the access token `access_token` still authorizes the user's own calls, asked
/// through the self-service read every signed-in user makes.
pub(crate) async fn token_still_authorizes(
    router: &MultiServiceRouter,
    access_token: &str,
) -> (u16, String) {
    let answered = dispatch(
        router,
        "GetUser",
        &json!({ "AccessToken": access_token }),
        false,
    )
    .await;
    let code = error_code(&answered.payload).to_string();
    (answered.status, code)
}

#[tokio::test]
async fn a_revocation_ends_the_one_session_its_id_names() {
    let rows: &[Row] = &[
        Row {
            case: "an administrator ends another session of the user",
            revoker: Revoker::Administrator,
            target: Target::AnotherSessionOfTheUser,
            outcome: Outcome::Revoked,
        },
        Row {
            case: "an administrator ends the session a live token belongs to",
            revoker: Revoker::Administrator,
            target: Target::TheCallingSession,
            outcome: Outcome::Revoked,
        },
        Row {
            case: "the user ends its other session",
            revoker: Revoker::TheUser,
            target: Target::AnotherSessionOfTheUser,
            outcome: Outcome::Revoked,
        },
        Row {
            case: "the user names the session its own token belongs to",
            revoker: Revoker::TheUser,
            target: Target::TheCallingSession,
            outcome: Outcome::Refused {
                status: REFUSED,
                code: "ForbiddenException",
                message: CURRENT_SESSION,
            },
        },
        Row {
            case: "an administrator names another user's session",
            revoker: Revoker::Administrator,
            target: Target::AnotherUsersSession,
            outcome: Outcome::Refused {
                status: REFUSED,
                code: "ResourceNotFoundException",
                message: SESSION_NOT_FOUND,
            },
        },
        Row {
            case: "the user names another user's session",
            revoker: Revoker::TheUser,
            target: Target::AnotherUsersSession,
            outcome: Outcome::Refused {
                status: REFUSED,
                code: "ResourceNotFoundException",
                message: SESSION_NOT_FOUND,
            },
        },
        Row {
            case: "an administrator names a session already revoked",
            revoker: Revoker::Administrator,
            target: Target::AnAlreadyRevokedSession,
            outcome: Outcome::Refused {
                status: REFUSED,
                code: "ResourceNotFoundException",
                message: SESSION_NOT_FOUND,
            },
        },
        Row {
            case: "the user names a session already revoked",
            revoker: Revoker::TheUser,
            target: Target::AnAlreadyRevokedSession,
            outcome: Outcome::Refused {
                status: REFUSED,
                code: "ResourceNotFoundException",
                message: SESSION_NOT_FOUND,
            },
        },
    ];

    let router = router();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (user_pool_id, client_id) = pool_with_client(
            &router,
            &format!("session-revocation-{index}"),
            SESSION_TRACKING_ENABLED,
        )
        .await;
        let holder = format!("holder-{index}");
        let stranger = format!("stranger-{index}");

        // Two sessions of one user, and one of another user of the same pool.
        let calling = first_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &holder,
            case,
            SignIn::SelfService,
        )
        .await;
        let other = password_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &holder,
            SignIn::SelfService,
        )
        .await;
        let stranger_sign_in = first_sign_in(
            &router,
            &user_pool_id,
            &client_id,
            &stranger,
            case,
            SignIn::SelfService,
        )
        .await;

        let calling_token = minted(case, &calling, "AccessToken").to_string();
        let other_token = minted(case, &other, "AccessToken").to_string();
        let stranger_token = minted(case, &stranger_sign_in, "AccessToken").to_string();
        let calling_session = session_of(case, "the calling access token", &calling_token);
        let other_session = session_of(case, "the other access token", &other_token);
        let stranger_session = session_of(case, "the stranger's access token", &stranger_token);

        // The row whose id names an already-revoked session ends it first, through the
        // administrative surface, so the call under test names a session that WAS the
        // user's and is no longer.
        if row.target == Target::AnAlreadyRevokedSession {
            ok(
                &router,
                "AdminRevokeUserSession",
                &json!({
                    "UserPoolId": &user_pool_id,
                    "Username": &holder,
                    "SessionId": &other_session,
                }),
            )
            .await;
        }

        let target = match row.target {
            Target::TheCallingSession => calling_session.clone(),
            Target::AnotherUsersSession => stranger_session.clone(),
            Target::AnotherSessionOfTheUser | Target::AnAlreadyRevokedSession => {
                other_session.clone()
            }
        };

        let (status, code, message) = match row.revoker {
            Revoker::Administrator => {
                let answered = call(
                    &router,
                    "AdminRevokeUserSession",
                    &json!({
                        "UserPoolId": &user_pool_id,
                        "Username": &holder,
                        "SessionId": &target,
                    }),
                )
                .await;
                let code = error_code(&answered.payload).to_string();
                let message = message_of(&answered.payload).to_string();
                (answered.status, code, message)
            }
            Revoker::TheUser => {
                let answered = dispatch(
                    &router,
                    "RevokeUserSession",
                    &json!({ "AccessToken": &calling_token, "SessionId": &target }),
                    false,
                )
                .await;
                let code = error_code(&answered.payload).to_string();
                let message = message_of(&answered.payload).to_string();
                (answered.status, code, message)
            }
        };

        match row.outcome {
            Outcome::Revoked => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the revocation must succeed, got {status} with {code} \
                     {message:?}"
                );
                // Exactly the targeted session is gone, and the user's other session stays.
                let surviving = if row.target == Target::TheCallingSession {
                    other_session.clone()
                } else {
                    calling_session.clone()
                };
                let remaining = listed_sessions(&router, &user_pool_id, &holder, case).await;
                assert_eq!(
                    remaining,
                    vec![surviving.clone()],
                    "case {case:?}: expected only {surviving:?} to survive the revocation of \
                     {target:?}, got {remaining:?}"
                );
                // The tokens that WERE the revoked session authorize nothing, and the
                // surviving session's token is untouched.
                let (revoked_token, kept_token) = if row.target == Target::TheCallingSession {
                    (&calling_token, &other_token)
                } else {
                    (&other_token, &calling_token)
                };
                let refused = token_still_authorizes(&router, revoked_token).await;
                assert_eq!(
                    refused,
                    (REFUSED, "NotAuthorizedException".to_string()),
                    "case {case:?}: expected the revoked session's token to authorize nothing, \
                     got {refused:?}"
                );
                let kept = token_still_authorizes(&router, kept_token).await;
                assert_eq!(
                    kept.0, 200,
                    "case {case:?}: expected the surviving session's token to still authorize \
                     its user, got {kept:?}"
                );
            }
            Outcome::Refused {
                status: expected_status,
                code: expected_code,
                message: expected_message,
            } => {
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (expected_status, expected_code, expected_message),
                    "case {case:?}: expected the refusal {expected_status} {expected_code} \
                     {expected_message:?}"
                );
                // A refused revocation ends nothing: every session the call did not end is
                // still reported and its tokens still authorize their user.
                let mut expected = vec![calling_session.clone(), other_session.clone()];
                if row.target == Target::AnAlreadyRevokedSession {
                    expected.retain(|id| id != &other_session);
                }
                expected.sort();
                let remaining = listed_sessions(&router, &user_pool_id, &holder, case).await;
                assert_eq!(
                    remaining, expected,
                    "case {case:?}: expected the refusal to end nothing, got {remaining:?}"
                );
                let kept = token_still_authorizes(&router, &calling_token).await;
                assert_eq!(
                    kept.0, 200,
                    "case {case:?}: expected the caller's token to still authorize it, got \
                     {kept:?}"
                );
                if row.target == Target::AnotherUsersSession {
                    let theirs = token_still_authorizes(&router, &stranger_token).await;
                    assert_eq!(
                        theirs.0, 200,
                        "case {case:?}: expected the other user's token to be untouched, got \
                         {theirs:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_pool_that_tracks_no_session_revokes_none() {
    let router = router();
    let (user_pool_id, client_id) = pool_with_client(
        &router,
        "session-revocation-untracked",
        SESSION_TRACKING_DISABLED,
    )
    .await;
    let holder = "untracked-holder";
    let signed_in = first_sign_in(
        &router,
        &user_pool_id,
        &client_id,
        holder,
        "an untracked pool",
        SignIn::SelfService,
    )
    .await;
    let access_token = minted("an untracked pool", &signed_in, "AccessToken").to_string();
    let unopened = unopened_session_id();

    // Both surfaces answer the pool's configuration, ahead of anything about the id: the
    // administrative one, and the self-service one the token names its pool through.
    let administrative = call(
        &router,
        "AdminRevokeUserSession",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": holder,
            "SessionId": &unopened,
        }),
    )
    .await;
    assert_eq!(
        (
            administrative.status,
            error_code(&administrative.payload),
            message_of(&administrative.payload),
        ),
        (REFUSED, "OperationNotEnabledException", TRACKING_NOT_ENABLED),
        "case \"the administrative revocation on an untracked pool\": expected the tracking \
         refusal, got {}",
        administrative.payload
    );

    let own = dispatch(
        &router,
        "RevokeUserSession",
        &json!({ "AccessToken": &access_token, "SessionId": &unopened }),
        false,
    )
    .await;
    assert_eq!(
        (
            own.status,
            error_code(&own.payload),
            message_of(&own.payload),
        ),
        (REFUSED, "OperationNotEnabledException", TRACKING_NOT_ENABLED),
        "case \"the self-service revocation on an untracked pool\": expected the tracking \
         refusal, got {}",
        own.payload
    );
}
