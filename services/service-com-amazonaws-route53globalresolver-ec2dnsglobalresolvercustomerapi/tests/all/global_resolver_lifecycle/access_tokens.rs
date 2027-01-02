// SPDX-License-Identifier: CC0-1.0

//! The access token resource — `CreateAccessToken` and `GetAccessToken` — driven end-to-end
//! over this service's own `restJson1` wire through the parent suite's emulator.
//!
//! The rules, each asserted over a table that spans the class rather than one shape:
//!
//! 1. ROUND TRIP. A create is answered out of the stored record, and the following get answers
//!    with the same record: the view it was created under, the resolver that view belongs to,
//!    the expiry it resolved and the value the create minted.
//! 2. REFUSALS. An id that names no token is this service's own 404 naming the kind the id was
//!    looked up as; a `dnsViewId` that names no view is the same 404 for a view; an expiry
//!    outside the documented window is the modelled 400 naming the member.
//! 3. LIFECYCLE. A token does not outlive the resolver whose view it authorizes queries of.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use super::{not_found_by_id, Answer, Emulator, ACCOUNT_ID, REGION, SIGNING_NAME};

/// A day, as the documented expiry window counts one.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// How far inside a bound of that window a request asks for its expiry, so the request's own
/// elapsed time cannot carry an instant meant to be inside the window outside it. Generous: the
/// test asserts which side of the bound an instant falls, never how fast the host answers.
const INSIDE: Duration = Duration::from_secs(60 * 60);

impl Emulator {
    /// `CreateAccessToken` under `dns_view_id`, carrying `body` verbatim.
    async fn create_token(&self, dns_view_id: &str, body: Value) -> Answer {
        self.call("POST", &format!("/tokens/{dns_view_id}"), Some(body))
            .await
    }

    /// `GetAccessToken` for `access_token_id`.
    async fn get_token(&self, access_token_id: &str) -> Answer {
        self.call("GET", &format!("/tokens/{access_token_id}"), None)
            .await
    }

    /// A DNS View under a fresh resolver, for a test to create tokens under: the view's id and
    /// the resolver's.
    async fn view_for_tokens(&self, name: &str) -> (String, String) {
        let resolver = self
            .create_resolver(json!({ "name": name, "regions": [REGION] }))
            .await;
        assert_eq!(
            resolver.status, 200,
            "case {name:?}: setup must mint a resolver, got {} with {}",
            resolver.status, resolver.body
        );
        let resolver_id = resolver.text("id");
        let view = self
            .create_view(&resolver_id, json!({ "name": format!("{name}-view") }))
            .await;
        assert_eq!(
            view.status, 200,
            "case {name:?}: setup must mint a DNS View, got {} with {}",
            view.status, view.body
        );
        (view.text("id"), resolver_id)
    }
}

/// An instant as a timestamp member of a request carries it: this protocol renders an
/// `ISO8601TimeString` as the seconds since the epoch, which is what the service reads one back
/// from, so a test that sends one sends the same form.
fn epoch_seconds(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// The instant a timestamp member of an answer names, in whole seconds since the epoch —
/// whichever of the two forms the wire carries it in, since a member's own
/// `@timestampFormat` decides that and not this test.
fn reported_seconds(member: &Value) -> u64 {
    if let Some(seconds) = member.as_f64() {
        assert!(
            seconds >= 0.0,
            "case {member}: expected an instant at or after the epoch"
        );
        return Duration::from_secs_f64(seconds).as_secs();
    }
    let text = member
        .as_str()
        .unwrap_or_else(|| panic!("case {member}: expected a timestamp member"));
    let parsed = ::aws_smithy_types::DateTime::from_str(
        text,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| panic!("case {text:?}: expected an instant: {error}"));
    let held = SystemTime::try_from(parsed)
        .unwrap_or_else(|_| panic!("case {text:?}: expected a holdable instant"));
    epoch_seconds(held)
}

/// One row of the create-and-read-back table: what the request carries beyond the view it names,
/// and how long after its creation the token it mints must expire.
struct TokenRow {
    case: &'static str,
    body: Value,
    /// The life the answer must report, or `None` where the request named no expiry at all and
    /// the service resolves the documented minimum.
    lifetime: Option<Duration>,
}

fn token_rows(now: SystemTime) -> Vec<TokenRow> {
    vec![
        TokenRow {
            case: "no optional member at all, so the documented minimum applies",
            body: json!({}),
            lifetime: None,
        },
        TokenRow {
            case: "a name and an expiry a month and a day out",
            body: json!({ "name": "doh-clients", "expiresAt": epoch_seconds(now + 31 * DAY) }),
            lifetime: Some(31 * DAY),
        },
        TokenRow {
            case: "tags and an expiry just inside the documented maximum",
            body: json!({
                "name": "dot-clients",
                "expiresAt": epoch_seconds(now + 365 * DAY - INSIDE),
                "tags": { "owner": "dns-team" }
            }),
            lifetime: Some(365 * DAY - INSIDE),
        },
        TokenRow {
            case: "an expiry just inside the documented minimum",
            body: json!({ "expiresAt": epoch_seconds(now + 30 * DAY + INSIDE) }),
            lifetime: Some(30 * DAY + INSIDE),
        },
    ]
}

#[tokio::test]
async fn a_created_token_reads_back_through_the_get() {
    let emulator = Emulator::new();
    let (view_id, resolver_id) = emulator.view_for_tokens("token-round-trip").await;
    let mut minted_values: BTreeSet<String> = BTreeSet::new();

    // The instant the rows are built against: every expiry the rows ask for is far enough
    // inside its bound that the time the requests themselves take cannot move it across one.
    let asked_from = SystemTime::now();
    for row in token_rows(asked_from) {
        let created = emulator.create_token(&view_id, row.body.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected the create to be served, got {} with {}",
            row.case, created.status, created.body
        );
        let id = created.text("id");
        assert!(
            id.starts_with("at-"),
            "case {:?}: expected a token id, got {id:?}",
            row.case
        );
        assert_eq!(
            created.text("arn"),
            format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:access-token/{id}"),
            "case {:?}: expected the ARN of {id}, got {:?}",
            row.case,
            created.text("arn")
        );
        assert_eq!(
            created.text("status"),
            "CREATING",
            "case {:?}: a token is provisioned before it is operational, got {:?}",
            row.case,
            created.text("status")
        );
        assert_eq!(
            created.text("dnsViewId"),
            view_id,
            "case {:?}: expected the view the request named, got {:?}",
            row.case,
            created.text("dnsViewId")
        );

        // The value is the secret the caller presents: within the bound the member declares,
        // and never the same for two tokens.
        let value = created.text("value");
        assert!(
            !value.is_empty() && value.len() <= 100,
            "case {:?}: expected a value within AccessTokenValue's 0..100, got {} characters",
            row.case,
            value.len()
        );
        assert!(
            minted_values.insert(value.clone()),
            "case {:?}: two tokens must not share a value, got the already-minted one",
            row.case
        );

        // The expiry: the instant the request asked for, or the documented minimum from the
        // instant the record was created at.
        let created_at = reported_seconds(created.member("createdAt"));
        let reported = reported_seconds(created.member("expiresAt"));
        match row.lifetime {
            None => assert_eq!(
                reported,
                created_at + 30 * DAY.as_secs(),
                "case {:?}: expected the documented minimum from creation, got {}",
                row.case,
                created.member("expiresAt")
            ),
            Some(lifetime) => assert_eq!(
                reported,
                reported_seconds(&row.body["expiresAt"]),
                "case {:?}: expected the expiry the request asked for ({} seconds out), got {}",
                row.case,
                lifetime.as_secs(),
                created.member("expiresAt")
            ),
        }

        // The read-back: the same record, plus the resolver the view belongs to.
        let fetched = emulator.get_token(&id).await;
        assert_eq!(
            fetched.status, 200,
            "case {:?}: expected the get to be served, got {} with {}",
            row.case, fetched.status, fetched.body
        );
        for member in ["id", "arn", "dnsViewId", "value", "createdAt", "expiresAt", "name"] {
            assert_eq!(
                fetched.member(member),
                created.member(member),
                "case {:?}: expected the get to report the created {member}, got {}",
                row.case,
                fetched.member(member)
            );
        }
        assert_eq!(
            fetched.text("globalResolverId"),
            resolver_id,
            "case {:?}: expected the resolver the view belongs to, got {:?}",
            row.case,
            fetched.text("globalResolverId")
        );

        // A read changes nothing a later caller would not already have seen: the second get
        // reports the same record as the first.
        let again = emulator.get_token(&id).await;
        for member in ["id", "arn", "dnsViewId", "value", "createdAt", "expiresAt"] {
            assert_eq!(
                again.member(member),
                fetched.member(member),
                "case {:?}: a second read reports the same {member}, got {}",
                row.case,
                again.member(member)
            );
        }
    }

    // The `@idempotent` replay: the same `clientToken` answers with the token it already
    // minted rather than a second one.
    let first = emulator
        .create_token(&view_id, json!({ "name": "replayed", "clientToken": "token-tok-1" }))
        .await;
    let replay = emulator
        .create_token(&view_id, json!({ "name": "replayed", "clientToken": "token-tok-1" }))
        .await;
    assert_eq!(
        replay.text("id"),
        first.text("id"),
        "case {:?}: expected the token the first call minted, got {}",
        "a replayed clientToken",
        replay.body
    );
    let conflicting = emulator
        .create_token(
            &view_id,
            json!({ "name": "replayed-differently", "clientToken": "token-tok-1" }),
        )
        .await;
    assert_eq!(
        conflicting.status, 409,
        "case {:?}: expected the modelled 409, got {} with {}",
        "a clientToken reused with other parameters", conflicting.status, conflicting.body
    );
}

#[tokio::test]
async fn a_token_request_this_service_cannot_answer_is_refused_where_the_rule_lives() {
    let emulator = Emulator::new();
    let (view_id, _) = emulator.view_for_tokens("token-refusals").await;

    // Rows: ids of every shape a caller can ask for that names no token of this store — one of
    // this service's own token ids, one of another resource's, and a value that is no id this
    // service mints at all.
    for id in ["at-000000000009", "dnsv-000000000001", "not-a-token", "0"] {
        let answer = emulator.get_token(id).await;
        assert_eq!(
            answer.status, 404,
            "case {id:?}: expected the modelled 404, got {} with {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_type.contains("ResourceNotFoundException"),
            "case {id:?}: expected a ResourceNotFoundException, got {:?} with {}",
            answer.error_type,
            answer.body
        );
        assert_eq!(
            answer.text("message"),
            not_found_by_id("AccessToken", id),
            "case {id:?}: expected this service's own not-found wording, got {:?}",
            answer.text("message")
        );
    }

    // The view a token is created under is resolved the same way, and named as the view it is.
    for view in ["dnsv-000000000009", "not-a-view"] {
        let answer = emulator.create_token(view, json!({})).await;
        assert_eq!(
            answer.status, 404,
            "case {view:?}: expected the modelled 404, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.text("message"),
            not_found_by_id("DnsView", view),
            "case {view:?}: expected the view named, got {:?}",
            answer.text("message")
        );
    }

    // Rows: an expiry one step outside each published bound of the documented window
    // ("Tokens can have a minimum expiration of 30 days and maximum of 365 days from
    // creation", `CreateAccessTokenInput$expiresAt`), and one inside each of them.
    let asked_from = SystemTime::now();
    let rows: Vec<(&str, Duration, u16)> = vec![
        ("a day short of the documented minimum", 29 * DAY, 400),
        ("a day past the documented maximum", 366 * DAY, 400),
        ("just inside the documented minimum", 30 * DAY + INSIDE, 200),
        ("just inside the documented maximum", 365 * DAY - INSIDE, 200),
    ];
    for (case, lifetime, status) in rows {
        let answer = emulator
            .create_token(
                &view_id,
                json!({ "expiresAt": epoch_seconds(asked_from + lifetime) }),
            )
            .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected {status}, got {} with {}",
            answer.status, answer.body
        );
        if status == 400 {
            assert!(
                answer.text("message").contains("expiresAt"),
                "case {case:?}: expected the member named in the message, got {:?}",
                answer.text("message")
            );
        }
    }
}

#[tokio::test]
async fn a_token_does_not_outlive_the_resolver_its_view_belongs_to() {
    let emulator = Emulator::new();

    // Rows: resolvers holding a different number of tokens, so the cascade is about the
    // parentage rather than about one token.
    for count in [1_usize, 3] {
        let (view_id, resolver_id) = emulator
            .view_for_tokens(&format!("token-cascade-{count}"))
            .await;
        let mut ids: Vec<String> = Vec::new();
        for index in 0..count {
            let created = emulator
                .create_token(&view_id, json!({ "name": format!("doomed-{index}") }))
                .await;
            assert_eq!(
                created.status, 200,
                "case {count:?}: setup must mint a token, got {} with {}",
                created.status, created.body
            );
            ids.push(created.text("id"));
        }
        assert_eq!(
            emulator.delete_resolver(&resolver_id).await.status,
            200,
            "case {count:?}: expected the resolver delete to be served"
        );
        for id in &ids {
            let answer = emulator.get_token(id).await;
            assert_eq!(
                answer.status, 404,
                "case {count:?}: expected {id} to go with its resolver, got {} with {}",
                answer.status, answer.body
            );
        }
    }
}
