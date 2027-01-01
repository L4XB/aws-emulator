// SPDX-License-Identifier: CC0-1.0

//! How the admission of a tag key is COMPOSED — which clause of the `TagKey`
//! shape is asked first and which class answers it — as every operation whose
//! input carries `TagKey`-constrained keys answers it, end to end over HTTP.
//!
//! The rule under test:
//!
//! > A tag key is judged by one composition of the two clauses `TagKey` declares
//! > (`smithy_query(query="shape", shape="TagKey")`: `@length(min: 1, max: 128)`
//! > and `@pattern(^(?!aws:)[a-zA-Z+-=._:/]+$)`): the reserved-prefix clause of
//! > that pattern is asked FIRST and answered as malformed input — HTTP 400 under
//! > the error type `BadRequestException`, stating its reason in the lowercase
//! > `message` member — and only then the rest of what the shape admits, answered
//! > in the calling operation's own `InvalidRequestException` naming the
//! > parameter that carried the key. Every operation carrying such keys asks the
//! > two clauses in that order and answers each in that class, so a key that is
//! > outside the shape on BOTH counts is answered by the prefix clause wherever
//! > it is stated, and a key both clauses admit is applied and read back.
//!
//! The rows differ along which clause refuses (the prefix alone, the rest of the
//! shape alone, both at once, neither), the case of the prefix and the character
//! that puts a key outside the class. Each row is driven through all three
//! operations that carry such keys — `CreateLifecyclePolicy` and `TagResource`
//! carry a `TagMap`, `UntagResource` a `TagKeyList` — so the composition is
//! asserted to be one composition rather than three.
//!
//! Every case goes through the router, so each one exercises routing, the query
//! or body binding of the keys, the member-constraint walk, the handler and the
//! persisted state — the path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every call here is signed for.
const REGION: &str = "us-east-2";

/// The class the reserved-prefix clause is answered in, its status and the text
/// it states. Spelled out here rather than read from the crate, so a wrong
/// constant cannot make this test pass.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;
const RESERVED_TAG_KEY_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// The modelled class the rest of the shape is answered in, its `@httpError`
/// status and the `Code` that class reports (`smithy_query(query="shape",
/// shape="InvalidRequestException")`).
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// The statuses a served `CreateLifecyclePolicy`, `TagResource` and
/// `UntagResource` answer (`OPERATIONS.md`).
const CREATE_POLICY_STATUS: u16 = 200;
const TAG_RESOURCE_STATUS: u16 = 204;
const UNTAG_RESOURCE_STATUS: u16 = 200;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the status, the `x-amzn-errortype` header and the
/// JSON body.
#[derive(Debug)]
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The error shape this answer names, as a restJson1 client resolves it: the
    /// `x-amzn-errortype` header, falling back to the body's `__type`, with any
    /// `namespace#` prefix stripped.
    fn error_shape(&self) -> &str {
        let named = if self.error_type.is_empty() {
            self.body["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        named.rsplit('#').next().unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service in `REGION`; it is what routes a
/// request to dlm.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!("{method} {uri} answered a body that is not JSON ({error}): {bytes:?}")
        })
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// `/tags/{ResourceArn}` for `arn`. The label is a single path segment, so the
/// ARN's `/` is percent-encoded.
fn tags_uri(arn: &str) -> String {
    format!("/tags/{}", arn.replace('/', "%2F"))
}

/// Percent-encode one tag key for the query string: a URI carries ASCII only and
/// a tag key is arbitrary text, so every byte outside the unreserved set is
/// escaped and reaches the handler as the byte the caller sent.
fn encoded(key: &str) -> String {
    let mut encoded = String::new();
    for byte in key.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `DELETE /tags/{arn}?tagKeys=<key>`, naming one key.
fn untag_uri(arn: &str, key: &str) -> String {
    format!("{}?tagKeys={}", tags_uri(arn), encoded(key))
}

/// The role every policy here names: one this account may pass.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// A well-formed `CreateLifecyclePolicy` request, as a client sends it.
fn create_request(description: &str) -> Value {
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": description,
        "State": "ENABLED",
        "PolicyDetails": {
            "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
            "ResourceTypes": ["VOLUME"],
            "TargetTags": [{"Key": "backup", "Value": "daily"}],
            "Schedules": [{
                "Name": "Daily",
                "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS", "Times": ["03:00"]},
                "RetainRule": {"Count": 1},
            }],
        },
    })
}

/// Create one policy, asserting it was accepted, and answer its id and its stored
/// `PolicyArn`.
async fn created_policy(router: &MultiServiceRouter, description: &str) -> (String, String) {
    let created = call(router, "POST", "/policies", Some(create_request(description))).await;
    assert_eq!(
        created.status, CREATE_POLICY_STATUS,
        "case {description:?}: the subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["PolicyId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {description:?}: a create must report a PolicyId, got {:?}",
                created.body
            )
        })
        .to_string();
    let arn = policy(router, &id).await["PolicyArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {description:?}: a policy must report its ARN"))
        .to_string();
    (id, arn)
}

/// The policy `GetLifecyclePolicy` reports for `id`.
async fn policy(router: &MultiServiceRouter, id: &str) -> Value {
    let read = call(router, "GET", &format!("/policies/{id}"), None).await;
    assert_eq!(
        read.status, CREATE_POLICY_STATUS,
        "case {id:?}: the policy must be readable, got {} with {:?}",
        read.status, read.body
    );
    read.body["Policy"].clone()
}

/// The tags the stored policy `id` carries, as a read of it reports them.
async fn stored_tags(router: &MultiServiceRouter, id: &str) -> Value {
    policy(router, id).await["Tags"].clone()
}

/// How many lifecycle policies the calling region holds.
async fn policy_count(router: &MultiServiceRouter) -> usize {
    let listed = call(router, "GET", "/policies", None).await;
    assert_eq!(
        listed.status, CREATE_POLICY_STATUS,
        "the policies must be listable, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["Policies"].as_array().map_or(0, Vec::len)
}

/// Which clause of the shape answers for a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clause {
    /// The reserved-prefix clause, asked first and answered as malformed input.
    ReservedPrefix,
    /// The rest of what the shape admits, answered in the operation's own
    /// modelled client error.
    RestOfTheShape,
    /// Neither: the shape admits the key.
    None,
}

/// One tag key, beside the clause that must answer for it and why it is outside
/// the shape.
struct Row {
    case: &'static str,
    key: &'static str,
    answered_by: Clause,
}

/// The rows: a key the prefix clause alone refuses (in two casings of the
/// prefix), a key only the rest of the shape refuses (a character on each side of
/// what the class admits), a key BOTH refuse — where the composition's order is
/// what decides which class answers — and a key neither refuses.
///
/// The character class of `TagKey`'s `@pattern` is the ASCII letters plus the
/// range from `+` (U+002B) to `=` (U+003D) plus `_` and `.`
/// (`smithy_query(query="shape", shape="TagKey")`), so a space and text outside
/// ASCII both fall outside it, while `team.cost:center` is inside it.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a key the shape admits whole",
            key: "team.cost:center",
            answered_by: Clause::None,
        },
        Row {
            case: "the reserved prefix as a client sends it",
            key: "aws:reserved",
            answered_by: Clause::ReservedPrefix,
        },
        Row {
            case: "the reserved prefix cased apart",
            key: "AwS:reserved",
            answered_by: Clause::ReservedPrefix,
        },
        Row {
            // Inside the reservation's own characters, outside nothing else: the
            // prefix and nothing after it.
            case: "the reserved prefix and nothing after it",
            key: "aws:",
            answered_by: Clause::ReservedPrefix,
        },
        Row {
            case: "a space, which the character class leaves out",
            key: "team name",
            answered_by: Clause::RestOfTheShape,
        },
        Row {
            case: "text outside ASCII, which the character class leaves out",
            key: "ключ",
            answered_by: Clause::RestOfTheShape,
        },
        Row {
            // Outside the shape on BOTH counts: the reserved prefix AND a
            // character the class leaves out. The clause asked first answers.
            case: "the reserved prefix before a space",
            key: "aws:team name",
            answered_by: Clause::ReservedPrefix,
        },
        Row {
            case: "the reserved prefix before text outside ASCII",
            key: "aws:ключ",
            answered_by: Clause::ReservedPrefix,
        },
        Row {
            case: "the reserved prefix cased apart, before a space",
            key: "AWS:team name",
            answered_by: Clause::ReservedPrefix,
        },
    ]
}

/// How a refused parameter is stated: the fixed text, then each parameter and the
/// value it held in braces.
fn invalid_parameters(parameters: &[String]) -> String {
    format!(
        "The following parameter(s) are invalid: {}",
        parameters.join(", ")
    )
}

/// The `Message` a refused key of a `TagMap` produces: the map member
/// subscripted by the entry's key, then the key as the value it held.
fn refused_map_key(key: &str) -> String {
    invalid_parameters(&[format!("Tags[{key}] {{{key}}}")])
}

/// The `Message` the single refused member of a `TagKeyList` produces: the list
/// member subscripted by its 1-based position, then the key.
fn refused_list_key(key: &str) -> String {
    invalid_parameters(&[format!("TagKeys[1] {{{key}}}")])
}

/// Assert `answer` is the malformed-input refusal the reserved-prefix clause is
/// answered in: its status and error type, its reason in the lowercase `message`
/// member, and none of the members a modelled error would have brought.
fn assert_reserved_prefix_answered(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, BAD_REQUEST_STATUS,
        "case {case:?}: expected HTTP {BAD_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_shape(),
        BAD_REQUEST_EXCEPTION,
        "case {case:?}: expected the error type {BAD_REQUEST_EXCEPTION}, got {:?} with {:?}",
        answer.error_type,
        answer.body
    );
    assert_eq!(
        answer.body["message"],
        json!(RESERVED_TAG_KEY_MESSAGE),
        "case {case:?}: expected the message {RESERVED_TAG_KEY_MESSAGE:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["Code"],
        Value::Null,
        "case {case:?}: this class declares no Code member, got {:?}",
        answer.body
    );
}

/// Assert `answer` is the modelled refusal the rest of the shape is answered in,
/// naming the parameter that carried the key as `expected_message` spells it.
fn assert_rest_of_the_shape_answered(case: &str, answer: &Answer, expected_message: &str) {
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_shape(),
        INVALID_REQUEST_EXCEPTION,
        "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?} with {:?}",
        answer.error_type,
        answer.body
    );
    assert_eq!(
        answer.body["Code"],
        json!(INVALID_PARAMETER_CODE),
        "case {case:?}: expected Code {INVALID_PARAMETER_CODE:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["Message"],
        json!(expected_message),
        "case {case:?}: expected Message {expected_message:?}, got {:?}",
        answer.body
    );
}

/// Assert `answer` is the clause `row` expects, with `refused_message` the wording
/// that clause uses for the collection the key arrived in.
fn assert_answered_by(case: &str, answer: &Answer, row: &Row, refused_message: &str) {
    match row.answered_by {
        Clause::ReservedPrefix => assert_reserved_prefix_answered(case, answer),
        Clause::RestOfTheShape => {
            assert_rest_of_the_shape_answered(case, answer, refused_message);
        }
        Clause::None => panic!("case {case:?}: an admitted key is asserted as a success"),
    }
}

/// RULE — the two clauses of the tag-key shape are asked in one order and each is
/// answered in one class, by `TagResource`, `CreateLifecyclePolicy` and
/// `UntagResource` alike: the prefix clause first as malformed input, then the
/// rest of the shape in the operation's own modelled client error. A key outside
/// the shape on both counts is therefore answered by the prefix clause on all
/// three surfaces, and a refused request changes nothing.
#[tokio::test]
async fn every_tag_key_surface_composes_the_two_clauses_alike() {
    let router = emulator();
    let (subject, arn) = created_policy(&router, "the composition subject").await;

    for row in rows() {
        let case = row.case;
        let key = row.key;

        // The tag-setting surface that addresses a stored policy.
        let tags_before = stored_tags(&router, &subject).await;
        let tagged = call(
            &router,
            "POST",
            &tags_uri(&arn),
            Some(json!({"Tags": {key: "value"}})),
        )
        .await;

        // The tag-setting surface that mints a policy holding the tags.
        let policies_before = policy_count(&router).await;
        // `PolicyDescription` is `^[0-9A-Za-z _-]+$`, so the row is named by its
        // key's clause rather than by the key under test.
        let mut request = create_request("tagged at create");
        request["Tags"] = json!({key: "value"});
        let created = call(&router, "POST", "/policies", Some(request)).await;

        if row.answered_by == Clause::None {
            assert_eq!(
                tagged.status, TAG_RESOURCE_STATUS,
                "case {case:?}: expected HTTP {TAG_RESOURCE_STATUS} from TagResource, got {} \
                 with {:?}",
                tagged.status, tagged.body
            );
            assert_eq!(
                stored_tags(&router, &subject).await[key],
                json!("value"),
                "case {case:?}: the tag that was set must be read back from the stored policy"
            );
            assert_eq!(
                created.status, CREATE_POLICY_STATUS,
                "case {case:?}: expected HTTP {CREATE_POLICY_STATUS} from CreateLifecyclePolicy, \
                 got {} with {:?}",
                created.status, created.body
            );
            let minted = created.body["PolicyId"].as_str().unwrap_or_default();
            assert_eq!(
                stored_tags(&router, minted).await[key],
                json!("value"),
                "case {case:?}: the minted policy must report the tag it was created with"
            );
            // And the removing surface admits the key the setting ones admitted,
            // so the tag that was set comes back off again.
            let untagged = call(&router, "DELETE", &untag_uri(&arn, key), None).await;
            assert_eq!(
                untagged.status, UNTAG_RESOURCE_STATUS,
                "case {case:?}: expected HTTP {UNTAG_RESOURCE_STATUS} from UntagResource, got {} \
                 with {:?}",
                untagged.status, untagged.body
            );
            assert_eq!(
                stored_tags(&router, &subject).await[key],
                Value::Null,
                "case {case:?}: the removed key must be absent from the stored policy"
            );
            continue;
        }

        // And the surface that names the keys to REMOVE, where the same shape is
        // carried by a list rather than by a map's keys.
        let untagged = call(&router, "DELETE", &untag_uri(&arn, key), None).await;

        assert_answered_by(
            &format!("TagResource: {case}"),
            &tagged,
            &row,
            &refused_map_key(key),
        );
        assert_answered_by(
            &format!("CreateLifecyclePolicy: {case}"),
            &created,
            &row,
            &refused_map_key(key),
        );
        assert_answered_by(
            &format!("UntagResource: {case}"),
            &untagged,
            &row,
            &refused_list_key(key),
        );

        // One composition, so the three surfaces answer the same class and status
        // for one key — and the modelled half differs only in the parameter it
        // names, which is what the collection the key arrived in decides.
        assert_eq!(
            tagged.error_shape(),
            untagged.error_shape(),
            "case {case:?}: the setting and the removing surface must answer one class, got {:?} \
             and {:?}",
            tagged.error_shape(),
            untagged.error_shape()
        );
        assert_eq!(
            tagged.error_shape(),
            created.error_shape(),
            "case {case:?}: both setting surfaces must answer one class, got {:?} and {:?}",
            tagged.error_shape(),
            created.error_shape()
        );
        assert_eq!(
            tagged.status, created.status,
            "case {case:?}: both setting surfaces must answer one status, got {} and {}",
            tagged.status, created.status
        );
        assert_eq!(
            tagged.status, untagged.status,
            "case {case:?}: the setting and the removing surface must answer one status, got {} \
             and {}",
            tagged.status, untagged.status
        );

        // And a refused request changes nothing: no tag set or removed, no policy
        // minted.
        assert_eq!(
            stored_tags(&router, &subject).await,
            tags_before,
            "case {case:?}: a refused tag call must leave the stored tags at {tags_before:?}"
        );
        assert_eq!(
            policy_count(&router).await,
            policies_before,
            "case {case:?}: a refused create must store no policy, so the region must still hold \
             {policies_before} of them"
        );
    }
}
