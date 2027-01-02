// SPDX-License-Identifier: CC0-1.0

//! Where the OpenID Connect endpoints `GetIdentityProviderConfig` reports LEAD, end to end
//! over each service's own wire protocol.
//!
//! RULE: `IdentityProviderConfig.Oidc.AuthorizationEndpoint` and `TokenEndpoint` are locators
//! a CLIENT DRIVES — it sends a browser to the one and exchanges the authorization code at the
//! other — so a read reports them rooted at the address this emulator announces, with the
//! provider's own path, query and fragment kept character for character. A host outside this
//! process resolves nowhere near it, so a client that followed such a value would leave the
//! emulated environment instead of reaching the authorization server this emulator serves.
//!
//! The rows differ along what the rule generalises over: the HOST the configured endpoint
//! names (a hosted authorization server on one of AWS's own hosts, a third-party provider, one
//! whose host carries a port, an address this emulator is itself served at), the PATH it
//! carries, whether the endpoint was STATED by the write or discovered from the issuer's own
//! document, and the address this emulator is SERVED at — two hosts on two ports — so a
//! reported value that named a constant, or any part of the configured host, is caught.
//!
//! The second case drives the announced endpoints: the authorization endpoint a read hands
//! back is answered by this emulator's own hosted authorization server, and so is the token
//! endpoint, which is what makes the announced locators addresses rather than strings.
//!
//! `tests/all/identity_provider_config.rs` owns the rest of the configuration's rules (what is
//! STORED, the refusal for an issuer publishing no document, the defaults, the round trip);
//! this suite owns where the reported locators lead. Amplify Gen 3 and Amazon Cognito user
//! pools are mounted on ONE engine, the shape `core/router/src/lib.rs` mounts them in.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::EndpointUrl;

use crate::git_repository_file_read::{Emulator, REGION};

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The addresses this emulator is served at across the suite
/// (`MultiServiceRouter::set_url_base`, which is what the core sets when it publishes the data
/// port): a loopback literal on the default data port and a name on another one, so a value
/// that took no part of the serving endpoint would differ between them.
const SERVED_AT_LOOPBACK: &str = "https://127.0.0.1:9297";
const SERVED_AT_NAME: &str = "https://localhost:34177";

/// This service and Amazon Cognito user pools over one engine, served at `served_base`.
fn served_emulator(served_base: &str) -> Emulator {
    let mut emulator = Emulator::new();
    emulator.router.register_service(
        ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(
            Arc::clone(&emulator.engine),
        ),
    );
    emulator
        .router
        .set_url_base(EndpointUrl::parse(served_base).expect("the row's served base parses"));
    emulator
}

/// A credential-scope header for `signing_name`: these cases exercise handlers rather than
/// SigV4, but the scope is where a handler reads its Region from.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20240101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// One Amazon Cognito user-pool call: awsJson1_1, addressed by `x-amz-target`. Asserts it
/// succeeded and answers its body.
async fn cognito(emulator: &Emulator, operation: &str, body: &Value) -> Value {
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
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    assert_eq!(
        status,
        200,
        "{operation} must succeed, got {status}: {}",
        String::from_utf8_lossy(&raw)
    );
    ::serde_json::from_slice(&raw).expect("a JSON response body")
}

/// A user pool holding the hosted domain `domain`, which is a provider this emulator serves an
/// authorization server for. Answers the pool's id.
async fn create_pool(emulator: &Emulator, domain: &str) -> String {
    let created = cognito(emulator, "CreateUserPool", &json!({"PoolName": domain})).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool {domain} must answer a pool id"))
        .to_string();
    cognito(
        emulator,
        "CreateUserPoolDomain",
        &json!({"Domain": domain, "UserPoolId": user_pool_id}),
    )
    .await;
    user_pool_id
}

/// The issuer an Amazon Cognito user pool of this Region publishes, which is the `IssuerUrl` an
/// app's configuration names: `https://cognito-idp.<region>.amazonaws.com/<UserPoolId>`.
fn pool_issuer(user_pool_id: &str) -> String {
    format!("https://cognito-idp.{REGION}.amazonaws.com/{user_pool_id}")
}

/// `CreateApp`, with the two environments it creates: one entry per `AppEnvironmentType`
/// value, which the model makes `@required`.
async fn create_app(emulator: &Emulator, app_name: &str) {
    let role = json!({"ExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/{app_name}")});
    emulator
        .send_with(
            "POST",
            "/apps",
            Some(&json!({
                "AppName": app_name,
                "DefaultEnvironmentsConfiguration": [
                    {"EnvironmentType": "PRODUCTION", "EnvironmentPermissionsConfig": role},
                    {"EnvironmentType": "PREVIEW", "EnvironmentPermissionsConfig": role},
                ],
            })),
        )
        .await
        .ok(&format!("CreateApp {app_name}"));
}

/// `PutIdentityProviderConfig` with `config` as the `Oidc` arm of the union, then
/// `GetIdentityProviderConfig`: the `Oidc` member of what the read reports.
async fn configured_and_read(
    emulator: &Emulator,
    case: &str,
    app_name: &str,
    config: Value,
) -> Value {
    emulator
        .send_with(
            "PUT",
            &format!("/apps/{app_name}/identity-provider-config"),
            Some(&json!({
                "IdentityProviderName": "PoolSignIn",
                "IdentityProviderConfig": {"Oidc": config},
            })),
        )
        .await
        .ok(case);
    let read = emulator
        .send("GET", &format!("/apps/{app_name}/identity-provider-config"))
        .await
        .ok(case)
        .clone();
    let oidc = read["IdentityProviderConfig"]["Oidc"].clone();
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

/// The `host[:port]` `locator` names — everything between its scheme and its path — or the
/// whole value for one that names no scheme.
fn authority_of(locator: &str) -> &str {
    let rest = locator
        .split_once("://")
        .map_or(locator, |(_scheme, rest)| rest);
    match rest.find(['/', '?', '#']) {
        Some(index) => &rest[..index],
        None => rest,
    }
}

/// The path, query and fragment `locator` carries after its authority, which a reported
/// endpoint keeps.
fn target_of(locator: &str) -> &str {
    let rest = locator
        .split_once("://")
        .map_or(locator, |(_scheme, rest)| rest);
    match rest.find(['/', '?', '#']) {
        Some(index) => &rest[index..],
        None => "",
    }
}

/// The locator `configured` is reported as on an emulator served at `served_base`: the
/// configured endpoint's own target over the address this emulator answers on.
fn expected_endpoint(served_base: &str, configured: &str) -> String {
    format!("{served_base}{}", target_of(configured))
}

/// The OpenID Connect discovery document the pool `user_pool_id` publishes, fetched at the
/// well-known path under its issuer — the document a relying party configured with that issuer
/// reads the provider's endpoints from.
async fn discovery_document(emulator: &Emulator, user_pool_id: &str) -> Value {
    let request = ::http::Request::builder()
        .method("GET")
        .uri(format!("/{user_pool_id}/.well-known/openid-configuration"))
        .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
        .body(Bytes::new())
        .expect("the request builds");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    assert_eq!(
        status,
        200,
        "the discovery document of {user_pool_id} must be served, got {status}: {}",
        String::from_utf8_lossy(&raw)
    );
    ::serde_json::from_slice(&raw).expect("a JSON discovery document")
}

/// One row: the endpoints the write states, if any, and the address this emulator is served at
/// while they are written and read.
struct Row {
    case: &'static str,
    app_name: &'static str,
    /// The hosted domain of the pool whose issuer the configuration names, which is also the
    /// first label of the host AWS serves that pool's authorization server on.
    domain: &'static str,
    /// The `AuthorizationEndpoint` the write states, or `None` to leave it to the issuer's own
    /// discovery document.
    stated_authorization: Option<&'static str>,
    stated_token: Option<&'static str>,
    served_base: &'static str,
}

/// The rows, spanning the hosts a configured endpoint names and the addresses this emulator is
/// served at.
const ROWS: &[Row] = &[
    Row {
        case: "a hosted authorization server on one of AWS's own hosts",
        app_name: "oidc-hosted-ui",
        domain: "idp-hosted-ui",
        stated_authorization: Some(
            "https://idp-hosted-ui.auth.us-east-1.amazoncognito.com/oauth2/authorize",
        ),
        stated_token: Some("https://idp-hosted-ui.auth.us-east-1.amazoncognito.com/oauth2/token"),
        served_base: SERVED_AT_LOOPBACK,
    },
    Row {
        case: "a third-party provider, on a name this emulator does not answer on",
        app_name: "oidc-third-party",
        domain: "idp-third-party",
        stated_authorization: Some("https://login.example.test/oidc/authorize"),
        stated_token: Some("https://login.example.test/oidc/token"),
        served_base: SERVED_AT_NAME,
    },
    Row {
        case: "a provider whose host carries a port and whose paths are deep",
        app_name: "oidc-deep-path",
        domain: "idp-deep-path",
        stated_authorization: Some(
            "https://idp.example.net:8443/auth/realms/main/protocol/openid-connect/auth",
        ),
        stated_token: Some(
            "https://idp.example.net:8443/auth/realms/main/protocol/openid-connect/token?v=2",
        ),
        served_base: SERVED_AT_LOOPBACK,
    },
    Row {
        case: "endpoints the write leaves to the issuer's own discovery document",
        app_name: "oidc-discovered",
        domain: "idp-discovered",
        stated_authorization: None,
        stated_token: None,
        served_base: SERVED_AT_NAME,
    },
    Row {
        case: "an authorization endpoint stated at the address this emulator is served at",
        app_name: "oidc-stated-here",
        domain: "idp-stated-here",
        stated_authorization: Some("https://127.0.0.1:9297/oauth2/authorize"),
        stated_token: None,
        served_base: SERVED_AT_LOOPBACK,
    },
];

/// RULE: every OpenID Connect endpoint a read reports is rooted at the address this emulator
/// announces, with the provider's own target kept.
#[tokio::test]
async fn reported_oidc_endpoints_are_rooted_at_the_address_this_emulator_answers_on() {
    for row in ROWS {
        let Row {
            case,
            app_name,
            domain,
            stated_authorization,
            stated_token,
            served_base,
        } = row;
        let emulator = served_emulator(served_base);
        let user_pool_id = create_pool(&emulator, domain).await;
        let announced = discovery_document(&emulator, &user_pool_id).await;
        create_app(&emulator, app_name).await;

        let mut config = json!({
            "IssuerUrl": pool_issuer(&user_pool_id),
            "ClientId": "client-for-endpoints",
            "ClientSecret": "secret-for-endpoints",
        });
        if let Some(endpoint) = stated_authorization {
            config["AuthorizationEndpoint"] = json!(endpoint);
        }
        if let Some(endpoint) = stated_token {
            config["TokenEndpoint"] = json!(endpoint);
        }
        let oidc = configured_and_read(&emulator, case, app_name, config).await;

        // The endpoint the read reports, for each member: the one the write stated, else the
        // one the issuer's own document announced, in both cases over the address this
        // emulator answers on.
        for (reported, stated, announced_member) in [
            (
                "AuthorizationEndpoint",
                stated_authorization,
                "authorization_endpoint",
            ),
            ("TokenEndpoint", stated_token, "token_endpoint"),
        ] {
            let configured = stated.map_or_else(
                || member(&announced, announced_member),
                ToString::to_string,
            );
            assert!(
                !configured.is_empty(),
                "case {case:?}: the issuer's document must announce {announced_member}, got \
                 {announced:?}"
            );
            let expected = expected_endpoint(served_base, &configured);
            let actual = member(&oidc, reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {reported} {expected:?}, got {actual:?}"
            );
            assert_eq!(
                authority_of(&actual),
                authority_of(served_base),
                "case {case:?}: expected {reported} on the address this emulator answers on \
                 ({served_base:?}), got {actual:?}"
            );
            assert_eq!(
                target_of(&actual),
                target_of(&configured),
                "case {case:?}: expected {reported} to keep the provider's own path, got \
                 {actual:?} against {configured:?}"
            );
        }
        // The issuer is the provider's IDENTITY rather than a locator a client drives, so it is
        // reported exactly as the write named it.
        let issuer = member(&oidc, "IssuerUrl");
        assert_eq!(
            issuer,
            pool_issuer(&user_pool_id),
            "case {case:?}: expected the issuer the write named, got {issuer:?}"
        );
    }
}

/// RULE, in what the announced locators REACH: the endpoints a read hands back are answered by
/// this emulator — the authorization endpoint by the hosted authorization server of the pool
/// the app signs its users in through, and the token endpoint by that server's OAuth2 token
/// endpoint — rather than naming a host nothing here serves.
#[tokio::test]
async fn the_announced_oidc_endpoints_are_answered_by_this_emulator() {
    let app_name = "oidc-reachable";
    let domain = "idp-reachable";
    let callback = "https://app.example.test/callback";
    let emulator = served_emulator(SERVED_AT_LOOPBACK);
    let user_pool_id = create_pool(&emulator, domain).await;
    // An app client of that pool, configured for the authorization-code flow: which pool's
    // authorization server a request at these paths is for is read off the app client it names.
    let client = cognito(
        &emulator,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "reachable-client",
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "CallbackURLs": [callback],
            "SupportedIdentityProviders": ["COGNITO"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("CreateUserPoolClient must answer a client id")
        .to_string();

    create_app(&emulator, app_name).await;
    let oidc = configured_and_read(
        &emulator,
        "the announced endpoints",
        app_name,
        json!({
            "IssuerUrl": pool_issuer(&user_pool_id),
            "ClientId": client_id,
            "ClientSecret": "secret-for-reachability",
            // The host AWS serves this pool's authorization server on, which is no address
            // this emulator answers at.
            "AuthorizationEndpoint":
                format!("https://{domain}.auth.{REGION}.amazoncognito.com/oauth2/authorize"),
            "TokenEndpoint":
                format!("https://{domain}.auth.{REGION}.amazoncognito.com/oauth2/token"),
        }),
    )
    .await;

    // The authorization endpoint, driven as a relying party drives it: a browser redirection
    // carrying the app client, the callback and the flow it asks for.
    let authorization_endpoint = member(&oidc, "AuthorizationEndpoint");
    let authorize = ::http::Request::builder()
        .method("GET")
        .uri(format!(
            "{authorization_endpoint}?client_id={client_id}&response_type=code&scope=openid\
             &redirect_uri=https%3A%2F%2Fapp.example.test%2Fcallback"
        ))
        .header("host", authority_of(&authorization_endpoint))
        .body(Bytes::new())
        .expect("the request builds");
    let answered = emulator.router.dispatch(authorize).await;
    let status = answered.status().as_u16();
    let error_type = answered
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(
        status < 400 && error_type.is_empty(),
        "case \"the announced authorization endpoint\": expected {authorization_endpoint:?} to \
         be answered by this emulator, got {status} {error_type:?}"
    );

    // The token endpoint, driven as a relying party drives it: the code exchange of RFC 6749
    // §4.1.3, in the form encoding that endpoint speaks. The grant is not one this pool issued,
    // so the answer is that endpoint's own OAuth2 error rather than tokens — which is this
    // endpoint answering, and not something else serving the path.
    let token_endpoint = member(&oidc, "TokenEndpoint");
    let exchange = ::http::Request::builder()
        .method("POST")
        .uri(token_endpoint.clone())
        .header("host", authority_of(&token_endpoint))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(format!(
            "grant_type=authorization_code&client_id={client_id}&code=not-a-code\
             &redirect_uri=https%3A%2F%2Fapp.example.test%2Fcallback"
        )))
        .expect("the request builds");
    let answered = emulator.router.dispatch(exchange).await;
    let status = answered.status().as_u16();
    let raw = answered.into_body();
    let body: Value = ::serde_json::from_slice(&raw)
        .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&raw)}));
    assert!(
        status == 200 || body.get("error").is_some(),
        "case \"the announced token endpoint\": expected {token_endpoint:?} to be answered by \
         this emulator's token endpoint, got {status} {body:?}"
    );
}
