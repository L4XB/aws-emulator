// SPDX-License-Identifier: CC0-1.0

//! Where a policy may create the snapshots of the resources it targets, end to
//! end over HTTP.
//!
//! The rule under test: a schedule's creation destination has to be one the
//! location of the policy's targeted resources allows, and a create or an update
//! stating a destination that location rules out is refused with
//! `InvalidRequestException` (HTTP 400, `Code` `InvalidParameter`) before
//! anything is stored or changed.
//!
//! The sentences are `CreateRule$Location`'s own (`smithy_query(query="doc",
//! shape="CreateRule", member="Location")`): "The allowed destinations depend on
//! the location of the targeted resources. If the policy targets resources in a
//! Region, then you must create snapshots in the same Region as the source
//! resource. If the policy targets resources in a Local Zone, you can create
//! snapshots in the same Local Zone or in its parent Region. If the policy
//! targets resources on an Outpost, then you can create snapshots on the same
//! Outpost or in its parent Region." Where the resources live is what
//! `PolicyDetails$ResourceLocations` states ("If the source resources are located
//! in a Region, specify `CLOUD` ... in a Local Zone, specify `LOCAL_ZONE` ... on
//! an Outpost ... specify `OUTPOST`", `smithy_query(query="doc",
//! shape="PolicyDetails", member="ResourceLocations")`). Nothing in the model
//! expresses the pairing — it relates two members of one configuration.
//!
//! The table spans the class rather than the configuration an issue cited:
//!
//! * EVERY `ResourceLocationValues` member against EVERY `LocationValues` member
//!   (`smithy_query(query="shape", shape="ResourceLocationValues")` and
//!   `smithy_query(query="shape", shape="LocationValues")`) — the nine pairs, so
//!   each sentence is exercised on the destination it allows, on the parent
//!   Region it allows and on the destination it rules out;
//! * a schedule that states no destination, which asks for the member's
//!   documented default (`CLOUD`), and a configuration that states no resource
//!   location, which states nothing for a destination to be judged against;
//! * each row through both write paths (the create and the update, which run the
//!   one rule) and at two positions of `Schedules` (`@length(min: 1, max: 4)`),
//!   beside a schedule that states no destination of its own;
//! * a policy whose type may not state the members at all, which is refused for
//!   the member rather than for these sentences.
//!
//! Every refusal is checked to have stored and changed nothing, and every
//! accepted configuration is read back through `GetLifecyclePolicy`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-east-1";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// Every `LocationValues` member — the destinations a schedule can state
/// (`smithy_query(query="shape", shape="LocationValues")`).
const LOCATION_VALUES: [&str; 3] = ["CLOUD", "OUTPOST_LOCAL", "LOCAL_ZONE"];

/// Every `ResourceLocationValues` member — where a policy can say its targeted
/// resources live (`smithy_query(query="shape",
/// shape="ResourceLocationValues")`).
const RESOURCE_LOCATION_VALUES: [&str; 3] = ["CLOUD", "OUTPOST", "LOCAL_ZONE"];

/// The in-Region destination, which `CreateRule$Location` documents as the
/// default and as the parent Region of a Local Zone and of an Outpost.
const IN_REGION_LOCATION: &str = "CLOUD";

/// The documented sentence each `ResourceLocationValues` member's own bullet
/// states, which is the fixed text of the refusal for a destination that bullet
/// rules out.
const SENTENCES: [(&str, &str); 3] = [
    (
        "CLOUD",
        "If the policy targets resources in a Region, then you must create snapshots in the same \
         Region as the source resource.",
    ),
    (
        "LOCAL_ZONE",
        "If the policy targets resources in a Local Zone, you can create snapshots in the same \
         Local Zone or in its parent Region.",
    ),
    (
        "OUTPOST",
        "If the policy targets resources on an Outpost, then you can create snapshots on the same \
         Outpost or in its parent Region.",
    ),
];

/// The name the schedule under test carries, so a refusal can be seen to blame
/// it and not another schedule of the same policy.
const SUBJECT_SCHEDULE: &str = "under-test";

/// The name the schedule beside it carries.
const OTHER_SCHEDULE: &str = "beside-it";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,4}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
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

async fn create(router: &MultiServiceRouter, description: &str, details: Value) -> Answer {
    let spelled: String = description
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect();
    let request = json!({
        "ExecutionRoleArn": role_arn(),
        "Description": spelled,
        "State": "ENABLED",
        "PolicyDetails": details,
    });
    call(router, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

async fn update(router: &MultiServiceRouter, id: &str, details: Value) -> Answer {
    call(
        router,
        "PATCH",
        &format!("/policies/{id}"),
        Some(json!({"PolicyDetails": details})),
    )
    .await
}

/// How many policies the store holds, read through `GetLifecyclePolicies`.
async fn policy_count(router: &MultiServiceRouter) -> usize {
    call(router, "GET", "/policies", None).await.body["Policies"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A complete custom EBS snapshot policy configuration carrying `schedules`.
/// Both members under test are "[Custom snapshot policies only]" /
/// "[Custom snapshot and AMI policies only]" (`smithy_query(query="shape",
/// shape="CreateRule")` and `smithy_query(query="shape", shape="PolicyDetails")`),
/// so every row configures a snapshot policy. `resource_location` is where the
/// policy says its targeted resources live, stated only when the row states one.
fn snapshot_details(resource_location: Option<&str>, schedules: Vec<Value>) -> Value {
    let mut details = json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": schedules,
    });
    if let Some(location) = resource_location {
        details["ResourceLocations"] = json!([location]);
    }
    details
}

/// One schedule: a daily creation rule creating snapshots in `location` (stated
/// only when the row states one) and count-based retention.
fn schedule(name: &str, location: Option<&str>) -> Value {
    let mut create_rule = json!({"Interval": 24, "IntervalUnit": "HOURS"});
    if let Some(location) = location {
        create_rule["Location"] = json!(location);
    }
    json!({
        "Name": name,
        "CreateRule": create_rule,
        "RetainRule": {"Count": 2},
    })
}

/// What the service owes one request.
#[derive(Debug, Clone)]
enum Owed {
    /// The destination is one the location of the targeted resources allows, or
    /// one of the two members was not stated at all, so the configuration is
    /// applied.
    Accepted,
    /// Refused, naming the destination the schedule stated, the location the
    /// policy stated and that location's own documented sentence.
    Refused {
        location: &'static str,
        resource_location: &'static str,
    },
}

/// The sentence the bullet for `resource_location` states.
fn sentence_for(resource_location: &str) -> &'static str {
    SENTENCES
        .iter()
        .find(|(location, _)| *location == resource_location)
        .map(|(_, sentence)| *sentence)
        .unwrap_or_else(|| panic!("this test states no sentence for {resource_location:?}"))
}

/// One row: where the policy says its resources live, the destination the
/// schedule under test creates in, and what the service owes.
struct DestinationCase {
    case: String,
    /// The `CreateRule$Location` the row states, or `None` for a schedule that
    /// states none and so asks for the documented default.
    location: Option<&'static str>,
    /// The `ResourceLocationValues` member the policy states, or `None` for a
    /// configuration that states none.
    resource_location: Option<&'static str>,
    owed: Owed,
}

/// Assert `answer` satisfies `owed`, where `blamed` is how the refusal must name
/// the schedule at fault.
fn assert_owed(case: &str, answer: &Answer, owed: &Owed, blamed: &str) {
    match owed {
        Owed::Accepted => assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        ),
        Owed::Refused {
            location,
            resource_location,
        } => {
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
            let message = answer.message();
            for named in [
                "CreateRule.Location".to_string(),
                format!("{{{blamed}}}"),
                (*location).to_string(),
                "PolicyDetails.ResourceLocations".to_string(),
                (*resource_location).to_string(),
                sentence_for(resource_location).to_string(),
            ] {
                assert!(
                    message.contains(&named),
                    "case {case:?}: the refusal must name {named:?}, got {message:?}"
                );
            }
            // The rule relates two members of the one structure nested inside a
            // request parameter, not two of the request's own parameters, so
            // neither structured parameter list is filled in.
            for list in ["RequiredParameters", "MutuallyExclusiveParameters"] {
                let reported = at(&answer.body, &format!("/{list}"));
                assert_eq!(
                    reported,
                    Value::Null,
                    "case {case:?}: {list} must be absent, got {reported:?}"
                );
            }
        }
    }
}

/// A policy holding a configuration the service accepts, for the update rows to
/// patch.
async fn subject(router: &MultiServiceRouter) -> String {
    let created = create(
        router,
        "creation destination subject",
        snapshot_details(None, vec![schedule(OTHER_SCHEDULE, None)]),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    created.policy_id()
}

/// Run every row against the create (as the only schedule and as the second of
/// two) and against the update, asserting a refused request stores and changes
/// nothing and an accepted one is read back carrying both members it stated.
async fn assert_destination_cases(rows: Vec<DestinationCase>) {
    let router = emulator();
    let subject_id = subject(&router).await;
    let restored = snapshot_details(None, vec![schedule(OTHER_SCHEDULE, None)]);

    for row in rows {
        for position in [1usize, 2] {
            let subject_schedule = schedule(SUBJECT_SCHEDULE, row.location);
            let mut schedules = Vec::new();
            if position == 2 {
                // The schedule beside it states no destination of its own, so
                // it asks for the default every location allows and never trips
                // the rule itself.
                schedules.push(schedule(OTHER_SCHEDULE, None));
            }
            schedules.push(subject_schedule.clone());
            let details = snapshot_details(row.resource_location, schedules);

            let case = format!("{} (as schedule {position} of a create)", row.case);
            let before = policy_count(&router).await;
            let answer = create(&router, &case, details.clone()).await;
            assert_owed(&case, &answer, &row.owed, SUBJECT_SCHEDULE);
            match row.owed {
                Owed::Accepted => {
                    assert_eq!(
                        policy_count(&router).await,
                        before + 1,
                        "case {case:?}: an accepted create must store its policy"
                    );
                    let stored = at(get(&router, &answer.policy_id()).await.policy(), "/PolicyDetails");
                    assert_eq!(
                        at(
                            &stored,
                            &format!("/Schedules/{}/CreateRule/Location", position - 1)
                        ),
                        json!(row.location.unwrap_or(IN_REGION_LOCATION)),
                        "case {case:?}: the stored schedule must report the destination it \
                         created in, got {stored:?}"
                    );
                    assert_eq!(
                        at(&stored, "/ResourceLocations"),
                        json!([row.resource_location.unwrap_or(IN_REGION_LOCATION)]),
                        "case {case:?}: the stored configuration must report where its \
                         resources live, got {stored:?}"
                    );
                }
                Owed::Refused { .. } => assert_eq!(
                    policy_count(&router).await,
                    before,
                    "case {case:?}: a refused create must store no policy"
                ),
            }

            // The update runs the same rule, so it owes the same answer, and a
            // refused one leaves the stored configuration exactly as it was.
            let stored_before = at(get(&router, &subject_id).await.policy(), "/PolicyDetails");
            let case = format!("{} (as schedule {position} of an update)", row.case);
            let answer = update(&router, &subject_id, details).await;
            assert_owed(&case, &answer, &row.owed, SUBJECT_SCHEDULE);
            let read = at(get(&router, &subject_id).await.policy(), "/PolicyDetails");
            match row.owed {
                Owed::Accepted => {
                    assert_eq!(
                        at(
                            &read,
                            &format!("/Schedules/{}/CreateRule/Location", position - 1)
                        ),
                        json!(row.location.unwrap_or(IN_REGION_LOCATION)),
                        "case {case:?}: an accepted update must store the destination it \
                         stated, got {read:?}"
                    );
                    // Leave the subject holding the accepted configuration
                    // again, so the next row compares against a known state.
                    let answer = update(&router, &subject_id, restored.clone()).await;
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: the subject policy must be restored, got {} with {:?}",
                        answer.status, answer.body
                    );
                }
                Owed::Refused { .. } => assert_eq!(
                    read, stored_before,
                    "case {case:?}: a refused update must leave the stored configuration alone"
                ),
            }
        }
    }
}

/// The destinations the bullet for `resource_location` allows: the destination
/// that names the same place, plus the parent Region for a Local Zone and for an
/// Outpost.
fn allows(resource_location: &str, location: &str) -> bool {
    match resource_location {
        "CLOUD" => location == IN_REGION_LOCATION,
        "LOCAL_ZONE" => location == "LOCAL_ZONE" || location == IN_REGION_LOCATION,
        "OUTPOST" => location == "OUTPOST_LOCAL" || location == IN_REGION_LOCATION,
        other => panic!("this test states no pairing for {other:?}"),
    }
}

/// RULE: a schedule may create its snapshots only where the location of the
/// policy's targeted resources allows — in the same Region for resources in a
/// Region, in the same Local Zone or its parent Region for resources in a Local
/// Zone, on the same Outpost or its parent Region for resources on an Outpost.
///
/// Every `ResourceLocationValues` member is driven against every
/// `LocationValues` member, through both write paths and at two positions of
/// `Schedules`.
#[tokio::test]
async fn a_destination_must_be_allowed_by_the_location_of_the_targeted_resources() {
    let mut rows = Vec::new();
    for resource_location in RESOURCE_LOCATION_VALUES {
        for location in LOCATION_VALUES {
            rows.push(DestinationCase {
                case: format!(
                    "resources in {resource_location} with a schedule creating in {location}"
                ),
                location: Some(location),
                resource_location: Some(resource_location),
                owed: if allows(resource_location, location) {
                    Owed::Accepted
                } else {
                    Owed::Refused {
                        location,
                        resource_location,
                    }
                },
            });
        }
    }
    assert_destination_cases(rows).await;
}

/// RULE, for the halves a request can leave out: a schedule that states no
/// destination asks for `CreateRule$Location`'s documented default, `CLOUD`,
/// which every location allows as the source Region or its parent Region; and a
/// configuration that states no resource location states nothing for a
/// destination to be judged against, so every destination stays accepted —
/// which is what keeps the configuration a read of such a policy reports one
/// the update accepts back.
#[tokio::test]
async fn a_member_a_request_left_out_is_judged_against_nothing() {
    let mut rows = vec![DestinationCase {
        case: "neither member stated".to_string(),
        location: None,
        resource_location: None,
        owed: Owed::Accepted,
    }];
    for resource_location in RESOURCE_LOCATION_VALUES {
        rows.push(DestinationCase {
            case: format!("resources in {resource_location} with a schedule stating no Location"),
            location: None,
            resource_location: Some(resource_location),
            owed: Owed::Accepted,
        });
    }
    for location in LOCATION_VALUES {
        rows.push(DestinationCase {
            case: format!("a schedule creating in {location} with no ResourceLocations"),
            location: Some(location),
            resource_location: None,
            owed: Owed::Accepted,
        });
    }
    assert_destination_cases(rows).await;
}

/// RULE, per schedule: the destination judged is each schedule's own, so the
/// refusal blames whichever schedule states the destination the policy's
/// location rules out and names no other schedule of the same policy.
#[tokio::test]
async fn the_refusal_blames_the_schedule_that_states_the_destination() {
    let router = emulator();

    for resource_location in RESOURCE_LOCATION_VALUES {
        for location in LOCATION_VALUES {
            if allows(resource_location, location) {
                continue;
            }
            let case =
                format!("resources in {resource_location} beside a schedule creating in {location}");
            let details = snapshot_details(
                Some(resource_location),
                vec![
                    schedule(OTHER_SCHEDULE, Some(IN_REGION_LOCATION)),
                    schedule(SUBJECT_SCHEDULE, Some(location)),
                ],
            );
            let before = policy_count(&router).await;
            let answer = create(&router, &case, details).await;
            assert_owed(
                &case,
                &answer,
                &Owed::Refused {
                    location,
                    resource_location,
                },
                SUBJECT_SCHEDULE,
            );
            assert!(
                !answer.message().contains(&format!("{{{OTHER_SCHEDULE}}}")),
                "case {case:?}: the refusal must blame only the schedule that states the \
                 destination, got {:?}",
                answer.message()
            );
            assert_eq!(
                policy_count(&router).await,
                before,
                "case {case:?}: a refused create must store no policy"
            );
        }
    }
}

/// A policy whose type may state neither member AT ALL is refused for the
/// members themselves — the parameters the caller has to remove — and not for
/// these sentences: `CreateRule$Location` is "[Custom snapshot policies only]"
/// and `PolicyDetails$ResourceLocations` is "[Custom snapshot and AMI policies
/// only]", so an event-based policy has no pairing for them to be asked about.
#[tokio::test]
async fn an_event_based_policy_is_refused_for_the_members_it_may_not_state() {
    let router = emulator();

    let case = "an event-based policy stating a resource location and a destination";
    let mut details = json!({
        "PolicyType": "EVENT_BASED_POLICY",
        "EventSource": {
            "Type": "MANAGED_CWE",
            "Parameters": {
                "EventType": "shareSnapshot",
                "SnapshotOwner": ["000000000000"],
                "DescriptionRegex": "^.*$",
            },
        },
        "Actions": [{
            "Name": "copy",
            "CrossRegionCopy": [{
                "Target": "us-west-2",
                "EncryptionConfiguration": {"Encrypted": false},
                "RetainRule": {"Interval": 1, "IntervalUnit": "DAYS"},
            }],
        }],
    });
    details["ResourceLocations"] = json!(["CLOUD"]);
    details["Schedules"] = json!([schedule(SUBJECT_SCHEDULE, Some("LOCAL_ZONE"))]);

    let before = policy_count(&router).await;
    let answer = create(&router, case, details).await;
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    let message = answer.message();
    assert!(
        message.contains("ResourceLocations"),
        "case {case:?}: the refusal must name the member the policy type does not admit, \
         got {message:?}"
    );
    assert!(
        !message.contains(sentence_for("CLOUD")),
        "case {case:?}: a policy that may state neither member is not refused for the pairing, \
         got {message:?}"
    );
    assert_eq!(
        policy_count(&router).await,
        before,
        "case {case:?}: a refused create must store no policy"
    );
}
