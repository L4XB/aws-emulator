// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORM every operation holds an `anomalyDetectorArn` to.
//!
//! The rule under test, over every operation that carries that member: the value is read as an
//! ANOMALY DETECTOR'S ARN before anything is resolved against the store, so
//!
//! * a value that holds no ARN at all is refused as the ARN it is not, with the sentence this
//!   service states for a member it cannot read as one;
//! * an ARN outside the form an anomaly detector's ARN is written in
//!   (`^arn:aws:logs:[a-z0-9-]+:\d{12}:anomaly-detector:[a-zA-Z0-9-]+`, which is also the
//!   expression the refusal quotes) is the single-constraint validation failure it is, under
//!   the operation's `InvalidParameterException`;
//! * only a value OF that form is resolved, so the missing-resource answer is reserved for a
//!   detector of the form that the account does not hold.
//!
//! Both refusals precede the lookup, which the last suite below pins from the other side: a
//! record stored under a non-conforming ARN is still refused for the form, and is still there
//! afterwards.
//!
//! Each table spans what the rule generalises over rather than one request — which FIELD of the
//! ARN is not an anomaly detector's (the partition, the service, the Region, the account, the
//! resource type, the detector id), and which form a conforming id takes — and every case runs
//! against all five operations that read the member. Every case drives the service the way a
//! client does, `POST /` with `X-Amz-Target: Logs_20140328.<Operation>` through the router that
//! mounts it.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    anomaly_detector_arn, anomaly_detector_not_found_message, log_group_arn,
    AnomalyDetectorRecord, ComAmazonawsCloudwatchlogsLogs20140328State,
};

use crate::harness::{now_ms, Logs, REGION};

/// The code CloudWatch Logs answers for a parameter it will not accept.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The code answered when the detector a conforming ARN names is not there.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The sentence this service refuses a member it reads as an ARN and was handed no ARN with.
const INVALID_ARN: &str = "Invalid ARN";

/// The whole refusal for an `anomalyDetectorArn` holding an ARN outside the anomaly-detector
/// ARN form: the single-constraint validation sentence, quoting the expression the service
/// publishes for that member (source: `crate::state::ANOMALY_DETECTOR_ARN_PATTERN`). Spelled
/// out here rather than read off the service, so every case below pins the text.
const FORM_REFUSAL: &str = concat!(
    "1 validation error detected: Value at 'anomalyDetectorArn' failed to satisfy constraint: ",
    r"Member must satisfy regular expression pattern: ",
    r"^arn:aws:logs:[a-z0-9-]+:\d{12}:anomaly-detector:[a-zA-Z0-9-]+"
);

/// The log group the detector the account holds watches.
const GROUP: &str = "anomaly-detector-arn-form/watched";

/// The account every ARN this emulator mints carries, which is also the only account whose
/// detectors this store holds.
const ACCOUNT: &str = "000000000000";

/// Every operation whose input carries `anomalyDetectorArn`, with whatever else the request
/// requires, addressing `value`. Source: the model — the detector read, delete and update, the
/// finding-suppression write and the anomaly enumeration
/// (`smithy_query(query="operation",operation="GetLogAnomalyDetector,DeleteLogAnomalyDetector,UpdateLogAnomalyDetector,UpdateAnomaly,ListAnomalies")`).
fn addressing(value: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "GetLogAnomalyDetector",
            json!({"anomalyDetectorArn": value}),
        ),
        (
            "DeleteLogAnomalyDetector",
            json!({"anomalyDetectorArn": value}),
        ),
        (
            "UpdateLogAnomalyDetector",
            json!({"anomalyDetectorArn": value, "enabled": true}),
        ),
        (
            "UpdateAnomaly",
            json!({"anomalyDetectorArn": value, "anomalyId": "a".repeat(36)}),
        ),
        ("ListAnomalies", json!({"anomalyDetectorArn": value})),
    ]
}

/// One log group the account holds, and one anomaly detector over it, so every refusal below is
/// about the value submitted rather than about an empty store.
async fn held_detector(logs: &Logs) -> String {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogAnomalyDetector",
        &json!({"logGroupArnList": [log_group_arn(REGION, GROUP, false)]}),
    )
    .await
    .get("anomalyDetectorArn")
    .and_then(Value::as_str)
    .unwrap_or_else(|| panic!("a create answers anomalyDetectorArn"))
    .to_string()
}

/// The detector id an anomaly detector's ARN carries.
fn detector_id(arn: &str) -> String {
    arn.rsplit(':')
        .next()
        .unwrap_or_else(|| panic!("case {arn:?}: an anomaly detector's ARN carries an id"))
        .to_string()
}

/// An ARN that is one, and is no anomaly detector's, is refused for its FORM — whichever field
/// of it is not an anomaly detector's — with the expression the member is held to, by every
/// operation that reads the member.
#[tokio::test]
async fn an_arn_outside_the_anomaly_detector_form_is_refused_with_that_form() {
    let logs = Logs::new();
    let held = held_detector(&logs).await;
    let id = detector_id(&held);

    // (case, an ARN that is no anomaly detector's). One row per FIELD of the form that the
    // value gets wrong, each still an ARN — so what refuses it is the form rather than the ARN
    // parse.
    let outside: Vec<(&str, String)> = vec![
        (
            "another partition",
            format!("arn:aws-cn:logs:{REGION}:{ACCOUNT}:anomaly-detector:{id}"),
        ),
        (
            "another service's resource",
            "arn:aws:s3:::anomaly-detector-form".to_string(),
        ),
        (
            "another service, the resource written as a detector's",
            format!("arn:aws:monitoring:{REGION}:{ACCOUNT}:anomaly-detector:{id}"),
        ),
        (
            "another kind of this service's resource",
            log_group_arn(REGION, GROUP, false),
        ),
        (
            "the resource type written with another separator",
            format!("arn:aws:logs:{REGION}:{ACCOUNT}:anomaly-detector/{id}"),
        ),
        (
            "a Region field in upper case",
            format!("arn:aws:logs:EU-WEST-2:{ACCOUNT}:anomaly-detector:{id}"),
        ),
        (
            "no Region field",
            format!("arn:aws:logs::{ACCOUNT}:anomaly-detector:{id}"),
        ),
        (
            "an account field of eleven digits",
            format!("arn:aws:logs:{REGION}:00000000000:anomaly-detector:{id}"),
        ),
        (
            "an account field of thirteen digits",
            format!("arn:aws:logs:{REGION}:0000000000000:anomaly-detector:{id}"),
        ),
        (
            "an account field that is no number",
            format!("arn:aws:logs:{REGION}:an-account:anomaly-detector:{id}"),
        ),
        (
            "no account field",
            format!("arn:aws:logs:{REGION}::anomaly-detector:{id}"),
        ),
        (
            "no detector id at all",
            format!("arn:aws:logs:{REGION}:{ACCOUNT}:anomaly-detector:"),
        ),
        (
            "a detector id carrying an underscore",
            anomaly_detector_arn(REGION, "detector_id"),
        ),
        (
            "a detector id carrying a dot",
            anomaly_detector_arn(REGION, "detector.id"),
        ),
        (
            "a detector id carrying a space",
            anomaly_detector_arn(REGION, "detector id"),
        ),
        (
            "a detector id carrying a star",
            anomaly_detector_arn(REGION, "*"),
        ),
        (
            "the held detector's id with a segment appended",
            format!("{held}:suppression"),
        ),
    ];

    for (case, value) in &outside {
        for (operation, body) in addressing(value) {
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, FORM_REFUSAL),
                "case {case:?} ({operation}) with {value:?}: expected {INVALID_PARAMETER} and \
                 the form clause, got {code} {message:?}"
            );
        }
    }

    // The detector the account holds is untouched by every refusal above, and still reads back.
    let read = logs
        .ok("GetLogAnomalyDetector", &json!({"anomalyDetectorArn": held}))
        .await;
    assert_eq!(
        read.get("logGroupArnList").and_then(Value::as_array),
        Some(&vec![json!(log_group_arn(REGION, GROUP, false))]),
        "case the held detector: every refusal left it as it was, got {read}"
    );
}

/// A value that holds no ARN at all is refused as the ARN it is not, with this service's own
/// sentence for that reading rather than with the form expression: there is no ARN there to
/// hold to a form.
#[tokio::test]
async fn a_value_that_holds_no_arn_is_refused_as_the_arn_it_is_not() {
    let logs = Logs::new();
    held_detector(&logs).await;

    // (case, a value that parses as no ARN): too few segments to be one, or no `arn:` opening
    // at all.
    let no_arn: Vec<(&str, String)> = vec![
        ("the blank value", String::new()),
        ("a bare word", "detector-1".to_string()),
        ("a detector id on its own", "a".repeat(36)),
        ("an ARN prefix with no fields", "arn:".to_string()),
        (
            "an ARN missing its account and resource",
            "arn:aws:logs".to_string(),
        ),
        (
            "an ARN missing its resource",
            format!("arn:aws:logs:{REGION}"),
        ),
        (
            "a value longer than any ARN the member takes",
            "a".repeat(2_049),
        ),
    ];

    for (case, value) in &no_arn {
        for (operation, body) in addressing(value) {
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, INVALID_ARN),
                "case {case:?} ({operation}): expected {INVALID_PARAMETER} {INVALID_ARN:?}, got \
                 {code} {message:?}"
            );
        }
    }
}

/// The boundary of the form: an ARN that IS of the form is RESOLVED — to the detector the
/// account holds, or to the missing resource a detector of that form it does not hold is —
/// whatever the Region, the account and the id form the ARN carries.
#[tokio::test]
async fn an_arn_of_the_form_is_resolved_rather_than_refused_for_its_form() {
    let logs = Logs::new();
    let held = held_detector(&logs).await;
    let id = detector_id(&held);

    // (case, an ARN of the form naming a detector this store does not hold). The id's class
    // (`[a-zA-Z0-9-]+`) admits more than the UUID the create mints, and the Region and account
    // fields admit more than this emulator's own, so each of those is a row.
    let absent: Vec<(&str, String)> = vec![
        (
            "an id nothing minted",
            anomaly_detector_arn(REGION, "ffffffff-ffff-ffff-ffff-ffffffffffff"),
        ),
        ("an id of one character", anomaly_detector_arn(REGION, "a")),
        (
            "an id of digits alone",
            anomaly_detector_arn(REGION, "1234567890"),
        ),
        (
            "an id in mixed case",
            anomaly_detector_arn(REGION, "Detector-7B"),
        ),
        (
            "this detector's id in another Region",
            anomaly_detector_arn("us-east-1", &id),
        ),
        (
            "this detector's id in a Region whose label carries digits",
            anomaly_detector_arn("us-gov-west-1", &id),
        ),
        (
            "this detector's id in another account",
            format!("arn:aws:logs:{REGION}:111122223333:anomaly-detector:{id}"),
        ),
    ];

    for (case, value) in &absent {
        for (operation, body) in addressing(value) {
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (NOT_FOUND, anomaly_detector_not_found_message(value).as_str()),
                "case {case:?} ({operation}): a conforming ARN is resolved, got {code} \
                 {message:?}"
            );
        }
    }

    // And the detector the account DOES hold is served: the form admits what the create mints.
    let read = logs
        .ok(
            "GetLogAnomalyDetector",
            &json!({"anomalyDetectorArn": &held}),
        )
        .await;
    assert_eq!(
        read.get("logGroupArnList").and_then(Value::as_array),
        Some(&vec![json!(log_group_arn(REGION, GROUP, false))]),
        "case the held detector: a conforming ARN resolves to it, got {read}"
    );
    logs.ok(
        "DeleteLogAnomalyDetector",
        &json!({"anomalyDetectorArn": &held}),
    )
    .await;
}

/// The form is a precondition on the REQUEST, so it is answered before the store is consulted:
/// a record stored under a non-conforming ARN is still refused for the form, and is still
/// stored afterwards.
#[tokio::test]
async fn the_form_is_answered_before_the_store_is_consulted() {
    let logs = Logs::new();
    held_detector(&logs).await;
    let group = log_group_arn(REGION, GROUP, false);

    // A record under an ARN no create could mint — its id carries a character the id's class
    // excludes — written straight into the store, which is the only way such a key gets there.
    let stored_arn = anomaly_detector_arn(REGION, "detector_id");
    {
        let state = logs
            .engine()
            .state::<ComAmazonawsCloudwatchlogsLogs20140328State>();
        let mut store = state.lock();
        let record = AnomalyDetectorRecord::new(&stored_arn, vec![group.clone()], now_ms());
        store.anomaly_detectors.insert(stored_arn.clone(), record);
    }

    for (operation, body) in addressing(&stored_arn) {
        let (code, message) = logs.refusal(operation, &body).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (INVALID_PARAMETER, FORM_REFUSAL),
            "case a stored non-conforming ARN ({operation}): the form is answered first, got \
             {code} {message:?}"
        );
    }

    let state = logs
        .engine()
        .state::<ComAmazonawsCloudwatchlogsLogs20140328State>();
    let still_stored = state.lock().anomaly_detectors.contains_key(&stored_arn);
    assert!(
        still_stored,
        "case a stored non-conforming ARN: the refused delete removed nothing"
    );
}
