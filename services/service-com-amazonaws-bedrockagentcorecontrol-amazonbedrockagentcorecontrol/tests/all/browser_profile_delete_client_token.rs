// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the idempotency token a browser-profile DELETION requires, and
//! for what a refused deletion leaves behind.
//!
//! Two rules, both read off `src/ops/delete_browser_profile.rs`:
//!
//! 1. `DeleteBrowserProfile` REQUIRES a non-blank `clientToken`. The member is optional in
//!    the model (`smithy_query(query="operation", operation="DeleteBrowserProfile")` gives
//!    `clientToken` -> `ClientToken`, `@httpQuery("clientToken")`, `@idempotencyToken`,
//!    `@length` 33..256, `@pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`), and this operation
//!    refuses a request that carries none with the modelled `ValidationException` (HTTP 400).
//!    A token the request DID carry is measured against that member's own `@length` and
//!    `@pattern` by the boundary walk instead, which words its refusal as the framework's
//!    aggregate report — the suite for that half is `probe_blank_token.rs`.
//! 2. A REFUSED deletion changes nothing. The profile it addressed keeps its own status and
//!    its own instants, and a later deletion carrying the token is served in full: HTTP 200
//!    with the profile's `profileId`, the `profileArn` its create handed back, a
//!    `lastUpdatedAt` and the terminal `DELETED` status, after which every call addressing
//!    the profile is the modelled 404.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. The store is the one shared
//! engine, so what one request writes is what the next request reads.

use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// `ClientToken`'s modelled `@length` bounds (`smithy_query(query="operation",
/// operation="DeleteBrowserProfile")`).
const CLIENT_TOKEN_MIN: usize = 33;
const CLIENT_TOKEN_MAX: usize = 256;

/// What this operation answers a deletion that carries no token: fixed text for the class,
/// with no part of it taken from the request or from this service's state.
const TOKEN_REQUIRED: &str = "Client token cannot be null or blank for browser profile deletion";

/// The `BrowserProfileStatus` a living profile holds, and the terminal one its accepted
/// deletion reports (`smithy_query(query="shape", shape="BrowserProfileStatus")` gives
/// `READY | DELETING | DELETED | SAVING`).
const READY: &str = "READY";
const DELETED: &str = "DELETED";

/// A `profileId` inside `BrowserProfileId`'s `@pattern`
/// `^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$` that no profile of the store holds.
const UNHELD_PROFILE_ID: &str = "absentProfile-0123456789";

/// A `clientToken` of `length` characters, inside `ClientToken`'s `@pattern`: one leading
/// alphanumeric and the rest alphanumeric too.
fn token_of_length(seed: &str, length: usize) -> String {
    let padded = format!("{seed}{}", "0".repeat(length));
    padded[..length].to_string()
}

/// A `clientToken` every constraint of the member admits.
fn client_token(seed: &str) -> String {
    token_of_length(seed, CLIENT_TOKEN_MIN + 7)
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    crate::authorized_signing_identity::given_authorized_caller(&engine);
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service in `region`. It is what the router routes
/// on, and the identity it names.
fn authorization(region: &str) -> String {
    let key = crate::authorized_signing_identity::AUTHORIZED_KEY_ID;
    format!(
        "AWS4-HMAC-SHA256 Credential={key}/20240101/{region}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization(REGION))
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `CreateBrowserProfile`: `PUT /browser-profiles`.
async fn create_profile(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    send(router, "PUT", "/browser-profiles", Some(body)).await
}

/// `GetBrowserProfile`: `GET /browser-profiles/{profileId}`.
async fn get_profile(router: &MultiServiceRouter, profile_id: &str) -> (u16, Value) {
    send(
        router,
        "GET",
        &format!("/browser-profiles/{profile_id}"),
        None,
    )
    .await
}

/// `DeleteBrowserProfile`: `DELETE /browser-profiles/{profileId}`, with `clientToken` on the
/// query string exactly when the row carries one — a row carrying `None` sends no parameter
/// at all, which is the request the refusal above is worded for.
async fn delete_profile(
    router: &MultiServiceRouter,
    profile_id: &str,
    client_token: Option<&str>,
) -> (u16, Value) {
    let uri = match client_token {
        Some(token) => format!("/browser-profiles/{profile_id}?clientToken={token}"),
        None => format!("/browser-profiles/{profile_id}"),
    };
    send(router, "DELETE", &uri, None).await
}

/// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE 1: a browser-profile deletion that carries no `clientToken` is refused with this
/// operation's own sentence — HTTP 400 `ValidationException` — and the profile it addressed
/// survives the refusal untouched.
///
/// The rows differ along what the request addresses and what else its query string carries:
/// a profile this account holds, a `profileId` no profile holds, and a query string carrying
/// an unrelated parameter. The refusal is the same for all three: the token is INPUT, so it
/// is judged before the id is looked up, and no parameter other than `clientToken` stands in
/// for it. A token the request DID carry is measured against the member's own constraints
/// instead, which is `probe_blank_token.rs`.
#[tokio::test]
async fn a_browser_profile_deletion_without_a_client_token_is_refused_and_changes_nothing() {
    let router = router();

    let (status, created) = create_profile(&router, &json!({"name": "tokenGuardedProfile"})).await;
    assert_eq!(
        status, 200,
        "the profile the refusals are measured against is created, got {status} ({created})"
    );
    let profile_id = text(&created, "profileId");
    // What the profile reads back as before any refusal: every refused row must leave this
    // unchanged, member for member.
    let (status, baseline) = get_profile(&router, &profile_id).await;
    assert_eq!(
        (status, text(&baseline, "status")),
        (200, READY.to_string()),
        "the profile reads back READY before the refusals, got {status} ({baseline})"
    );

    // (case, the profileId addressed, what the query string carries beside no token)
    let rows: [(&str, &str, &str); 3] = [
        ("a profile this account holds", &profile_id, ""),
        ("a profileId no profile holds", UNHELD_PROFILE_ID, ""),
        (
            "a query string carrying an unrelated parameter",
            &profile_id,
            "?unrelated=1",
        ),
    ];

    for (case, addressed, query) in rows {
        let (status, answered) = send(
            &router,
            "DELETE",
            &format!("/browser-profiles/{addressed}{query}"),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from DeleteBrowserProfile, got {status} \
             ({answered})"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected the modelled ValidationException, got {} ({answered})",
            error_code(&answered)
        );
        let message = text(&answered, "message");
        assert_eq!(
            message, TOKEN_REQUIRED,
            "case {case:?}: expected {TOKEN_REQUIRED:?}, got {message:?}"
        );

        // Nothing of the refusal reached the store: the profile reads back exactly as it did
        // before the row was sent.
        let (status, fetched) = get_profile(&router, &profile_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a refused deletion leaves the profile readable, got {status} \
             ({fetched})"
        );
        assert_eq!(
            fetched, baseline,
            "case {case:?}: a refused deletion changes nothing of the profile, got {fetched} \
             against {baseline}"
        );
    }
}

/// RULE 2: the profile a refused deletion left behind is deleted in full by a request
/// carrying the token — HTTP 200 with the profile's own identity, an instant and the terminal
/// `DELETED` — and from then on every call addressing it is the modelled 404.
///
/// The rows differ along what the profile carries (nothing beyond its name, a description,
/// tags) and along the token the accepted deletion presents (the shortest the member admits,
/// the longest, and one in between), since neither is any part of what the deletion reports.
#[tokio::test]
async fn the_profile_a_refused_deletion_left_behind_is_deleted_with_a_token() {
    let router = router();

    // (case, name, the members beyond `name`, the accepted deletion's token)
    let rows: [(&str, &str, Value, String); 3] = [
        (
            "only the required name, deleted with the shortest token the member admits",
            "bareGuarded",
            json!({}),
            token_of_length("minToken", CLIENT_TOKEN_MIN),
        ),
        (
            "a described profile, deleted with the longest token the member admits",
            "describedGuarded",
            json!({"description": "the shared shopping profile"}),
            token_of_length("maxToken", CLIENT_TOKEN_MAX),
        ),
        (
            "a tagged profile",
            "taggedGuarded",
            json!({"tags": {"owner": "retail", "environment": "test"}}),
            client_token("tagToken"),
        ),
    ];

    // One profile nobody deletes, so what the deletions take away is shown to be their own.
    let (status, untouched) = create_profile(&router, &json!({"name": "keptGuarded"})).await;
    assert_eq!(
        status, 200,
        "the profile nobody deletes is created, got {status} ({untouched})"
    );

    for (case, name, extra, token) in rows {
        let mut body = json!({"name": name});
        for (member, value) in extra.as_object().expect("the row's members are an object") {
            body[member] = value.clone();
        }
        let (status, created) = create_profile(&router, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateBrowserProfile, got {status} ({created})"
        );
        let profile_id = text(&created, "profileId");

        // The deletion this service refuses, first: the profile must survive it.
        let (status, refused) = delete_profile(&router, &profile_id, None).await;
        assert_eq!(
            (status, text(&refused, "message")),
            (400, TOKEN_REQUIRED.to_string()),
            "case {case:?}: expected the tokenless deletion to be refused, got {status} \
             ({refused})"
        );

        let (status, deleted) = delete_profile(&router, &profile_id, Some(&token)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the deletion carrying the token, got \
             {status} ({deleted})"
        );
        assert_eq!(
            text(&deleted, "profileId"),
            profile_id,
            "case {case:?}: the deletion reports the profile it addressed, got {}",
            text(&deleted, "profileId")
        );
        assert_eq!(
            text(&deleted, "profileArn"),
            text(&created, "profileArn"),
            "case {case:?}: the deletion reports the ARN the create handed back, got {}",
            text(&deleted, "profileArn")
        );
        assert_eq!(
            text(&deleted, "status"),
            DELETED,
            "case {case:?}: an accepted deletion reports the terminal status, got {}",
            text(&deleted, "status")
        );
        let last_updated = text(&deleted, "lastUpdatedAt");
        let parsed = DateTime::from_str(&last_updated, Format::DateTime).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: lastUpdatedAt must be an RFC 3339 date-time ({error}), got \
                 {last_updated:?}"
            )
        });
        assert!(
            parsed.secs() > 0,
            "case {case:?}: lastUpdatedAt must name a real instant, got {last_updated:?}"
        );

        // The profile's data went with the deletion, so every call addressing it is the
        // modelled 404 from that instant on.
        let (status, fetched) = get_profile(&router, &profile_id).await;
        assert_eq!(
            (status, error_code(&fetched)),
            (404, "ResourceNotFoundException".to_string()),
            "case {case:?}: the deleted profile is not found, got {status} ({fetched})"
        );
    }

    // And the profile nobody deleted is untouched by any of it.
    let (status, kept) = get_profile(&router, &text(&untouched, "profileId")).await;
    assert_eq!(
        (status, text(&kept, "status")),
        (200, READY.to_string()),
        "the profile nobody deleted is still READY, got {status} ({kept})"
    );
}
