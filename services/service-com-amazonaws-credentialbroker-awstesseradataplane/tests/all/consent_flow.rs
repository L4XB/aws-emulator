// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the credential broker's consent flow, driven over HTTP through the
//! same `MultiServiceRouter` the emulator serves with, against the credential providers the
//! CONTROL plane holds (this data plane models no provider-creating operation, so a provider
//! is held by the plane that owns one).
//!
//! The rules under test here, each asserted over a TABLE of inputs rather than one case:
//!
//! * `StartOAuthSession` MINTS and persists a session: the `sessionUri` it reports is the key
//!   the session is stored under, the `authorizationUrl` it reports is the stored one and
//!   embeds that session's handle, and the status is `IN_PROGRESS` while consent is required;
//! * `GetOAuthToken` with `AUTHORIZATION_CODE` reports the named session's own status, and no
//!   token until that session has been bound;
//! * `CompleteOAuthSessionBinding` binds exactly the stored session, echoes the stored
//!   `sessionUri`, and makes the token it obtained retrievable;
//! * a replayed binding is refused with `ConflictException` and `SESSION_STATE_CONFLICT`, and
//!   the session keeps the token it already holds;
//! * a session that waited past its own deadline can no longer be bound, and reports `FAILED`;
//! * an unknown provider, and a session a TOKEN request names that the caller's own provider
//!   holds none of, are refused with `ResourceNotFoundException`, echoing the identifier from
//!   the request (a handle presented to be BOUND is refused differently — see
//!   `session_handle_refusals`).
//!
//! This file also holds the fixture the sibling suites drive: one emulator holding the two
//! planes and the Secrets Manager an API key provider's key lives in, the providers those
//! suites address, and the four operations as HTTP calls.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_credentialbroker_awstesseradataplane::state::{
    self, ComAmazonawsCredentialbrokerAwstesseradataplaneState as BrokerState,
    CONSENT_SESSION_LIFETIME, MAX_CACHED_TOKEN_LIFETIME,
};
use service_com_amazonaws_credentialbroker_awstesseradataplane::EmulatedService;
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane as control;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the one the fixture's ARNs carry.
pub(crate) const REGION: &str = "us-east-1";

/// The endpoint an SDK addresses this service at (its `endpointPrefix`).
pub(crate) const BROKER_HOST: &str = "credentialbroker.us-east-1.amazonaws.com";

/// The access-key id every call below is signed with unless a test names another, which is the
/// identity this plane records as the caller of such a call.
pub(crate) const CALLER_AKID: &str = "AKIDEMULATORTEST";

/// A SigV4 credential scope naming this service, which is how the router resolves a request to
/// it. Request authentication is switched off in the fixture, so the signature itself is never
/// verified.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEMULATORTEST/20260101/us-east-1/credentialbroker/aws4_request, \
     SignedHeaders=host, Signature=00";

/// The same credential scope for the access-key id `akid`, so a test can drive one call as
/// ANOTHER caller of this service.
pub(crate) fn authorization_as(akid: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={akid}/20260101/{REGION}/credentialbroker/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// The grant a consent flow grants.
pub(crate) const AUTHORIZATION_CODE: &str = "AUTHORIZATION_CODE";
/// The grant that represents the workload itself.
pub(crate) const CLIENT_CREDENTIALS: &str = "CLIENT_CREDENTIALS";
/// The grant that re-scopes an existing token, preserving the identity it represents.
pub(crate) const TOKEN_EXCHANGE: &str = "TOKEN_EXCHANGE";
/// The grant that presents a signed JWT instead of a client secret, which is how the one
/// vendor that accepts it spells the same on-behalf-of delegation.
pub(crate) const JWT_AUTHORIZATION_GRANT: &str = "JWT_AUTHORIZATION_GRANT";

/// The ARN of the credential provider `(pool, provider)` names, in the one spelling
/// `CredentialProviderArn` admits.
pub(crate) fn provider_arn(pool: &str, provider: &str) -> String {
    state::credential_provider_arn(REGION, pool, provider)
}

/// The OAuth provider allowing both the consent grant and the workload grant, and
/// constraining no session-binding URL.
pub(crate) fn consent_provider() -> String {
    provider_arn("pool1", "consent")
}

/// The OAuth provider allowing only grants that need no consent.
pub(crate) fn workload_provider() -> String {
    provider_arn("pool1", "workload")
}

/// The OAuth provider allowing EVERY modelled grant: the consent flow that leaves a stored
/// user token behind, the workload's own grant, and both spellings of on-behalf-of delegation.
pub(crate) fn delegating_provider() -> String {
    provider_arn("pool1", "delegating")
}

/// The OAuth provider that allows the consent grant but only ONE session-binding URL.
pub(crate) fn restricted_provider() -> String {
    provider_arn("pool2", "restricted")
}

/// The one session-binding URL [`restricted_provider`] allows.
pub(crate) const ALLOWED_BINDING_URL: &str = "https://handler.example.com/oauth/return";

/// The API key provider holding the shortest key the model admits (`ApiKey` is `len 1..65536`).
pub(crate) fn short_key_provider() -> String {
    provider_arn("pool1", "apikeyshort")
}

/// The API key provider holding a long key, so the rule is tested at both ends of the modelled
/// length range rather than on one key shape.
pub(crate) fn long_key_provider() -> String {
    provider_arn("pool2", "apikeylong")
}

/// A provider ARN of exactly the modelled form that no plane holds a provider under.
pub(crate) fn unseeded_provider() -> String {
    provider_arn("pool9", "missing")
}

/// The key [`short_key_provider`] holds: one character, the shortest `ApiKey` there is.
pub(crate) const SHORT_API_KEY: &str = "k";

/// The JSON key the fixture's own secrets hold their API key under: a secret's value is a
/// JSON document, and a reference to a secret the caller owns names the member the key sits
/// in.
pub(crate) const API_KEY_JSON_KEY: &str = "fixtureKey";

/// The key [`long_key_provider`] holds, well inside the modelled 65536-character maximum.
pub(crate) fn long_api_key() -> String {
    "A1b2-_".repeat(680)
}

/// One answered call: the HTTP status and the parsed body.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) body: Value,
}

impl Answer {
    /// The string member `name` carries, or the empty string when it carries none.
    pub(crate) fn text(&self, name: &str) -> String {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The member at the `/`-separated path `path`, if the body carries it.
    pub(crate) fn at(&self, path: &str) -> Option<&Value> {
        let mut here = &self.body;
        for segment in path.split('/').filter(|segment| !segment.is_empty()) {
            here = here.get(segment)?;
        }
        Some(here)
    }

    /// The string at the `/`-separated path `path`, or the empty string.
    pub(crate) fn deep(&self, path: &str) -> String {
        self.at(path)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// Whether the body carries `name` at all.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.body.get(name).is_some_and(|value| !value.is_null())
    }

    /// The wire error code (`__type`) of a failure response, as a client matches on it.
    pub(crate) fn error_code(&self) -> String {
        let code = self.text("__type");
        code.rsplit('#').next().unwrap_or_default().to_string()
    }

    /// The epoch seconds an `expiresAt` carries, or `None` when it carries none.
    pub(crate) fn expires_at(&self) -> Option<i64> {
        self.body.get("expiresAt").and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_f64().map(|seconds| seconds as i64))
        })
    }
}

/// One answered fetch of a published address: the status, the headers it was answered with and
/// the document.
#[derive(Debug)]
pub(crate) struct Fetched {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl Fetched {
    /// The value of the response header `name`, or the empty string when it carries none.
    pub(crate) fn header(&self, name: &str) -> String {
        self.headers
            .iter()
            .find(|(held, _)| held.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }
}

/// One emulator holding this data plane, the CONTROL plane whose store owns the credential
/// providers it resolves, and the Secrets Manager an API key provider's key really lives in —
/// over ONE shared engine, as `router/src/lib.rs` mounts them.
pub(crate) struct Broker {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Broker {
    /// An emulator whose control plane holds the fixture's providers, spanning what the rules
    /// generalise over: which grants a provider allows, whether it constrains its
    /// session-binding URLs, and whether it holds an API key and in which secret.
    pub(crate) async fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let broker = Self { engine, router };
        broker.hold_oauth_provider(consent_provider(), &[AUTHORIZATION_CODE, CLIENT_CREDENTIALS], None);
        broker.hold_oauth_provider(workload_provider(), &[CLIENT_CREDENTIALS, TOKEN_EXCHANGE], None);
        broker.hold_oauth_provider(
            delegating_provider(),
            &[
                AUTHORIZATION_CODE,
                CLIENT_CREDENTIALS,
                TOKEN_EXCHANGE,
                JWT_AUTHORIZATION_GRANT,
            ],
            None,
        );
        broker.hold_oauth_provider(
            restricted_provider(),
            &[AUTHORIZATION_CODE],
            Some(vec![ALLOWED_BINDING_URL.to_string()]),
        );
        // The key an API key provider vends lives in a Secrets Manager secret, so the fixture
        // puts each one in a real secret of this account and holds the provider against it.
        broker
            .hold_api_key_provider(short_key_provider(), "fixture/apikeyshort", SHORT_API_KEY)
            .await;
        broker
            .hold_api_key_provider(long_key_provider(), "fixture/apikeylong", &long_api_key())
            .await;
        broker
    }

    /// Hold an OAuth provider under the ARN `arn`, allowing `grant_types` and the
    /// session-binding URLs `binding_urls` names, in the plane that OWNS a credential
    /// provider — exactly as that plane's own create persists one, `READY`.
    ///
    /// Every OAuth provider is created with the client it authenticates to its vendor's
    /// authorization server as, so the fixture's providers carry one too
    /// ([`oauth_client_id`]).
    pub(crate) fn hold_oauth_provider(
        &self,
        arn: String,
        grant_types: &[&str],
        binding_urls: Option<Vec<String>>,
    ) {
        let (_, provider_id) = provider_ids(&arn);
        let vendor =
            control::ops::types::OAuthVendorConfigurationOutput::githubConfiguration(
                control::ops::types::GithubOAuthConfigurationOutput {
                    client_authentication_configuration: Some(
                        control::ops::types::ClientAuthenticationConfigurationOutput {
                            client_id: Some(oauth_client_id(&provider_id)),
                            ..Default::default()
                        },
                    ),
                    ..Default::default()
                },
            );
        let configuration = control::ops::types::CredentialProviderConfigurationOutput::oauthConfiguration(
            control::ops::types::OAuthCredentialProviderConfigurationOutput {
                allowed_grant_types: grant_types.iter().map(|grant| (*grant).to_string()).collect(),
                allowed_session_binding_urls: binding_urls,
                vendor_configuration_output: Some(vendor),
                ..Default::default()
            },
        );
        hold_provider(
            &self.engine,
            &arn,
            control::state::PROVIDER_TYPE_OAUTH,
            configuration,
        );
    }

    /// Create a secret named `secret_name` holding `api_key`, and hold an API key provider
    /// under the ARN `arn` that references it — the `EXTERNAL` source, a secret the caller
    /// owns, read under the JSON key the reference names. Answers the secret's own ARN.
    pub(crate) async fn hold_api_key_provider(
        &self,
        arn: String,
        secret_name: &str,
        api_key: &str,
    ) -> String {
        let secret_arn = self
            .owned_secret(secret_name, API_KEY_JSON_KEY, api_key)
            .await;
        self.hold_api_key_secret(
            arn,
            control::ops::types::ApiKeySecretOutput {
                api_key_secret_arn: secret_arn.clone(),
                api_key_secret_source: control::state::managed_secrets::SECRET_SOURCE_EXTERNAL
                    .to_string(),
                api_key_secret_json_key: Some(API_KEY_JSON_KEY.to_string()),
            },
        );
        secret_arn
    }

    /// A secret of this account holding `material` under `json_key`, created through Secrets
    /// Manager's own front door. Answers the ARN that service minted for it.
    pub(crate) async fn owned_secret(&self, name: &str, json_key: &str, material: &str) -> String {
        self.raw_secret(name, Some(json!({ json_key: material }).to_string()), None)
            .await
    }

    /// A secret of this account holding `secret_string`, or `secret_binary` (base64, as the
    /// wire carries a blob), VERBATIM — the value goes in as given rather than wrapped in a
    /// document, so a secret whose value is no JSON document, or that holds no string at all,
    /// is held exactly as its owner left it. Answers the ARN that service minted for it.
    pub(crate) async fn raw_secret(
        &self,
        name: &str,
        secret_string: Option<String>,
        secret_binary: Option<&str>,
    ) -> String {
        let mut request = json!({
            "Name": name,
            // A create stakes the secret's initial version, which a raw HTTP request has to
            // name: `ClientRequestToken` is 32..64 characters.
            "ClientRequestToken": format!("{name:x>32}"),
        });
        let object = request
            .as_object_mut()
            .expect("the request body is a JSON object");
        if let Some(value) = secret_string {
            object.insert("SecretString".to_string(), Value::from(value));
        }
        if let Some(value) = secret_binary {
            object.insert("SecretBinary".to_string(), Value::from(value));
        }
        let created = self.secrets("CreateSecret", &request).await;
        assert_eq!(
            created.status, 200,
            "the fixture secret {name:?} must be created, got {created:?}"
        );
        let arn = created.text("ARN");
        assert!(
            !arn.is_empty(),
            "the fixture secret {name:?} must report its ARN, got {created:?}"
        );
        arn
    }

    /// Put `material` into the secret `secret_id` as a new version, the way its owner rotates
    /// one.
    pub(crate) async fn rotate_secret(&self, secret_id: &str, json_key: &str, material: &str) {
        let put = self
            .secrets(
                "PutSecretValue",
                &json!({
                    "SecretId": secret_id,
                    "ClientRequestToken": format!("{material:x>32}"),
                    "SecretString": json!({ json_key: material }).to_string(),
                }),
            )
            .await;
        assert_eq!(
            put.status, 200,
            "the fixture secret {secret_id:?} must take a new version, got {put:?}"
        );
    }

    /// Create a secret named `secret_name` holding `api_key` under the layout a secret the
    /// SERVICE manages is written with, and hold an API key provider under the ARN `arn` that
    /// records it as `MANAGED` — such a secret reports no `jsonKey`, because its layout is the
    /// service's own. Answers the secret's ARN.
    pub(crate) async fn hold_managed_api_key_provider(
        &self,
        arn: String,
        secret_name: &str,
        api_key: &str,
    ) -> String {
        let json_key = control::state::managed_secrets::MANAGED_API_KEY_JSON_KEY;
        let secret_arn = self.owned_secret(secret_name, json_key, api_key).await;
        self.hold_api_key_secret(
            arn,
            control::ops::types::ApiKeySecretOutput {
                api_key_secret_arn: secret_arn.clone(),
                api_key_secret_source: control::state::managed_secrets::SECRET_SOURCE_MANAGED
                    .to_string(),
                api_key_secret_json_key: None,
            },
        );
        secret_arn
    }

    /// Hold an API key provider under the ARN `arn` whose configuration records `secret`.
    pub(crate) fn hold_api_key_secret(
        &self,
        arn: String,
        secret: control::ops::types::ApiKeySecretOutput,
    ) {
        let configuration =
            control::ops::types::CredentialProviderConfigurationOutput::apiKeyConfiguration(
                control::ops::types::ApiKeyCredentialProviderConfigurationOutput {
                    api_key_secret_output: Some(secret),
                },
            );
        hold_provider(
            &self.engine,
            &arn,
            control::state::PROVIDER_TYPE_API_KEY,
            configuration,
        );
    }

    /// Hold an API key provider under the ARN `arn` whose configuration names no secret at
    /// all — a provider the owning plane holds and reports `READY`, with no key behind it.
    pub(crate) fn hold_keyless_api_key_provider(&self, arn: String) {
        let configuration =
            control::ops::types::CredentialProviderConfigurationOutput::apiKeyConfiguration(
                control::ops::types::ApiKeyCredentialProviderConfigurationOutput {
                    api_key_secret_output: None,
                },
            );
        hold_provider(
            &self.engine,
            &arn,
            control::state::PROVIDER_TYPE_API_KEY,
            configuration,
        );
    }

    /// Report `status` for the provider `arn`, as the plane that owns it reports the status of
    /// a provider the clock has not finished with.
    pub(crate) fn set_provider_status(&self, arn: &str, status: &str) {
        let (pool_id, provider_id) = provider_ids(arn);
        let state = control::state::service_state(&*self.engine).expect("the control plane store");
        let mut store = state.lock();
        let mut pool = store
            .pool(&pool_id)
            .cloned()
            .unwrap_or_else(|| panic!("the fixture pool {pool_id:?} must be held"));
        pool.providers
            .get_mut(&provider_id)
            .unwrap_or_else(|| panic!("the provider {arn:?} must be held"))
            .status = status.to_string();
        store.put_pool(pool);
    }

    /// Forget the provider `arn`, as `DeleteCredentialProvider` finishing on the control plane
    /// leaves it: gone from the plane that owns it.
    pub(crate) fn forget_provider(&self, arn: &str) {
        let (pool_id, provider_id) = provider_ids(arn);
        let state =
            control::state::service_state(&*self.engine).expect("the control plane store");
        let mut store = state.lock();
        let mut pool = store
            .pool(&pool_id)
            .cloned()
            .unwrap_or_else(|| panic!("the fixture pool {pool_id:?} must be held"));
        assert!(
            pool.providers.remove(&provider_id).is_some(),
            "the provider {arn:?} must be held before it is forgotten"
        );
        store.put_pool(pool);
    }

    /// The same store the handlers reach: the consent sessions and the tokens this plane
    /// models no operation that creates one.
    pub(crate) fn state(&self) -> engine::ServiceState<BrokerState> {
        state::service_state(&*self.engine).expect("the credential broker store is reachable")
    }

    /// `POST <path>` with `body` as the request body.
    pub(crate) async fn post(&self, path: &str, body: &Value) -> Answer {
        self.posted(path, body).await.0
    }

    /// `POST <path>` with `body`, reporting the response HEADERS beside the answer: a
    /// restJson1 client resolves the error shape of a refusal from `x-amzn-errortype`, which
    /// the body alone does not show.
    pub(crate) async fn posted(&self, path: &str, body: &Value) -> (Answer, Vec<(String, String)>) {
        self.posted_as(path, body, CALLER_AKID).await
    }

    /// `POST <path>` with `body`, signed with the access-key id `akid` — the identity this
    /// plane reads off the request, so one flow can be driven by two different callers.
    pub(crate) async fn post_as(&self, path: &str, body: &Value, akid: &str) -> Answer {
        self.posted_as(path, body, akid).await.0
    }

    /// `POST <path>` with `body` signed as `akid`, reporting the response headers beside the
    /// answer.
    pub(crate) async fn posted_as(
        &self,
        path: &str,
        body: &Value,
        akid: &str,
    ) -> (Answer, Vec<(String, String)>) {
        let payload = serde_json::to_vec(body).expect("serialize the request body");
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{BROKER_HOST}{path}"))
            .header("host", BROKER_HOST)
            .header("content-type", "application/json")
            .header("authorization", authorization_as(akid))
            .body(bytes::Bytes::from(payload))
            .expect("the test built a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (Answer { status, body }, headers)
    }

    /// One `restJson1` call to the CONTROL plane of the same API, which shares this signing
    /// name and is told apart by the routes its own model declares.
    pub(crate) async fn control(&self, route: &str, body: &Value) -> Answer {
        let host = format!("credentialbroker-control.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{host}{route}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header("authorization", AUTHORIZATION)
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("the test built a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }

    /// One `awsJson1_1` call to the emulator's own Secrets Manager.
    pub(crate) async fn secrets(&self, operation: &str, body: &Value) -> Answer {
        let host = format!("secretsmanager.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("secretsmanager.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/\
                     secretsmanager/aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("the test built a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }

    /// A fetch of an address this service published, the way a browser that is connected to
    /// this emulator opens it: in origin form, anonymously, with no credential scope and no
    /// target naming the service.
    ///
    /// `url` is the whole published address; what goes on the wire is its path, which is what
    /// a client that resolved the address and connected to the emulator sends.
    pub(crate) async fn fetch(&self, url: &str, method: http::Method) -> Fetched {
        self.fetch_with(url, method, &[]).await
    }

    /// The same fetch, carrying `headers` — what a browser adds when the fetch was driven by
    /// another site.
    pub(crate) async fn fetch_with(
        &self,
        url: &str,
        method: http::Method,
        headers: &[(&str, &str)],
    ) -> Fetched {
        let path = served_path(url);
        let mut builder = http::Request::builder().method(method).uri(path);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::new())
            .expect("the test built a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let answered: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let body = String::from_utf8_lossy(response.body()).to_string();
        Fetched {
            status,
            headers: answered,
            body,
        }
    }

    pub(crate) async fn start_session(&self, request: &Value) -> Answer {
        self.post("/StartOAuthSession", request).await
    }

    /// `StartOAuthSession`, signed as `akid`: the identity this plane records as the starter of
    /// the consent flow.
    pub(crate) async fn start_session_as(&self, request: &Value, akid: &str) -> Answer {
        self.post_as("/StartOAuthSession", request, akid).await
    }

    pub(crate) async fn complete_binding(&self, session_uri: &str) -> Answer {
        self.post(
            "/CompleteOAuthSessionBinding",
            &json!({"sessionUri": session_uri}),
        )
        .await
    }

    /// `CompleteOAuthSessionBinding`, signed as `akid`: the identity completing the binding.
    pub(crate) async fn complete_binding_as(&self, session_uri: &str, akid: &str) -> Answer {
        self.post_as(
            "/CompleteOAuthSessionBinding",
            &json!({"sessionUri": session_uri}),
            akid,
        )
        .await
    }

    pub(crate) async fn get_token(&self, request: &Value) -> Answer {
        self.post("/oauth2/token", request).await
    }

    pub(crate) async fn get_api_key(&self, credential_provider_arn: &str) -> Answer {
        self.post(
            "/GetApiKey",
            &json!({"credentialProviderArn": credential_provider_arn}),
        )
        .await
    }
}

/// The OAuth client the fixture's provider `provider_id` authenticates as.
pub(crate) fn oauth_client_id(provider_id: &str) -> String {
    format!("{provider_id}-app-client")
}

/// The pool id and provider id a credential provider ARN embeds, as the plane that owns the
/// provider reads them.
pub(crate) fn provider_ids(arn: &str) -> (String, String) {
    let (pool_id, provider_id) = control::state::provider_ref_from_identifier(arn)
        .unwrap_or_else(|| panic!("{arn:?} must be a credential provider ARN"));
    (
        pool_id.unwrap_or_else(|| panic!("{arn:?} must name its pool")),
        provider_id,
    )
}

/// Hold one credential provider in the plane that OWNS credential providers, under the pool
/// and provider ids `arn` embeds, with its pool — both `READY`, exactly as that plane's own
/// creates leave them once the clock has settled.
///
/// The records are written through that plane's own seeding seam rather than created over its
/// API, because the ARNs these suites address are fixed: what is under test is what the data
/// plane makes of a provider that plane holds, not how that plane mints one.
pub(crate) fn hold_provider(
    engine: &engine::InMemoryEngine,
    arn: &str,
    provider_type: &str,
    configuration: control::ops::types::CredentialProviderConfigurationOutput,
) {
    let (pool_id, provider_id) = provider_ids(arn);
    let now = SystemTime::now();
    let state = control::state::service_state(engine).expect("the control plane store");
    let mut store = state.lock();
    let mut pool = store.pool(&pool_id).cloned().unwrap_or(control::state::Pool {
        id: pool_id.clone(),
        arn: control::state::pool_arn(REGION, &pool_id),
        name: pool_id.clone(),
        status: control::state::STATUS_READY.to_string(),
        status_reason: None,
        encryption_configuration: control::state::pool_encryption::or_service_managed(None),
        identity_center_configuration: None,
        identity_center_application_arn: None,
        tags: BTreeMap::new(),
        created_at: now,
        updated_at: now,
        pending: None,
        providers: BTreeMap::new(),
        provider_client_tokens: BTreeMap::new(),
    });
    pool.providers.insert(
        provider_id.clone(),
        control::state::Provider {
            id: provider_id.clone(),
            arn: arn.to_string(),
            pool_id: pool_id.clone(),
            name: provider_id,
            provider_type: provider_type.to_string(),
            status: control::state::STATUS_READY.to_string(),
            status_reason: None,
            provider_configuration: configuration,
            // github publishes no issuer identifier for an OAuth app, and an API key provider
            // has no authorization server at all, so the fixture's providers name none; the
            // derived issuer is driven through the control plane's own create
            // ([`super::control_plane_created_providers`]).
            authorization_server_issuer: None,
            tags: BTreeMap::new(),
            created_at: now,
            updated_at: now,
            pending: None,
        },
    );
    store.put_pool(pool);
}

/// The base URL this emulator is served at, as a handler reads it (`ctx.endpoint()`): the data
/// port's URL when the emulator is served, and [`smithy_server_runtime::UNSERVED_URL_BASE`] in
/// a test, which mounts the service on no port.
pub(crate) fn served_base() -> &'static str {
    smithy_server_runtime::UNSERVED_URL_BASE
}

/// The PATH of a published address — what a client that resolved the address and connected to
/// this emulator puts on the wire. The reading is the workspace's one
/// ([`service_common::request_path`]).
pub(crate) fn served_path(url: &str) -> String {
    service_common::request_path(url).to_string()
}

/// `at` as whole epoch seconds, the unit restJson1 renders a `Timestamp` in.
pub(crate) fn epoch_seconds(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// Whether `handle` is a session handle the modelled `SessionUri` pattern admits
/// (`^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$`, from
/// `smithy_query(query="shape", shape="SessionUri")`).
pub(crate) fn is_modelled_session_uri(session_uri: &str) -> bool {
    let Some(handle) = session_uri.strip_prefix("urn:ietf:params:oauth:request_uri:") else {
        return false;
    };
    !handle.is_empty()
        && handle
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~'))
}

/// One row of the start-and-bind table: a case name, the provider consent is asked for, the
/// session-binding URL, and the scopes, resources, audiences, custom parameters and custom
/// state the request carries.
struct StartCase {
    name: &'static str,
    provider: String,
    binding_url: &'static str,
    scopes: Vec<&'static str>,
    resources: Vec<&'static str>,
    audiences: Vec<&'static str>,
    custom_parameters: Vec<(&'static str, &'static str)>,
    custom_state: Option<&'static str>,
}

impl StartCase {
    /// The `StartOAuthSession` request body this case sends: every optional member is omitted
    /// when the case names none, so a row with no scopes is a request with no `scopes`.
    fn request(&self) -> Value {
        let mut request = json!({
            "credentialProviderArn": self.provider,
            "sessionBindingUrl": self.binding_url,
        });
        let object = request
            .as_object_mut()
            .expect("the request body is a JSON object");
        if !self.scopes.is_empty() {
            object.insert("scopes".to_string(), json!(self.scopes));
        }
        if !self.resources.is_empty() {
            object.insert("resources".to_string(), json!(self.resources));
        }
        if !self.audiences.is_empty() {
            object.insert("audiences".to_string(), json!(self.audiences));
        }
        if !self.custom_parameters.is_empty() {
            let parameters: serde_json::Map<String, Value> = self
                .custom_parameters
                .iter()
                .map(|(key, value)| ((*key).to_string(), Value::from(*value)))
                .collect();
            object.insert("customParameters".to_string(), Value::Object(parameters));
        }
        if let Some(custom_state) = self.custom_state {
            object.insert("customState".to_string(), Value::from(custom_state));
        }
        request
    }
}

/// The rows the consent-flow rules are asserted over. They differ along everything the rules
/// generalise over: which provider is asked, which of the optional request members are present,
/// how many scopes, resources and audiences are named, and the provider's own token lifetime.
fn start_cases() -> Vec<StartCase> {
    vec![
        StartCase {
            name: "one scope, nothing else",
            provider: consent_provider(),
            binding_url: "https://example.com/cb",
            scopes: vec!["openid"],
            resources: Vec::new(),
            audiences: Vec::new(),
            custom_parameters: Vec::new(),
            custom_state: None,
        },
        StartCase {
            name: "no optional members at all",
            provider: consent_provider(),
            binding_url: "http://127.0.0.1:8080/return",
            scopes: Vec::new(),
            resources: Vec::new(),
            audiences: Vec::new(),
            custom_parameters: Vec::new(),
            custom_state: None,
        },
        StartCase {
            name: "every optional member, several values each",
            provider: consent_provider(),
            binding_url: "https://example.com/callback?flow=a",
            scopes: vec!["openid", "profile", "offline_access"],
            resources: vec!["https://api.example.com", "https://api2.example.com"],
            audiences: vec!["https://aud.example.com"],
            custom_parameters: vec![("prompt", "consent"), ("login_hint", "someone")],
            custom_state: Some("opaque-state-value"),
        },
        StartCase {
            name: "a provider that allows one binding URL and short-lived tokens",
            provider: restricted_provider(),
            binding_url: ALLOWED_BINDING_URL,
            scopes: vec!["read"],
            resources: Vec::new(),
            audiences: vec!["https://aud.example.com", "https://aud2.example.com"],
            custom_parameters: Vec::new(),
            custom_state: Some("another-state"),
        },
    ]
}

/// RULE: a consent session is MINTED and persisted by `StartOAuthSession`, read by
/// `GetOAuthToken` under the handle that call reported, bound by
/// `CompleteOAuthSessionBinding`, and the token the binding obtained is the one the next token
/// request returns — for every shape of start request.
#[tokio::test]
async fn a_started_session_is_stored_bound_and_then_vends_its_token() {
    let broker = Broker::new().await;

    for case in start_cases() {
        let name = case.name;
        let started = broker.start_session(&case.request()).await;
        assert_eq!(
            started.status, 200,
            "case {name:?}: StartOAuthSession must answer 200, got {started:?}"
        );
        let session_uri = started.text("sessionUri");
        assert!(
            is_modelled_session_uri(&session_uri),
            "case {name:?}: sessionUri must match the modelled pattern, got {session_uri:?}"
        );
        let authorization_url = started.text("authorizationUrl");
        assert!(
            authorization_url.starts_with("https://")
                && !authorization_url.contains(char::is_whitespace),
            "case {name:?}: authorizationUrl must match ^https://[^\\s]+$, got \
             {authorization_url:?}"
        );
        assert!(
            authorization_url.starts_with(served_base()),
            "case {name:?}: the consent address must lead back to this emulator at {:?}, got \
             {authorization_url:?}",
            served_base()
        );
        let handle = session_uri
            .strip_prefix("urn:ietf:params:oauth:request_uri:")
            .unwrap_or_default();
        assert!(
            authorization_url.contains(handle),
            "case {name:?}: authorizationUrl {authorization_url:?} must embed the session \
             handle {handle:?}"
        );
        assert_eq!(
            started.text("sessionStatus"),
            "IN_PROGRESS",
            "case {name:?}: consent is required, so the session must be IN_PROGRESS, got \
             {started:?}"
        );
        assert!(
            !started.has("accessToken"),
            "case {name:?}: no token exists before consent is granted, got {started:?}"
        );

        // The response is the STORE's: the handle keys the session, and what the session holds
        // is what the start call reported.
        {
            let store = broker.state();
            let store = store.lock();
            let session = store
                .session(&session_uri)
                .unwrap_or_else(|| panic!("case {name:?}: no session stored at {session_uri:?}"));
            assert_eq!(
                session.authorization_url, authorization_url,
                "case {name:?}: the reported authorizationUrl must be the stored one"
            );
            assert_eq!(
                session.credential_provider_arn, case.provider,
                "case {name:?}: the session must be stored against the provider asked for"
            );
            assert_eq!(
                session.session_binding_url, case.binding_url,
                "case {name:?}: the session must store the binding URL the request named"
            );
            let expected_scopes: Vec<String> =
                case.scopes.iter().map(|scope| (*scope).to_string()).collect();
            assert_eq!(
                session.scopes, expected_scopes,
                "case {name:?}: the session must store the scopes the request asked for"
            );
            let expected_resources: Vec<String> = case
                .resources
                .iter()
                .map(|resource| (*resource).to_string())
                .collect();
            assert_eq!(
                session.resources, expected_resources,
                "case {name:?}: the session must store the resources the request asked for"
            );
            assert_eq!(
                session.custom_state.as_deref(),
                case.custom_state,
                "case {name:?}: the session must store the customState the request carried"
            );
        }

        // Before the binding, the token request reports the session's own status and no token.
        let pending = broker
            .get_token(&json!({
                "credentialProviderArn": case.provider,
                "grantType": AUTHORIZATION_CODE,
                "sessionUri": session_uri,
            }))
            .await;
        assert_eq!(
            pending.status, 200,
            "case {name:?}: GetOAuthToken must answer 200 for a pending session, got {pending:?}"
        );
        assert_eq!(
            pending.text("sessionStatus"),
            "IN_PROGRESS",
            "case {name:?}: a session waiting for consent must report IN_PROGRESS, got \
             {pending:?}"
        );
        assert!(
            !pending.has("accessToken"),
            "case {name:?}: no token is retrievable before the session is bound, got {pending:?}"
        );

        // The binding echoes the STORED handle and obtains the token.
        let bound = broker.complete_binding(&session_uri).await;
        assert_eq!(
            bound.status, 200,
            "case {name:?}: CompleteOAuthSessionBinding must answer 200, got {bound:?}"
        );
        assert_eq!(
            bound.text("sessionUri"),
            session_uri,
            "case {name:?}: the binding must echo the session handle it bound, got {bound:?}"
        );

        let vended = broker
            .get_token(&json!({
                "credentialProviderArn": case.provider,
                "grantType": AUTHORIZATION_CODE,
                "sessionUri": session_uri,
            }))
            .await;
        assert_eq!(
            vended.status, 200,
            "case {name:?}: GetOAuthToken must answer 200 after the binding, got {vended:?}"
        );
        assert_eq!(
            vended.text("sessionStatus"),
            "COMPLETED",
            "case {name:?}: a bound session must report COMPLETED, got {vended:?}"
        );
        let token = vended.text("accessToken");
        assert!(
            !token.is_empty(),
            "case {name:?}: a bound session must vend a token, got {vended:?}"
        );
        let now = epoch_seconds(SystemTime::now());
        let expires_at = vended
            .expires_at()
            .unwrap_or_else(|| panic!("case {name:?}: the token must carry an expiry: {vended:?}"));
        assert!(
            expires_at > now,
            "case {name:?}: the token expiry must be in the future, got {expires_at} at {now}"
        );
        // The broker holds a token "until that token expires, or for up to one hour when the
        // token's own lifetime is longer than an hour".
        let longest = MAX_CACHED_TOKEN_LIFETIME;
        assert!(
            expires_at <= now + i64::try_from(longest.as_secs()).unwrap_or(i64::MAX),
            "case {name:?}: the token must not outlive the broker's cap of {longest:?}, \
             got {expires_at} at {now}"
        );

        // The token the caller was handed is the token the session holds.
        {
            let store = broker.state();
            let store = store.lock();
            let session = store
                .session(&session_uri)
                .unwrap_or_else(|| panic!("case {name:?}: no session stored at {session_uri:?}"));
            assert_eq!(
                session.access_token.as_deref(),
                Some(token.as_str()),
                "case {name:?}: the vended token must be the one stored on the session"
            );
            assert_eq!(
                session.state.as_str(),
                "COMPLETED",
                "case {name:?}: the bound session must be stored as COMPLETED"
            );
        }

        // A replayed binding is refused, and the session keeps the token it holds.
        let replayed = broker.complete_binding(&session_uri).await;
        assert_eq!(
            replayed.status, 409,
            "case {name:?}: a replayed binding must be refused with 409, got {replayed:?}"
        );
        assert_eq!(
            replayed.error_code(),
            "ConflictException",
            "case {name:?}: a replayed binding must be a ConflictException, got {replayed:?}"
        );
        assert_eq!(
            replayed.text("reason"),
            "SESSION_STATE_CONFLICT",
            "case {name:?}: the conflict's reason must be SESSION_STATE_CONFLICT, got \
             {replayed:?}"
        );
        assert_eq!(
            replayed.text("resourceId"),
            session_uri,
            "case {name:?}: the conflict must name the session it was about, got {replayed:?}"
        );
        {
            let store = broker.state();
            let store = store.lock();
            let session = store
                .session(&session_uri)
                .unwrap_or_else(|| panic!("case {name:?}: no session stored at {session_uri:?}"));
            assert_eq!(
                session.access_token.as_deref(),
                Some(token.as_str()),
                "case {name:?}: a refused replay must leave the stored token unchanged"
            );
        }
    }
}

/// RULE: two sessions are never confusable — every start call mints its own handle, and a
/// binding affects only the session it names.
#[tokio::test]
async fn each_started_session_gets_its_own_handle_and_is_bound_on_its_own() {
    let broker = Broker::new().await;
    let request = json!({
        "credentialProviderArn": consent_provider(),
        "sessionBindingUrl": "https://example.com/cb",
        "scopes": ["openid"],
    });

    let mut handles: Vec<String> = Vec::new();
    for round in 0..4_u32 {
        let started = broker.start_session(&request).await;
        assert_eq!(
            started.status, 200,
            "round {round}: StartOAuthSession must answer 200, got {started:?}"
        );
        handles.push(started.text("sessionUri"));
    }
    let mut unique = handles.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        handles.len(),
        "the same request must still mint distinct sessions, got {handles:?}"
    );
    // A pending consent session is addressed by its handle alone, which the OAuth profile the
    // modelled `SessionUri` names (RFC 9126 §2.2, pushed authorization requests) requires to
    // be unguessable: an attacker's chance of guessing one must be no better than 2^-128. So
    // the handle carries at least 32 hexadecimal characters of drawn value, and nothing a
    // caller supplied.
    for session_uri in &handles {
        let handle = session_uri
            .strip_prefix("urn:ietf:params:oauth:request_uri:")
            .unwrap_or_default();
        assert!(
            handle.len() >= 32 && handle.chars().all(|c| c.is_ascii_hexdigit()),
            "the session handle must be at least 128 bits of drawn value, got {handle:?}"
        );
        assert!(
            !handle.contains("example") && !handle.contains("000000000000"),
            "the session handle must not be derived from the request or the account, got \
             {handle:?}"
        );
    }

    // Binding one leaves every other waiting.
    let bound = broker.complete_binding(&handles[1]).await;
    assert_eq!(
        bound.status, 200,
        "binding the second session must answer 200, got {bound:?}"
    );
    let store = broker.state();
    let store = store.lock();
    for (index, session_uri) in handles.iter().enumerate() {
        let session = store
            .session(session_uri)
            .unwrap_or_else(|| panic!("no session stored at {session_uri:?}"));
        let expected = if index == 1 { "COMPLETED" } else { "IN_PROGRESS" };
        assert_eq!(
            session.state.as_str(),
            expected,
            "session {index} at {session_uri:?} must be {expected}, got {session:?}"
        );
    }
}

/// RULE: a consent session that waited past its own deadline without being bound can no longer
/// be bound — it reports `FAILED` and a binding is the modelled conflict.
///
/// The deadline is driven by RECORDING a session that started before it, the way a session that
/// has been waiting would be stored, rather than by waiting for a clock.
#[tokio::test]
async fn a_session_that_waited_too_long_can_no_longer_be_bound() {
    let broker = Broker::new().await;
    let provider = consent_provider();
    let cases: &[(&str, Duration)] = &[
        ("one second past the deadline", Duration::from_secs(1)),
        ("a minute past the deadline", Duration::from_secs(60)),
        ("a day past the deadline", Duration::from_secs(24 * 60 * 60)),
    ];

    for (index, (name, past)) in cases.iter().enumerate() {
        let handle = format!("agedsession{index}");
        let session_uri = state::session_uri(&handle);
        let started_at = SystemTime::now() - CONSENT_SESSION_LIFETIME - *past;
        {
            let store = broker.state();
            let mut store = store.lock();
            store.insert_session(state::OAuthSession::starting(
                &session_uri,
                &provider,
                CALLER_AKID,
                "https://example.com/cb",
                format!("https://emulator.invalid/_aws/credentialbroker-oauth-consent/{handle}"),
                started_at,
            ));
        }

        let refused = broker.complete_binding(&session_uri).await;
        assert_eq!(
            refused.status, 409,
            "case {name:?}: binding an expired session must be refused with 409, got {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            "SESSION_STATE_CONFLICT",
            "case {name:?}: the refusal's reason must be SESSION_STATE_CONFLICT, got {refused:?}"
        );

        let reported = broker
            .get_token(&json!({
                "credentialProviderArn": provider,
                "grantType": AUTHORIZATION_CODE,
                "sessionUri": session_uri,
            }))
            .await;
        assert_eq!(
            reported.status, 200,
            "case {name:?}: GetOAuthToken must answer 200 for an expired session, got \
             {reported:?}"
        );
        assert_eq!(
            reported.text("sessionStatus"),
            "FAILED",
            "case {name:?}: a session past its deadline must report FAILED, got {reported:?}"
        );
        assert!(
            !reported.has("accessToken"),
            "case {name:?}: an expired session vends no token, got {reported:?}"
        );
    }
}

/// RULE: an identifier this emulator holds no resource for is refused with
/// `ResourceNotFoundException`, echoing the identifier from the request — on every operation
/// that READS one, and whether the identifier names a provider or the consent session a token
/// request asks for a token against. The handle presented to BE BOUND is a bearer value rather
/// than an identifier a caller reads, so it is refused differently (`session_handle_refusals`).
#[tokio::test]
async fn an_unknown_provider_or_session_is_refused_with_resource_not_found() {
    let broker = Broker::new().await;
    let unseeded = unseeded_provider();
    // A session URI of exactly the modelled form that no start call minted.
    let unknown_session = state::session_uri("notasessionthisbrokerminted");
    // A session that exists, but under a DIFFERENT provider than the request names.
    let other_session = broker
        .start_session(&json!({
            "credentialProviderArn": consent_provider(),
            "sessionBindingUrl": "https://example.com/cb",
            "scopes": ["openid"],
        }))
        .await
        .text("sessionUri");

    struct Case {
        name: &'static str,
        path: &'static str,
        request: Value,
        resource_id: String,
    }
    let cases = vec![
        Case {
            name: "StartOAuthSession for an unseeded provider",
            path: "/StartOAuthSession",
            request: json!({
                "credentialProviderArn": unseeded,
                "sessionBindingUrl": "https://example.com/cb",
            }),
            resource_id: unseeded.clone(),
        },
        Case {
            name: "GetOAuthToken for an unseeded provider",
            path: "/oauth2/token",
            request: json!({
                "credentialProviderArn": unseeded,
                "grantType": CLIENT_CREDENTIALS,
            }),
            resource_id: unseeded.clone(),
        },
        Case {
            name: "GetApiKey for an unseeded provider",
            path: "/GetApiKey",
            request: json!({"credentialProviderArn": unseeded}),
            resource_id: unseeded.clone(),
        },
        Case {
            name: "GetOAuthToken for a session nobody started",
            path: "/oauth2/token",
            request: json!({
                "credentialProviderArn": consent_provider(),
                "grantType": AUTHORIZATION_CODE,
                "sessionUri": unknown_session,
            }),
            resource_id: unknown_session.clone(),
        },
        Case {
            name: "GetOAuthToken for a session of another provider",
            path: "/oauth2/token",
            request: json!({
                "credentialProviderArn": restricted_provider(),
                "grantType": AUTHORIZATION_CODE,
                "sessionUri": other_session,
            }),
            resource_id: other_session.clone(),
        },
    ];

    for case in cases {
        let name = case.name;
        let refused = broker.post(case.path, &case.request).await;
        assert_eq!(
            refused.status, 404,
            "case {name:?}: must be refused with 404, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {name:?}: must be a ResourceNotFoundException, got {refused:?}"
        );
        assert_eq!(
            refused.text("resourceId"),
            case.resource_id,
            "case {name:?}: the refusal must echo the identifier from the request, got \
             {refused:?}"
        );
        assert!(
            !refused.text("message").is_empty(),
            "case {name:?}: the refusal must say what was not found, got {refused:?}"
        );
    }
}
