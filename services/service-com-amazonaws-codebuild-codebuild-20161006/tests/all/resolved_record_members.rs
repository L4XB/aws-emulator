// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the members a stored RECORD states because the service resolves
//! them, driven over the wire the router serves through the harness
//! [`super::project_build_lifecycle`] owns.
//!
//! The rule under test: a member whose unset value the service itself supplies is STORED
//! with that value, so the write's answer and every later read report the configuration the
//! resource is actually in rather than only the members the request happened to carry.
//! Three configurations are covered here, each resolved on the write:
//!
//! * a project's `buildBatchConfig.timeoutInMins` — the deadline a batch build of the
//!   project runs to, the ceiling of the window the member is held to when the request
//!   states none;
//! * an S3 log destination's `encryptionDisabled` — the opt-out flag AWS documents as "By
//!   default S3 build logs are encrypted", on a project's `logsConfig`;
//! * a report group's `exportConfig.s3Destination.bucketOwner` — "The Amazon Web Services
//!   account identifier of the owner of the Amazon S3 bucket", which for a bucket named
//!   without an owner is the account that configured it;
//! * that same destination's `packaging` and `encryptionKey` — the form the raw data is
//!   written in, "NONE ... the default if packaging is not specified", and the key it is
//!   encrypted under, which for a destination naming none is the account's managed Amazon
//!   S3 key in the Region the destination was configured in.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::project_build_lifecycle::{call, create_project, emulator, stored_project, REGION};
use crate::read_response_shape::at;

/// The batch deadline a project that states none is stored with: the ceiling of the window
/// `ProjectBuildBatchConfig$timeoutInMins` is held to, which
/// `crate::state::build_batch_config_violation` states as 5..=2160 minutes — the whole 36
/// hours a batch may take.
const DEFAULT_BATCH_TIMEOUT: i64 = 2160;

/// A `logsConfig` that delivers build logs to the bucket `bucket`, with the encryption
/// opt-out set to `encryption_disabled` when the row states one.
fn logs_to(bucket: &str, encryption_disabled: Option<bool>) -> Value {
    let mut s3_logs = json!({"status": "ENABLED", "location": bucket});
    if let (Value::Object(target), Some(flag)) = (&mut s3_logs, encryption_disabled) {
        target.insert("encryptionDisabled".to_string(), json!(flag));
    }
    json!({"s3Logs": s3_logs})
}

/// RULE: the batch deadline a project runs its batch builds to is stored, so the create's
/// answer and every read state it — the value the request named, and the service default
/// when it named none.
///
/// The rows differ along what the rule generalises over: whether the request states a
/// timeout at all, and, when it does, each published bound of the window the member is held
/// to plus a value inside it.
#[tokio::test]
async fn a_project_states_the_batch_deadline_its_batch_builds_run_to() {
    // (case, the `buildBatchConfig` the request carries, the timeout the record states)
    let rows: Vec<(&str, Value, i64)> = vec![
        (
            "a batch configuration stating no timeout",
            json!({"serviceRole": "arn:aws:iam::000000000000:role/service-role/codebuild"}),
            DEFAULT_BATCH_TIMEOUT,
        ),
        (
            "a batch configuration at the floor of the window",
            json!({"timeoutInMins": 5}),
            5,
        ),
        (
            "a batch configuration inside the window",
            json!({"timeoutInMins": 61}),
            61,
        ),
        (
            "a batch configuration at the ceiling of the window",
            json!({"timeoutInMins": DEFAULT_BATCH_TIMEOUT}),
            DEFAULT_BATCH_TIMEOUT,
        ),
        (
            "a batch configuration that restricts the fan-out but states no timeout",
            json!({"restrictions": {"maximumBuildsAllowed": 3}}),
            DEFAULT_BATCH_TIMEOUT,
        ),
    ];

    for (index, (case, config, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("batch-deadline-{index:02}");
        let created = create_project(&router, &name, json!({"buildBatchConfig": config})).await;
        assert_eq!(
            at(&created, "buildBatchConfig.timeoutInMins"),
            json!(expected),
            "case {case:?} / CreateProject: expected the batch timeout {expected}, got {created}"
        );
        // The resolution is PERSISTED, not computed per answer: the read reports the very
        // record the create stored, with the tag set a read states.
        let fetched = stored_project(&router, &name).await;
        assert_eq!(
            fetched,
            crate::project_effective_configuration::as_reported(&created),
            "case {case:?}: BatchGetProjects must report the stored project verbatim, got \
             {fetched}"
        );
    }
}

/// RULE: an S3 log destination a project is configured with states whether its log output
/// is encrypted — the value the request named, and the documented default (encryption on)
/// when it named none.
///
/// The rows differ along what the rule generalises over: whether the request states the
/// flag, both of its values, and whether log delivery to the bucket is enabled at all.
#[tokio::test]
async fn a_project_states_whether_its_s3_log_output_is_encrypted() {
    // (case, the `logsConfig` the request carries, the flag the record states)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a log destination stating no encryption flag",
            logs_to("log-bucket/build-log", None),
            false,
        ),
        (
            "a log destination that opts out of encryption",
            logs_to("log-bucket/build-log", Some(true)),
            true,
        ),
        (
            "a log destination that asks for encryption explicitly",
            logs_to("log-bucket/build-log", Some(false)),
            false,
        ),
        (
            "a disabled log destination stating no encryption flag",
            json!({"s3Logs": {"status": "DISABLED"}}),
            false,
        ),
        (
            "a log destination beside an enabled CloudWatch one",
            crate::project_build_lifecycle::merged(
                logs_to("other-bucket", None),
                json!({"cloudWatchLogs": {"status": "ENABLED"}}),
            ),
            false,
        ),
    ];

    for (index, (case, logs_config, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("log-encryption-{index:02}");
        let created = create_project(&router, &name, json!({"logsConfig": logs_config})).await;
        assert_eq!(
            at(&created, "logsConfig.s3Logs.encryptionDisabled"),
            json!(expected),
            "case {case:?} / CreateProject: expected the encryption flag {expected}, got \
             {created}"
        );
        let fetched = stored_project(&router, &name).await;
        assert_eq!(
            fetched,
            crate::project_effective_configuration::as_reported(&created),
            "case {case:?}: BatchGetProjects must report the stored project verbatim, got \
             {fetched}"
        );
    }
}

/// Create the report group `name` with the export configuration `export_config`, asserting
/// it succeeded, and hand back the record.
async fn create_report_group(
    router: &MultiServiceRouter,
    name: &str,
    export_config: Value,
) -> Value {
    let (status, body) = call(
        router,
        "CreateReportGroup",
        json!({"name": name, "type": "TEST", "exportConfig": export_config}),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateReportGroup {name:?}: expected 200, got {status} with {body}"
    );
    body["reportGroup"].clone()
}

/// RULE: the export destination a report group is configured with states the account that
/// owns its bucket — the owner the request named, and the calling account when it named
/// none.
///
/// The rows differ along what the rule generalises over: whether the request names an
/// owner, whether that owner is another account, and whether the destination exports at
/// all.
#[tokio::test]
async fn a_report_group_states_the_owner_of_its_export_bucket() {
    let account = engine::EMULATOR_ACCOUNT_ID.to_string();
    // (case, the `exportConfig` the request carries, the owner the record states)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "a bucket named without an owner",
            json!({"exportConfigType": "S3", "s3Destination": {"bucket": "report-bucket"}}),
            json!(account),
        ),
        (
            "a bucket owned by another account",
            json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": "report-bucket", "bucketOwner": "210987654321"},
            }),
            json!("210987654321"),
        ),
        (
            "a bucket named with a path and no owner",
            json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": "report-bucket", "path": "runs", "packaging": "ZIP"},
            }),
            json!(account),
        ),
        (
            "a configuration that exports nothing",
            json!({"exportConfigType": "NO_EXPORT"}),
            Value::Null,
        ),
    ];

    for (index, (case, export_config, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        let name = format!("export-owner-{index:02}");
        let created = create_report_group(&router, &name, export_config).await;
        assert_eq!(
            at(&created, "exportConfig.s3Destination.bucketOwner"),
            expected,
            "case {case:?} / CreateReportGroup: expected the bucket owner {expected}, got \
             {created}"
        );

        let (status, read) = call(
            &router,
            "BatchGetReportGroups",
            json!({"reportGroupArns": [created["arn"].as_str().unwrap_or_default()]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: BatchGetReportGroups expected 200, got {status} with {read}"
        );
        assert_eq!(
            read["reportGroups"][0], created,
            "case {case:?}: BatchGetReportGroups must report the stored record verbatim, got \
             {read}"
        );
    }
}

/// RULE: the export destination a report group is configured with states the form its raw
/// data is written in and the key that data is encrypted under — the values the request
/// named, and otherwise the documented default packaging and the account's managed Amazon S3
/// key in the Region the destination was configured in — and every report group a batch read
/// names reports them, not only the one written last.
///
/// The rows differ along what the rule generalises over: each `ReportPackagingType` value
/// (`smithy_query(query="shape",shape="ReportPackagingType")`: ZIP | NONE), whether the
/// request names packaging or a key at all, whether it opts out of encryption, and whether
/// the destination exports at all.
#[tokio::test]
async fn a_report_group_states_the_packaging_and_key_of_its_export_destination() {
    let router = emulator();
    let managed = state::default_encryption_key(REGION);
    // (case, the `exportConfig` the request carries, the packaging and the key the record
    // states)
    let rows: Vec<(&str, Value, Value, Value)> = vec![
        (
            "a destination naming neither packaging nor a key",
            json!({"exportConfigType": "S3", "s3Destination": {"bucket": "report-bucket"}}),
            json!("NONE"),
            json!(managed),
        ),
        (
            "a destination packaging its raw data as a zip",
            json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": "report-bucket", "packaging": "ZIP"},
            }),
            json!("ZIP"),
            json!(managed),
        ),
        (
            "a destination naming the default packaging explicitly",
            json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": "report-bucket", "packaging": "NONE", "path": "runs"},
            }),
            json!("NONE"),
            json!(managed),
        ),
        (
            "a destination naming its own key",
            json!({
                "exportConfigType": "S3",
                "s3Destination": {"bucket": "report-bucket", "encryptionKey": "alias/reports"},
            }),
            json!("NONE"),
            json!("alias/reports"),
        ),
        (
            // The key the destination is configured with is what the record states, whether
            // or not the destination also opts out of encrypting what is written there:
            // the two members answer different questions, and nothing ties the key to the
            // flag.
            "a destination that opts out of encryption",
            json!({
                "exportConfigType": "S3",
                "s3Destination": {
                    "bucket": "report-bucket",
                    "packaging": "ZIP",
                    "encryptionDisabled": true,
                },
            }),
            json!("ZIP"),
            json!(managed),
        ),
        (
            "a configuration that exports nothing",
            json!({"exportConfigType": "NO_EXPORT"}),
            Value::Null,
            Value::Null,
        ),
    ];

    // Every group is created against ONE emulator, so the batch read below asks about all
    // of them at once.
    let mut created: Vec<(&str, String, Value, Value, Value)> = Vec::new();
    for (index, (case, export_config, packaging, key)) in rows.into_iter().enumerate() {
        let name = format!("export-packaging-{index:02}");
        let record = create_report_group(&router, &name, export_config).await;
        assert_eq!(
            at(&record, "exportConfig.s3Destination.packaging"),
            packaging,
            "case {case:?} / CreateReportGroup: expected the packaging {packaging}, got {record}"
        );
        assert_eq!(
            at(&record, "exportConfig.s3Destination.encryptionKey"),
            key,
            "case {case:?} / CreateReportGroup: expected the encryption key {key}, got {record}"
        );
        let arn = record["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a created report group carries an arn"))
            .to_string();
        created.push((case, arn, record, packaging, key));
    }

    // ONE read naming every group: the members are stated for each of them, and each record
    // is the one the create persisted.
    let arns: Vec<String> = created.iter().map(|(_, arn, ..)| arn.clone()).collect();
    let (status, read) = call(
        &router,
        "BatchGetReportGroups",
        json!({"reportGroupArns": arns}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReportGroups over every group: expected 200, got {status} with {read}"
    );
    for (position, (case, _, record, packaging, key)) in created.iter().enumerate() {
        let reported = &read["reportGroups"][position];
        assert_eq!(
            at(reported, "exportConfig.s3Destination.packaging"),
            *packaging,
            "case {case:?} / BatchGetReportGroups: expected the packaging {packaging}, got \
             {reported}"
        );
        assert_eq!(
            at(reported, "exportConfig.s3Destination.encryptionKey"),
            *key,
            "case {case:?} / BatchGetReportGroups: expected the encryption key {key}, got \
             {reported}"
        );
        assert_eq!(
            reported, record,
            "case {case:?}: BatchGetReportGroups must report the stored record verbatim, got \
             {read}"
        );
    }
}
