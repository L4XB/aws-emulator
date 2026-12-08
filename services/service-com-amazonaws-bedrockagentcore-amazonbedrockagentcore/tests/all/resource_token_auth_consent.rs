// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the USER's own half of the AgentCore identity plane's OAuth2
//! resource-token flow: the address `GetResourceOauth2Token` hands out for a user to authorize
//! at, and the gate `CompleteResourceTokenAuth` stands behind.
//!
//! The rule under test: a user authorization session becomes confirmable only once the USER has
//! authorized the flow at the address the initiation handed out. Until then — and for every
//! session URI no live session of this account stands behind, and for one handed out for
//! another user — the confirmation is refused `AccessDeniedException` (403) with the one fixed
//! sentence of that gate, and the refusal binds nothing: the session stays `IN_PROGRESS` and
//! carries no access token.
//!
//! The user's authorization is therefore a surface of its own, and this suite drives it as a
//! user agent does: the address is OPENED (a read, which authorizes nothing) and the DECISION
//! the page states is posted (the one write). Every case drives real HTTP through the same
//! `MultiServiceRouter` the emulator serves with.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::resource_oauth2_tokens::{
    discovery_config, emulator, error_code, held_provider, post, user_token, COMPLETE_ROUTE,
    PROVIDER, REGION, TOKEN_ROUTE, WORKLOAD,
};

/// The user every case's flow is started for.
const USER: &str = "user-1";

/// The one sentence the plane refuses a resource-token session it does not accept with: fixed
/// text carrying no part of the request. Spelled out here rather than read off the emulator, so
/// the assertion states the expectation instead of restating the code.
const SESSION_REFUSED_MESSAGE: &str = "Invalid or expired session";

/// What a request to one address of this plane answered: its status, the media type it was
/// served as, whether it forbids type sniffing, and the document itself.
struct Fetched {
    status: u16,
    media_type: String,
    nosniff: bool,
    document: String,
}

/// Send `method` to `url`, the way a caller handed the address does: the address carries no
/// credential of its own — it is addressed by the pushed authorization request and by nothing
/// else — so the request carries the caller's own, which is what the emulator's front door
/// verifies before the surface runs.
async fn fetch(router: &MultiServiceRouter, method: &str, url: &str) -> Fetched {
    let request = http::Request::builder()
        .method(method)
        .uri(url)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("build the request to a published address");
    let response = router.dispatch(request).await;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    Fetched {
        status: response.status().as_u16(),
        media_type: header("content-type"),
        nosniff: header("x-content-type-options") == "nosniff",
        document: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// `GetResourceOauth2Token` for a `USER_FEDERATION` flow, naming `session` when the caller
/// carries one.
async fn ask(
    router: &MultiServiceRouter,
    token: &str,
    session: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({
        "workloadIdentityToken": token,
        "resourceCredentialProviderName": PROVIDER,
        "oauth2Flow": "USER_FEDERATION",
        "scopes": ["read"],
    });
    if let Some(session_uri) = session {
        request["sessionUri"] = json!(session_uri);
    }
    post(router, TOKEN_ROUTE, request).await
}

/// Start one user authorization: the session it belongs to and the address the user authorizes
/// it at.
async fn start_flow(router: &MultiServiceRouter, token: &str) -> (String, String) {
    let (status, started) = ask(router, token, None).await;
    assert_eq!(status, 200, "starting the flow answers 200: {started}");
    let session_uri = started["sessionUri"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let authorization_url = started["authorizationUrl"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !session_uri.is_empty() && !authorization_url.is_empty(),
        "starting the flow must hand out a session and the address it is authorized at, got \
         {started}"
    );
    (session_uri, authorization_url)
}

/// `CompleteResourceTokenAuth` naming `session_uri`, for the user `identifier` resolves to.
async fn complete(
    router: &MultiServiceRouter,
    session_uri: &str,
    identifier: Value,
) -> (u16, Value) {
    post(
        router,
        COMPLETE_ROUTE,
        json!({"sessionUri": session_uri, "userIdentifier": identifier}),
    )
    .await
}

/// The address the consent page states the decision `label` is recorded at.
fn decision_address(case: &str, page: &str, label: &str) -> String {
    let prefix = format!("{label}: POST ");
    page.lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the consent page must state where to {label:?}, got {page:?}")
        })
        .to_string()
}

/// Assert the confirmation of `session_uri` is refused with the one fixed sentence of the
/// session gate, quoting nothing of the request.
async fn assert_refused(
    case: &str,
    router: &MultiServiceRouter,
    session_uri: &str,
    identifier: Value,
) {
    let (status, body) = complete(router, session_uri, identifier).await;
    assert_eq!(
        status, 403,
        "case {case:?}: expected HTTP 403, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "AccessDeniedException",
        "case {case:?}: expected AccessDeniedException, got {body:?}"
    );
    let message = body["message"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        message, SESSION_REFUSED_MESSAGE,
        "case {case:?}: expected {SESSION_REFUSED_MESSAGE:?}, got {body:?}"
    );
    assert!(
        !message.contains(session_uri),
        "case {case:?}: the sentence must carry no part of the request, got {body:?}"
    );
}

/// Hold one session of this plane directly, the way the initiation records one, so a case can
/// drive a session state the clock would otherwise have to be waited out for. This is the test
/// reaching into the store the handlers share, not an emulator behaviour.
fn held_session(
    engine: &engine::InMemoryEngine,
    user: &str,
    age: Duration,
    authorized: bool,
    seq: u64,
) -> String {
    let issued_at = SystemTime::now() - age;
    let session_uri = agentcore::state::mint_resource_token_session_uri(issued_at, seq);
    let state = agentcore::state::service_state(engine).expect("the service state");
    state.lock().resource_token_auth_sessions.record(
        session_uri.clone(),
        agentcore::state::ResourceTokenAuthSession {
            workload_name: WORKLOAD.to_string(),
            resource_credential_provider_name: PROVIDER.to_string(),
            user_id: user.to_string(),
            issued_at,
            expires_at: issued_at + agentcore::state::RESOURCE_TOKEN_AUTH_SESSION_TTL,
            authorized_at: authorized.then_some(issued_at),
            confirmed_at: None,
            seq,
        },
        issued_at,
    );
    session_uri
}

/// RULE: a session the USER has not authorized at the address the initiation handed out is not
/// confirmable — the confirmation is refused with the one fixed sentence of that gate and binds
/// nothing — and it becomes confirmable once, and only once, that authorization has happened.
///
/// The rows span why no confirmable session backs the request: a session nobody has authorized
/// (asked for by its own user, by its own user's bearer token, and by another user), a session
/// whose window the clock has closed although its user authorized it, a session of another user
/// that user authorized, and a well-formed URI this plane never handed out.
#[tokio::test]
async fn a_session_no_user_has_authorized_is_not_confirmable() {
    let (router, engine) = emulator();
    held_provider(&engine, PROVIDER, "GithubOauth2", discovery_config("gh-client"));
    super::harness::create_workload_identity(&engine, REGION, WORKLOAD);
    let token = user_token(&router, USER).await;
    let (session_uri, authorization_url) = start_flow(&router, &token).await;

    // A session whose window the clock has closed, and one of another user, each authorized by
    // its own user: what is missing is not the authorization.
    let closed = held_session(
        &engine,
        USER,
        agentcore::state::RESOURCE_TOKEN_AUTH_SESSION_TTL + Duration::from_secs(60),
        true,
        101,
    );
    let someone_elses = held_session(&engine, "user-2", Duration::from_secs(5), true, 102);
    // Inside `RequestUri`'s `^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$`, so the
    // request reaches the handler and is refused by the gate rather than by a constraint.
    let never_issued = "urn:ietf:params:oauth:request_uri:9f8e7d6c5b4a39281706f5e4d3c2b1a0";

    let cases: Vec<(&str, String, Value)> = vec![
        (
            "a session nobody has authorized, asked for by its own user",
            session_uri.clone(),
            json!({"userId": USER}),
        ),
        (
            "a session nobody has authorized, asked for by another user",
            session_uri.clone(),
            json!({"userId": "user-3"}),
        ),
        (
            "its window closed although its user authorized it",
            closed,
            json!({"userId": USER}),
        ),
        (
            "another user's authorized session",
            someone_elses.clone(),
            json!({"userId": USER}),
        ),
        (
            "a well-formed URI this plane never handed out",
            never_issued.to_string(),
            json!({"userId": USER}),
        ),
    ];

    for (case, refused_uri, identifier) in cases {
        assert_refused(case, &router, &refused_uri, identifier).await;
        // The refusal binds nothing: the flow is exactly where it was, with no token.
        let (status, pending) = ask(&router, &token, Some(&session_uri)).await;
        assert_eq!(status, 200, "case {case:?}: asking again answers 200: {pending}");
        assert!(
            pending.get("accessToken").is_none()
                && pending["sessionStatus"] == json!("IN_PROGRESS"),
            "case {case:?}: expected the session still in progress and no token, got {pending}"
        );
    }

    // OPENING the address is a read: it authorizes nothing, so the confirmation is still
    // refused afterwards.
    let page = fetch(&router, "GET", &authorization_url).await;
    assert_eq!(
        page.status, 200,
        "case \"the address handed out\": expected the consent page, got {} with {:?}",
        page.status, page.document
    );
    assert_refused(
        "the address merely opened",
        &router,
        &session_uri,
        json!({"userId": USER}),
    )
    .await;

    // The USER authorizes it, at the address the initiation handed out.
    let allow = decision_address("the user authorizes", &page.document, "Authorize");
    let recorded = fetch(&router, "POST", &allow).await;
    assert_eq!(
        recorded.status, 200,
        "case \"the user authorizes\": expected the decision recorded, got {} with {:?}",
        recorded.status, recorded.document
    );
    assert!(
        recorded.document.contains("authorized this resource-token flow"),
        "case \"the user authorizes\": expected the authorization stated, got {:?}",
        recorded.document
    );

    // And now the session confirms, for the user it was handed out for and for nobody else.
    let (status, confirmed) = complete(&router, &session_uri, json!({"userId": USER})).await;
    assert_eq!(
        status, 200,
        "case \"an authorized session\": expected HTTP 200, got {status} with {confirmed:?}"
    );
    assert!(
        confirmed.as_object().is_none_or(|members| members.is_empty()),
        "case \"an authorized session\": expected the modelled empty output, got {confirmed:?}"
    );
    assert_refused(
        "an authorized session asked for by another user",
        &router,
        &session_uri,
        json!({"userId": "user-3"}),
    )
    .await;

    // The token the flow was started for is due only now.
    let (status, issued) = ask(&router, &token, Some(&session_uri)).await;
    assert_eq!(status, 200, "the confirmed flow answers 200: {issued}");
    assert!(
        issued["accessToken"].as_str().is_some_and(|token| !token.is_empty()),
        "case \"a confirmed session\": expected the resource's token, got {issued}"
    );
}

/// RULE: the address the initiation hands out is one this emulator SERVES, addressed by the
/// pushed authorization request the session stands for and by nothing else, and a request to
/// it states that session out of the store alone.
///
/// The rows span both methods an address is opened with (`GET`, and the `HEAD` that asks only
/// what is there), and the three ways an address stands behind no session at all.
#[tokio::test]
async fn the_address_handed_out_is_a_page_this_emulator_serves() {
    let (router, engine) = emulator();
    held_provider(&engine, PROVIDER, "GithubOauth2", discovery_config("gh-client"));
    super::harness::create_workload_identity(&engine, REGION, WORKLOAD);
    let token = user_token(&router, USER).await;
    let (session_uri, authorization_url) = start_flow(&router, &token).await;

    // The address is this emulator's own, at the path this plane serves the authorization at,
    // and it names the pushed authorization request the session stands for.
    assert!(
        !authorization_url.contains("amazonaws.com")
            && authorization_url.starts_with("https://")
            && authorization_url.contains(agentcore::state::RESOURCE_TOKEN_AUTH_CONSENT_PATH),
        "expected an https address of this emulator at this plane's consent path, got \
         {authorization_url:?}"
    );
    assert_eq!(
        authorization_url.split_once('?').map(|(_base, query)| query),
        Some(
            format!(
                "{}={session_uri}",
                agentcore::state::RESOURCE_TOKEN_AUTH_REQUEST_URI_FIELD
            )
            .as_str()
        ),
        "expected the pushed authorization request to address it and nothing else, got \
         {authorization_url:?}"
    );

    for (case, method, body_wanted) in [
        ("opened with a GET", "GET", true),
        ("asked what is there with a HEAD", "HEAD", false),
    ] {
        let page = fetch(&router, method, &authorization_url).await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            page.status, page.document
        );
        assert!(
            page.media_type == agentcore::state::RESOURCE_TOKEN_AUTH_CONSENT_MEDIA_TYPE
                && page.nosniff,
            "case {case:?}: expected the page's own media type and no type sniffing, got {:?}",
            page.media_type
        );
        if body_wanted {
            for stated in [WORKLOAD, PROVIDER, USER, "not recorded yet"] {
                assert!(
                    page.document.contains(stated),
                    "case {case:?}: expected the page to state {stated:?} of the stored session, \
                     got {:?}",
                    page.document
                );
            }
            assert!(
                page.document
                    .contains(agentcore::state::RESOURCE_TOKEN_AUTH_DECISION_FIELD),
                "case {case:?}: expected the page to state where a decision is recorded, got \
                 {:?}",
                page.document
            );
        } else {
            assert!(
                page.document.is_empty(),
                "case {case:?}: expected no body, got {:?}",
                page.document
            );
        }
    }

    // Nothing is invented for an address no live session of this account stands behind, and no
    // such fetch reports anything of a session it did not address.
    let closed = held_session(
        &engine,
        USER,
        agentcore::state::RESOURCE_TOKEN_AUTH_SESSION_TTL + Duration::from_secs(1),
        true,
        201,
    );
    let base = authorization_url
        .split_once('?')
        .map_or(authorization_url.as_str(), |(base, _query)| base)
        .to_string();
    let field = agentcore::state::RESOURCE_TOKEN_AUTH_REQUEST_URI_FIELD;
    let cases: Vec<(&str, String)> = vec![
        (
            "a URI this plane never handed out",
            format!("{base}?{field}=urn:ietf:params:oauth:request_uri:0000000000000000"),
        ),
        (
            "a session whose window the clock has closed",
            format!("{base}?{field}={closed}"),
        ),
        ("an address naming no session at all", base.clone()),
    ];
    for (case, address) in cases {
        let page = fetch(&router, "GET", &address).await;
        assert_eq!(
            page.status, 404,
            "case {case:?}: expected HTTP 404, got {} with {:?}",
            page.status, page.document
        );
        assert!(
            !page.document.contains(WORKLOAD) && !page.document.contains(USER),
            "case {case:?}: expected a page naming no stored session, got {:?}",
            page.document
        );
    }
}

/// RULE: only the decisions this plane publishes an address for record anything, and the one
/// that authorizes nothing records nothing: a declined session stays unconfirmable, and a
/// request recording no decision of this plane records none either.
#[tokio::test]
async fn a_declined_authorization_records_nothing() {
    let (router, engine) = emulator();
    held_provider(&engine, PROVIDER, "GithubOauth2", discovery_config("gh-client"));
    super::harness::create_workload_identity(&engine, REGION, WORKLOAD);
    let token = user_token(&router, USER).await;
    let (session_uri, authorization_url) = start_flow(&router, &token).await;
    let page = fetch(&router, "GET", &authorization_url).await;
    let deny = decision_address("the user declines", &page.document, "Do not authorize");

    let declined = fetch(&router, "POST", &deny).await;
    assert_eq!(
        declined.status, 200,
        "case \"the user declines\": expected the decision answered, got {} with {:?}",
        declined.status, declined.document
    );
    assert!(
        declined.document.contains("authorized nothing"),
        "case \"the user declines\": expected it to record nothing, got {:?}",
        declined.document
    );
    assert_refused(
        "a declined session",
        &router,
        &session_uri,
        json!({"userId": USER}),
    )
    .await;
    let (status, pending) = ask(&router, &token, Some(&session_uri)).await;
    assert!(
        status == 200
            && pending.get("accessToken").is_none()
            && pending["sessionStatus"] == json!("IN_PROGRESS"),
        "case \"a declined session\": expected the session still in progress and no token, got \
         {pending}"
    );

    // A request recording a decision this plane publishes no address for, and one recording a
    // decision on a session nothing stands behind.
    let allow = decision_address("the user authorizes", &page.document, "Authorize");
    let cases: Vec<(&str, String, u16)> = vec![
        (
            "a decision this plane publishes no address for",
            allow.replace("decision=allow", "decision=maybe"),
            400,
        ),
        (
            "a decision spelled in another case",
            allow.replace("decision=allow", "decision=ALLOW"),
            400,
        ),
        (
            "no decision at all",
            allow.replace("&decision=allow", ""),
            400,
        ),
        (
            "a session this plane never handed out",
            allow.replace(
                session_uri.as_str(),
                "urn:ietf:params:oauth:request_uri:0000000000000000",
            ),
            404,
        ),
    ];
    for (case, address, expected) in cases {
        let answered = fetch(&router, "POST", &address).await;
        assert_eq!(
            answered.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} with {:?}",
            answered.status, answered.document
        );
        assert_refused(case, &router, &session_uri, json!({"userId": USER})).await;
    }
}
