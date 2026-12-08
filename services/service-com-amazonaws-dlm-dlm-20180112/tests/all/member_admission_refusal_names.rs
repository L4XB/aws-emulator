// SPDX-License-Identifier: CC0-1.0

//! How the member-admission refusal NAMES the configuration member it refuses,
//! end to end over HTTP.
//!
//! The rule under test: when a write is refused because the policy it describes
//! does not admit a configuration member — `Parameters` documents that "the set
//! of valid parameters depends on the combination of policy type and target
//! resource type" (`smithy_query(query="shape", shape="Parameters")`) — the
//! message names each offending parameter by the model's own member name ALONE,
//! once, in the order the configuration declares them: no structure that carries
//! the member is prefixed to it and no position of the list it was stated in is
//! subscripted onto it. So the same member is named the same way wherever the
//! request stated it, and no name points a caller at a list element that is not
//! the one it stated (or at one the request does not have).
//!
//! The wording around the names is `The following parameter(s) are invalid for
//! <deciding member> {<values stated>}: <members>`, where the deciding member is
//! `Resource Type` for the target a policy's `ResourceTypes` — or the kind of
//! default policy it is — states, and `Policy Type` for what
//! `PolicyDetails$PolicyType` says it manages; the class is the modelled
//! `InvalidRequestException` (HTTP 400, `Code` `InvalidParameter`).
//!
//! The member names, the structures that declare them and the list bounds are
//! the model's (`smithy_query(query="shape", shape="PolicyDetails")`,
//! `shape="Schedule"`, `shape="CreateRule"`, `shape="CrossRegionCopyRule"`,
//! `shape="Parameters"`, `shape="Exclusions"`, `shape="ScheduleList"`,
//! `shape="CrossRegionCopyRules"`).
//!
//! The rows span what the rule generalises over: both dimensions that judge a
//! member, a member of each structure a configuration nests (a schedule, its
//! creation rule, its cross-Region copy rule, the optional parameters, the
//! exclusions) at every position the lists admit, both places a request may
//! state its `Exclusions` in, one member stated in several places at once, and
//! several refused members at once — beside the policy that ADMITS the member,
//! which stores it and reports it back.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-west-2";

/// A destination Region for a cross-Region copy, matching `TargetRegion`'s
/// `^([a-z]+-){2,3}\d$`.
const OTHER_REGION: &str = "eu-west-1";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// `ResourceTypeValues` members, which are also the two kinds of default policy
/// `DefaultPolicyTypeValues` spells (`smithy_query(query="shape",
/// shape="ResourceTypeValues")`).
const VOLUME_TARGET: &str = "VOLUME";
const INSTANCE_TARGET: &str = "INSTANCE";

/// `PolicyTypeValues` members, verbatim from the model
/// (`smithy_query(query="shape", shape="PolicyTypeValues")`).
const SNAPSHOT_POLICY_TYPE: &str = "EBS_SNAPSHOT_MANAGEMENT";
const IMAGE_POLICY_TYPE: &str = "IMAGE_MANAGEMENT";

/// How the refusal names each of the two facts a member's documentation can be
/// restricted by.
const BY_RESOURCE_TYPE: &str = "Resource Type";
const BY_POLICY_TYPE: &str = "Policy Type";

/// `ScheduleList` is `@length(min: 1, max: 4)`, so position 4 is the last one a
/// schedule can be stated at.
const MAX_SCHEDULES: usize = 4;

/// `Schedule$CrossRegionCopyRules` is `@length(min: 0, max: 3)`.
const MAX_COPY_RULES: usize = 3;

/// A creation interval `CreateRule$Interval`'s documentation publishes ("The
/// supported values are 1, 2, 3, 4, 6, 8, 12, and 24") and the one unit
/// `IntervalUnitValues` offers.
const CREATE_INTERVAL: i32 = 24;
const CREATE_INTERVAL_UNIT: &str = "HOURS";

/// `PolicyDetails$PolicyLanguage`: "`SIMPLIFIED` To create a default policy."
const DEFAULT_POLICY_LANGUAGE: &str = "SIMPLIFIED";

/// A creation frequency of a month, for the schedule that states an
/// `ArchiveRule`: "the creation frequency ... must be at least 28 days", which
/// the interval form `CreateRule$Interval` publishes no value for.
const MONTHLY_CRON: &str = "cron(0 0 1 * ? *)";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,3}){0,2}:iam::\d+:role/`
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

/// `CreateLifecyclePolicy` with `members` merged into the identity every row
/// carries.
async fn create(router: &MultiServiceRouter, description: &str, members: Value) -> Answer {
    let mut request = json!({
        "ExecutionRoleArn": role_arn(),
        "Description": description,
        "State": "ENABLED",
    });
    for (member, value) in members.as_object().expect("the row states members") {
        request[member] = value.clone();
    }
    call(router, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A schedule the service accepts on its own: an interval-driven creation rule
/// and count-based retention of more than one snapshot, which is the floor a rule
/// acting on retained snapshots raises.
fn good_schedule(name: &str) -> Value {
    json!({
        "Name": name,
        "CreateRule": {"Interval": CREATE_INTERVAL, "IntervalUnit": CREATE_INTERVAL_UNIT},
        "RetainRule": {"Count": 2},
    })
}

/// `subject` as the element at `position` (1-based) of `Schedules`, behind as
/// many acceptable schedules as it takes to put it there.
fn schedules_at(position: usize, subject: Value) -> Value {
    let mut schedules: Vec<Value> = (1..position)
        .map(|leading| good_schedule(&format!("leading-{leading}")))
        .collect();
    schedules.push(subject);
    Value::Array(schedules)
}

/// A complete custom configuration of `policy_type` targeting `target` and
/// carrying `schedules`.
fn custom_details(policy_type: &str, target: &str, schedules: Value) -> Value {
    json!({
        "PolicyType": policy_type,
        // `ResourceTypeValuesList` is `@length(min: 1, max: 1)`.
        "ResourceTypes": [target],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": schedules,
    })
}

/// `holder` with `member` stated at the structure its JSON `parent` points at.
fn stating(mut holder: Value, parent: &str, member: &str, value: Value) -> Value {
    let structure = holder
        .pointer_mut(parent)
        .expect("the base configuration carries the member's parent structure");
    structure[member] = value;
    holder
}

/// The wording this service answers for members the policy a request describes
/// does not admit: the fixed text, the values stated for the deciding member in
/// braces, then the members refused.
fn invalid_for(deciding_member: &str, stated: &str, members: &[&str]) -> String {
    format!(
        "The following parameter(s) are invalid for {deciding_member} {{{stated}}}: {}",
        members.join(", ")
    )
}

/// Assert `answer` is the modelled refusal naming exactly `members`, each by its
/// bare model name.
fn assert_refused_naming(
    case: &str,
    answer: &Answer,
    deciding_member: &str,
    stated: &str,
    members: &[&str],
) {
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
    let expected = invalid_for(deciding_member, stated, members);
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
    // The expected message spells every name the row states, so the row itself is where a
    // name that qualified or subscripted the member would show: each one is asserted to be
    // the bare model name here, once, before the whole message is compared.
    for name in members {
        assert!(
            name.chars().all(|character| character.is_ascii_alphanumeric()),
            "case {case:?}: a row may only expect a bare modeled member name, got {name:?}"
        );
    }
}

/// One request stating a member the policy it describes does not admit, and the
/// refusal it is owed.
struct Row {
    case: &'static str,
    /// Which fact decided the refusal, as the message names it.
    deciding_member: &'static str,
    /// The value the request stated for that fact, as the message spells it
    /// inside the braces.
    stated: &'static str,
    /// The request body, built from the model's members.
    request: fn() -> Value,
    /// The members the refusal must name, in order, each exactly once.
    members: &'static [&'static str],
}

/// Every row: one member of each structure a configuration nests, in both
/// dimensions, plus the multi-member and multi-place cases.
///
/// Sources for the restricted members: `Schedule$VariableTags` ("[AMI policies
/// and snapshot policies that target instances only]"), `CreateRule$Scripts` and
/// `Parameters$ExcludeBootVolume` ("[Custom snapshot policies that target
/// instances only]"), `Schedule$ArchiveRule` ("[Custom snapshot policies that
/// target volumes only]"), `Exclusions$ExcludeBootVolumes` ("[Default and
/// MultiAvailabilityZone policies for EBS snapshots only]"),
/// `CrossRegionCopyRule$Target` and
/// `Schedule$FastRestoreRule` ("[Custom snapshot policies only]"),
/// `Schedule$DeprecateRule` and `Parameters$NoReboot` ("[Custom AMI policies
/// only]").
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The member a schedule declares directly, on a policy targeting the
            // resource type its sentence does not admit.
            case: "VariableTags on a volume-targeting policy",
            deciding_member: BY_RESOURCE_TYPE,
            stated: VOLUME_TARGET,
            request: || {
                let schedule = stating(
                    good_schedule("tagged"),
                    "",
                    "VariableTags",
                    json!([{"Key": "tracker", "Value": "$(instance-id)"}]),
                );
                json!({
                    "PolicyDetails": custom_details(
                        SNAPSHOT_POLICY_TYPE,
                        VOLUME_TARGET,
                        json!([schedule]),
                    ),
                })
            },
            members: &["VariableTags"],
        },
        Row {
            // The same member in its other documented value format and on the
            // LAST element `ScheduleList` admits: the name does not move with the
            // position.
            case: "VariableTags on the last schedule a policy may carry",
            deciding_member: BY_RESOURCE_TYPE,
            stated: VOLUME_TARGET,
            request: || {
                let schedule = stating(
                    good_schedule("stamped"),
                    "",
                    "VariableTags",
                    json!([{"Key": "stamped", "Value": "$(timestamp)"}]),
                );
                json!({
                    "PolicyDetails": custom_details(
                        SNAPSHOT_POLICY_TYPE,
                        VOLUME_TARGET,
                        schedules_at(MAX_SCHEDULES, schedule),
                    ),
                })
            },
            members: &["VariableTags"],
        },
        Row {
            // A member of the structure nested INSIDE a schedule.
            case: "Scripts on a creation rule of a volume-targeting policy",
            deciding_member: BY_RESOURCE_TYPE,
            stated: VOLUME_TARGET,
            request: || {
                let schedule = stating(
                    good_schedule("scripted"),
                    "/CreateRule",
                    "Scripts",
                    json!([{"ExecutionHandler": "AWS_VSS_BACKUP"}]),
                );
                json!({
                    "PolicyDetails": custom_details(
                        SNAPSHOT_POLICY_TYPE,
                        VOLUME_TARGET,
                        json!([schedule]),
                    ),
                })
            },
            members: &["Scripts"],
        },
        Row {
            // The member restricted to the OTHER target, so the dimension is
            // exercised in both directions.
            case: "an ArchiveRule on an instance-targeting policy",
            deciding_member: BY_RESOURCE_TYPE,
            stated: INSTANCE_TARGET,
            request: || {
                // A schedule carrying an `ArchiveRule` must create no more often
                // than every 28 days, so this one states a monthly cron
                // expression instead of the interval form.
                let schedule = json!({
                    "Name": "archived",
                    "CreateRule": {"CronExpression": MONTHLY_CRON},
                    "RetainRule": {"Count": 2},
                    "ArchiveRule": {"RetainRule": {"RetentionArchiveTier": {"Count": 90}}},
                });
                json!({
                    "PolicyDetails": custom_details(
                        SNAPSHOT_POLICY_TYPE,
                        INSTANCE_TARGET,
                        json!([schedule]),
                    ),
                })
            },
            members: &["ArchiveRule"],
        },
        Row {
            // A member of the optional `Parameters` structure.
            case: "ExcludeBootVolume on a volume-targeting policy",
            deciding_member: BY_RESOURCE_TYPE,
            stated: VOLUME_TARGET,
            request: || {
                let mut details =
                    custom_details(SNAPSHOT_POLICY_TYPE, VOLUME_TARGET, json!([good_schedule("daily")]));
                details["Parameters"] = json!({"ExcludeBootVolume": true});
                json!({"PolicyDetails": details})
            },
            members: &["ExcludeBootVolume"],
        },
        Row {
            // The exclusions of a DEFAULT policy, stated in the request BODY.
            case: "ExcludeBootVolumes in the request body of a default instance policy",
            deciding_member: BY_RESOURCE_TYPE,
            stated: INSTANCE_TARGET,
            request: || {
                json!({
                    "DefaultPolicy": INSTANCE_TARGET,
                    "Exclusions": {"ExcludeBootVolumes": true},
                })
            },
            members: &["ExcludeBootVolumes"],
        },
        Row {
            // The same member of the same structure, stated in the OTHER place a
            // request may carry it: the member is named alike.
            case: "ExcludeBootVolumes inside the PolicyDetails of a default instance policy",
            deciding_member: BY_RESOURCE_TYPE,
            stated: INSTANCE_TARGET,
            request: || {
                json!({
                    "DefaultPolicy": INSTANCE_TARGET,
                    "PolicyDetails": {
                        "PolicyLanguage": DEFAULT_POLICY_LANGUAGE,
                        "Exclusions": {"ExcludeBootVolumes": true},
                    },
                })
            },
            members: &["ExcludeBootVolumes"],
        },
        Row {
            // The other dimension: a member of a cross-Region copy rule, two
            // collections deep, refused for what the policy MANAGES.
            case: "the copy Target of an AMI policy",
            deciding_member: BY_POLICY_TYPE,
            stated: IMAGE_POLICY_TYPE,
            request: || {
                let schedule = stating(
                    good_schedule("copied"),
                    "",
                    "CrossRegionCopyRules",
                    json!([{"Target": OTHER_REGION, "Encrypted": false}]),
                );
                json!({
                    "PolicyDetails": custom_details(
                        IMAGE_POLICY_TYPE,
                        INSTANCE_TARGET,
                        json!([schedule]),
                    ),
                })
            },
            members: &["Target"],
        },
        Row {
            // One member name declared by TWO structures, stated in both at once:
            // one documented sentence, so one member to drop, named once.
            case: "a DeprecateRule on a snapshot policy's schedule and copy rule",
            deciding_member: BY_POLICY_TYPE,
            stated: SNAPSHOT_POLICY_TYPE,
            request: || {
                let schedule = stating(
                    stating(
                        good_schedule("deprecating"),
                        "",
                        "DeprecateRule",
                        json!({"Count": 1}),
                    ),
                    "",
                    "CrossRegionCopyRules",
                    json!([{
                        "Encrypted": false,
                        "DeprecateRule": {"Interval": 1, "IntervalUnit": "DAYS"},
                    }]),
                );
                json!({
                    "PolicyDetails": custom_details(
                        SNAPSHOT_POLICY_TYPE,
                        INSTANCE_TARGET,
                        json!([schedule]),
                    ),
                })
            },
            members: &["DeprecateRule"],
        },
        Row {
            // Several refused members at once, named in the order the
            // configuration declares them: a schedule's own rule, the member of
            // the rule nested in it, then the `Parameters` one.
            case: "every instance-only member at once on a volume-targeting policy",
            deciding_member: BY_RESOURCE_TYPE,
            stated: VOLUME_TARGET,
            request: || {
                let schedule = stating(
                    stating(
                        good_schedule("everything"),
                        "",
                        "VariableTags",
                        json!([{"Key": "tracker", "Value": "$(instance-id)"}]),
                    ),
                    "/CreateRule",
                    "Scripts",
                    json!([{"ExecutionHandler": "AWS_VSS_BACKUP"}]),
                );
                let mut details =
                    custom_details(SNAPSHOT_POLICY_TYPE, VOLUME_TARGET, json!([schedule]));
                details["Parameters"] = json!({
                    "ExcludeBootVolume": true,
                    "ExcludeDataVolumeTags": [{"Key": "data", "Value": "exclude"}],
                });
                json!({"PolicyDetails": details})
            },
            members: &[
                "VariableTags",
                "Scripts",
                "ExcludeBootVolume",
                "ExcludeDataVolumeTags",
            ],
        },
        Row {
            // The same, in the other dimension: two members of two structures a
            // snapshot policy does not admit.
            case: "the AMI-only members at once on a snapshot policy",
            deciding_member: BY_POLICY_TYPE,
            stated: SNAPSHOT_POLICY_TYPE,
            request: || {
                let schedule = stating(
                    good_schedule("deprecating"),
                    "",
                    "DeprecateRule",
                    json!({"Count": 1}),
                );
                let mut details =
                    custom_details(SNAPSHOT_POLICY_TYPE, INSTANCE_TARGET, json!([schedule]));
                details["Parameters"] = json!({"NoReboot": true});
                json!({"PolicyDetails": details})
            },
            members: &["DeprecateRule", "NoReboot"],
        },
    ]
}

/// RULE — every refusal of a member the policy does not admit names that member
/// by its own model name alone, once, in the order the configuration declares
/// the members.
#[tokio::test]
async fn a_refused_member_is_named_by_its_model_name_alone() {
    let router = emulator();
    for row in rows() {
        let answer = create(&router, "admission naming", (row.request)()).await;
        assert_refused_naming(
            row.case,
            &answer,
            row.deciding_member,
            row.stated,
            row.members,
        );
    }
}

/// RULE, the invariant the recorded defect broke — the name a refusal gives a
/// member does not depend on WHERE in a list the request stated it: the member
/// stated at every position `ScheduleList` admits, and at every position
/// `CrossRegionCopyRules` admits, is named the same way each time.
#[tokio::test]
async fn the_name_does_not_depend_on_the_position_in_a_list() {
    let router = emulator();
    let variable_tags = json!([{"Key": "tracker", "Value": "$(instance-id)"}]);

    for position in 1..=MAX_SCHEDULES {
        let case = format!("VariableTags on schedule {position} of a volume-targeting policy");
        let case = case.as_str();
        let subject = stating(
            good_schedule("tagged"),
            "",
            "VariableTags",
            variable_tags.clone(),
        );
        let details = custom_details(
            SNAPSHOT_POLICY_TYPE,
            VOLUME_TARGET,
            schedules_at(position, subject),
        );
        let answer = create(&router, "schedule position", json!({"PolicyDetails": details})).await;
        assert_refused_naming(
            case,
            &answer,
            BY_RESOURCE_TYPE,
            VOLUME_TARGET,
            &["VariableTags"],
        );
    }

    for position in 1..=MAX_COPY_RULES {
        let case = format!("the copy Target of copy rule {position} of an AMI policy");
        let case = case.as_str();
        let mut copy_rules: Vec<Value> = (1..position)
            .map(|_| json!({"Encrypted": false}))
            .collect();
        copy_rules.push(json!({"Target": OTHER_REGION, "Encrypted": false}));
        let subject = stating(
            good_schedule("copied"),
            "",
            "CrossRegionCopyRules",
            Value::Array(copy_rules),
        );
        let details = custom_details(IMAGE_POLICY_TYPE, INSTANCE_TARGET, json!([subject]));
        let answer = create(&router, "copy rule position", json!({"PolicyDetails": details})).await;
        assert_refused_naming(case, &answer, BY_POLICY_TYPE, IMAGE_POLICY_TYPE, &["Target"]);
    }

    // The same member on several schedules at once is still the ONE member the
    // caller has to drop, so it is named once.
    let case = "VariableTags on every schedule of a volume-targeting policy";
    let schedules: Vec<Value> = (1..=MAX_SCHEDULES)
        .map(|position| {
            stating(
                good_schedule(&format!("tagged-{position}")),
                "",
                "VariableTags",
                variable_tags.clone(),
            )
        })
        .collect();
    let details = custom_details(
        SNAPSHOT_POLICY_TYPE,
        VOLUME_TARGET,
        Value::Array(schedules),
    );
    let answer = create(&router, "every schedule", json!({"PolicyDetails": details})).await;
    assert_refused_naming(
        case,
        &answer,
        BY_RESOURCE_TYPE,
        VOLUME_TARGET,
        &["VariableTags"],
    );
}

/// The positive control of the rule: the policy whose target the member's
/// documentation ADMITS takes the very same configuration, stores it and reports
/// it back — so the rows above refuse the member for what the policy is, and not
/// for stating it at all.
#[tokio::test]
async fn the_admitting_policy_stores_the_member_and_reports_it_back() {
    let router = emulator();
    let variable_tags = json!([{"Key": "tracker", "Value": "$(instance-id)"}]);
    let case = "VariableTags on an instance-targeting snapshot policy";

    let subject = stating(
        good_schedule("tagged"),
        "",
        "VariableTags",
        variable_tags.clone(),
    );
    let details = custom_details(
        SNAPSHOT_POLICY_TYPE,
        INSTANCE_TARGET,
        schedules_at(MAX_SCHEDULES, subject),
    );
    let accepted = create(&router, "admitted member", json!({"PolicyDetails": details})).await;
    assert_eq!(
        accepted.status, 200,
        "case {case:?}: expected HTTP 200, got {} with {:?}",
        accepted.status, accepted.body
    );

    let read = get(&router, &accepted.policy_id()).await;
    let pointer = format!(
        "/Policy/PolicyDetails/Schedules/{}/VariableTags",
        MAX_SCHEDULES - 1
    );
    assert_eq!(
        at(&read.body, &pointer),
        variable_tags,
        "case {case:?}: expected {pointer} to report {variable_tags:?}, got {:?}",
        at(&read.body, &pointer)
    );
}
