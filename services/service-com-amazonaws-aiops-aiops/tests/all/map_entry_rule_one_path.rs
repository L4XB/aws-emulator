// SPDX-License-Identifier: CC0-1.0

//! The ONE map-entry rule, driven through an operation of each half it covers.
//!
//! Two modelled constraint classes never reach the centralized walk — a map entry's KEY,
//! which the walk captures as a path segment of the entry's value, and a value that is
//! itself a COLLECTION, whose own `@length` the walk cannot tell from the enclosing
//! collection's — so the handlers apply them. Both halves are judged by one walk over a
//! shadow value and worded by one clause builder, differing only in what each entry
//! contributes to the walk (a key as a string, an entry's element count) and in which
//! shared sentence words the requirement bundle.
//!
//! This suite drives that single path through an operation of each half: `TagResource`,
//! which accepts only `tags` and therefore reaches the KEY half alone, and
//! `CreateInvestigationGroup` / `UpdateInvestigationGroup`, which carry the one map whose
//! values are a bounded list and therefore reach the VALUE-COLLECTION half. A request
//! breaking one of each is refused with both clauses in one envelope, which is the two
//! halves composing through the one entry point.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! deserialization including the `@httpLabel` path members, the centralized constraint
//! walk and this service's handlers — so what is asserted is what a signed AWS SDK
//! request observes. Nothing about the responses is new: `tests/all/modelled_map_key_constraints.rs`
//! pins each half's rows, and this suite pins that the two still answer through one path.
//!
//! An account holds ONE investigation group per Region, so the rows that need their own
//! group sign for their own Region.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the group the tagging and update rows read and write lives in.
const REGION: &str = "eu-west-1";

/// The Region the `CreateInvestigationGroup` rows sign for: their own, so a refusal can
/// only have come from the rule under test and never from the per-Region group quota.
const CREATE_REGION: &str = "ap-south-1";

/// A role ARN that satisfies the modelled `RoleArn` (`@length` 20..2048, `^arn:.*$`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AIOpsAssistantRole";

/// A key the modelled `ChatbotNotificationChannel` admits
/// (`smithy_query(query="shape",shape="ChatbotNotificationChannel")`: the map's key
/// targets `SNSTopicArn`, `@length` 20..2048, `@pattern` `^arn:.*$`).
const TOPIC_ARN: &str = "arn:aws:sns:eu-west-1:000000000000:ops-topic";

/// An element a `chatbotNotificationChannel` entry's list may hold, satisfying the
/// modelled `ChatConfigurationArn` (`@length` 20..2048, `^arn:.*$`).
const CHAT_CONFIGURATION_ARN: &str =
    "arn:aws:chatbot::000000000000:chat-configuration/slack-channel/ops";

/// The published bounds of a `chatbotNotificationChannel` ENTRY's list
/// (`smithy_query(query="shape",shape="ChatConfigurationArns")`: `@length` 1..5).
const CHAT_ARNS_MIN_LENGTH: usize = 1;
const CHAT_ARNS_MAX_LENGTH: usize = 5;

/// The longest key the modelled `TagKey` admits
/// (`smithy_query(query="shape",shape="TagKey")`: `@length` 1..128).
const TAG_KEY_MAX_LENGTH: usize = 128;

/// The requirements a tag KEY states, as a clause bundles them at the map member, from
/// `TagKey`'s own constraints (`@length` 1..128, `@pattern`
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]+)$`, reported without the anchors a model spells a
/// whole-string match with).
const TAG_KEY_REQUIREMENTS: &[&str] = &[
    "Member must have length less than or equal to 128",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]+)",
];

/// The requirements an entry's value LIST states, from `ChatConfigurationArns`' own
/// `@length` 1..5.
const CHAT_ARNS_REQUIREMENTS: &[&str] = &[
    "Member must have length less than or equal to 5",
    "Member must have length greater than or equal to 1",
];

/// The error code a modelled-constraint refusal carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_aiops_aiops::EmulatedService::new(
        engine,
    ));
    router
}

/// A request signed for `aiops` in `region`, the signal the router routes on.
fn request(
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("aiops.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDAIOPSTEST/20260101/{region}/aiops/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status, error code, `message` and parsed body of one call.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, String, String, Value) {
    let response = router.dispatch(request(region, method, uri, body)).await;
    let status = response.status().as_u16();
    let header_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or(header_type)
        .unwrap_or_default()
        // An error `__type` may be namespaced (`com.amazonaws.aiops#Foo`).
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let message = parsed
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (status, code, message, parsed)
}

/// Percent-encode a value for use as one `@httpLabel` path segment, which is what an SDK
/// does: a non-greedy label may not carry a raw `/`.
fn label(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '/' => "%2F".to_string(),
            ' ' => "%20".to_string(),
            ':' => "%3A".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// One clause of a KEY refusal: the map member, and the bundle its key shape states.
fn key_clause(member: &str, requirements: &[&str]) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Map keys must satisfy constraint: \
         [{}]",
        requirements.join(", ")
    )
}

/// One clause of a map VALUE refusal: the map member, and the bundle its value shape
/// states.
fn value_clause(member: &str, requirements: &[&str]) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Map value must satisfy constraint: \
         [{}]",
        requirements.join(", ")
    )
}

/// The whole message a refusal of one fact states.
fn one_error(clause: String) -> String {
    format!("1 validation error detected: {clause}")
}

/// `size` distinct configuration ARNs, each inside the modelled `ChatConfigurationArn`.
fn chat_configuration_arns(size: usize) -> Vec<String> {
    (0..size)
        .map(|index| format!("{CHAT_CONFIGURATION_ARN}-{index}"))
        .collect()
}

/// A `CreateInvestigationGroup` body carrying `members` beside the required ones.
fn create_body(members: Vec<(&str, Value)>) -> Value {
    let mut body = Map::new();
    body.insert("name".to_string(), json!("map-entry-one-path"));
    body.insert("roleArn".to_string(), json!(ROLE_ARN));
    for (member, value) in members {
        body.insert(member.to_string(), value);
    }
    Value::Object(body)
}

/// Create the one group of `region` and answer its ARN.
async fn create_group(
    router: &MultiServiceRouter,
    region: &str,
    members: Vec<(&str, Value)>,
) -> String {
    let (status, code, message, body) = call(
        router,
        region,
        "POST",
        "/investigationGroups",
        Some(&create_body(members)),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating the group in {region}: expected 201, got {status} / {code} / {message:?}"
    );
    body.get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("creating the group in {region}: no arn in {body:?}"))
        .to_string()
}

/// One row: a request, and the refusal the one rule states for it.
struct Case {
    name: String,
    region: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    expected: String,
}

#[tokio::test]
async fn both_halves_of_the_map_entry_rule_answer_through_one_path() {
    let router = emulator();
    let arn = create_group(&router, REGION, Vec::new()).await;
    let tags_uri = format!("/tags/{}", label(&arn));
    let group_uri = format!("/investigationGroups/{}", label(&arn));

    let mut cases: Vec<Case> = Vec::new();

    // The KEY half, through the operation that reaches it alone: `TagResource` accepts
    // `tags` and nothing else. The rows differ along the constraint broken — each
    // published bound and the character class — and the clause is the key sentence,
    // whatever was broken, because the bundle is the key shape's whole constraint set.
    for (case, key) in [
        ("a key past the published maximum", "k".repeat(TAG_KEY_MAX_LENGTH + 1)),
        ("a key below the published minimum", String::new()),
        ("a key outside the character class", "cost*centre".to_string()),
    ] {
        cases.push(Case {
            name: format!("TagResource with {case}"),
            region: REGION,
            method: "POST",
            uri: tags_uri.clone(),
            body: json!({ "tags": { key: "v" } }),
            expected: one_error(key_clause("tags", TAG_KEY_REQUIREMENTS)),
        });
    }

    // The VALUE-COLLECTION half, through each operation that carries the map whose values
    // are a bounded list. The rows differ along the bound broken and how far past it the
    // entry is.
    for (case, size) in [
        ("an entry one element past the maximum", CHAT_ARNS_MAX_LENGTH + 1),
        ("an entry far past the maximum", CHAT_ARNS_MAX_LENGTH + 20),
        ("an entry below the minimum", CHAT_ARNS_MIN_LENGTH - 1),
    ] {
        let channel = json!({ TOPIC_ARN: chat_configuration_arns(size) });
        cases.push(Case {
            name: format!("CreateInvestigationGroup with {case}"),
            region: CREATE_REGION,
            method: "POST",
            uri: "/investigationGroups".to_string(),
            body: create_body(vec![("chatbotNotificationChannel", channel.clone())]),
            expected: one_error(value_clause(
                "chatbotNotificationChannel",
                CHAT_ARNS_REQUIREMENTS,
            )),
        });
        cases.push(Case {
            name: format!("UpdateInvestigationGroup with {case}"),
            region: REGION,
            method: "PATCH",
            uri: group_uri.clone(),
            body: json!({ "chatbotNotificationChannel": channel }),
            expected: one_error(value_clause(
                "chatbotNotificationChannel",
                CHAT_ARNS_REQUIREMENTS,
            )),
        });
    }

    // One request breaking a half of each: two facts, each worded by its own shared
    // sentence, composed in one envelope that counts them — the two halves meeting at the
    // one entry point, in the order the input declares the members.
    cases.push(Case {
        name: "CreateInvestigationGroup breaking the key half and the value half at once"
            .to_string(),
        region: CREATE_REGION,
        method: "POST",
        uri: "/investigationGroups".to_string(),
        body: create_body(vec![
            ("tags", json!({ "cost*centre": "v" })),
            (
                "chatbotNotificationChannel",
                json!({ TOPIC_ARN: chat_configuration_arns(CHAT_ARNS_MAX_LENGTH + 1) }),
            ),
        ]),
        expected: format!(
            "2 validation errors detected: {}; {}",
            key_clause("tags", TAG_KEY_REQUIREMENTS),
            value_clause("chatbotNotificationChannel", CHAT_ARNS_REQUIREMENTS),
        ),
    });

    for case in cases {
        let Case {
            name,
            region,
            method,
            uri,
            body,
            expected,
        } = case;
        let (status, code, message, _) = call(&router, region, method, &uri, Some(&body)).await;
        assert_eq!(
            status, 400,
            "case {name:?}: expected 400, got {status} / {code} / {message:?}"
        );
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {name:?}: expected {VALIDATION_EXCEPTION}, got {code} / {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {name:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The one path refuses what the two shapes exclude and nothing else: a key inside
    // `TagKey` and an entry on each published bound of its list are accepted and read
    // back, so neither half's walk judges the other's entries.
    let accepted_tags = json!({ "CostCentre-4711": "v" });
    let (status, code, message, _) = call(
        &router,
        REGION,
        "POST",
        &tags_uri,
        Some(&json!({ "tags": accepted_tags.clone() })),
    )
    .await;
    assert_eq!(
        status, 200,
        "tagging with an admitted key: expected 200, got {status} / {code} / {message:?}"
    );

    for (case, size) in [
        ("an entry at the minimum", CHAT_ARNS_MIN_LENGTH),
        ("an entry at the maximum", CHAT_ARNS_MAX_LENGTH),
    ] {
        let arns = chat_configuration_arns(size);
        let (status, code, message, _) = call(
            &router,
            REGION,
            "PATCH",
            &group_uri,
            Some(&json!({ "chatbotNotificationChannel": { TOPIC_ARN: arns.clone() } })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} / {code} / {message:?}"
        );
        let (status, code, message, body) = call(&router, REGION, "GET", &group_uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: reading the group back expected 200, got {status} / {code} / \
             {message:?}"
        );
        assert_eq!(
            body.get("chatbotNotificationChannel")
                .and_then(|channel| channel.get(TOPIC_ARN)),
            Some(&json!(arns)),
            "case {case:?}: expected the stored entry {arns:?}, got {body:?}"
        );
    }

    // The admitted tag key is stored too, read back through the operation that reports a
    // resource's tags.
    let (status, code, message, body) = call(&router, REGION, "GET", &tags_uri, None).await;
    assert_eq!(
        status, 200,
        "listing the tags back: expected 200, got {status} / {code} / {message:?}"
    );
    assert_eq!(
        body.get("tags"),
        Some(&accepted_tags),
        "after the refusals: expected the accepted tag stored, got {body:?}"
    );
}
