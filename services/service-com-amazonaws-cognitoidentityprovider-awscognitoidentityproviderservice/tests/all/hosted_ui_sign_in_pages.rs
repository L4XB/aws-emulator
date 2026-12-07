// SPDX-License-Identifier: CC0-1.0

//! The BROWSER-facing endpoints of a user pool's DOMAIN, over the wire: its authorization
//! endpoint, its managed sign-in pages, its sign-out endpoint and its error page.
//!
//! RULE under test: **a pool that holds a domain serves the browser-facing endpoints its own
//! discovery document announces, on the address this emulator is reached on** — so a browser
//! that follows what the pool published completes the authorization-code flow against the
//! emulator:
//!
//! * `GET .../oauth2/authorize` judges the app client, the callback and the scopes the request
//!   asks for and redirects the browser to the pool's own sign-in page, carrying that request;
//! * a request whose `redirect_uri` is not one the app client registered cannot be answered at
//!   that address, so it goes to the pool's error page with `error=redirect_mismatch`, while
//!   every refusal of a request whose callback IS registered goes back to that callback as the
//!   `error` of RFC 6749 §4.1.2.1 beside the request's own `state`;
//! * the sign-in page's credential redirects to the callback with a single-use `code` and the
//!   `state`, which `POST .../oauth2/token` exchanges for the pool's tokens ONCE — a second
//!   exchange, and one that does not satisfy the proof key the code was bound to, are
//!   `invalid_grant`;
//! * `GET .../logout` redirects to exactly a registered sign-out URL and ends the browser's
//!   session, after which the authorization endpoint asks for the credential again.
//!
//! The rows differ along what the rule generalises over: the address the request reached (the
//! emulator's own endpoint, and the pool's prefix-domain host, each with the domain in the path
//! and without it), the `response_type` (the code and the implicit grant), the proof key the
//! grant is bound to (none, `plain`, `S256`), whether the request states a `state` and a
//! `scope` at all, and which part of the request the app client does not permit.
//!
//! Every assertion names the case it asserts and reports the actual value.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes the modelled calls of this suite to the
/// service. The signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A local address the emulator is reached at, which is where a browser on this machine
/// reaches a pool's hosted pages.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// The password every fixture user holds.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user every fixture pool holds.
const USERNAME: &str = "alice";

/// The callback and the sign-out URL every fixture app client registers, and one of each that
/// none registers.
const CALLBACK_URL: &str = "https://app.example.com/callback";
const SECOND_CALLBACK_URL: &str = "https://app.example.com/other-callback";
const UNLISTED_CALLBACK_URL: &str = "https://attacker.example.com/callback";
const LOGOUT_URL: &str = "https://app.example.com/signed-out";
const UNLISTED_LOGOUT_URL: &str = "https://attacker.example.com/signed-out";

/// The scopes every fixture app client may authorize, and one it may not.
const PERMITTED_SCOPES: [&str; 2] = ["openid", "email"];
const UNPERMITTED_SCOPE: &str = "profile";

/// The media type a form-encoded body travels in.
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router.set_request_authentication(false);
    router
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", LOCAL_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "{operation} answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// What one request to a hosted endpoint answered.
struct Answered {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answered {
    /// The one value `name` carries, or `None` when the answer states no such header.
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .iter()
            .find(|(stated, _)| stated.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    /// The address a redirect sends the browser to.
    fn location(&self, case: &str) -> String {
        self.header("location")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Location header, got {self:?}"))
    }

    /// The answer's body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The answer's JSON document, or `Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "an endpoint answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }
}

impl std::fmt::Debug for Answered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Answered")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .field("body", &String::from_utf8_lossy(&self.body))
            .finish()
    }
}

/// Send one request to a hosted endpoint of this emulator: `method path` on `host`, with
/// `headers` and `body`.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answered {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        headers: response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().unwrap_or_default().to_string(),
                )
            })
            .collect(),
        body: response.body().to_vec(),
    }
}

/// POST a form to a hosted endpoint.
async fn post_form(
    router: &MultiServiceRouter,
    host: &str,
    path: &str,
    fields: &[(&str, &str)],
) -> Answered {
    send(
        router,
        "POST",
        host,
        path,
        &[("content-type", FORM_MEDIA_TYPE)],
        &encoded(fields),
    )
    .await
}

/// `pairs` as `application/x-www-form-urlencoded`, which is both a query and a form body.
fn encoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        serializer.append_pair(name, value);
    }
    serializer.finish()
}

/// The authority, the path and the parameters of `url`, read as a browser would.
fn parts_of(case: &str, url: &str) -> (String, String, Vec<(String, String)>) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: expected an https URL, got {url:?}"));
    let (authority, rest) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, "/"),
    };
    // The implicit grant states its parameters in the FRAGMENT and every other redirect in
    // the query, so both separators are read here.
    let (path, encoded) = match rest.find(['?', '#']) {
        Some(at) => (&rest[..at], &rest[at + 1..]),
        None => (rest, ""),
    };
    (
        authority.to_string(),
        path.to_string(),
        ::url::form_urlencoded::parse(encoded.as_bytes())
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect(),
    )
}

/// The one value `name` carries among `parameters`.
fn parameter(parameters: &[(String, String)], name: &str) -> Option<String> {
    parameters
        .iter()
        .find(|(stated, _)| stated == name)
        .map(|(_, value)| value.clone())
}

/// A pool with a prefix domain, an app client configured for the hosted authorization server,
/// and one confirmed user that can sign in at its pages.
struct Hosted {
    user_pool_id: String,
    domain: String,
    client_id: String,
}

impl Hosted {
    /// The path of `page` under the domain prefix, which is the address beside the page's own
    /// path that this emulator serves for a client handed one of them.
    fn under_domain(&self, page: &str) -> String {
        format!("/{}{page}", self.domain)
    }

    /// The prefix-domain host of this pool, which is the HOST a client that resolved the
    /// pool's hosted domain addresses: "a prefix value of myprefix for a user pool in the
    /// us-east-1 Region results in a domain of myprefix.auth.us-east-1.amazoncognito.com"
    /// (`CreateUserPoolDomain.Domain` in this service's model).
    fn domain_host(&self) -> String {
        format!("{}.auth.us-east-1.amazoncognito.com", self.domain)
    }
}

/// Create a pool with `domain` and an app client that permits `flows`, `callbacks` and the
/// standard scopes, with one `CONFIRMED` user holding [`GOOD_PASSWORD`].
async fn hosted_pool(
    router: &MultiServiceRouter,
    name: &str,
    domain: &str,
    flows: &[&str],
    callbacks: &[&str],
) -> Hosted {
    let user_pool_id = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await["UserPool"]
        ["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client_id = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "hosted-ui-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            "CallbackURLs": callbacks,
            "LogoutURLs": [LOGOUT_URL],
            "AllowedOAuthFlows": flows,
            "AllowedOAuthScopes": PERMITTED_SCOPES,
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    ok(
        router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [
                { "Name": "email", "Value": "alice@example.com" },
                { "Name": "email_verified", "Value": "true" },
            ],
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    Hosted {
        user_pool_id,
        domain: domain.to_string(),
        client_id,
    }
}

/// `BASE64URL(SHA256(ASCII(verifier)))` with no padding: the `S256` proof-key transformation
/// of RFC 7636 §4.2, computed here from the definition rather than from the service, so a
/// wrong transformation in the service cannot be the reason a row passes.
fn s256_challenge(verifier: &str) -> String {
    use ::base64::Engine as _;
    use ::sha2::Digest as _;
    ::base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(::sha2::Sha256::digest(verifier.as_bytes()))
}

/// One row of the authorization endpoint's redirect to the sign-in page: the address the
/// browser reached and the request it made there.
struct AuthorizeRow {
    case: &'static str,
    /// The `Host` the browser addressed.
    host: fn(&Hosted) -> String,
    /// The path it addressed, which carries the domain or does not.
    path: fn(&Hosted) -> String,
    response_type: Option<&'static str>,
    state: Option<&'static str>,
    scope: Option<&'static str>,
}

/// The authorization endpoint the pool's own discovery document announces is served by this
/// emulator, and it carries the request a client made to the pool's own sign-in page.
#[tokio::test]
async fn the_authorization_endpoint_carries_the_request_to_the_pools_own_sign_in_page() {
    let router = router();
    let hosted = hosted_pool(
        &router,
        "hosted-ui-authorize-pool",
        "hosted-ui-authorize",
        &["code", "implicit"],
        &[CALLBACK_URL],
    )
    .await;

    // The endpoint the pool PUBLISHES for a browser is the one this emulator answers on: the
    // document is read first, and the address it names is the address the rows request.
    let document = send(
        &router,
        "GET",
        LOCAL_HOST,
        &format!("/{}/.well-known/openid-configuration", hosted.user_pool_id),
        &[],
        "",
    )
    .await;
    assert_eq!(
        document.status, 200,
        "the discovery document must be served, got {document:?}"
    );
    let announced = document.json()["authorization_endpoint"]
        .as_str()
        .expect("the document names an authorization endpoint")
        .to_string();
    let (authority, path, _) = parts_of("the announced authorization endpoint", &announced);
    let visited = send(
        &router,
        "GET",
        &authority,
        &format!(
            "{path}?{}",
            encoded(&[
                ("client_id", hosted.client_id.as_str()),
                ("response_type", "code"),
                ("redirect_uri", CALLBACK_URL),
            ])
        ),
        &[],
        "",
    )
    .await;
    assert_eq!(
        visited.status, 302,
        "the announced authorization endpoint must be served by this emulator, got {visited:?}"
    );

    let rows = [
        AuthorizeRow {
            case: "the endpoint's own path on the address the browser reached",
            host: |_| LOCAL_HOST.to_string(),
            path: |_| "/oauth2/authorize".to_string(),
            response_type: Some("code"),
            state: Some("row-state-1"),
            scope: Some("openid email"),
        },
        AuthorizeRow {
            case: "the domain-prefixed path beside it",
            host: |_| LOCAL_HOST.to_string(),
            path: |hosted| hosted.under_domain("/oauth2/authorize"),
            response_type: Some("code"),
            state: Some("row-state-2"),
            scope: Some("openid"),
        },
        AuthorizeRow {
            case: "the pool's prefix-domain host, which is where AWS carries the domain",
            host: |hosted| hosted.domain_host(),
            path: |_| "/oauth2/authorize".to_string(),
            response_type: Some("code"),
            state: None,
            scope: None,
        },
        AuthorizeRow {
            case: "the implicit grant, which states another response type",
            host: |_| LOCAL_HOST.to_string(),
            path: |_| "/oauth2/authorize".to_string(),
            response_type: Some("token"),
            state: Some("row-state-4"),
            scope: Some("openid"),
        },
        AuthorizeRow {
            case: "the implicit grant under the domain-prefixed path, asking for no scope",
            host: |_| LOCAL_HOST.to_string(),
            path: |hosted| hosted.under_domain("/oauth2/authorize"),
            response_type: Some("token"),
            state: None,
            scope: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let host = (row.host)(&hosted);
        let path = (row.path)(&hosted);
        let mut query: Vec<(&str, &str)> = vec![("client_id", &hosted.client_id)];
        if let Some(response_type) = row.response_type {
            query.push(("response_type", response_type));
        }
        query.push(("redirect_uri", CALLBACK_URL));
        if let Some(state) = row.state {
            query.push(("state", state));
        }
        if let Some(scope) = row.scope {
            query.push(("scope", scope));
        }
        let answered = send(
            &router,
            "GET",
            &host,
            &format!("{path}?{}", encoded(&query)),
            &[],
            "",
        )
        .await;
        assert_eq!(
            answered.status, 302,
            "case {case:?}: the authorization endpoint must redirect the browser, got {answered:?}"
        );
        let location = answered.location(case);
        let (redirected_authority, redirected_path, carried) = parts_of(case, &location);
        assert_eq!(
            redirected_authority, host,
            "case {case:?}: the sign-in page must be on the address the request reached \
             ({host}), got {location:?}"
        );
        let expected_path = match path.starts_with(&format!("/{}", hosted.domain)) {
            true => hosted.under_domain("/login"),
            false => "/login".to_string(),
        };
        assert_eq!(
            redirected_path, expected_path,
            "case {case:?}: expected the sign-in page at {expected_path:?}, got {location:?}"
        );
        assert_eq!(
            parameter(&carried, "client_id").as_deref(),
            Some(hosted.client_id.as_str()),
            "case {case:?}: the sign-in page must carry the request's client_id, got {location:?}"
        );
        assert_eq!(
            parameter(&carried, "redirect_uri").as_deref(),
            Some(CALLBACK_URL),
            "case {case:?}: the sign-in page must carry the request's redirect_uri, got \
             {location:?}"
        );
        assert_eq!(
            parameter(&carried, "state").as_deref(),
            row.state,
            "case {case:?}: the sign-in page must carry the request's state, got {location:?}"
        );
        // A request that states no response type asks for no grant at all: `response_type` is
        // required (RFC 6749 §4.1.1), so every row states one and the missing-parameter case
        // is a refusal (`an_authorization_request_the_app_client_does_not_permit_…`).
        let expected_response_type = row.response_type.unwrap_or("code");
        assert_eq!(
            parameter(&carried, "response_type").as_deref(),
            Some(expected_response_type),
            "case {case:?}: expected the response type {expected_response_type:?} to be \
             carried, got {location:?}"
        );
        let permitted = PERMITTED_SCOPES.join(" ");
        let mut expected_scopes: Vec<&str> = row.scope.unwrap_or(&permitted).split(' ').collect();
        expected_scopes.sort_unstable();
        let carried_scope = parameter(&carried, "scope").unwrap_or_default();
        let mut carried_scopes: Vec<&str> = carried_scope.split(' ').collect();
        carried_scopes.sort_unstable();
        assert_eq!(
            carried_scopes, expected_scopes,
            "case {case:?}: expected the scopes {expected_scopes:?} to be carried, got \
             {location:?}"
        );

        // The page that address names is served, and it is a form the credential is submitted
        // back to the same address with.
        let page = send(&router, "GET", &host, &format!("{redirected_path}?{}", encoded(&carried.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect::<Vec<_>>())), &[], "").await;
        assert_eq!(
            page.status, 200,
            "case {case:?}: the sign-in page must be served, got {page:?}"
        );
        let body = page.text();
        for expected in ["<form", "name=\"username\"", "name=\"password\""] {
            assert!(
                body.contains(expected),
                "case {case:?}: the sign-in page must carry {expected:?}, got {body:?}"
            );
        }
    }
}

/// One row of a request the pool's authorization endpoint does not serve as asked.
struct RefusalRow {
    case: &'static str,
    /// The parameters the request states, with the app client's own id substituted for
    /// `"<client>"`.
    query: &'static [(&'static str, &'static str)],
    /// Whether the request is made on the DOMAIN-prefixed path rather than the endpoint's
    /// own, which is where a request naming an app client this emulator does not hold still
    /// resolves the authorization server it addressed.
    under_domain: bool,
    /// The path the browser is redirected to: the pool's error page, or the app client's
    /// registered callback.
    redirected_to: &'static str,
    error: &'static str,
    /// Whether the refusal carries the request's `state` back, which only a refusal returned
    /// to the registered callback does.
    carries_state: bool,
}

/// A request the app client does not permit is refused where OAuth 2.0 says it is refused: at
/// the pool's error page while the callback is not one the client registered, and at that
/// callback once it is.
#[tokio::test]
async fn an_authorization_request_the_app_client_does_not_permit_is_refused_where_oauth2_says() {
    let router = router();
    let hosted = hosted_pool(
        &router,
        "hosted-ui-refusal-pool",
        "hosted-ui-refusal",
        &["code"],
        &[CALLBACK_URL, SECOND_CALLBACK_URL],
    )
    .await;

    let rows = [
        RefusalRow {
            case: "a redirect_uri the app client did not register",
            query: &[
                ("client_id", "<client>"),
                ("response_type", "code"),
                ("redirect_uri", UNLISTED_CALLBACK_URL),
                ("state", "refused-state"),
            ],
            redirected_to: "/error",
            error: "redirect_mismatch",
            under_domain: false,
            carries_state: false,
        },
        RefusalRow {
            case: "an app client this pool does not hold",
            query: &[
                ("client_id", "4ljvyfrmptfp0h3m8e4ec3kkbb"),
                ("response_type", "code"),
                ("redirect_uri", CALLBACK_URL),
            ],
            // On the DOMAIN's own path, because that is what still names WHICH authorization
            // server the request addressed: a request to the endpoint's own path naming an app
            // client no pool holds names no pool either, and this endpoint does not answer it.
            under_domain: true,
            redirected_to: "/error",
            error: "invalid_request",
            carries_state: false,
        },
        RefusalRow {
            case: "no redirect_uri at all, where the client registered several and defaults \
                   to none",
            query: &[("client_id", "<client>"), ("response_type", "code")],
            under_domain: false,
            redirected_to: "/error",
            error: "redirect_mismatch",
            carries_state: false,
        },
        RefusalRow {
            case: "a response type this authorization server does not serve",
            query: &[
                ("client_id", "<client>"),
                ("response_type", "code id_token"),
                ("redirect_uri", CALLBACK_URL),
                ("state", "refused-state"),
            ],
            redirected_to: CALLBACK_URL,
            error: "unsupported_response_type",
            under_domain: false,
            carries_state: true,
        },
        RefusalRow {
            case: "no response type at all, which is a required parameter",
            query: &[
                ("client_id", "<client>"),
                ("redirect_uri", CALLBACK_URL),
                ("state", "refused-state"),
            ],
            redirected_to: CALLBACK_URL,
            error: "invalid_request",
            under_domain: false,
            carries_state: true,
        },
        RefusalRow {
            case: "the implicit grant, which this app client does not permit",
            query: &[
                ("client_id", "<client>"),
                ("response_type", "token"),
                ("redirect_uri", CALLBACK_URL),
                ("state", "refused-state"),
            ],
            redirected_to: CALLBACK_URL,
            error: "unauthorized_client",
            under_domain: false,
            carries_state: true,
        },
        RefusalRow {
            case: "a scope the app client may not authorize",
            query: &[
                ("client_id", "<client>"),
                ("response_type", "code"),
                ("redirect_uri", CALLBACK_URL),
                ("scope", UNPERMITTED_SCOPE),
                ("state", "refused-state"),
            ],
            redirected_to: CALLBACK_URL,
            error: "invalid_scope",
            under_domain: false,
            carries_state: true,
        },
        RefusalRow {
            case: "a proof-key method this authorization server does not transform under",
            query: &[
                ("client_id", "<client>"),
                ("response_type", "code"),
                ("redirect_uri", CALLBACK_URL),
                ("code_challenge", "a-challenge"),
                ("code_challenge_method", "S512"),
                ("state", "refused-state"),
            ],
            redirected_to: CALLBACK_URL,
            error: "invalid_request",
            under_domain: false,
            carries_state: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let query: Vec<(&str, &str)> = row
            .query
            .iter()
            .map(|(name, value)| {
                (
                    *name,
                    match *value {
                        "<client>" => hosted.client_id.as_str(),
                        stated => stated,
                    },
                )
            })
            .collect();
        let authorize_path = match row.under_domain {
            true => hosted.under_domain("/oauth2/authorize"),
            false => "/oauth2/authorize".to_string(),
        };
        let answered = send(
            &router,
            "GET",
            LOCAL_HOST,
            &format!("{authorize_path}?{}", encoded(&query)),
            &[],
            "",
        )
        .await;
        assert_eq!(
            answered.status, 302,
            "case {case:?}: a refused authorization request must redirect the browser, got \
             {answered:?}"
        );
        let location = answered.location(case);
        let (authority, path, carried) = parts_of(case, &location);
        let expected = match row.redirected_to {
            "/error" => (
                LOCAL_HOST.to_string(),
                match row.under_domain {
                    true => hosted.under_domain("/error"),
                    false => "/error".to_string(),
                },
            ),
            callback => {
                let (authority, path, _) = parts_of(case, callback);
                (authority, path)
            }
        };
        assert_eq!(
            (authority.clone(), path.clone()),
            expected,
            "case {case:?}: expected the refusal at {expected:?}, got {location:?}"
        );
        assert_eq!(
            parameter(&carried, "error").as_deref(),
            Some(row.error),
            "case {case:?}: expected the error {:?}, got {location:?}",
            row.error
        );
        let state = parameter(&carried, "state");
        assert_eq!(
            state.is_some(),
            row.carries_state,
            "case {case:?}: expected the state to be carried back: {}, got {location:?}",
            row.carries_state
        );
        // Nothing of the refused request reached the pool's error page but the error and the
        // app client it named: a callback nobody registered is never echoed into a redirect.
        if row.redirected_to == "/error" {
            assert!(
                !location.contains("attacker.example.com"),
                "case {case:?}: an unregistered callback must not be redirected to, got \
                 {location:?}"
            );
        }
    }
}

/// One row of the sign-in that hands out a code: the proof key the grant is bound to and the
/// verifier the exchange presents.
struct CodeRow {
    case: &'static str,
    /// The `code_challenge` and `code_challenge_method` the authorization request states.
    challenge: Option<(String, &'static str)>,
    /// The `code_verifier` the exchange presents.
    verifier: Option<&'static str>,
    /// Whether the exchange states the `redirect_uri` the authorization request stated, which
    /// RFC 6749 §4.1.3 requires of it.
    states_redirect_uri: bool,
    /// Whether the exchange is the one the code authorizes.
    exchanged: bool,
}

/// The sign-in page's credential redirects to the app client's callback with a single-use
/// code, and the token endpoint exchanges exactly that code once.
#[tokio::test]
async fn a_hosted_sign_in_hands_out_a_single_use_code_the_token_endpoint_exchanges() {
    let router = router();
    let hosted = hosted_pool(
        &router,
        "hosted-ui-code-pool",
        "hosted-ui-code",
        &["code"],
        &[CALLBACK_URL],
    )
    .await;
    // The verifier is the one RFC 7636 §4.1 describes: a high-entropy string the client keeps.
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";

    let rows = [
        CodeRow {
            case: "a grant bound to no proof key",
            challenge: None,
            verifier: None,
            states_redirect_uri: true,
            exchanged: true,
        },
        CodeRow {
            case: "a grant bound to a plain proof key",
            challenge: Some((verifier.to_string(), "plain")),
            verifier: Some(verifier),
            states_redirect_uri: true,
            exchanged: true,
        },
        CodeRow {
            case: "a grant bound to an S256 proof key",
            challenge: Some((s256_challenge(verifier), "S256")),
            verifier: Some(verifier),
            states_redirect_uri: true,
            exchanged: true,
        },
        CodeRow {
            case: "an S256 grant whose exchange presents no verifier",
            challenge: Some((s256_challenge(verifier), "S256")),
            verifier: None,
            states_redirect_uri: true,
            exchanged: false,
        },
        CodeRow {
            case: "an S256 grant whose exchange presents another verifier",
            challenge: Some((s256_challenge(verifier), "S256")),
            verifier: Some("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"),
            states_redirect_uri: true,
            exchanged: false,
        },
        CodeRow {
            case: "an exchange that omits the redirect_uri the authorization request stated",
            challenge: None,
            verifier: None,
            states_redirect_uri: false,
            exchanged: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let state = format!("code-state-{index}");
        let mut query: Vec<(&str, &str)> = vec![
            ("client_id", &hosted.client_id),
            ("response_type", "code"),
            ("redirect_uri", CALLBACK_URL),
            ("scope", "openid email"),
            ("state", &state),
        ];
        if let Some((challenge, method)) = &row.challenge {
            query.push(("code_challenge", challenge));
            query.push(("code_challenge_method", method));
        }
        // The credential is submitted to the sign-in page the authorization endpoint sent the
        // browser to, carrying the request it was sent with.
        let submitted = post_form(
            &router,
            LOCAL_HOST,
            &format!("{}?{}", hosted.under_domain("/login"), encoded(&query)),
            &[
                ("username", USERNAME),
                ("password", GOOD_PASSWORD),
                ("signInSubmitButton", "Sign in"),
            ],
        )
        .await;
        assert_eq!(
            submitted.status, 302,
            "case {case:?}: a completed sign-in must redirect to the callback, got {submitted:?}"
        );
        let location = submitted.location(case);
        let (authority, path, carried) = parts_of(case, &location);
        let (expected_authority, expected_path, _) = parts_of(case, CALLBACK_URL);
        assert_eq!(
            (authority, path),
            (expected_authority, expected_path),
            "case {case:?}: expected the redirect to the registered callback, got {location:?}"
        );
        assert_eq!(
            parameter(&carried, "state").as_deref(),
            Some(state.as_str()),
            "case {case:?}: the callback must carry the request's state, got {location:?}"
        );
        let code = parameter(&carried, "code")
            .unwrap_or_else(|| panic!("case {case:?}: expected a code, got {location:?}"));
        assert!(
            !code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric()),
            "case {case:?}: expected an opaque code, got {code:?}"
        );

        // The exchange at the token endpoint, which is what the code is for.
        let mut fields: Vec<(&str, &str)> = vec![
            ("grant_type", "authorization_code"),
            ("client_id", &hosted.client_id),
            ("code", &code),
        ];
        if row.states_redirect_uri {
            fields.push(("redirect_uri", CALLBACK_URL));
        }
        if let Some(verifier) = row.verifier {
            fields.push(("code_verifier", verifier));
        }
        let exchanged = post_form(
            &router,
            LOCAL_HOST,
            &hosted.under_domain("/oauth2/token"),
            &fields,
        )
        .await;
        if !row.exchanged {
            assert_eq!(
                exchanged.status, 400,
                "case {case:?}: an exchange the code does not authorize must be refused, got \
                 {exchanged:?}"
            );
            assert_eq!(
                exchanged.json()["error"].as_str(),
                Some("invalid_grant"),
                "case {case:?}: expected invalid_grant, got {exchanged:?}"
            );
            continue;
        }
        assert_eq!(
            exchanged.status, 200,
            "case {case:?}: the code must be exchanged for tokens, got {exchanged:?}"
        );
        let tokens = exchanged.json();
        for member in ["access_token", "id_token", "refresh_token"] {
            assert!(
                tokens[member].as_str().is_some_and(|token| !token.is_empty()),
                "case {case:?}: expected the exchange to answer a {member}, got {tokens}"
            );
        }
        assert_eq!(
            tokens["token_type"].as_str(),
            Some("Bearer"),
            "case {case:?}: expected a Bearer token type, got {tokens}"
        );
        // The tokens are the pool's own: the access token reads the signed-in user's claims at
        // the pool's user-info endpoint, which is what the grant was for.
        let access_token = tokens["access_token"].as_str().expect("an access token");
        let claims = send(
            &router,
            "GET",
            LOCAL_HOST,
            &hosted.under_domain("/oauth2/userInfo"),
            &[("authorization", &format!("Bearer {access_token}"))],
            "",
        )
        .await;
        assert_eq!(
            claims.status, 200,
            "case {case:?}: the exchanged access token must read the user's claims, got \
             {claims:?}"
        );
        assert_eq!(
            claims.json()["username"].as_str(),
            Some(USERNAME),
            "case {case:?}: expected the claims of {USERNAME:?}, got {:?}",
            claims.json()
        );

        // A code is redeemable ONCE: the same exchange again authorizes nothing.
        let replayed = post_form(
            &router,
            LOCAL_HOST,
            &hosted.under_domain("/oauth2/token"),
            &fields,
        )
        .await;
        assert_eq!(
            replayed.status, 400,
            "case {case:?}: a replayed code must be refused, got {replayed:?}"
        );
        assert_eq!(
            replayed.json()["error"].as_str(),
            Some("invalid_grant"),
            "case {case:?}: expected invalid_grant for a replayed code, got {replayed:?}"
        );
    }
}

/// The sign-out endpoint redirects to exactly a registered sign-out URL and ends the browser's
/// session, and a sign-out URL the app client did not register is not redirected to at all.
#[tokio::test]
async fn the_sign_out_endpoint_returns_to_a_registered_url_and_ends_the_session() {
    let router = router();
    let hosted = hosted_pool(
        &router,
        "hosted-ui-logout-pool",
        "hosted-ui-logout",
        &["code"],
        &[CALLBACK_URL],
    )
    .await;
    let authorize_query = encoded(&[
        ("client_id", hosted.client_id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", CALLBACK_URL),
        ("state", "logout-state"),
    ]);

    // A sign-in at the pool's pages establishes the browser's session.
    let submitted = post_form(
        &router,
        LOCAL_HOST,
        &format!("/login?{authorize_query}"),
        &[("username", USERNAME), ("password", GOOD_PASSWORD)],
    )
    .await;
    assert_eq!(
        submitted.status, 302,
        "a completed sign-in must redirect to the callback, got {submitted:?}"
    );
    let cookie = submitted
        .header("set-cookie")
        .unwrap_or_else(|| panic!("a completed sign-in must establish a session, got {submitted:?}"));
    let session = cookie
        .split(';')
        .next()
        .expect("a cookie carries its value first")
        .to_string();
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("Secure") && cookie.contains("SameSite"),
        "the session cookie must be a credential cookie, got {cookie:?}"
    );

    // While that session lasts, the authorization endpoint issues the grant without asking for
    // the credential again.
    let signed_in = send(
        &router,
        "GET",
        LOCAL_HOST,
        &format!("/oauth2/authorize?{authorize_query}"),
        &[("cookie", &session)],
        "",
    )
    .await;
    let location = signed_in.location("a session that is still live");
    assert!(
        location.starts_with(CALLBACK_URL),
        "a live session must be issued the grant at the callback, got {location:?}"
    );

    // A sign-out URL the app client did not register is not redirected to: the browser goes to
    // the pool's error page, and the session is left alone.
    let refused = send(
        &router,
        "GET",
        LOCAL_HOST,
        &format!(
            "/logout?{}",
            encoded(&[
                ("client_id", hosted.client_id.as_str()),
                ("logout_uri", UNLISTED_LOGOUT_URL),
            ])
        ),
        &[("cookie", &session)],
        "",
    )
    .await;
    let location = refused.location("an unregistered sign-out URL");
    let (_, path, carried) = parts_of("an unregistered sign-out URL", &location);
    assert_eq!(
        path, "/error",
        "an unregistered sign-out URL must send the browser to the pool's error page, got \
         {location:?}"
    );
    assert_eq!(
        parameter(&carried, "error").as_deref(),
        Some("redirect_mismatch"),
        "expected redirect_mismatch, got {location:?}"
    );
    let still_signed_in = send(
        &router,
        "GET",
        LOCAL_HOST,
        &format!("/oauth2/authorize?{authorize_query}"),
        &[("cookie", &session)],
        "",
    )
    .await;
    let location = still_signed_in.location("a session a refused sign-out did not end");
    assert!(
        location.starts_with(CALLBACK_URL),
        "a refused sign-out must leave the session in force, got {location:?}"
    );

    // The registered sign-out URL is redirected to EXACTLY, and the session is ended.
    let signed_out = send(
        &router,
        "GET",
        LOCAL_HOST,
        &format!(
            "/logout?{}",
            encoded(&[
                ("client_id", hosted.client_id.as_str()),
                ("logout_uri", LOGOUT_URL),
            ])
        ),
        &[("cookie", &session)],
        "",
    )
    .await;
    assert_eq!(
        signed_out.status, 302,
        "the sign-out endpoint must redirect the browser, got {signed_out:?}"
    );
    assert_eq!(
        signed_out.location("a registered sign-out URL"),
        LOGOUT_URL,
        "the sign-out must redirect to exactly the registered URL"
    );
    assert!(
        signed_out
            .header("set-cookie")
            .is_some_and(|cookie| cookie.contains("Max-Age=0")),
        "the sign-out must clear the browser's session cookie, got {signed_out:?}"
    );

    // The session is gone, so the authorization endpoint asks for the credential again.
    let after = send(
        &router,
        "GET",
        LOCAL_HOST,
        &format!("/oauth2/authorize?{authorize_query}"),
        &[("cookie", &session)],
        "",
    )
    .await;
    let location = after.location("a session the sign-out ended");
    let (_, path, _) = parts_of("a session the sign-out ended", &location);
    assert_eq!(
        path, "/login",
        "a sign-out must end the session, so the next authorization asks for the credential \
         again, got {location:?}"
    );
}

/// The implicit grant hands the browser the tokens themselves, in the fragment, and no refresh
/// token.
#[tokio::test]
async fn the_implicit_grant_hands_the_browser_its_tokens_in_the_fragment() {
    let router = router();
    let hosted = hosted_pool(
        &router,
        "hosted-ui-implicit-pool",
        "hosted-ui-implicit",
        &["implicit"],
        &[CALLBACK_URL],
    )
    .await;
    let submitted = post_form(
        &router,
        LOCAL_HOST,
        &format!(
            "/login?{}",
            encoded(&[
                ("client_id", hosted.client_id.as_str()),
                ("response_type", "token"),
                ("redirect_uri", CALLBACK_URL),
                ("scope", "openid"),
                ("state", "implicit-state"),
            ])
        ),
        &[("username", USERNAME), ("password", GOOD_PASSWORD)],
    )
    .await;
    assert_eq!(
        submitted.status, 302,
        "a completed sign-in must redirect to the callback, got {submitted:?}"
    );
    let location = submitted.location("the implicit grant");
    assert!(
        location.starts_with(&format!("{CALLBACK_URL}#")),
        "the implicit grant must carry its parameters in the fragment, got {location:?}"
    );
    let (_, _, carried) = parts_of("the implicit grant", &location);
    for member in ["access_token", "id_token"] {
        assert!(
            parameter(&carried, member).is_some_and(|token| !token.is_empty()),
            "the implicit grant must carry a {member}, got {location:?}"
        );
    }
    assert_eq!(
        parameter(&carried, "token_type").as_deref(),
        Some("Bearer"),
        "the implicit grant must state the token type, got {location:?}"
    );
    assert_eq!(
        parameter(&carried, "state").as_deref(),
        Some("implicit-state"),
        "the implicit grant must carry the request's state, got {location:?}"
    );
    assert!(
        parameter(&carried, "expires_in").is_some_and(|value| value.parse::<u64>().is_ok()),
        "the implicit grant must state how long its access token lasts, got {location:?}"
    );
    assert_eq!(
        parameter(&carried, "refresh_token"),
        None,
        "the implicit grant must issue no refresh token, got {location:?}"
    );
}

/// A credential the pool does not hold completes no sign-in: the page is served again, saying
/// nothing about whether the name exists, and no grant is handed out.
#[tokio::test]
async fn a_credential_the_pool_does_not_hold_completes_no_sign_in() {
    let router = router();
    let hosted = hosted_pool(
        &router,
        "hosted-ui-credential-pool",
        "hosted-ui-credential",
        &["code"],
        &[CALLBACK_URL],
    )
    .await;
    let query = encoded(&[
        ("client_id", hosted.client_id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", CALLBACK_URL),
    ]);

    let rows: [(&str, &str, &str); 3] = [
        ("a password that is not the user's", USERNAME, "Wr0ngPassw0rd!"),
        ("a name no user of the pool holds", "nobody", GOOD_PASSWORD),
        ("an empty password", USERNAME, ""),
    ];
    for (case, username, password) in rows {
        let answered = post_form(
            &router,
            LOCAL_HOST,
            &format!("/login?{query}"),
            &[("username", username), ("password", password)],
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: a refused sign-in must serve the page again, got {answered:?}"
        );
        assert_eq!(
            answered.header("location"),
            None,
            "case {case:?}: a refused sign-in must hand out no grant, got {answered:?}"
        );
        assert_eq!(
            answered.header("set-cookie"),
            None,
            "case {case:?}: a refused sign-in must establish no session, got {answered:?}"
        );
        let body = answered.text();
        assert!(
            body.contains("Incorrect username or password."),
            "case {case:?}: expected the page to say the credential was not accepted, got \
             {body:?}"
        );
        assert!(
            !body.contains(username) || username == USERNAME,
            "case {case:?}: the page must not echo a name back, got {body:?}"
        );
    }
}

/// A hosted-UI path that resolves no pool of this emulator is NOT this endpoint's request: it
/// is left to whatever else serves that address rather than answered with some pool's page.
#[tokio::test]
async fn a_hosted_path_that_resolves_no_pool_of_this_emulator_is_not_answered_here() {
    let router = router();
    // One pool with a domain exists, so what decides each row is the request itself rather
    // than the emulator holding no hosted pool at all.
    let hosted = hosted_pool(
        &router,
        "hosted-ui-unclaimed-pool",
        "hosted-ui-unclaimed",
        &["code"],
        &[CALLBACK_URL],
    )
    .await;

    let unknown_client = "4ljvyfrmptfp0h3m8e4ec3kkbb";
    let rows: [(&str, &str, &str); 4] = [
        ("a sign-in page naming no app client", "GET", "/login"),
        (
            "a sign-in page naming an app client no pool holds",
            "GET",
            &format!("/login?client_id={unknown_client}"),
        ),
        ("an error page naming no app client", "GET", "/error?error=x"),
        (
            "an authorization endpoint naming an app client no pool holds",
            "GET",
            &format!("/oauth2/authorize?client_id={unknown_client}"),
        ),
    ];
    for (case, method, path) in rows {
        let answered = send(&router, method, LOCAL_HOST, path, &[], "").await;
        assert_eq!(
            answered.header("location"),
            None,
            "case {case:?}: a request naming no pool of this emulator must not be redirected \
             by this endpoint, got {answered:?}"
        );
        let body = answered.text();
        for page in ["<form", "Sign-in error"] {
            assert!(
                !body.contains(page),
                "case {case:?}: a request naming no pool of this emulator must not be \
                 answered with a pool's page, got {body:?}"
            );
        }
    }

    // The same addresses OF THAT POOL are answered, so the rows above are refused for naming
    // no pool rather than because these paths are unserved.
    let claimed = send(
        &router,
        "GET",
        LOCAL_HOST,
        &format!(
            "{}?{}",
            hosted.under_domain("/login"),
            encoded(&[
                ("client_id", hosted.client_id.as_str()),
                ("response_type", "code"),
                ("redirect_uri", CALLBACK_URL),
            ])
        ),
        &[],
        "",
    )
    .await;
    assert_eq!(
        claimed.status, 200,
        "the same page of a pool this emulator holds must be served, got {claimed:?}"
    );
    assert!(
        claimed.text().contains("<form"),
        "the pool's own sign-in page must carry the form, got {:?}",
        claimed.text()
    );
}
