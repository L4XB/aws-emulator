// SPDX-License-Identifier: CC0-1.0

//! WHO may complete a consent session's binding, driven over the same `MultiServiceRouter` the
//! emulator serves with.
//!
//! The rules under test, each over a TABLE of inputs rather than the one case a report cites:
//!
//! * a consent flow belongs to the identity that started it: `CompleteOAuthSessionBinding` is
//!   served only to that identity, and a call by any other is refused with the modelled 403
//!   (`AccessDeniedException`) and `reason` `SESSION_BINDING_IDENTITY_MISMATCH`, with nothing
//!   written — the session stays waiting to be bound, no token is minted onto it and none is
//!   cached, so the flow's own caller can still bind it afterwards;
//! * that refusal comes BEFORE anything about the session is reported, so a caller that is not
//!   the flow's own learns neither the session's state nor whether its provider still resolves:
//!   where the flow's own caller would be told the modelled conflict or the modelled 404, a
//!   stranger is told the same 403.

use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_credentialbroker_awstesseradataplane::state::{
    self, CONSENT_SESSION_LIFETIME,
};

use super::consent_flow::{
    consent_provider, restricted_provider, Broker, ALLOWED_BINDING_URL, CALLER_AKID,
};

/// The error shape a denial of this API is reported as.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The `AccessDeniedReason` the model declares for this condition
/// (`smithy_query(query="shape", shape="AccessDeniedReason")`).
const IDENTITY_MISMATCH_REASON: &str = "SESSION_BINDING_IDENTITY_MISMATCH";

/// What that refusal says, as the model states the rule for this reason: "the identity that
/// completed the session-binding call is not the identity that started the consent flow. The
/// same identity must do both." Spelled out here rather than read off the emulator, so the
/// assertion states the expectation instead of restating the code.
const IDENTITY_MISMATCH_MESSAGE: &str =
    "The identity that completed the session-binding call is not the identity that started the \
     consent flow. The same identity must do both.";

/// One case of "a caller that is not the one that started the flow": who starts the flow and who
/// then presents its handle.
struct Mismatch {
    name: &'static str,
    started_by: String,
    completed_by: String,
}

/// The rows the rule generalises over: which identity starts the flow, and how the identity that
/// presents the handle differs from it. The last row starts the flow as somebody OTHER than the
/// fixture's usual caller, so the comparison cannot be keyed to one identity.
fn mismatch_cases() -> Vec<Mismatch> {
    vec![
        Mismatch {
            name: "another access key id entirely",
            started_by: CALLER_AKID.to_string(),
            completed_by: "AKIDANOTHERCALLER".to_string(),
        },
        Mismatch {
            name: "the starting identity in another case",
            started_by: CALLER_AKID.to_string(),
            completed_by: CALLER_AKID.to_lowercase(),
        },
        Mismatch {
            name: "an identity differing in its last character",
            started_by: CALLER_AKID.to_string(),
            completed_by: format!("{}X", &CALLER_AKID[..CALLER_AKID.len() - 1]),
        },
        Mismatch {
            name: "a prefix of the starting identity",
            started_by: CALLER_AKID.to_string(),
            completed_by: CALLER_AKID[..8].to_string(),
        },
        Mismatch {
            name: "the starting identity with more characters after it",
            started_by: CALLER_AKID.to_string(),
            completed_by: format!("{CALLER_AKID}2"),
        },
        Mismatch {
            name: "a flow another caller started, presented by the usual one",
            started_by: "AKIDSECONDCALLER".to_string(),
            completed_by: CALLER_AKID.to_string(),
        },
    ]
}

/// RULE: only the identity that started a consent flow can complete its binding; a call by any
/// other identity is the modelled 403 with `reason` `SESSION_BINDING_IDENTITY_MISMATCH` and
/// writes NOTHING, so the flow's own caller can still bind it.
#[tokio::test]
async fn a_binding_by_another_identity_is_refused_and_keeps_nothing() {
    let broker = Broker::new().await;
    let provider = consent_provider();

    for case in mismatch_cases() {
        let name = case.name;
        let started = broker
            .start_session_as(
                &json!({
                    "credentialProviderArn": provider,
                    "sessionBindingUrl": "https://handler.example.com/return",
                    "scopes": ["openid"],
                }),
                &case.started_by,
            )
            .await;
        assert_eq!(
            started.status, 200,
            "case {name:?}: the flow must start, got {started:?}"
        );
        let session_uri = started.text("sessionUri");

        let refused = broker
            .complete_binding_as(&session_uri, &case.completed_by)
            .await;
        assert_eq!(
            refused.status, 403,
            "case {name:?}: a binding by another identity must be refused with 403, got \
             {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            ACCESS_DENIED,
            "case {name:?}: expected an {ACCESS_DENIED}, got {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            IDENTITY_MISMATCH_REASON,
            "case {name:?}: expected reason {IDENTITY_MISMATCH_REASON}, got {refused:?}"
        );
        assert_eq!(
            refused.text("message"),
            IDENTITY_MISMATCH_MESSAGE,
            "case {name:?}: expected {IDENTITY_MISMATCH_MESSAGE:?}, got {refused:?}"
        );
        let answered = refused.body.to_string();
        assert!(
            !answered.contains(&session_uri) && !answered.contains(&case.started_by),
            "case {name:?}: the refusal must carry neither the submitted handle nor the \
             identity the session is held for, got {answered:?}"
        );

        // Nothing was written: the session is still waiting for its own caller, holds no token,
        // and no token reached the provider-level cache either.
        {
            let store = broker.state();
            let store = store.lock();
            let session = store
                .session(&session_uri)
                .unwrap_or_else(|| panic!("case {name:?}: the session must still be held"));
            assert_eq!(
                session.state.as_str(),
                "IN_PROGRESS",
                "case {name:?}: the refused session must still be waiting to be bound, got \
                 {session:?}"
            );
            assert!(
                session.access_token.is_none(),
                "case {name:?}: the refused session must hold no token, got {session:?}"
            );
            assert_eq!(
                store.cached_token_count(),
                0,
                "case {name:?}: a refused binding must cache no token"
            );
        }

        // The flow's OWN caller still binds it, which is what makes the refusal above about the
        // identity rather than about the handle.
        let bound = broker
            .complete_binding_as(&session_uri, &case.started_by)
            .await;
        assert_eq!(
            bound.status, 200,
            "case {name:?}: the identity that started the flow must still bind it, got {bound:?}"
        );
        assert_eq!(
            bound.text("sessionUri"),
            session_uri,
            "case {name:?}: the stored handle must be echoed, got {bound:?}"
        );
        {
            let store = broker.state();
            let store = store.lock();
            let session = store
                .session(&session_uri)
                .unwrap_or_else(|| panic!("case {name:?}: the bound session must be held"));
            assert_eq!(
                session.state.as_str(),
                "COMPLETED",
                "case {name:?}: the bound session must be COMPLETED, got {session:?}"
            );
            assert!(
                session.access_token.is_some(),
                "case {name:?}: the bound session must hold the token it obtained, got \
                 {session:?}"
            );
        }
    }
}

/// RULE: the identity comparison is made before anything about the session is reported, so a
/// caller that is not the flow's own is told the same 403 wherever the flow's own caller would be
/// told the session's state or that its provider is gone.
#[tokio::test]
async fn a_caller_that_is_not_the_flows_own_learns_nothing_about_it() {
    let broker = Broker::new().await;
    let stranger = "AKIDSTRANGERCALLER";

    // A session the flow's own caller already bound: to that caller the handle is the modelled
    // conflict.
    let bound_uri = broker
        .start_session_as(
            &json!({
                "credentialProviderArn": consent_provider(),
                "sessionBindingUrl": "https://handler.example.com/return",
                "scopes": ["openid"],
            }),
            CALLER_AKID,
        )
        .await
        .text("sessionUri");
    let bound = broker.complete_binding_as(&bound_uri, CALLER_AKID).await;
    assert_eq!(
        bound.status, 200,
        "the fixture session must be bound, got {bound:?}"
    );

    // A session that waited past its own deadline, recorded the way one that has been waiting is
    // stored: to the flow's own caller it is the modelled conflict too.
    let aged_handle = "agedsessionidentity";
    let aged_uri = state::session_uri(aged_handle);
    {
        let store = broker.state();
        let mut store = store.lock();
        store.insert_session(state::OAuthSession::starting(
            &aged_uri,
            consent_provider(),
            CALLER_AKID,
            "https://handler.example.com/return",
            format!("https://emulator.invalid/_aws/credentialbroker-oauth-consent/{aged_handle}"),
            SystemTime::now() - CONSENT_SESSION_LIFETIME - Duration::from_secs(1),
        ));
    }

    // A session whose provider the owning plane no longer holds: to the flow's own caller it is
    // the modelled 404 about that provider.
    let orphaned_uri = broker
        .start_session_as(
            &json!({
                "credentialProviderArn": restricted_provider(),
                "sessionBindingUrl": ALLOWED_BINDING_URL,
                "scopes": ["openid"],
            }),
            CALLER_AKID,
        )
        .await
        .text("sessionUri");
    broker.forget_provider(&restricted_provider());

    // Each row: what the handle is, and the answer the flow's OWN caller earns for it.
    let rows: &[(&str, &str, u16, &str)] = &[
        (
            "a session that is already bound",
            &bound_uri,
            409,
            "ConflictException",
        ),
        (
            "a session that waited past its deadline",
            &aged_uri,
            409,
            "ConflictException",
        ),
        (
            "a session whose provider is gone",
            &orphaned_uri,
            404,
            "ResourceNotFoundException",
        ),
    ];

    for (name, session_uri, own_status, own_code) in rows {
        let refused = broker.complete_binding_as(session_uri, stranger).await;
        assert_eq!(
            refused.status, 403,
            "case {name:?}: a stranger must be refused with 403 rather than told the session's \
             own answer, got {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            IDENTITY_MISMATCH_REASON,
            "case {name:?}: expected reason {IDENTITY_MISMATCH_REASON}, got {refused:?}"
        );

        // The flow's own caller is told what the session really is, which is what the 403 above
        // withheld.
        let answered = broker.complete_binding_as(session_uri, CALLER_AKID).await;
        assert_eq!(
            answered.status, *own_status,
            "case {name:?}: the flow's own caller must be answered with {own_status}, got \
             {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            *own_code,
            "case {name:?}: expected {own_code} for the flow's own caller, got {answered:?}"
        );
    }
}
