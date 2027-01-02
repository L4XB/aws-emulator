// SPDX-License-Identifier: CC0-1.0

//! The KMS key a Resilience Hub v2 resource names, resolved through the service that owns keys.
//!
//! The rule under test: a `kmsKeyId` is a REFERENCE to a resource another service holds — all
//! the model declares of it is an `@length` of 1..2048, with no pattern
//! (`smithy_query(query="shape", shape="KmsKeyId")`) — so every create that takes one resolves
//! the identifier against the key service BEFORE it writes, and an identifier that service does
//! not resolve is refused 400 `ValidationException` whose message carries the answer that call
//! came back with: the identifier of the answer, then the sentence the key service worded about
//! the key the request named. Nothing is written on that path, so the refused name stays free
//! and the listing does not name it.
//!
//! Two crates have to agree for that to hold — Resilience Hub asks, the key service answers
//! whether the identifier resolves — so the emulator this suite builds mounts this service
//! beside the key service on one engine. That crate is a dev-dependency of this one, so the
//! suite runs in this crate's own integration-test target rather than in the router's, whose
//! single target links every service crate and has to stay inside the link budget.
//!
//! The rows differ along what the rule generalises over: the FORM the identifier takes (a key
//! id, a key ARN, an alias name, an alias ARN, and a value in none of those forms), its length —
//! including the member's `@length` maximum, the value that reaches the lookup at all — whether
//! the key service holds a key for it, and which of the creates that take a `kmsKeyId` carried
//! it.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for, and so the Region the keys and the resources
/// belong to.
const REGION: &str = "us-east-1";

/// The `X-Amz-Target` prefix of the key service's awsJson1_1 wire.
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The modelled Resilience Hub routes this suite drives.
const CREATE_POLICY: &str = "/v2/create-policy";
const LIST_POLICIES: &str = "/v2/list-policies";
const CREATE_SERVICE: &str = "/v2/create-service";
const CREATE_SYSTEM: &str = "/v2/create-system";

/// `KmsKeyId`'s modelled `@length` maximum: the longest identifier a request may carry, which
/// passes this service's own field-format check and so reaches the lookup.
const KMS_KEY_ID_MAX_LENGTH: usize = 2048;

/// How the relayed answer's own identifier is introduced, and what separates it from the
/// sentence the key service worded — the fixed text of this refusal class.
const REQUEST_ID_PREFIX: &str = "KMS RequestId: ";
const REASON_SEPARATOR: &str = " - ";

/// A SigV4 `Authorization` header whose credential scope names `signing_name` in [`REGION`]:
/// what routes the request to the service that signs under that name. The signature itself is
/// never checked, since this router runs with request authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY00000000/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    )
}

/// This service beside the one the rule needs, on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(engine),
    );
    router
}

/// One Resilience Hub v2 restJson1 call, returning `(status, error code, body)`.
async fn resiliencehubv2(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, String, Value) {
    let payload = body
        .map(|value| bytes::Bytes::from(value.to_string()))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://resiliencehub.{REGION}.amazonaws.com{path}"))
        .header("host", format!("resiliencehub.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("resiliencehub"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, code, parsed)
}

/// One call on the key service's awsJson1_1 wire.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{KMS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("kms"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create a symmetric encryption key through the key service's own `CreateKey` and answer its
/// `(key id, key ARN)`.
async fn create_key(router: &MultiServiceRouter, description: &str) -> (String, String) {
    let (status, created) = kms(router, "CreateKey", &json!({"Description": description})).await;
    assert_eq!(
        status, 200,
        "setup: CreateKey expected HTTP 200, got {status} {created:?}"
    );
    let metadata = &created["KeyMetadata"];
    (
        metadata["KeyId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: no KeyMetadata.KeyId in {created:?}"))
            .to_string(),
        metadata["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: no KeyMetadata.Arn in {created:?}"))
            .to_string(),
    )
}

/// Point the alias `alias_name` at the key `key_id`, through the key service's own
/// `CreateAlias`.
async fn create_alias(router: &MultiServiceRouter, alias_name: &str, key_id: &str) {
    let (status, body) = kms(
        router,
        "CreateAlias",
        &json!({"AliasName": alias_name, "TargetKeyId": key_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateAlias for {alias_name:?} expected HTTP 200, got {status} {body:?}"
    );
}

/// The sentence the key service itself words about the identifier `identifier`, read by asking
/// it directly — so the relayed half of the refusal is compared against the ANSWER rather than
/// against a sentence spelled twice.
async fn key_service_sentence(router: &MultiServiceRouter, identifier: &str) -> String {
    let (status, body) = kms(router, "DescribeKey", &json!({"KeyId": identifier})).await;
    assert!(
        status >= 400,
        "setup: DescribeKey for an unresolvable identifier must be refused, got {status} \
         {body:?}"
    );
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no message in {body:?}"))
        .to_string()
}

/// Assert that `body` is the relayed key-lookup refusal whose reason is `sentence`: the fixed
/// text of the class around the identifier of the answer and that sentence, with the id itself
/// read back out rather than asserted literally — it belongs to the call, which is made afresh
/// on every request.
fn assert_relayed_refusal(
    case: &str,
    status: u16,
    code: &str,
    body: &Value,
    sentence: &str,
) -> String {
    assert_eq!(
        (status, code),
        (400, "ValidationException"),
        "case {case:?}: expected a 400 ValidationException, got {status} {code:?} {body:?}"
    );
    let message = body["message"].as_str().unwrap_or_default().to_string();
    let tail = format!("{REASON_SEPARATOR}{sentence}");
    assert!(
        message.starts_with(REQUEST_ID_PREFIX),
        "case {case:?}: expected the message to open {REQUEST_ID_PREFIX:?}, got {message:?}"
    );
    assert!(
        message.ends_with(&tail),
        "case {case:?}: expected the message to end {tail:?}, got {message:?}"
    );
    let request_id = message
        .strip_prefix(REQUEST_ID_PREFIX)
        .and_then(|rest| rest.strip_suffix(&tail))
        .unwrap_or_default()
        .to_string();
    assert!(
        !request_id.is_empty(),
        "case {case:?}: expected the answer's own request id, got {message:?}"
    );
    request_id
}

/// The policy names `ListPolicies` reports, paged to its end.
async fn listed_policy_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut path = LIST_POLICIES.to_string();
        if let Some(token) = &next {
            path.push_str(&format!("?nextToken={token}"));
        }
        let (status, code, body) = resiliencehubv2(router, "GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: listing the policies expected HTTP 200, got {status} {code:?} \
             {body:?}"
        );
        for summary in body["policySummaries"].as_array().cloned().unwrap_or_default() {
            names.push(summary["name"].as_str().unwrap_or_default().to_string());
        }
        match body["nextToken"].as_str() {
            Some(token) => next = Some(token.to_string()),
            None => return names,
        }
    }
}

/// RULE: an identifier the key service does not resolve refuses the create, whatever form that
/// identifier takes, with the answer that lookup came back with — and nothing is written, so
/// the name stays free and the listing does not name it.
#[tokio::test]
async fn a_policy_naming_a_key_nothing_resolves_is_refused_with_the_relayed_answer() {
    let router = emulator();
    // The account holds a key and an alias, so the rows turn on the identifier rather than on
    // an empty key service.
    let (held_key_id, _) = create_key(&router, "the key this account holds").await;
    create_alias(&router, "alias/resiliencehub-suite", &held_key_id).await;

    // (case, the identifier the create named)
    let rows: Vec<(&str, String)> = vec![
        (
            "a value in no identifier form at all",
            "not-a-key-identifier".to_string(),
        ),
        (
            "a value at the member's length maximum",
            "q".repeat(KMS_KEY_ID_MAX_LENGTH),
        ),
        (
            "a key id of the right form that names no key",
            "00000000-0000-0000-0000-000000000000".to_string(),
        ),
        (
            "a key ARN of this account that names no key",
            format!(
                "arn:aws:kms:{REGION}:{}:key/00000000-0000-0000-0000-000000000000",
                engine::emulator_account_id()
            ),
        ),
        (
            "an alias name nothing is held under",
            "alias/no-such-alias".to_string(),
        ),
        (
            "an alias ARN nothing is held under",
            format!(
                "arn:aws:kms:{REGION}:{}:alias/no-such-alias",
                engine::emulator_account_id()
            ),
        ),
    ];

    for (index, (case, identifier)) in rows.into_iter().enumerate() {
        let name = format!("KmsRefusedPolicy{index}");
        let sentence = key_service_sentence(&router, &identifier).await;
        let (status, code, body) = resiliencehubv2(
            &router,
            "POST",
            CREATE_POLICY,
            Some(json!({
                "name": name,
                "availabilitySlo": {"target": 99.95},
                "kmsKeyId": identifier,
            })),
        )
        .await;
        let first_id = assert_relayed_refusal(case, status, &code, &body, &sentence);

        let listed = listed_policy_names(&router, case).await;
        assert!(
            !listed.contains(&name),
            "case {case:?}: a refused create must leave no policy behind, got {listed:?}"
        );

        // The name the refused create asked for is still free: the same name, with no key
        // named at all, is served.
        let (status, code, body) = resiliencehubv2(
            &router,
            "POST",
            CREATE_POLICY,
            Some(json!({
                "name": name,
                "availabilitySlo": {"target": 99.95},
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the refused name must stay free, got {status} {code:?} {body:?}"
        );
        assert_eq!(
            body["policy"]["kmsKeyId"],
            Value::Null,
            "case {case:?}: a policy naming no key reports none, got {:?}",
            body["policy"]
        );

        // The id belongs to the CALL, so a second refusal of the same identifier reports its
        // own.
        let (status, code, body) = resiliencehubv2(
            &router,
            "POST",
            CREATE_POLICY,
            Some(json!({
                "name": format!("{name}Again"),
                "availabilitySlo": {"target": 99.95},
                "kmsKeyId": identifier,
            })),
        )
        .await;
        let second_id = assert_relayed_refusal(case, status, &code, &body, &sentence);
        assert_ne!(
            first_id, second_id,
            "case {case:?}: each lookup reports its own request id, got {first_id:?} twice"
        );
    }
}

/// RULE: the same rule read the other way — every form of identifier the key service DOES
/// resolve is served, and the policy reports the identifier exactly as it was sent.
#[tokio::test]
async fn a_policy_naming_a_key_the_key_service_holds_is_served() {
    let router = emulator();
    let (key_id, key_arn) = create_key(&router, "the key the policies name").await;
    let alias_name = "alias/resiliencehub-policies";
    create_alias(&router, alias_name, &key_id).await;
    let alias_arn = format!(
        "arn:aws:kms:{REGION}:{}:{}",
        engine::emulator_account_id(),
        alias_name
    );

    // (case, the identifier the create named)
    let rows: Vec<(&str, String)> = vec![
        ("the key id", key_id.clone()),
        ("the key ARN", key_arn),
        ("the alias name", alias_name.to_string()),
        ("the alias ARN", alias_arn),
    ];

    for (index, (case, identifier)) in rows.into_iter().enumerate() {
        let (status, code, body) = resiliencehubv2(
            &router,
            "POST",
            CREATE_POLICY,
            Some(json!({
                "name": format!("KmsServedPolicy{index}"),
                "availabilitySlo": {"target": 99.95},
                "kmsKeyId": identifier,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} {code:?} {body:?}"
        );
        assert_eq!(
            body["policy"]["kmsKeyId"].as_str(),
            Some(identifier.as_str()),
            "case {case:?}: expected the identifier as sent, got {:?}",
            body["policy"]
        );
    }
}

/// One row of the create table: why it is here, the route it drives, and the body it words
/// around `(name, identifier)`.
type CreateRow = (&'static str, &'static str, fn(&str, &str) -> Value);

/// RULE: the lookup belongs to the MEMBER, not to one operation: every create that takes a
/// `kmsKeyId` resolves it the same way and is refused with the same relayed answer, and the
/// same call naming the key the account holds is served.
#[tokio::test]
async fn every_create_that_takes_a_key_identifier_resolves_it() {
    let router = emulator();
    let (key_id, _) = create_key(&router, "the key the resources name").await;
    let absent = "not-a-key-identifier";
    let sentence = key_service_sentence(&router, absent).await;

    // (case, the route, the create's body around the identifier it is handed)
    let rows: Vec<CreateRow> = vec![
        ("the policy create", CREATE_POLICY, |name, identifier| {
            json!({
                "name": name,
                "availabilitySlo": {"target": 99.95},
                "kmsKeyId": identifier,
            })
        }),
        ("the service create", CREATE_SERVICE, |name, identifier| {
            json!({
                "name": name,
                "regions": [REGION],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
                "kmsKeyId": identifier,
            })
        }),
        ("the system create", CREATE_SYSTEM, |name, identifier| {
            json!({"name": name, "kmsKeyId": identifier})
        }),
    ];

    for (index, (case, path, build)) in rows.into_iter().enumerate() {
        let (status, code, body) = resiliencehubv2(
            &router,
            "POST",
            path,
            Some(build(&format!("KmsRefused{index}"), absent)),
        )
        .await;
        assert_relayed_refusal(case, status, &code, &body, &sentence);

        let (status, code, body) = resiliencehubv2(
            &router,
            "POST",
            path,
            Some(build(&format!("KmsServed{index}"), &key_id)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the key the account holds must be served, got {status} {code:?} \
             {body:?}"
        );
    }
}
