// SPDX-License-Identifier: CC0-1.0

//! What a stored registration holds about the access token behind its `SecretArn` is
//! whatever its reported `SubscriptionProviderStatus` says it is — however the record got
//! into the store.
//!
//! The rule: a registration's `SubscriptionProviderStatus` is the MATERIALIZATION of the
//! service's verdict about the token it holds (it is usable for a token the validation
//! honoured, and it says the token was rejected — with the sentence this service has about
//! such a token — for one that validation did not), so the verdict a stored registration
//! stands on is the one its own status and status message report. A later
//! `RegisterSubscriptionProvider` naming the same `SubscriptionProviderSource` decides on
//! exactly that verdict whether the credential it just read is the one the registration
//! already holds: it is the `@idempotent` repeat only when the verdict it reached is the
//! one the registration's status reports, and otherwise the registration goes back to
//! `PENDING` and the validation behind it lands on the verdict THIS call reached.
//!
//! The rows span what the rule generalises over — which status the stored registration
//! reports, whether it reports anything about its token, and which verdict this service
//! reaches about the token the named secret holds NOW — over registrations placed STRAIGHT
//! into the store (`crate::harness::seed_settled_provider`, the seam the handlers read),
//! which is what a record no registration call produced is. Everything after the placement
//! goes over the wire, with Secrets Manager mounted beside this service on one engine, so
//! the token a row stores is the token the handler reads.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::harness::{
    create_secret, get_provider, harness_with_secrets_manager, jwt, member, provider_arn,
    register, seed_settled_provider, stored_provider_count, terminal_provider_report,
    token_header, Reply, ACTIVE, INVALID, PENDING, RED_HAT, TOKEN_REFUSAL_MESSAGE,
};

/// The issuer an offline token names: the provider's single sign-on realm.
const SSO_ISSUER: &str = "https://sso.example-provider.com/auth/realms/external";

/// Whole seconds since the epoch — the NumericDate form `exp` and `nbf` are written in
/// (RFC 7519 §2).
fn unix_seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs() as i64)
        .unwrap_or_default()
}

/// An offline token whose payload declares the offline token type, the issuer and `window`:
/// what makes it the credential a registration needs, plus the row's validity claims
/// (`SecretArn`: "the secret contains your Red Hat Offline token").
fn offline_token(window: &Value) -> String {
    let mut payload = json!({
        "typ": "Offline",
        "iss": SSO_ISSUER,
        "scope": "offline_access",
    });
    for (claim, value) in window
        .as_object()
        .expect("a row's window claims are a JSON object")
    {
        payload[claim] = value.clone();
    }
    jwt(&token_header(), &payload, false)
}

/// One row: the registration as it is PLACED in the store, the token the secret it names
/// holds when the re-registration reads it, and what that call must do.
struct Case {
    /// How the row reads in an assertion message.
    label: &'static str,
    /// The resource id the placed registration's `SubscriptionProviderArn` carries.
    id: &'static str,
    /// The `SubscriptionProviderStatus` the registration is placed reporting.
    placed_status: &'static str,
    /// What it is placed reporting about the token it holds, if anything.
    placed_message: Option<&'static str>,
    /// The window claims of the token the named secret holds when the call reads it.
    window: Value,
    /// The `SubscriptionProviderStatus` the re-registration itself answers: `PENDING` when
    /// the verdict it reached is not the one the registration stands on, and the status the
    /// registration already reports when it is the `@idempotent` repeat.
    answers: &'static str,
    /// The `SubscriptionProviderStatus` the registration reports afterwards.
    lands: &'static str,
    /// What it reports about its token then.
    reports_message: Option<&'static str>,
    /// Whether it reports a `LastSuccessfulDataRetrievalTime` then: one a usable
    /// registration's status is about, and one an earlier token of the same registration
    /// made does not un-happen.
    reports_retrieval: bool,
}

/// The rows, against `now` in whole seconds.
fn cases(now: i64) -> Vec<Case> {
    vec![
        Case {
            label: "a rejected registration whose secret holds a token the service honours",
            id: "00000000-0000-4000-8000-0000000000b1",
            placed_status: INVALID,
            placed_message: Some(TOKEN_REFUSAL_MESSAGE),
            window: json!({ "exp": now + 86_400 }),
            answers: PENDING,
            lands: ACTIVE,
            reports_message: None,
            reports_retrieval: true,
        },
        Case {
            label: "a rejected registration whose secret holds a token it still does not honour",
            id: "00000000-0000-4000-8000-0000000000b2",
            placed_status: INVALID,
            placed_message: Some(TOKEN_REFUSAL_MESSAGE),
            window: json!({ "nbf": now + 3_600, "exp": now + 86_400 }),
            answers: INVALID,
            lands: INVALID,
            reports_message: Some(TOKEN_REFUSAL_MESSAGE),
            reports_retrieval: false,
        },
        Case {
            label: "a usable registration whose secret holds a token the service still honours",
            id: "00000000-0000-4000-8000-0000000000b3",
            placed_status: ACTIVE,
            placed_message: None,
            window: json!({ "exp": now + 172_800 }),
            answers: ACTIVE,
            lands: ACTIVE,
            reports_message: None,
            reports_retrieval: true,
        },
        Case {
            label: "a usable registration whose secret holds a token the service does not honour",
            id: "00000000-0000-4000-8000-0000000000b4",
            placed_status: ACTIVE,
            placed_message: None,
            window: json!({ "nbf": now + 86_400, "exp": now + 172_800 }),
            answers: PENDING,
            lands: INVALID,
            reports_message: Some(TOKEN_REFUSAL_MESSAGE),
            reports_retrieval: true,
        },
        Case {
            label: "a rejected registration reporting nothing about the token it holds",
            id: "00000000-0000-4000-8000-0000000000b5",
            placed_status: INVALID,
            placed_message: None,
            window: json!({ "nbf": now + 7_200, "exp": now + 259_200 }),
            answers: PENDING,
            lands: INVALID,
            reports_message: Some(TOKEN_REFUSAL_MESSAGE),
            reports_retrieval: false,
        },
    ]
}

/// A string member of a 200 body that may be absent or null.
fn string_member(reply: &Reply, case: &str, name: &str) -> Option<String> {
    match reply.ok(case).get(name) {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: {name} must be a string, got {value:?}"))
                .to_string(),
        ),
    }
}

/// The whole table: a re-registration of a PLACED registration's source is judged against
/// the verdict that registration's own status reports.
#[tokio::test]
async fn a_placed_registration_is_re_registered_against_the_verdict_its_status_reports() {
    let now = unix_seconds(SystemTime::now());
    for (index, case) in cases(now).into_iter().enumerate() {
        // An emulator per row: the account holds ONE registration per source, so a row's
        // placed registration is the only one its store may hold.
        let h = harness_with_secrets_manager();
        let label = case.label;
        let secret_arn = create_secret(
            &h,
            &format!("placed-provider-{index:02}"),
            &json!({ "SecretString": offline_token(&case.window) }),
        )
        .await;
        let arn = seed_settled_provider(
            &h,
            case.id,
            &secret_arn,
            case.placed_status,
            case.placed_message,
            &[],
        );

        // What the placed registration reports before anything is registered: the status
        // and the message the row placed, which is what the verdict it stands on has to
        // agree with.
        let placed = get_provider(&h, &arn).await;
        assert_eq!(
            member(&placed, label, "SubscriptionProviderStatus"),
            Some(case.placed_status),
            "case {label:?}: the placed registration must report {}, got {:?}",
            case.placed_status,
            placed.body
        );
        assert_eq!(
            string_member(&placed, label, "SubscriptionProviderStatusMessage").as_deref(),
            case.placed_message,
            "case {label:?}: expected {:?} about the placed registration's token, got {:?}",
            case.placed_message,
            placed.body
        );

        let request = json!({ "SubscriptionProviderSource": RED_HAT, "SecretArn": secret_arn });
        let again = register(&h, &request).await;
        assert_eq!(
            provider_arn(&again, label),
            arn,
            "case {label:?}: a registration of the same source must answer the registration \
             the store already holds, got {:?}",
            again.body
        );
        assert_eq!(
            member(&again, label, "SubscriptionProviderStatus"),
            Some(case.answers),
            "case {label:?}: expected the call to answer {}, got {:?}",
            case.answers,
            again.body
        );

        let report = terminal_provider_report(&h, &arn, label).await;
        assert_eq!(
            member(&report, label, "SubscriptionProviderStatus"),
            Some(case.lands),
            "case {label:?}: expected the registration to report {} for the token the service \
             now holds, got {:?}",
            case.lands,
            report.body
        );
        assert_eq!(
            string_member(&report, label, "SubscriptionProviderStatusMessage").as_deref(),
            case.reports_message,
            "case {label:?}: expected {:?} about the token the service now holds, got {:?}",
            case.reports_message,
            report.body
        );
        assert_eq!(
            string_member(&report, label, "LastSuccessfulDataRetrievalTime").is_some(),
            case.reports_retrieval,
            "case {label:?}: expected a reported retrieval time: {}, got {:?}",
            case.reports_retrieval,
            report.body
        );
        assert_eq!(
            member(&report, label, "SecretArn"),
            Some(secret_arn.as_str()),
            "case {label:?}: the registration must still name the secret it was placed with, \
             got {:?}",
            report.body
        );
        assert_eq!(
            stored_provider_count(&h),
            1,
            "case {label:?}: the account holds one registration per source, got {}",
            stored_provider_count(&h)
        );
    }
}
