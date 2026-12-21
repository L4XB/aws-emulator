// SPDX-License-Identifier: CC0-1.0

//! An app's identity provider configuration, end to end over each service's own wire
//! protocol.
//!
//! Amplify Gen 3 and Amazon Cognito user pools are mounted on ONE engine — the shape
//! `core/router/src/lib.rs` mounts them in — so an issuer a `PutIdentityProviderConfig`
//! request names is an issuer a provider of this emulator really publishes under, and the
//! discovery document this suite fetches at that issuer's well-known path is the same
//! document the write reads.
//!
//! The rules under test:
//!
//! 1. an OpenID Connect endpoint the request STATES is the one stored, and one it leaves
//!    out is the one the configured issuer announces in its OpenID Connect discovery
//!    document — so a client handed `AuthorizationEndpoint` or `TokenEndpoint` by a read
//!    is handed the endpoint that issuer itself serves;
//! 2. a request that leaves an endpoint out and names an issuer publishing no such
//!    document to this emulator cannot be completed: it is refused with the operation's
//!    modelled `ValidationException` and leaves the configuration in force untouched;
//! 3. `TokenType`, `GrantType` and `RefreshTokenStrategy` a request does not state resolve
//!    to this service's own defaults, and ones it does state are stored as stated;
//! 4. a written configuration is reported `UPDATING` until the span applying it takes has
//!    passed and `ACTIVE` from then on, and a retry carrying the same `ClientToken` is the
//!    same request rather than a second one;
//! 5. the configuration round-trips through `GetIdentityProviderConfig` — never reporting
//!    the client secret — and a delete removes it, after which a read reports that the app
//!    has none.
//!
//! The rows differ along what the rules generalise over: which endpoints the request
//! states, what the issuer is (a pool this emulator serves, a pool it no longer serves, an
//! id no pool ever had, an issuer outside the emulator entirely), and which of the three
//! enum settings the request states.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The Region every call below is signed for, and so the Region of the pools it mints.
const REGION: &str = "us-west-2";

/// `IdentityProviderStatus`'s two values a written configuration passes through, from
/// `state::IDENTITY_PROVIDER_STATUS_UPDATING` / `..._ACTIVE`. Written out here rather than
/// read from the crate so a change of what a write reports is caught rather than followed.
const STATUS_UPDATING: &str = "UPDATING";
const STATUS_ACTIVE: &str = "ACTIVE";

/// The settings an `Oidc` configuration takes when the request states none, from
/// `state::DEFAULT_ACCESS_CONTROL_TOKEN_TYPE` and its siblings — written out here for the
/// same reason.
const DEFAULT_SETTINGS: Settings = ("ID", "CODE_WITH_PKCE", "NO_SCOPE");

/// `TokenType`, `GrantType` and `RefreshTokenStrategy`, in that order: the three settings
/// an `Oidc` configuration resolves either from the request or from this service's own
/// defaults.
type Settings = (&'static str, &'static str, &'static str);

/// How long a case may wait for the transition the clock owes a written configuration.
/// Generous against the span itself so a loaded or slow host does not fail a case that is
/// only waiting for a condition to hold.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks at a condition.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Amplify Gen 3 and Amazon Cognito user pools over ONE engine, addressed through the
/// production router.
struct Emulator {
    router: MultiServiceRouter,
}

/// What a dispatched request answered.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The error shape name, from `x-amzn-errortype`; empty on success.
    error_code: String,
    body: Value,
}

impl Reply {
    /// The response body, asserting the call succeeded.
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} {:?} {:?}",
            self.status, self.error_code, self.body
        );
        &self.body
    }

    /// Assert the call was refused with `status` and `code`, and that it said something.
    fn refused(&self, case: &str, status: u16, code: &str) {
        assert_eq!(
            (self.status, self.error_code.as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got {} {:?} {:?}",
            self.status,
            self.error_code,
            self.body
        );
        assert!(
            !self.message().is_empty(),
            "case {case:?}: expected a refusal message, got {:?}",
            self.body
        );
    }

    /// The refusal's `message` member.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These requests carry an unverifiable placeholder signature: this suite tests the
        // operations, not SigV4.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_amplifygen3_omega::EmulatedService::new(std::sync::Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(
                std::sync::Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One Amplify Gen 3 call: restJson1, addressed by path.
    async fn amplify(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let mut request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("amplifygen3.{REGION}.amazonaws.com"))
            .header("authorization", authorization("amplifygen3"));
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        self.dispatch(request.body(payload).expect("the request builds"))
            .await
    }

    /// One Amazon Cognito user-pool call: awsJson1_1, addressed by `x-amz-target`.
    async fn cognito(&self, operation: &str, body: &Value) -> Reply {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://cognito-idp.{REGION}.amazonaws.com/"))
            .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header(
                "x-amz-target",
                format!("AWSCognitoIdentityProviderService.{operation}"),
            )
            .header("authorization", authorization("cognito-idp"))
            .body(Bytes::from(body.to_string()))
            .expect("the request builds");
        self.dispatch(request).await
    }

    /// One document a provider of this emulator publishes, fetched from the address its own
    /// issuer names: an anonymous GET of that path, which is how a relying party reads a
    /// discovery document.
    async fn fetch(&self, path: &str) -> Reply {
        let request = ::http::Request::builder()
            .method("GET")
            .uri(path)
            .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
            .body(Bytes::new())
            .expect("the request builds");
        self.dispatch(request).await
    }

    async fn dispatch(&self, request: ::http::Request<Bytes>) -> Reply {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw)
                .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&raw)}))
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateApp`, which creates the app's two default environments with it.
    async fn create_app(&self, app_name: &str) -> &Self {
        let role = json!({"ExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/amplify")});
        let body = json!({
            "AppName": app_name,
            "DefaultEnvironmentsConfiguration": [
                {"EnvironmentType": "PRODUCTION", "EnvironmentPermissionsConfig": role},
                {"EnvironmentType": "PREVIEW", "EnvironmentPermissionsConfig": role},
            ],
        });
        self.amplify("POST", "/apps", Some(&body))
            .await
            .ok(&format!("CreateApp {app_name}"));
        self
    }

    /// `CreateUserPool` plus `CreateUserPoolDomain`: a pool that hosts an authorization
    /// server, which is the provider an app signs its users in with. Answers the pool's id.
    async fn create_pool(&self, domain: &str) -> String {
        let created = self.cognito("CreateUserPool", &json!({"PoolName": domain})).await;
        let user_pool_id = created.ok(&format!("CreateUserPool {domain}"))["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateUserPool {domain} must answer a pool id"))
            .to_string();
        self.cognito(
            "CreateUserPoolDomain",
            &json!({"Domain": domain, "UserPoolId": user_pool_id}),
        )
        .await
        .ok(&format!("CreateUserPoolDomain {domain}"));
        user_pool_id
    }

    /// `PutIdentityProviderConfig` with `config` as the `Oidc` arm of the union.
    async fn put_oidc(&self, app_name: &str, provider_name: &str, config: Value) -> Reply {
        self.put(
            app_name,
            &json!({
                "IdentityProviderName": provider_name,
                "IdentityProviderConfig": {"Oidc": config},
            }),
        )
        .await
    }

    /// `PutIdentityProviderConfig` with the whole request body.
    async fn put(&self, app_name: &str, body: &Value) -> Reply {
        self.amplify(
            "PUT",
            &format!("/apps/{app_name}/identity-provider-config"),
            Some(body),
        )
        .await
    }

    /// `GetIdentityProviderConfig`.
    async fn get(&self, app_name: &str) -> Reply {
        self.amplify(
            "GET",
            &format!("/apps/{app_name}/identity-provider-config"),
            None,
        )
        .await
    }

    /// `DeleteIdentityProviderConfig`.
    async fn delete(&self, app_name: &str) -> Reply {
        self.amplify(
            "DELETE",
            &format!("/apps/{app_name}/identity-provider-config"),
            None,
        )
        .await
    }

    /// The OpenID Connect discovery document the pool `user_pool_id` publishes, fetched at
    /// the well-known path under its issuer — the document a relying party configured with
    /// that issuer reads the provider's endpoints from.
    async fn discovery_document(&self, user_pool_id: &str) -> Value {
        let reply = self
            .fetch(&format!(
                "/{user_pool_id}/.well-known/openid-configuration"
            ))
            .await;
        reply
            .ok(&format!("the discovery document of {user_pool_id}"))
            .clone()
    }

    /// The configuration the app reports, polled until it is `ACTIVE`: the transition the
    /// clock owes a written configuration, waited for by LOOKING AGAIN rather than by
    /// sleeping out the span.
    async fn active_config(&self, case: &str, app_name: &str) -> Value {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let reply = self.get(app_name).await;
            let body = reply.ok(case).clone();
            if body["Status"].as_str() == Some(STATUS_ACTIVE) {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the configuration never reached {STATUS_ACTIVE}, last read \
                 {body:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A credential-scope header for `signing_name`: these cases exercise handlers rather than
/// SigV4, but the scope is where a handler reads its Region from.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20240101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// The issuer an Amazon Cognito user pool of this Region publishes:
/// `https://cognito-idp.<region>.amazonaws.com/<UserPoolId>`.
fn pool_issuer(user_pool_id: &str) -> String {
    format!("https://cognito-idp.{REGION}.amazonaws.com/{user_pool_id}")
}

/// The `Oidc` member of a reported configuration, asserting the read answered one.
fn reported_oidc<'r>(case: &str, read: &'r Value) -> &'r Value {
    let oidc = &read["IdentityProviderConfig"]["Oidc"];
    assert!(
        oidc.is_object(),
        "case {case:?}: expected an Oidc configuration, got {read:?}"
    );
    oidc
}

/// The string `member` of `document`, or the empty string when it names none.
fn member(document: &Value, member: &str) -> String {
    document[member].as_str().unwrap_or_default().to_string()
}

/// RULE 1: an endpoint the request states is stored as stated, and one it leaves out is
/// taken from the OpenID Connect discovery document the configured issuer publishes.
#[tokio::test]
async fn unstated_oidc_endpoints_come_from_the_issuers_discovery_document() {
    let emulator = Emulator::new();
    let user_pool_id = emulator.create_pool("idp-discovery-pool").await;
    let issuer = pool_issuer(&user_pool_id);
    let announced = emulator.discovery_document(&user_pool_id).await;
    let announced_authorization = member(&announced, "authorization_endpoint");
    let announced_token = member(&announced, "token_endpoint");
    assert!(
        !announced_authorization.is_empty() && !announced_token.is_empty(),
        "the pool's discovery document must announce both endpoints, got {announced:?}"
    );

    /// An endpoint a request may state, and the endpoint the stored configuration then
    /// carries.
    struct Row {
        case: &'static str,
        app_name: &'static str,
        stated_authorization: Option<&'static str>,
        stated_token: Option<&'static str>,
        /// The issuer the request names, which an endpoint it leaves out comes from.
        issuer: String,
    }

    // A locator of a provider OUTSIDE this emulator: nothing is published under it here, so
    // a row naming it has to state both endpoints itself.
    let foreign_issuer = "https://login.example.test/oidc";
    let rows = [
        Row {
            case: "neither endpoint stated",
            app_name: "idp-discovers-both",
            stated_authorization: None,
            stated_token: None,
            issuer: issuer.clone(),
        },
        Row {
            case: "only the authorization endpoint stated",
            app_name: "idp-discovers-token",
            stated_authorization: Some("https://stated.example.test/authorize"),
            stated_token: None,
            issuer: issuer.clone(),
        },
        Row {
            case: "only the token endpoint stated",
            app_name: "idp-discovers-authorize",
            stated_authorization: None,
            stated_token: Some("https://stated.example.test/token"),
            issuer: issuer.clone(),
        },
        Row {
            case: "both endpoints stated, an issuer this emulator publishes nothing under",
            app_name: "idp-states-both",
            stated_authorization: Some("https://stated.example.test/authorize"),
            stated_token: Some("https://stated.example.test/token"),
            issuer: foreign_issuer.to_string(),
        },
    ];

    for row in &rows {
        let Row {
            case,
            app_name,
            stated_authorization,
            stated_token,
            issuer,
        } = row;
        emulator.create_app(app_name).await;
        let mut config = json!({
            "IssuerUrl": issuer,
            "ClientId": "client-for-discovery",
            "ClientSecret": "secret-for-discovery",
        });
        if let Some(endpoint) = stated_authorization {
            config["AuthorizationEndpoint"] = json!(endpoint);
        }
        if let Some(endpoint) = stated_token {
            config["TokenEndpoint"] = json!(endpoint);
        }
        emulator
            .put_oidc(app_name, "PoolSignIn", config)
            .await
            .ok(case);

        let read = emulator.active_config(case, app_name).await;
        let oidc = reported_oidc(case, &read);
        let expected_authorization =
            stated_authorization.map_or(announced_authorization.clone(), ToString::to_string);
        let expected_token = stated_token.map_or(announced_token.clone(), ToString::to_string);
        assert_eq!(
            member(oidc, "AuthorizationEndpoint"),
            expected_authorization,
            "case {case:?}: expected AuthorizationEndpoint {expected_authorization:?}, got \
             {oidc:?}"
        );
        assert_eq!(
            member(oidc, "TokenEndpoint"),
            expected_token,
            "case {case:?}: expected TokenEndpoint {expected_token:?}, got {oidc:?}"
        );
        // The issuer, the client and the name are the request's own either way.
        assert_eq!(
            member(oidc, "IssuerUrl"),
            *issuer,
            "case {case:?}: expected the issuer the request named, got {oidc:?}"
        );
        assert!(
            oidc.get("ClientSecret").is_none(),
            "case {case:?}: a read must not report the client secret, got {oidc:?}"
        );
    }
}

/// RULE 2: a request that leaves an endpoint out and names an issuer publishing no
/// discovery document to this emulator is refused, and the configuration in force stands.
#[tokio::test]
async fn an_issuer_publishing_no_discovery_document_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let deleted_pool = emulator.create_pool("idp-deleted-pool").await;
    emulator
        .cognito("DeleteUserPool", &json!({"UserPoolId": deleted_pool}))
        .await
        .ok("DeleteUserPool");

    // Every issuer below is one nothing publishes a discovery document under: a pool this
    // emulator served until it was deleted, an id no pool of this Region ever had, and a
    // provider outside this emulator entirely.
    let rows = [
        (
            "the issuer of a pool that was deleted",
            "idp-refused-deleted",
            pool_issuer(&deleted_pool),
        ),
        (
            "an issuer whose pool id no pool ever had",
            "idp-refused-unknown",
            pool_issuer(&format!("{REGION}_nosuchpool")),
        ),
        (
            "an issuer outside this emulator",
            "idp-refused-foreign",
            "https://login.example.test/oidc".to_string(),
        ),
    ];

    for (case, app_name, issuer) in &rows {
        emulator.create_app(app_name).await;
        // The configuration in force, written with both endpoints stated so it needs no
        // document of its own.
        emulator
            .put_oidc(
                app_name,
                "InForce",
                json!({
                    "IssuerUrl": "https://login.example.test/oidc",
                    "ClientId": "client-in-force",
                    "ClientSecret": "secret-in-force",
                    "AuthorizationEndpoint": "https://login.example.test/oidc/authorize",
                    "TokenEndpoint": "https://login.example.test/oidc/token",
                }),
            )
            .await
            .ok(case);
        let before = emulator.active_config(case, app_name).await;

        let refusal = emulator
            .put_oidc(
                app_name,
                "Replacement",
                json!({
                    "IssuerUrl": issuer,
                    "ClientId": "client-for-replacement",
                    "ClientSecret": "secret-for-replacement",
                }),
            )
            .await;
        refusal.refused(case, 400, "ValidationException");

        let after = emulator.get(app_name).await;
        assert_eq!(
            after.ok(case),
            &before,
            "case {case:?}: a refused write must leave the configuration in force, got {:?}",
            after.body
        );
    }
}

/// RULE 3: `TokenType`, `GrantType` and `RefreshTokenStrategy` a request does not state
/// resolve to this service's own defaults; ones it states are stored as stated.
///
/// The value sets are the model's own (`smithy_query shape=AccessControlTokenType` ->
/// `ID`, `ACCESS`; `AccessControlGrantType` -> `CODE`, `CODE_WITH_PKCE`;
/// `RefreshTokenStrategy` -> `OFFLINE_ACCESS_SCOPE`, `NO_SCOPE`), so each row names a value
/// the model declares and the unstated row names none of them.
#[tokio::test]
async fn unstated_oidc_settings_take_this_services_defaults() {
    let emulator = Emulator::new();
    let user_pool_id = emulator.create_pool("idp-settings-pool").await;
    let issuer = pool_issuer(&user_pool_id);

    // One row: the case, the app it is written on, the settings the request states (none,
    // for the row that states none) and the settings the configuration then carries.
    struct Row {
        case: &'static str,
        app_name: &'static str,
        stated: Option<Settings>,
        expected: Settings,
    }

    let rows = [
        Row {
            case: "none of the three stated",
            app_name: "idp-settings-default",
            stated: None,
            expected: DEFAULT_SETTINGS,
        },
        Row {
            case: "all three stated as the values the defaults are not",
            app_name: "idp-settings-stated",
            stated: Some(("ACCESS", "CODE", "OFFLINE_ACCESS_SCOPE")),
            expected: ("ACCESS", "CODE", "OFFLINE_ACCESS_SCOPE"),
        },
        Row {
            case: "all three stated as the values the defaults are",
            app_name: "idp-settings-restated",
            stated: Some(DEFAULT_SETTINGS),
            expected: DEFAULT_SETTINGS,
        },
    ];

    for Row {
        case,
        app_name,
        stated,
        expected,
    } in &rows
    {
        emulator.create_app(app_name).await;
        let mut config = json!({
            "IssuerUrl": issuer,
            "ClientId": "client-for-settings",
            "ClientSecret": "secret-for-settings",
        });
        if let Some((token_type, grant_type, refresh_token_strategy)) = stated {
            config["TokenType"] = json!(token_type);
            config["GrantType"] = json!(grant_type);
            config["RefreshTokenStrategy"] = json!(refresh_token_strategy);
        }
        emulator
            .put_oidc(app_name, "PoolSignIn", config)
            .await
            .ok(case);

        let read = emulator.active_config(case, app_name).await;
        let oidc = reported_oidc(case, &read);
        let actual = (
            member(oidc, "TokenType"),
            member(oidc, "GrantType"),
            member(oidc, "RefreshTokenStrategy"),
        );
        let expected = (
            expected.0.to_string(),
            expected.1.to_string(),
            expected.2.to_string(),
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected (TokenType, GrantType, RefreshTokenStrategy) \
             {expected:?}, got {actual:?}"
        );
    }
}

/// RULES 4 and 5: a written configuration applies over a span, round-trips through the
/// read, is left alone by a retry of the same request, and is gone once deleted.
#[tokio::test]
async fn a_written_configuration_applies_round_trips_and_is_deleted() {
    let emulator = Emulator::new();
    let user_pool_id = emulator.create_pool("idp-lifecycle-pool").await;
    let issuer = pool_issuer(&user_pool_id);
    let app_name = "idp-lifecycle";
    emulator.create_app(app_name).await;

    let case = "a configuration written with a client token";
    let request = json!({
        "IdentityProviderName": "PoolSignIn",
        "ClientToken": "token-for-the-one-request",
        "IdentityProviderConfig": {"Oidc": {
            "IssuerUrl": issuer,
            "ClientId": "client-for-lifecycle",
            "ClientSecret": "secret-for-lifecycle",
        }},
    });
    let written = emulator.put(app_name, &request).await;
    assert_eq!(
        member(written.ok(case), "Status"),
        STATUS_UPDATING,
        "case {case:?}: the write that starts applying a configuration must report \
         {STATUS_UPDATING}, got {:?}",
        written.body
    );

    // The read reports the configuration the write stored, and the status the clock owes
    // it once the span applying it has passed.
    let active = emulator.active_config(case, app_name).await;
    assert_eq!(
        member(&active, "AppName"),
        app_name,
        "case {case:?}: expected the app the configuration belongs to, got {active:?}"
    );
    assert_eq!(
        member(&active, "IdentityProviderName"),
        "PoolSignIn",
        "case {case:?}: expected the name the write stored, got {active:?}"
    );
    assert_eq!(
        member(reported_oidc(case, &active), "ClientId"),
        "client-for-lifecycle",
        "case {case:?}: expected the client the write stored, got {active:?}"
    );
    for stamp in ["CreatedAt", "UpdatedAt"] {
        assert!(
            active[stamp].is_number(),
            "case {case:?}: expected a {stamp} timestamp, got {active:?}"
        );
    }

    // A RETRY of that one request — the same client token — is the same request, so it
    // changes nothing about the configuration it already stored.
    emulator.put(app_name, &request).await.ok(case);
    let after_retry = emulator.get(app_name).await;
    assert_eq!(
        after_retry.ok(case),
        &active,
        "case {case:?}: a retry carrying the same ClientToken must leave the configuration \
         exactly as it is, got {:?}",
        after_retry.body
    );

    // Deleting it leaves the app signing nobody in: the read, and a second delete, report
    // that the app has no configuration.
    emulator.delete(app_name).await.ok(case);
    emulator
        .get(app_name)
        .await
        .refused(case, 404, "ResourceNotFoundException");
    emulator
        .delete(app_name)
        .await
        .refused(case, 404, "ResourceNotFoundException");
    // An app this service holds none of is a different 404, on the app itself.
    emulator
        .get("idp-no-such-app")
        .await
        .refused(case, 404, "ResourceNotFoundException");
}
