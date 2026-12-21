// SPDX-License-Identifier: CC0-1.0

//! The ID TOKEN of an OpenID Connect identity provider a cluster's control plane
//! ASSOCIATED, presented at the Kubernetes API server that cluster publishes.
//!
//! The rule under test: **a cluster whose control plane associated an OIDC identity
//! provider authenticates an ID token that provider really SIGNED — verified against the
//! key set the issuer publishes — as the username the configuration's `usernameClaim`
//! names under its `usernamePrefix` and in the groups its `groupsClaim` names under its
//! `groupsPrefix`, and what that identity may then do is decided by the cluster's own RBAC
//! objects over exactly those names: a `ClusterRoleBinding` of the token's groups to the
//! published `view` ClusterRole admits a LIST of a collection and leaves a CREATE of it
//! forbidden, naming the user, the verb and the resource. A value that provider did not
//! sign, and one of an issuer the control plane never associated, authenticate NOBODY.**
//!
//! Two crates have to agree for that to hold — Amazon Cognito mints the ID token and
//! publishes the key set it is verified against, Amazon EKS associates the provider and
//! serves the cluster's API — so the suite lives here rather than in either of them. The
//! token is a real sign-in of a real user of a real user pool of this emulator, so what is
//! asserted is what a client holding a provider's own ID token observes.
//!
//! The rows differ along what the rule generalises over: which claim the username is read
//! from and which prefix it carries (defaulted to the issuer URL, the `email` claim that
//! carries none, and prefixing disabled), whether a groups prefix is stated, whether the
//! configuration requires a claim, the verb the RBAC decision is taken on, and — for the
//! refusals — which part of the presented value is not the issuer's.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_pod_identity_credentials_are_scoped_to_the_role::{
    kubernetes_client, provisioned_kubeconfig, served_origin, Kubeconfig,
};
use crate::eks_wire::{account_kubernetes_bearer_token, cluster_body, eks, REGION};

/// The stack the runtime's worker threads are given: the published cluster's own listener
/// is driven on it, as the sibling EKS suites of this target give it.
const STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a polled condition is given before the case fails, and how often it is looked
/// at again. Generous: the spans these cases wait out are the service's own.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace the RBAC decisions below are taken in, and the collection they are taken
/// on: the core group's ConfigMaps, which the published `view` ClusterRole may read and may
/// not write.
const NAMESPACE: &str = "default";

/// The subnets the host cluster is placed in.
const SUBNETS: [&str; 2] = ["subnet-0a1b2c3d", "subnet-1a2b3c4d"];

/// The password the pool's user signs in with, and the key every setup call is signed with.
const USER_PASSWORD: &str = "Sim2Real-Passw0rd!";
const SETUP_KEY_ID: &str = "AKIDEXAMPLE";

/// One answer of a call to a service of this router.
struct Answer {
    status: u16,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// One `awsJson1_1` call to Amazon Cognito's user-pool API.
fn cognito(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    operation: &str,
    body: &Value,
) -> Answer {
    let host = format!("cognito-idp.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.clone())
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={SETUP_KEY_ID}/20260101/{REGION}/cognito-idp/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon Cognito request");
    let response = runtime.block_on(router.dispatch(request));
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// The same call, asserted to have been served.
fn cognito_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    operation: &str,
    body: &Value,
) -> Value {
    let answered = cognito(router, runtime, operation, body);
    assert_eq!(
        answered.status,
        200,
        "setup: {operation} must be served, got {} with {}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One user pool of this emulator with one app client, one group and one signed-in user:
/// the issuer it publishes, the client its tokens are issued for, the group the user is in
/// and the ID TOKEN of that sign-in.
struct Provider {
    issuer: String,
    client_id: String,
    group: String,
    email: String,
    subject: String,
    id_token: String,
}

/// Create that pool and sign its user in.
///
/// The issuer is the one Amazon Cognito publishes for a user pool —
/// `https://cognito-idp.<region>.amazonaws.com/<UserPoolId>` — which is also the `iss` claim
/// of the tokens it mints and the base its key set is published under, so the association
/// below names the pool's own address rather than a value this suite invented.
fn signed_in_provider(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    name: &str,
) -> Provider {
    let pool = cognito_ok(
        router,
        runtime,
        "CreateUserPool",
        &json!({ "PoolName": name }),
    );
    let pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateUserPool must report an Id, got {pool}"))
        .to_string();
    let client = cognito_ok(
        router,
        runtime,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": ["ADMIN_NO_SRP_AUTH"],
        }),
    );
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateUserPoolClient must report a ClientId: {client}"))
        .to_string();
    let group = format!("{name}-viewers");
    cognito_ok(
        router,
        runtime,
        "CreateGroup",
        &json!({ "UserPoolId": pool_id, "GroupName": group }),
    );
    let username = format!("{name}-user");
    let email = format!("{username}@example.com");
    let created = cognito_ok(
        router,
        runtime,
        "AdminCreateUser",
        &json!({
            "UserPoolId": pool_id,
            "Username": username,
            "UserAttributes": [
                { "Name": "email", "Value": email },
                { "Name": "email_verified", "Value": "true" },
            ],
        }),
    );
    // The SUBJECT the pool gave that user, which is the `sub` claim of every token it mints
    // for them — read from the service that owns it rather than out of the token.
    let subject = created["User"]["Attributes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|attribute| attribute["Name"] == json!("sub"))
        .and_then(|attribute| attribute["Value"].as_str())
        .unwrap_or_else(|| panic!("setup: the created user carries a sub attribute: {created}"))
        .to_string();
    cognito_ok(
        router,
        runtime,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": pool_id,
            "Username": username,
            "Password": USER_PASSWORD,
            "Permanent": true,
        }),
    );
    cognito_ok(
        router,
        runtime,
        "AdminAddUserToGroup",
        &json!({ "UserPoolId": pool_id, "Username": username, "GroupName": group }),
    );
    let signed_in = cognito_ok(
        router,
        runtime,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": USER_PASSWORD },
        }),
    );
    let id_token = signed_in["AuthenticationResult"]["IdToken"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the sign-in must mint an IdToken, got {signed_in}"))
        .to_string();
    Provider {
        issuer: format!("https://cognito-idp.{REGION}.amazonaws.com/{pool_id}"),
        client_id,
        group,
        email,
        subject,
        id_token,
    }
}

/// `AssociateIdentityProviderConfig` for the issuer `issuer` and the client `client_id` on
/// `cluster`, with the claim members `members` states beside them — then wait for the
/// association to complete, which is when the cluster trusts the issuer.
fn associated(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    cluster: &str,
    name: &str,
    issuer: &str,
    client_id: &str,
    members: Value,
) {
    let mut oidc = json!({
        "identityProviderConfigName": name,
        "issuerUrl": issuer,
        "clientId": client_id,
    });
    if let (Some(oidc), Some(members)) = (oidc.as_object_mut(), members.as_object()) {
        for (member, value) in members {
            oidc.insert(member.clone(), value.clone());
        }
    }
    let associated = eks(
        router,
        runtime,
        "POST",
        &format!("/clusters/{cluster}/identity-provider-configs/associate"),
        Some(json!({ "oidc": oidc })),
    );
    assert_eq!(
        associated.status, 200,
        "setup: the association of {name:?} must be accepted, got {associated:?}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = eks(
            router,
            runtime,
            "POST",
            &format!("/clusters/{cluster}/identity-provider-configs/describe"),
            Some(json!({
                "identityProviderConfig": { "type": "oidc", "name": name },
            })),
        );
        if described.body["identityProviderConfig"]["oidc"]["status"] == json!("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the clock owes {name:?} ACTIVE, got {described:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// One request to the cluster's published Kubernetes API address presenting `bearer`.
fn dial(
    client: &reqwest::blocking::Client,
    origin: &str,
    case: &str,
    method: &str,
    path: &str,
    bearer: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let verb = reqwest::Method::from_bytes(method.as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: {method:?} must be a method: {error}"));
    let mut request = client
        .request(verb, format!("{origin}{path}"))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {bearer}"));
    if let Some(body) = body {
        request = request.body(body.to_string());
    }
    let response = request.send().unwrap_or_else(|error| {
        panic!("case {case:?}: {method} {path} must reach the published endpoint: {error}")
    });
    let status = response.status().as_u16();
    let text = response.text().unwrap_or_default();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// The identity the API server reports about the holder of `bearer`: `status.userInfo` of a
/// `SelfSubjectReview`, which every authenticated client may create.
fn reported_identity(
    client: &reqwest::blocking::Client,
    origin: &str,
    case: &str,
    bearer: &str,
) -> Value {
    let (status, body) = dial(
        client,
        origin,
        case,
        "POST",
        "/apis/authentication.k8s.io/v1/selfsubjectreviews",
        bearer,
        Some(&json!({
            "apiVersion": "authentication.k8s.io/v1",
            "kind": "SelfSubjectReview",
        })),
    );
    assert_eq!(
        status, 201,
        "case {case:?}: the API server must report who the token speaks for, got {status} with \
         {body}"
    );
    body["status"]["userInfo"].clone()
}

/// The two services the rule spans, over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These rows exercise handler behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::
            EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_eks_awswesleyfrontend::EmulatedService::new(engine),
    );
    router
}

/// A runtime carrying the IO driver the cluster's own listener is opened on.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(STACK_SIZE)
        .enable_all()
        .build()
        .expect("a runtime with the IO driver")
}

/// The cluster of this suite, created and provisioned.
fn provisioned_cluster(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    name: &str,
) -> Kubeconfig {
    let subnets: Vec<String> = SUBNETS.iter().map(|subnet| (*subnet).to_string()).collect();
    let created = eks(
        router,
        runtime,
        "POST",
        "/clusters",
        Some(cluster_body(name, &subnets)),
    );
    assert_eq!(
        created.status, 200,
        "setup: the cluster {name:?} must be created, got {created:?}"
    );
    provisioned_kubeconfig(router, runtime, name)
}

#[test]
fn an_associated_providers_id_token_authenticates_and_is_governed_by_the_clusters_rbac() {
    let runtime = runtime();
    let router = emulator();
    let cluster = "oidc-governed";
    let config = provisioned_cluster(&router, &runtime, cluster);
    let origin = served_origin(&config);
    let client = kubernetes_client(&config);
    let provider = signed_in_provider(&router, &runtime, "governed");
    let case = "an ID token of the associated provider, bound to the view role";
    associated(
        &router,
        &runtime,
        cluster,
        "corporate",
        &provider.issuer,
        &provider.client_id,
        json!({ "usernameClaim": "email", "groupsClaim": "cognito:groups" }),
    );

    // The cluster's administrator binds the token's GROUP to the published `view`
    // ClusterRole, which is what an operator does once a provider is associated.
    let (created, body) = dial(
        &client,
        &origin,
        case,
        "POST",
        "/apis/rbac.authorization.k8s.io/v1/clusterrolebindings",
        &account_kubernetes_bearer_token(),
        Some(&json!({
            "apiVersion": "rbac.authorization.k8s.io/v1",
            "kind": "ClusterRoleBinding",
            "metadata": { "name": "oidc-viewers" },
            "roleRef": {
                "apiGroup": "rbac.authorization.k8s.io",
                "kind": "ClusterRole",
                "name": "view",
            },
            "subjects": [{
                "apiGroup": "rbac.authorization.k8s.io",
                "kind": "Group",
                "name": provider.group,
            }],
        })),
    );
    assert_eq!(
        created, 201,
        "case {case:?}: the binding must be created, got {created} with {body}"
    );

    // The identity the API server serves that token as: the username the configuration's
    // claim names, and the group the provider's own claim carries.
    let identity = reported_identity(&client, &origin, case, &provider.id_token);
    assert_eq!(
        identity["username"],
        json!(provider.email),
        "case {case:?}: expected the username the configuration names, got {identity}"
    );
    assert!(
        identity["groups"]
            .as_array()
            .is_some_and(|groups| groups.contains(&json!(provider.group))),
        "case {case:?}: expected the token's group among the identity's, got {identity}"
    );

    // (the case, the method, the body, the status the bound role decides)
    let rows: [(&str, &str, Option<Value>, u16); 2] = [
        ("a read the view role admits", "GET", None, 200),
        (
            "a write the view role does not admit",
            "POST",
            Some(json!({
                "apiVersion": "v1",
                "kind": "ConfigMap",
                "metadata": { "name": "written-by-oidc" },
                "data": { "key": "value" },
            })),
            403,
        ),
    ];
    for (row, method, manifest, expected) in rows {
        let (status, body) = dial(
            &client,
            &origin,
            row,
            method,
            &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
            &provider.id_token,
            manifest.as_ref(),
        );
        assert_eq!(
            status, expected,
            "case {row:?}: expected {expected} for the bound identity, got {status} with {body}"
        );
        if expected == 403 {
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                format!(
                    "configmaps is forbidden: User \"{}\" cannot create resource \"configmaps\" \
                     in API group \"\" in the namespace \"{NAMESPACE}\"",
                    provider.email
                ),
                "case {row:?}: the refusal names the user, the verb and the resource, got {body}"
            );
        }
    }
}

#[test]
fn the_identity_an_id_token_names_is_the_one_its_configuration_states() {
    let runtime = runtime();
    let router = emulator();
    let cluster = "oidc-claims";
    let config = provisioned_cluster(&router, &runtime, cluster);
    let origin = served_origin(&config);
    let client = kubernetes_client(&config);

    // (the case, the claim members the configuration states, whether the username is the
    // `sub` claim under the issuer's own prefix, whether the groups carry the `oidc:`
    // prefix) — one provider per row, since a configuration is found by the issuer whose
    // tokens it trusts. Source for every rule: `OidcIdentityProviderConfigRequest`'s own
    // members (`smithy_query(query="shape",shape="OidcIdentityProviderConfigRequest")`).
    let rows: [(&str, Value, bool, bool); 3] = [
        (
            "no claim members at all: the username is sub under the issuer prefix",
            json!({}),
            true,
            false,
        ),
        (
            "the email claim, which carries no prefix of its own, with prefixed groups",
            json!({
                "usernameClaim": "email",
                "groupsClaim": "cognito:groups",
                "groupsPrefix": "oidc:",
            }),
            false,
            true,
        ),
        (
            "prefixing disabled, with a claim the configuration requires",
            json!({
                "usernameClaim": "email",
                "usernamePrefix": "-",
                "groupsClaim": "cognito:groups",
                "requiredClaims": { "token_use": "id" },
            }),
            false,
            false,
        ),
    ];
    for (index, (case, members, subject_under_the_issuer, prefixed_groups)) in
        rows.into_iter().enumerate()
    {
        let provider = signed_in_provider(&router, &runtime, &format!("claims-{index}"));
        associated(
            &router,
            &runtime,
            cluster,
            &format!("provider-{index}"),
            &provider.issuer,
            &provider.client_id,
            members,
        );
        let identity = reported_identity(&client, &origin, case, &provider.id_token);
        let expected = match subject_under_the_issuer {
            true => format!("{}#{}", provider.issuer, provider.subject),
            false => provider.email.clone(),
        };
        assert_eq!(
            identity["username"],
            json!(expected),
            "case {case:?}: expected the username {expected:?}, got {identity}"
        );
        let groups: Vec<String> = identity["groups"]
            .as_array()
            .map(|groups| {
                groups
                    .iter()
                    .filter_map(|group| group.as_str().map(str::to_string))
                    .filter(|group| group != "system:authenticated")
                    .collect()
            })
            .unwrap_or_default();
        let expected_groups: Vec<String> = match (subject_under_the_issuer, prefixed_groups) {
            // The row that states no groups claim names no group of the provider's.
            (true, _) => Vec::new(),
            (false, true) => vec![format!("oidc:{}", provider.group)],
            (false, false) => vec![provider.group.clone()],
        };
        assert_eq!(
            groups, expected_groups,
            "case {case:?}: expected the groups the configuration names, got {identity}"
        );
    }
}

#[test]
fn a_value_the_associated_provider_did_not_sign_authenticates_nobody() {
    let runtime = runtime();
    let router = emulator();
    let cluster = "oidc-refused";
    let config = provisioned_cluster(&router, &runtime, cluster);
    let origin = served_origin(&config);
    let client = kubernetes_client(&config);
    let provider = signed_in_provider(&router, &runtime, "refused");
    associated(
        &router,
        &runtime,
        cluster,
        "corporate",
        &provider.issuer,
        &provider.client_id,
        json!({ "usernameClaim": "email", "groupsClaim": "cognito:groups" }),
    );
    // A pool of this emulator the cluster was NEVER associated with: its tokens are signed
    // by an issuer no configuration of this cluster carries.
    let stranger = signed_in_provider(&router, &runtime, "stranger");
    // ... one whose configuration names ANOTHER client, so its tokens are issued for an
    // audience that configuration does not name ...
    let other_audience = signed_in_provider(&router, &runtime, "other-audience");
    associated(
        &router,
        &runtime,
        cluster,
        "other-audience",
        &other_audience.issuer,
        &format!("{}-not-this-one", other_audience.client_id),
        json!({}),
    );
    // ... and one whose configuration REQUIRES a claim the provider's tokens do not carry.
    let unmatched_claim = signed_in_provider(&router, &runtime, "unmatched-claim");
    associated(
        &router,
        &runtime,
        cluster,
        "unmatched-claim",
        &unmatched_claim.issuer,
        &unmatched_claim.client_id,
        json!({ "requiredClaims": { "tenant": "platform" } }),
    );

    let segments: Vec<&str> = provider.id_token.split('.').collect();
    let [header, claims, signature] = segments.as_slice() else {
        panic!("setup: an ID token is three segments, got {}", provider.id_token);
    };
    // The same token with its SIGNATURE replaced by another token's — a signature of the
    // right shape that these bytes were not signed with.
    let other_signature = stranger
        .id_token
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_string();
    let forged = format!("{header}.{claims}.{other_signature}");
    // ... and the same token with another token's CLAIM SET in place of its own, which is
    // what a holder who wants another identity presents: a claim set these bytes were not
    // signed with.
    let other_claims = stranger
        .id_token
        .split('.')
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let rewritten = format!("{header}.{other_claims}.{signature}");

    // (the case, the value presented)
    let rows: [(&str, String); 6] = [
        ("a signature the issuer did not produce", forged),
        ("a claim set these bytes were not signed with", rewritten),
        (
            "a token of a provider the cluster was never associated with",
            stranger.id_token.clone(),
        ),
        (
            "a token issued for an audience the configuration does not name",
            other_audience.id_token.clone(),
        ),
        (
            "a token carrying none of the claims the configuration requires",
            unmatched_claim.id_token.clone(),
        ),
        (
            "a value that is no token at all",
            "not-a-json-web-token".to_string(),
        ),
    ];
    for (case, presented) in rows {
        let (status, body) = dial(
            &client,
            &origin,
            case,
            "GET",
            &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
            &presented,
            None,
        );
        assert_eq!(
            status, 401,
            "case {case:?}: expected the request to authenticate nobody, got {status} with {body}"
        );
    }

    // And the token the provider DID sign authenticates, which is what makes the rows above
    // about the value presented rather than about the cluster refusing everything.
    let identity = reported_identity(
        &client,
        &origin,
        "the provider's own ID token",
        &provider.id_token,
    );
    assert_eq!(
        identity["username"],
        json!(provider.email),
        "case \"the provider's own ID token\": expected the username the configuration names, \
         got {identity}"
    );
}
