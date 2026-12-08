// SPDX-License-Identifier: CC0-1.0

//! The ISSUER the tokens of a CloudFormation-deployed user pool announce, against the
//! PROVIDER NAME the same stack publishes for that pool.
//!
//! The rule under test, one level above the deployment that reported it (a stack declaring a
//! pool, an app client and an identity-pool principal-tag mapping, whose ID token announced
//! the emulator's listener address while the stack's `ProviderName` output named the pool):
//!
//! > A user pool's token issuer NAMES THE POOL: every token it mints carries `iss` =
//! > `https://` + the pool's provider name, which is
//! > `cognito-idp.<region>.amazonaws.com/<UserPoolId>` — the pool's own Region and the id
//! > Amazon Cognito minted — whatever endpoint the deploying client reached and whatever
//! > address this emulator is served at. So the string a relying party reads out of a token
//! > is byte-identical to the one the stack published for the provider it registered, and to
//! > the key it must present in a `Logins` map.
//!
//! The provider name is what CloudFormation publishes for the resource: `AWS::Cognito::
//! UserPool`'s "Return values" section gives `ProviderName`, "the provider name of the
//! Amazon Cognito user pool", and `ProviderURL`, "the URL of the provider", which is that
//! same name as an `https` URL. Amazon Cognito Identity's
//! `CognitoIdentityProvider$ProviderName`
//! (`smithy_query(query="shape",shape="CognitoIdentityProvider")`) states its form: "the
//! provider name for an Amazon Cognito user pool. For example:
//! cognito-idp.us-east-1.amazonaws.com/us-east-1_123456789". The `iss` claim itself is token
//! content no model describes; `IssuerConfigurationType.Type` in the user-pools model states
//! the same host form for a pool's issuer URL.
//!
//! The rows differ along what the rule generalises over: the template language (JSON and
//! YAML), the Region the stack deploys in, the intrinsic the provider name is published with
//! (`Fn::GetAtt` and `Fn::Sub`), the endpoint the client dialled, and WHETHER this emulator
//! is served on a port at all — which is what decides where the pool's well-known documents
//! are served, and what the reported deployment varied when it got a listener address in the
//! `iss` claim.
//!
//! What each row asserts is the agreement the rule exists for: both signed tokens of one
//! sign-in announce `https://` + the published provider name, that value is the documented
//! form of the pool's own Region and minted id, the stack's `ProviderURL` is the same URL,
//! and the discovery document this emulator serves for the pool states that issuer and
//! locates a key set this emulator answers, holding the key the tokens name.
//!
//! Two crates have to agree for the rule to hold — CloudFormation provisions the pool and
//! publishes its provider name, Amazon Cognito user pools mint the tokens and serve the
//! documents — so the suite lives here rather than in either of them.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

// The awsQuery form encoder and the XML readers this crate writes ONCE
// (`tests/all/query_wire.rs`).
use super::query_wire::{form_encode, opt_element, outputs_of};
// The compact-JWS claim-set reader this test tree already writes once.
use super::cognito_group_role_mapping::claims_of;

/// How long one `DescribeStacks` poll waits before the next, and how many are made: a
/// stack's status transition is owed on its own clock, so the suite waits for the STATUS
/// rather than for a span, with a deadline generous enough for a loaded host.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLLS: usize = 1200;

/// The user every row signs in, and the password it signs in with.
const USERNAME: &str = "tenant-admin";
const PASSWORD: &str = "Provider#Name42";

/// The two members of `AuthenticationResult` that carry a SIGNED token, both of which
/// announce the minting pool's issuer.
const TOKEN_MEMBERS: [&str; 2] = ["IdToken", "AccessToken"];

/// The paths under a pool's published base its OpenID Connect discovery document and its key
/// set are served at (RFC 8414 §3, and the Amazon Cognito Developer Guide's "Verifying a
/// JSON web token").
const OPENID_CONFIGURATION: &str = "/.well-known/openid-configuration";
const JWKS: &str = "/.well-known/jwks.json";

/// One deployment: the template, where it is deployed and how the client that deploys it
/// addresses this emulator.
struct Row {
    case: &'static str,
    /// The Region every call of the row is signed for, and so the Region of its pool.
    region: &'static str,
    /// The stack name the row deploys under.
    stack: &'static str,
    /// The template body, in the language the row writes it in.
    template: &'static str,
    /// The output key the pool handle is published under.
    pool_output: &'static str,
    /// The output key the pool's provider name is published under.
    provider_name_output: &'static str,
    /// The output key the pool's provider URL is published under.
    provider_url_output: &'static str,
    /// The output key the app client's id is published under.
    client_output: &'static str,
    /// The base URL this emulator reports as its endpoint, or `None` for one served on no
    /// port at all.
    served_base: Option<&'static str>,
    /// The `Host` every call of the row carries — `None` for the service's own published
    /// regional host, resolved at run time from the row's Region.
    dialled_host: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the reported deployment: a JSON stack deployed by a client configured with \
               this emulator's served endpoint",
        region: "us-west-2",
        stack: "provider-name-json",
        template: r#"{
            "Resources": {
                "Pool": {
                    "Type": "AWS::Cognito::UserPool",
                    "Properties": {
                        "UserPoolName": "tenant-directory",
                        "Policies": { "PasswordPolicy": { "MinimumLength": 8 } }
                    }
                },
                "Client": {
                    "Type": "AWS::Cognito::UserPoolClient",
                    "Properties": {
                        "UserPoolId": { "Ref": "Pool" },
                        "ClientName": "tenant-client",
                        "GenerateSecret": false,
                        "ExplicitAuthFlows": [
                            "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                            "ALLOW_REFRESH_TOKEN_AUTH"
                        ]
                    }
                }
            },
            "Outputs": {
                "UserPoolId": { "Value": { "Ref": "Pool" } },
                "ProviderName": { "Value": { "Fn::GetAtt": ["Pool", "ProviderName"] } },
                "ProviderURL": { "Value": { "Fn::GetAtt": ["Pool", "ProviderURL"] } },
                "ClientId": { "Value": { "Ref": "Client" } }
            }
        }"#,
        pool_output: "UserPoolId",
        provider_name_output: "ProviderName",
        provider_url_output: "ProviderURL",
        client_output: "ClientId",
        served_base: Some("https://127.0.0.1:32877"),
        dialled_host: Some("127.0.0.1:32877"),
    },
    Row {
        case: "a YAML stack in another Region, its provider name read with Fn::Sub, deployed \
               through a loopback NAME on another port",
        region: "eu-west-1",
        stack: "provider-name-yaml",
        template: r#"Resources:
  Directory:
    Type: AWS::Cognito::UserPool
    Properties:
      MfaConfiguration: 'OFF'
  SignIn:
    Type: AWS::Cognito::UserPoolClient
    Properties:
      UserPoolId: !Ref Directory
      ClientName: directory-sign-in
      ExplicitAuthFlows:
        - ALLOW_ADMIN_USER_PASSWORD_AUTH
        - ALLOW_REFRESH_TOKEN_AUTH
Outputs:
  PoolHandle:
    Value: !Ref Directory
  Provider:
    Value: !Sub '${Directory.ProviderName}'
  ProviderUrl:
    Value: !Sub '${Directory.ProviderURL}'
  SignInClient:
    Value: !Ref SignIn
"#,
        pool_output: "PoolHandle",
        provider_name_output: "Provider",
        provider_url_output: "ProviderUrl",
        client_output: "SignInClient",
        served_base: Some("https://localhost:9297"),
        dialled_host: Some("localhost:9297"),
    },
    Row {
        case: "a JSON stack deployed by a client that resolves AWS's own hostnames, on an \
               emulator served on no port at all",
        region: "us-east-2",
        stack: "provider-name-unserved",
        template: r#"{
            "Resources": {
                "Pool": { "Type": "AWS::Cognito::UserPool", "Properties": {} },
                "Client": {
                    "Type": "AWS::Cognito::UserPoolClient",
                    "Properties": {
                        "UserPoolId": { "Ref": "Pool" },
                        "ExplicitAuthFlows": [
                            "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                            "ALLOW_REFRESH_TOKEN_AUTH"
                        ]
                    }
                }
            },
            "Outputs": {
                "PoolRef": { "Value": { "Ref": "Pool" } },
                "Provider": { "Value": { "Fn::GetAtt": ["Pool", "ProviderName"] } },
                "ProviderUrl": { "Value": { "Fn::GetAtt": ["Pool", "ProviderURL"] } },
                "ClientRef": { "Value": { "Ref": "Client" } }
            }
        }"#,
        pool_output: "PoolRef",
        provider_name_output: "Provider",
        provider_url_output: "ProviderUrl",
        client_output: "ClientRef",
        served_base: None,
        dialled_host: None,
    },
];

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, and served as the row says. Request authentication
/// is off, as in every other suite here; the in-process call CloudFormation makes signs its
/// request either way (the credential scope is what routes it).
fn build_router(row: &Row) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::
            EmulatedService::new(engine),
    );
    if let Some(base) = row.served_base {
        router.set_url_base(EndpointUrl::parse(base).expect("the row's base URL must parse"));
    }
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which
/// is what routes the request and what each handler reads its Region from. The signature is
/// never checked: this router runs with request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// The `Host` a call of `row` to `service` carries: the endpoint the row's client dialled,
/// and that service's own published regional host for a client that resolves AWS's own
/// hostnames.
fn host_of(row: &Row, service: &str) -> String {
    row.dialled_host
        .map(str::to_string)
        .unwrap_or_else(|| format!("{service}.{}.amazonaws.com", row.region))
}

/// Call one CloudFormation operation over its awsQuery wire, at the endpoint the row dials.
async fn cloudformation(
    router: &MultiServiceRouter,
    row: &Row,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host_of(row, "cloudformation"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", row.region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Amazon Cognito user-pools operation over its awsJson1_1 wire, at the endpoint the
/// row dials, requiring success.
async fn cognito_ok(
    router: &MultiServiceRouter,
    row: &Row,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host_of(row, "cognito-idp"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization("cognito-idp", row.region))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from {operation}, got {status} with body {payload}",
        row.case
    );
    payload
}

/// An ANONYMOUS GET of `url`, addressed at the authority the URL itself names — which is what
/// a relying party does with a locator it read.
async fn fetch(router: &MultiServiceRouter, case: &str, url: &str) -> (u16, Value) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: {url:?} must be an https URL"));
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let response = router
        .dispatch(
            http::Request::builder()
                .method("GET")
                .uri(path)
                .header("host", authority)
                .body(Bytes::new())
                .expect("a well-formed request"),
        )
        .await;
    let status = response.status().as_u16();
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, body)
}

/// Wait for `stack` to report `wanted`, looking again until it does or the deadline passes.
async fn wait_for_stack_status(
    router: &MultiServiceRouter,
    row: &Row,
    stack: &str,
    wanted: &str,
) -> String {
    let mut body = String::new();
    for _ in 0..POLLS {
        let (status, reported) =
            cloudformation(router, row, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: DescribeStacks {stack:?} must answer 200, got {status} with {reported}",
            row.case
        );
        body = reported;
        if opt_element(&body, "StackStatus").as_deref() == Some(wanted) {
            return body;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {:?}: stack {stack:?} never reached {wanted:?}; last answer was {body}",
        row.case
    );
}

/// Deploy the row's template and answer the outputs the completed stack publishes.
async fn deploy(router: &MultiServiceRouter, row: &Row) -> BTreeMap<String, String> {
    let (status, body) = cloudformation(
        router,
        row,
        "CreateStack",
        &[("StackName", row.stack), ("TemplateBody", row.template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateStack must answer 200, got {status} with {body}",
        row.case
    );
    let described = wait_for_stack_status(router, row, row.stack, "CREATE_COMPLETE").await;
    outputs_of(&described)
}

/// One output of a completed stack, or a panic naming the case and the outputs there were.
fn output(outputs: &BTreeMap<String, String>, key: &str, case: &str) -> String {
    outputs
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: expected an output {key:?}, got {outputs:?}"))
        .clone()
}

/// A string member of a document, or a panic naming the case.
fn member(case: &str, document: &Value, name: &str) -> String {
    document[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {name:?} in {document}"))
        .to_string()
}

/// The JOSE header of a compact JWS, read the way [`claims_of`] reads its claim set.
fn header_of(case: &str, token: &str) -> Value {
    let segment = token
        .split('.')
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: a token is a compact JWS, got {token:?}"));
    let mut standard = segment.replace('-', "+").replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    let bytes = aws_smithy_types::base64::decode(&standard)
        .unwrap_or_else(|error| panic!("case {case:?}: a JOSE header is base64url ({error})"));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("case {case:?}: a JOSE header carries JSON ({error})"))
}

/// Create the row's user in the deployed pool, give it a permanent password and sign it in
/// through the deployed app client, answering the `AuthenticationResult`.
async fn signed_in(router: &MultiServiceRouter, row: &Row, pool: &str, client: &str) -> Value {
    cognito_ok(
        router,
        row,
        "AdminCreateUser",
        &json!({ "UserPoolId": pool, "Username": USERNAME, "MessageAction": "SUPPRESS" }),
    )
    .await;
    cognito_ok(
        router,
        row,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": pool,
            "Username": USERNAME,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    cognito_ok(
        router,
        row,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": pool,
            "ClientId": client,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": PASSWORD },
        }),
    )
    .await["AuthenticationResult"]
        .clone()
}

/// Every row: the tokens the deployed pool mints announce `https://` + the provider name the
/// stack published for it, that name is the documented form of the pool's Region and minted
/// id, and the documents a verifier dereferences for the pool are served by this emulator and
/// state that same issuer.
#[tokio::test]
async fn a_deployed_pools_tokens_announce_the_provider_name_the_stack_published() {
    for row in ROWS {
        let case = row.case;
        let router = build_router(row);
        let outputs = deploy(&router, row).await;

        let pool = output(&outputs, row.pool_output, case);
        let client = output(&outputs, row.client_output, case);
        let provider_name = output(&outputs, row.provider_name_output, case);
        let provider_url = output(&outputs, row.provider_url_output, case);

        // The provider name is the documented form of the pool's own Region and the id
        // Amazon Cognito minted, and the provider URL is that same name as an https URL.
        let documented = format!("cognito-idp.{}.amazonaws.com/{pool}", row.region);
        assert_eq!(
            provider_name, documented,
            "case {case:?}: the stack must publish the pool's provider name {documented:?}, \
             got {provider_name:?}"
        );
        let expected_issuer = format!("https://{provider_name}");
        assert_eq!(
            provider_url, expected_issuer,
            "case {case:?}: the provider URL must be the provider name as an https URL \
             ({expected_issuer:?}), got {provider_url:?}"
        );

        // Both signed tokens of one sign-in announce exactly that issuer.
        let result = signed_in(&router, row, &pool, &client).await;
        let mut key_ids = Vec::new();
        for token_member in TOKEN_MEMBERS {
            let token = result[token_member]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a sign-in returns {token_member}"));
            let announced = member(case, &claims_of(token), "iss");
            assert_eq!(
                announced, expected_issuer,
                "case {case:?}: {token_member} must announce iss {expected_issuer:?} — the \
                 provider name the stack published — got {announced:?}"
            );
            key_ids.push(member(case, &header_of(case, token), "kid"));
        }

        // Nothing of the address the deploying client dialled is in the issuer: a relying
        // party pins the provider it registered, and that value cannot move with a listener.
        if let Some(dialled) = row.dialled_host {
            assert!(
                !expected_issuer.contains(dialled),
                "case {case:?}: the issuer must not carry the address the client dialled \
                 ({dialled}), got {expected_issuer:?}"
            );
        }

        // The documents a verifier dereferences for the pool are served by THIS emulator:
        // under the pool's id on the endpoint the deploy reached, and on the documented host
        // for a deployment with no address of its own.
        let served_base = match row.served_base {
            Some(base) => format!("{base}/{pool}"),
            None => expected_issuer.clone(),
        };
        let discovery_url = format!("{served_base}{OPENID_CONFIGURATION}");
        let (status, document) = fetch(&router, case, &discovery_url).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {discovery_url} must be served by this emulator, got {status} \
             with {document}"
        );
        let stated = member(case, &document, "issuer");
        assert_eq!(
            stated, expected_issuer,
            "case {case:?}: the discovery document must state the pool's issuer \
             {expected_issuer:?}, got {stated:?}"
        );
        let jwks_uri = member(case, &document, "jwks_uri");
        assert_eq!(
            jwks_uri,
            format!("{served_base}{JWKS}"),
            "case {case:?}: the key set must sit where this emulator serves the pool's \
             documents, got {jwks_uri:?}"
        );
        let (status, key_set) = fetch(&router, case, &jwks_uri).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {jwks_uri} must be served by this emulator, got {status} with \
             {key_set}"
        );
        let published: Vec<String> = key_set["keys"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a key set holds a keys array, got {key_set}"))
            .iter()
            .map(|key| member(case, key, "kid"))
            .collect();
        for key_id in &key_ids {
            assert!(
                published.contains(key_id),
                "case {case:?}: the key set at {jwks_uri} must hold the key {key_id:?} a token \
                 names, got {published:?}"
            );
        }
    }
}
