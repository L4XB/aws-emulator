// SPDX-License-Identifier: CC0-1.0

//! One `UpdateLifecyclePolicy` request answers the wholesale-versus-partial
//! question about its replacement `PolicyDetails` ONCE: the ordering its cadence
//! is judged by and the configuration its write leaves stored read the same
//! answer, end to end over HTTP.
//!
//! The rule under test: whether a replacement `PolicyDetails` replaces the
//! `[Default policies only]` configuration a policy holds WHOLESALE is decided by
//! the kind of policy whose configuration that structure IS — a default policy's,
//! `UpdateLifecyclePolicyRequest$PolicyDetails` being "The configuration of the
//! lifecycle policy" (`smithy_query(query="doc",
//! shape="UpdateLifecyclePolicyRequest", member="PolicyDetails")`) — so for a
//! default policy every member the replacement omits goes back to the default its
//! own documentation publishes, while for a policy that keeps those members
//! outside the structure (one of the class that "Creates a MultiAvailabilityZone
//! policy", `smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
//! member="PolicyClass")`, which states them in the request body) the replacement
//! speaks for the members it STATES and every other keeps the value stored. A
//! request stating no replacement structure speaks for none of them, so it keeps
//! the whole stored configuration whatever kind of policy it addresses.
//!
//! Every rule an update reads that answer for must read the SAME one, and this
//! pins both of them on one request: the documented ordering between the two
//! cadence members, which an update stating one of them is judged by against the
//! other ("it must be greater than the creation frequency to ensure that the
//! policy retains at least 1 snapshot or AMI at any given time",
//! `smithy_query(query="doc", shape="UpdateLifecyclePolicyRequest",
//! member="RetainInterval")`), and the configuration a later read reports. A
//! request judged against a configuration other than the one it leaves stored
//! would accept a policy whose own reads break the ordering, or refuse one that
//! does not.
//!
//! Each row states BOTH readings — what the service owes if the structure
//! replaces the configuration wholesale and what it owes if the structure speaks
//! only for the members it states — and the test picks the one the kind of policy
//! decides, so a row fails if either rule reads the question the other way. The
//! rows span both kinds of default policy, the class that keeps the
//! configuration in the request body, a classless custom policy, both places a
//! request states the configuration in, a replacement stating one cadence member
//! and a replacement stating none, and both outcomes of the ordering.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-east-1";

/// The one `PolicyClassValues` member (`smithy_query(query="shape",
/// shape="PolicyClassValues")`), the class that "Creates a MultiAvailabilityZone
/// policy".
const MULTI_AVAILABILITY_ZONE_POLICY: &str = "MULTI_AVAILABILITY_ZONE_POLICY";

/// The `DefaultPolicyTypeValues` members, the two kinds of default policy
/// (`smithy_query(query="shape", shape="DefaultPolicyTypeValues")`).
const VOLUME: &str = "VOLUME";
const INSTANCE: &str = "INSTANCE";

/// The `PolicyTypeValues` member a custom snapshot policy manages
/// (`smithy_query(query="shape", shape="PolicyTypeValues")`).
const SNAPSHOT_TYPE: &str = "EBS_SNAPSHOT_MANAGEMENT";

/// The documented default each cadence member takes when a request states none:
/// `CreateInterval` "If you do not specify a value, the default is 1",
/// `RetainInterval` "If you do not specify a value, the default is 7"
/// (`smithy_query(query="doc", shape="UpdateLifecyclePolicyRequest",
/// member="CreateInterval")` / `member="RetainInterval"`).
const CREATE_INTERVAL_DEFAULT: i64 = 1;
const RETAIN_INTERVAL_DEFAULT: i64 = 7;

/// `CopyTags`: "If you do not specify a value, the default is `false`"
/// (`smithy_query(query="doc", shape="UpdateLifecyclePolicyRequest",
/// member="CopyTags")`).
const COPY_TAGS_DEFAULT: bool = false;

/// The modelled client error a refused request is answered with, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// An `ExecutionRoleArn` in the emulator's own account, so `iam:PassRole` is
/// granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
///
/// One per case, because "You can create one MultiAvailabilityZone policy per
/// Region" (`smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
/// member="PolicyClass")`).
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn policy(&self) -> &Value {
        &self.body["Policy"]
    }

    fn policy_id(&self) -> String {
        self.body["PolicyId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["Message"]
            .as_str()
            .or_else(|| self.body["message"].as_str())
            .unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service — what routes the request to dlm.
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
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn create(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

async fn update(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

/// The value at `pointer`, or `Value::Null`.
fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// The exclusion parameters a row stores before its update, as a value both a
/// default policy and a policy of the class admit: `ExcludeTags` is restricted to
/// neither target resource type (`smithy_query(query="shape",
/// shape="Exclusions")`).
fn exclusions() -> Value {
    json!({"ExcludeTags": [{"Key": "skip", "Value": "true"}]})
}

/// The configuration a classless custom snapshot policy is built from
/// (`ResourceTypes`, `TargetTags` and `Schedules`), with `tag` as the single tag
/// identifying the resources it targets.
fn custom_configuration(tag: &str) -> Value {
    json!({
        "PolicyType": SNAPSHOT_TYPE,
        "ResourceTypes": [VOLUME],
        "TargetTags": [{"Key": "backup", "Value": tag}],
        "Schedules": [{
            "Name": "daily",
            "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
            "RetainRule": {"Count": 7},
        }],
    })
}

/// Which KIND of policy a case addresses.
#[derive(Debug, Clone, Copy)]
enum Kind {
    /// A default policy for EBS snapshots.
    DefaultVolume,
    /// A default policy for EBS-backed AMIs — the other kind of default policy,
    /// so the answer is pinned for a default policy rather than for one of them.
    DefaultInstance,
    /// A policy of the MultiAvailabilityZone class, which keeps the members of
    /// that configuration at the request-body level.
    MultiAvailabilityZone,
    /// A custom policy of no class, which holds no member of that configuration
    /// at all.
    Custom,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::DefaultVolume => "a default VOLUME policy",
            Kind::DefaultInstance => "a default INSTANCE policy",
            Kind::MultiAvailabilityZone => "a MultiAvailabilityZone policy",
            Kind::Custom => "a custom policy of no class",
        }
    }

    /// THE RULE: whether a replacement `PolicyDetails` for a policy of this kind
    /// IS that policy's `[Default policies only]` configuration, so stating the
    /// structure replaces it wholesale.
    fn structure_replaces_the_configuration(self) -> bool {
        match self {
            Kind::DefaultVolume | Kind::DefaultInstance => true,
            Kind::MultiAvailabilityZone | Kind::Custom => false,
        }
    }

    /// What makes a create the create of a policy of this kind.
    fn create_members(self) -> Value {
        match self {
            Kind::DefaultVolume => json!({"DefaultPolicy": VOLUME}),
            Kind::DefaultInstance => json!({"DefaultPolicy": INSTANCE}),
            Kind::MultiAvailabilityZone => json!({"PolicyClass": MULTI_AVAILABILITY_ZONE_POLICY}),
            Kind::Custom => json!({"PolicyDetails": custom_configuration("daily")}),
        }
    }
}

/// What the service owes for one request under ONE reading of the question.
#[derive(Debug, Clone)]
enum Outcome {
    /// Accepted, and a later read reports each member at the pointer named,
    /// relative to the policy the read answers.
    Accepted(Vec<(&'static str, Value)>),
    /// Refused by the documented ordering, on the `(CreateInterval,
    /// RetainInterval)` pair the policy would have run on.
    OrderingRefused(i64, i64),
}

/// The ordering refusal this service words, naming both members and the two
/// values the policy would have run on.
fn ordering_refusal(create_interval: i64, retain_interval: i64) -> String {
    format!(
        "The parameter RetainInterval ({retain_interval} days) must be greater than the creation \
         frequency CreateInterval ({create_interval} days) to ensure that the policy retains at \
         least 1 snapshot or AMI at any given time."
    )
}

/// One case: a policy of each listed kind, created holding `created_with`, then
/// patched with `update` — and what the service owes under each reading of the
/// question the patch raises.
struct Row {
    case: &'static str,
    kinds: &'static [Kind],
    /// The request-body members the create states beside the ones its kind needs.
    created_with: Value,
    update: Value,
    /// What is owed if a replacement structure replaces the stored
    /// `[Default policies only]` configuration wholesale.
    wholesale: Outcome,
    /// What is owed if it speaks only for the members it states.
    partial: Outcome,
}

impl Row {
    /// Whether this patch states a replacement structure at all. A patch that
    /// states none speaks for no member of that configuration, so the stored one
    /// survives whatever kind of policy it addresses.
    fn states_a_structure(&self) -> bool {
        self.update.get("PolicyDetails").is_some()
    }
}

/// The cadence pointers a read of a default policy reports.
const CREATE_INTERVAL_AT: &str = "/PolicyDetails/CreateInterval";
const RETAIN_INTERVAL_AT: &str = "/PolicyDetails/RetainInterval";
const COPY_TAGS_AT: &str = "/PolicyDetails/CopyTags";
const EXCLUSIONS_AT: &str = "/PolicyDetails/Exclusions";

/// The table.
fn rows() -> Vec<Row> {
    vec![
        // The WRITE the question decides, on a member every one of these kinds
        // admits: the same patch against a policy whose configuration the
        // structure IS and against one that keeps it in the request body.
        Row {
            case: "a replacement structure saying nothing about the stored CopyTags",
            kinds: &[
                Kind::DefaultVolume,
                Kind::DefaultInstance,
                Kind::MultiAvailabilityZone,
            ],
            created_with: json!({"CopyTags": true}),
            update: json!({"PolicyDetails": {}}),
            wholesale: Outcome::Accepted(vec![(COPY_TAGS_AT, json!(COPY_TAGS_DEFAULT))]),
            partial: Outcome::Accepted(vec![(COPY_TAGS_AT, json!(true))]),
        },
        Row {
            case: "a replacement structure saying nothing about the stored Exclusions",
            kinds: &[
                Kind::DefaultVolume,
                Kind::DefaultInstance,
                Kind::MultiAvailabilityZone,
            ],
            created_with: json!({"Exclusions": exclusions()}),
            update: json!({"PolicyDetails": {}}),
            wholesale: Outcome::Accepted(vec![(EXCLUSIONS_AT, Value::Null)]),
            partial: Outcome::Accepted(vec![(EXCLUSIONS_AT, exclusions())]),
        },
        // And the ORDERING the same question decides, which only a default policy
        // can hold the members of: a replacement stating one interval is judged
        // against the other as the same answer leaves it.
        Row {
            case: "a replacement structure stating a creation frequency the documented \
                   retention default does not exceed, against a stored retention period that \
                   would",
            kinds: &[Kind::DefaultVolume, Kind::DefaultInstance],
            created_with: json!({"CreateInterval": 3, "RetainInterval": 10}),
            update: json!({"PolicyDetails": {"CreateInterval": RETAIN_INTERVAL_DEFAULT}}),
            wholesale: Outcome::OrderingRefused(RETAIN_INTERVAL_DEFAULT, RETAIN_INTERVAL_DEFAULT),
            partial: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(RETAIN_INTERVAL_DEFAULT)),
                (RETAIN_INTERVAL_AT, json!(10)),
            ]),
        },
        Row {
            case: "a replacement structure stating a creation frequency the documented \
                   retention default exceeds",
            kinds: &[Kind::DefaultVolume, Kind::DefaultInstance],
            created_with: json!({"CreateInterval": 3, "RetainInterval": 10}),
            update: json!({"PolicyDetails": {"CreateInterval": 5}}),
            wholesale: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(5)),
                (RETAIN_INTERVAL_AT, json!(RETAIN_INTERVAL_DEFAULT)),
            ]),
            partial: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(5)),
                (RETAIN_INTERVAL_AT, json!(10)),
            ]),
        },
        Row {
            case: "a replacement structure stating a retention period and no creation frequency",
            kinds: &[Kind::DefaultVolume, Kind::DefaultInstance],
            created_with: json!({"CreateInterval": 5, "RetainInterval": 14}),
            update: json!({"PolicyDetails": {"RetainInterval": 12}}),
            wholesale: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(CREATE_INTERVAL_DEFAULT)),
                (RETAIN_INTERVAL_AT, json!(12)),
            ]),
            partial: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(5)),
                (RETAIN_INTERVAL_AT, json!(12)),
            ]),
        },
        Row {
            case: "a replacement structure beside a cadence member stated in the request body, \
                   which is the place that takes effect",
            kinds: &[Kind::DefaultVolume],
            created_with: json!({"CreateInterval": 3, "RetainInterval": 10}),
            update: json!({"PolicyDetails": {}, "RetainInterval": 14}),
            wholesale: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(CREATE_INTERVAL_DEFAULT)),
                (RETAIN_INTERVAL_AT, json!(14)),
            ]),
            partial: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(3)),
                (RETAIN_INTERVAL_AT, json!(14)),
            ]),
        },
        // A patch stating NO replacement structure: nothing speaks for the
        // stored configuration, so it survives — and the ordering is judged
        // against it, not against the documented defaults.
        Row {
            case: "a creation frequency stated in the request body, against a stored retention \
                   period that does not exceed it",
            kinds: &[Kind::DefaultVolume, Kind::DefaultInstance],
            created_with: json!({"CreateInterval": 1, "RetainInterval": 3}),
            update: json!({"CreateInterval": 5}),
            wholesale: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(5)),
                (RETAIN_INTERVAL_AT, json!(RETAIN_INTERVAL_DEFAULT)),
            ]),
            partial: Outcome::OrderingRefused(5, 3),
        },
        Row {
            case: "a creation frequency stated in the request body that only the stored \
                   retention period exceeds",
            kinds: &[Kind::DefaultVolume, Kind::DefaultInstance],
            created_with: json!({"CreateInterval": 1, "RetainInterval": 8}),
            update: json!({"CreateInterval": RETAIN_INTERVAL_DEFAULT}),
            wholesale: Outcome::OrderingRefused(RETAIN_INTERVAL_DEFAULT, RETAIN_INTERVAL_DEFAULT),
            partial: Outcome::Accepted(vec![
                (CREATE_INTERVAL_AT, json!(RETAIN_INTERVAL_DEFAULT)),
                (RETAIN_INTERVAL_AT, json!(8)),
            ]),
        },
        // And the kind that holds no member of that configuration at all: its
        // replacement structure is stored either way, and neither reading has a
        // member to move.
        Row {
            case: "a replacement structure for a policy holding no member of the configuration",
            kinds: &[Kind::Custom],
            created_with: json!({}),
            update: json!({"PolicyDetails": custom_configuration("weekly")}),
            wholesale: Outcome::Accepted(vec![
                ("/PolicyDetails/TargetTags/0/Value", json!("weekly")),
                (COPY_TAGS_AT, Value::Null),
                (EXCLUSIONS_AT, Value::Null),
            ]),
            partial: Outcome::Accepted(vec![
                ("/PolicyDetails/TargetTags/0/Value", json!("weekly")),
                (COPY_TAGS_AT, Value::Null),
                (EXCLUSIONS_AT, Value::Null),
            ]),
        },
    ]
}

/// Assert `answer` is this service's modelled refusal of the ordering, worded for
/// the pair the policy would have run on.
fn assert_ordering_refused(case: &str, answer: &Answer, create_interval: i64, retain_interval: i64) {
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.error_code().ends_with(INVALID_REQUEST_EXCEPTION),
        "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        at(&answer.body, "/Code"),
        json!(INVALID_PARAMETER_CODE),
        "case {case:?}: expected Code {INVALID_PARAMETER_CODE:?}, got {:?}",
        at(&answer.body, "/Code")
    );
    let expected = ordering_refusal(create_interval, retain_interval);
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// The create of a policy of `kind` holding `created_with`, answering its id.
async fn created(
    router: &MultiServiceRouter,
    case: &str,
    kind: Kind,
    created_with: &Value,
) -> String {
    let mut request = json!({
        "ExecutionRoleArn": role_arn(),
        "Description": "the subject of a patch",
        "State": "ENABLED",
    });
    for source in [&kind.create_members(), created_with] {
        for (member, value) in source.as_object().expect("the row states an object") {
            request[member] = value.clone();
        }
    }
    let answer = create(router, request).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {} must be created, got {} with {:?}",
        kind.label(),
        answer.status,
        answer.body
    );
    answer.policy_id()
}

/// RULE — one update asks ONCE whether its replacement `PolicyDetails` replaces
/// the stored `[Default policies only]` configuration wholesale, and the answer is
/// the kind of policy's: the ordering the request's cadence is judged by and the
/// configuration its write leaves stored follow that one answer, so a patch is
/// never judged against a configuration other than the one it leaves behind.
#[tokio::test]
async fn the_cadence_check_and_the_write_read_one_answer() {
    for row in rows() {
        let states_a_structure = row.states_a_structure();
        for &kind in row.kinds {
            let case = format!("{} patched with {}", row.case, kind.label());
            // The one question, asked of the kind: a patch stating no
            // replacement structure speaks for no member of the configuration,
            // and one that states a structure replaces that configuration
            // wholesale only where the structure IS it.
            let replaces_the_configuration =
                states_a_structure && kind.structure_replaces_the_configuration();
            let expected = if replaces_the_configuration {
                row.wholesale.clone()
            } else {
                row.partial.clone()
            };

            let router = emulator();
            let id = created(&router, &case, kind, &row.created_with).await;
            let before = get(&router, &id).await;
            assert_eq!(
                before.status, 200,
                "case {case:?}: the subject policy must be readable, got {} with {:?}",
                before.status, before.body
            );
            let stored = before.policy().clone();

            let answer = update(&router, &id, row.update.clone()).await;
            match expected {
                Outcome::Accepted(reports) => {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: the update must be accepted, got {} with {:?}",
                        answer.status, answer.body
                    );
                    let read = get(&router, &id).await;
                    assert_eq!(
                        read.status, 200,
                        "case {case:?}: the policy must be readable, got {} with {:?}",
                        read.status, read.body
                    );
                    for (pointer, expected) in reports {
                        let actual = at(read.policy(), pointer);
                        assert_eq!(
                            actual, expected,
                            "case {case:?}: expected {pointer} to report {expected:?}, \
                             got {actual:?}"
                        );
                    }
                }
                Outcome::OrderingRefused(create_interval, retain_interval) => {
                    assert_ordering_refused(&case, &answer, create_interval, retain_interval);
                    let after = get(&router, &id).await;
                    assert_eq!(
                        after.policy(),
                        &stored,
                        "case {case:?}: a refused update must leave the stored policy untouched, \
                         got {:?}",
                        after.policy()
                    );
                }
            }
        }
    }
}
