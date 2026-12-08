// SPDX-License-Identifier: CC0-1.0

//! The documented defaults of a submitted `DeletionConfig`, end to end over HTTP:
//! `StartEdgeConfigurationUpdate` materialises them as it stores the edge configuration,
//! so both reads that report one (`DescribeEdgeConfiguration` and
//! `ListEdgeAgentConfigurations`) report the configuration in force.
//!
//! A submodule of the `stream_configuration` suite, whose harness (the router, the
//! `restJson1` call and the condition-driven polls) these cases drive the request walk
//! through.

use super::*;

/// The value the service applies to a deletion configuration's `EdgeRetentionInHours`
/// when the submission names none: "The number of hours that you want to retain the data
/// in the stream on the Edge Agent. The default value of the retention time is 720 hours,
/// which translates to 30 days" (`smithy_query(query="shape", shape="DeletionConfig")`,
/// the `EdgeRetentionInHours` member doc). Written out here so this case is an oracle for
/// the service rather than a restatement of it.
const DEFAULT_EDGE_RETENTION_IN_HOURS: i64 = 720;

/// The value the service applies to a deletion configuration's `DeleteAfterUpload` when
/// the submission names none: "Since the default value is set to `true`, configure the
/// uploader schedule such that the media files are not being deleted before they are
/// initially uploaded to the Amazon Web Services cloud" (same shape, the
/// `DeleteAfterUpload` member doc). See [`DEFAULT_EDGE_RETENTION_IN_HOURS`].
const DEFAULT_DELETE_AFTER_UPLOAD: bool = true;

/// The band an `EdgeRetentionInHours` value may be written in: `@range(min: 1, max: 720)`
/// on the same member. Both bounds are what the rows below supply EXPLICITLY, to separate
/// a value the caller chose from the default the service applies, and a figure one past
/// either bound is refused ahead of any write.
const MIN_EDGE_RETENTION_IN_HOURS: i64 = 1;
/// See [`MIN_EDGE_RETENTION_IN_HOURS`].
const MAX_EDGE_RETENTION_IN_HOURS: i64 = 720;

/// One submitted `DeletionConfig` and the structure every read of the stored edge
/// configuration has to report for it.
struct DeletionDefaultCase {
    case: &'static str,
    /// The `DeletionConfig` the submission carries, or `None` when it carries none at all.
    submitted: Option<serde_json::Value>,
    /// The `DeletionConfig` every read has to report, or `None` when the stored
    /// configuration carries none at all.
    expected: Option<serde_json::Value>,
    /// Which `MediaUriType` the row's recorder names, so the rows differ in the members
    /// beside the one under test.
    media_uri_type: &'static str,
    /// Whether the row's recorder carries a `ScheduleConfig`.
    recorder_schedule: bool,
    /// Whether the row's configuration carries an `UploaderConfig`.
    uploader: bool,
}

/// The `EdgeConfig` of one row, built around its `DeletionConfig`.
///
/// Every value satisfies the modeled constraint of its member, so the boundary validator
/// is the oracle: `HubDeviceArn`'s IoT-thing pattern, `MediaUriSecretArn`'s Secrets
/// Manager pattern, `MediaUriType`'s enum, `ScheduleExpression`'s 11..100 length and
/// `DurationInSeconds`' 60..3600 range.
fn edge_config_for(case: &DeletionDefaultCase, hub_device_arn: &str) -> serde_json::Value {
    let mut config = serde_json::json!({
        "HubDeviceArn": hub_device_arn,
        "RecorderConfig": {
            "MediaSourceConfig": {
                "MediaUriSecretArn":
                    "arn:aws:secretsmanager:us-east-1:000000000000:secret:camera-credentials",
                "MediaUriType": case.media_uri_type
            }
        }
    });
    if case.recorder_schedule {
        config["RecorderConfig"]["ScheduleConfig"] =
            serde_json::json!({ "ScheduleExpression": "0 0 12 * * ?", "DurationInSeconds": 120 });
    }
    if case.uploader {
        config["UploaderConfig"] = serde_json::json!({
            "ScheduleConfig": { "ScheduleExpression": "0 30 * * * ?", "DurationInSeconds": 3600 }
        });
    }
    if let Some(deletion_config) = case.submitted.clone() {
        config["DeletionConfig"] = deletion_config;
    }
    config
}

/// The `EdgeConfig` `ListEdgeAgentConfigurations` reports for `stream_name` under
/// `hub_device_arn`, the second read of a stored edge configuration.
async fn listed_edge_config(
    router: &MultiServiceRouter,
    hub_device_arn: &str,
    stream_name: &str,
) -> serde_json::Value {
    let answer = list_edge_agent_configurations(router, hub_device_arn, None, None).await;
    assert_eq!(
        answer.status, 200,
        "case {stream_name:?}: ListEdgeAgentConfigurations answered {} {:?}",
        answer.status, answer.body
    );
    answer
        .body
        .get("EdgeConfigs")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| {
                    item.get("StreamName").and_then(serde_json::Value::as_str) == Some(stream_name)
                })
                .and_then(|item| item.get("EdgeConfig"))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!(
                "case {stream_name:?}: the listing carries no row for the stream: {:?}",
                answer.body
            )
        })
}

/// RULE: where a configuration member's model documentation names the value the service
/// applies when the caller provides none, the service materialises that value into the
/// structure the caller submitted as it stores it, so every read of the configuration
/// reports the value in force; a value the caller did provide is stored unchanged, and an
/// optional structure the submission named no value for stays absent rather than being
/// grown.
///
/// The rows differ along which members of the submitted `DeletionConfig` carry a value —
/// neither, each one alone, both, each published bound of the retention band, and no
/// `DeletionConfig` at all — and along the members beside it (`MediaUriType`, the
/// recorder's `ScheduleConfig`, `UploaderConfig`, `LocalSizeConfig`). Every row is read
/// back through BOTH reads that report a stored edge configuration
/// (`DescribeEdgeConfiguration` and `ListEdgeAgentConfigurations`) as well as the
/// submission's own echo.
#[tokio::test]
async fn an_edge_configurations_documented_deletion_defaults_are_materialised() {
    let router = harness();

    let cases = [
        DeletionDefaultCase {
            case: "a deletion configuration naming only LocalSizeConfig",
            submitted: Some(serde_json::json!({
                "LocalSizeConfig": { "MaxLocalMediaSizeInMB": 128 }
            })),
            expected: Some(serde_json::json!({
                "EdgeRetentionInHours": DEFAULT_EDGE_RETENTION_IN_HOURS,
                "LocalSizeConfig": { "MaxLocalMediaSizeInMB": 128 },
                "DeleteAfterUpload": DEFAULT_DELETE_AFTER_UPLOAD
            })),
            media_uri_type: "RTSP_URI",
            recorder_schedule: false,
            uploader: false,
        },
        DeletionDefaultCase {
            case: "a deletion configuration naming no member at all",
            submitted: Some(serde_json::json!({})),
            expected: Some(serde_json::json!({
                "EdgeRetentionInHours": DEFAULT_EDGE_RETENTION_IN_HOURS,
                "DeleteAfterUpload": DEFAULT_DELETE_AFTER_UPLOAD
            })),
            media_uri_type: "FILE_URI",
            recorder_schedule: true,
            uploader: true,
        },
        DeletionDefaultCase {
            case: "a deletion configuration naming the lowest retention the band accepts",
            submitted: Some(serde_json::json!({
                "EdgeRetentionInHours": MIN_EDGE_RETENTION_IN_HOURS
            })),
            expected: Some(serde_json::json!({
                "EdgeRetentionInHours": MIN_EDGE_RETENTION_IN_HOURS,
                "DeleteAfterUpload": DEFAULT_DELETE_AFTER_UPLOAD
            })),
            media_uri_type: "RTSP_URI",
            recorder_schedule: true,
            uploader: false,
        },
        DeletionDefaultCase {
            case: "a deletion configuration naming the highest retention the band accepts",
            submitted: Some(serde_json::json!({
                "EdgeRetentionInHours": MAX_EDGE_RETENTION_IN_HOURS
            })),
            expected: Some(serde_json::json!({
                "EdgeRetentionInHours": MAX_EDGE_RETENTION_IN_HOURS,
                "DeleteAfterUpload": DEFAULT_DELETE_AFTER_UPLOAD
            })),
            media_uri_type: "FILE_URI",
            recorder_schedule: false,
            uploader: true,
        },
        DeletionDefaultCase {
            // The default fills a member the submission left out; it never overrides a
            // value the submission wrote, not even the one the default happens to differ
            // from.
            case: "a deletion configuration naming only DeleteAfterUpload, as false",
            submitted: Some(serde_json::json!({ "DeleteAfterUpload": false })),
            expected: Some(serde_json::json!({
                "EdgeRetentionInHours": DEFAULT_EDGE_RETENTION_IN_HOURS,
                "DeleteAfterUpload": false
            })),
            media_uri_type: "RTSP_URI",
            recorder_schedule: true,
            uploader: true,
        },
        DeletionDefaultCase {
            case: "a deletion configuration naming every member",
            submitted: Some(serde_json::json!({
                "EdgeRetentionInHours": 24,
                "LocalSizeConfig": {
                    "MaxLocalMediaSizeInMB": 2048,
                    "StrategyOnFullSize": "DENY_NEW_MEDIA"
                },
                "DeleteAfterUpload": false
            })),
            expected: Some(serde_json::json!({
                "EdgeRetentionInHours": 24,
                "LocalSizeConfig": {
                    "MaxLocalMediaSizeInMB": 2048,
                    "StrategyOnFullSize": "DENY_NEW_MEDIA"
                },
                "DeleteAfterUpload": false
            })),
            media_uri_type: "FILE_URI",
            recorder_schedule: false,
            uploader: false,
        },
        DeletionDefaultCase {
            // The defaults belong to the members of a DeletionConfig the submission
            // carried: a submission that named none configured no deletion, so the member
            // stays absent rather than growing a structure the caller did not ask for.
            case: "a submission naming no DeletionConfig",
            submitted: None,
            expected: None,
            media_uri_type: "RTSP_URI",
            recorder_schedule: true,
            uploader: true,
        },
    ];

    // Each row gets its own stream and its own hub device, so the two reads of a row are
    // unambiguous and no row waits on another row's sync. The streams are created first
    // and then polled, so the activations the clock owes run together.
    let names: Vec<String> = (0..cases.len())
        .map(|index| format!("edge-defaults-{index}"))
        .collect();
    let hub_device_arns: Vec<String> = (0..cases.len())
        .map(|index| format!("arn:aws:iot:us-east-1:000000000000:thing/edge-defaults-hub-{index}"))
        .collect();
    for name in &names {
        // An edge configuration describes how the Edge Agent records and uploads the
        // stream's PERSISTED media, so it is written only on a stream that retains data.
        create_stream(
            &router,
            name,
            serde_json::json!({ "DataRetentionInHours": 24 }),
        )
        .await;
    }
    for name in &names {
        poll_until_active(&router, name).await;
    }

    for ((case, name), hub_device_arn) in cases.iter().zip(&names).zip(&hub_device_arns) {
        let config = edge_config_for(case, hub_device_arn);
        let answer = call(
            &router,
            "/startEdgeConfigurationUpdate",
            serde_json::json!({ "StreamName": name, "EdgeConfig": config.clone() }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected the submission to answer 200, got {} {:?}",
            case.case, answer.status, answer.body
        );

        // The submission's own echo, the single-stream read and the hub-device listing all
        // report the configuration the service stored.
        let reported = [
            (
                "the submission's echo",
                answer
                    .member("EdgeConfig")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            ),
            ("DescribeEdgeConfiguration", {
                let read = call(
                    &router,
                    "/describeEdgeConfiguration",
                    serde_json::json!({ "StreamName": name }),
                )
                .await;
                assert_eq!(
                    read.status, 200,
                    "case {:?}: expected the read to answer 200, got {} {:?}",
                    case.case, read.status, read.body
                );
                read.member("EdgeConfig")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null)
            }),
            (
                "ListEdgeAgentConfigurations",
                listed_edge_config(&router, hub_device_arn, name).await,
            ),
        ];

        for (read, reported) in &reported {
            match case.expected.as_ref() {
                Some(expected) => assert_eq!(
                    reported.get("DeletionConfig"),
                    Some(expected),
                    "case {:?}: expected {read} to report DeletionConfig {expected:?}, got \
                     {reported:?}",
                    case.case
                ),
                None => assert!(
                    reported
                        .get("DeletionConfig")
                        .is_none_or(serde_json::Value::is_null),
                    "case {:?}: expected {read} to report no DeletionConfig, got {reported:?}",
                    case.case
                ),
            }
            // Materialising the default touches nothing else: every other member of the
            // submitted structure is reported exactly as written.
            for (member, written) in config
                .as_object()
                .expect("the submitted EdgeConfig is a JSON object")
                .iter()
                .filter(|(member, _)| member.as_str() != "DeletionConfig")
            {
                assert_eq!(
                    reported.get(member),
                    Some(written),
                    "case {:?}: expected {read} to report {member} as written ({written:?}), got \
                     {reported:?}",
                    case.case
                );
            }
        }
    }
}

/// RULE: a retention the submission writes outside `EdgeRetentionInHours`' published band
/// is refused ahead of any write, so the stored configuration is the last one the service
/// accepted.
///
/// The rows are one figure below each published bound of the band and one above it.
#[tokio::test]
async fn a_retention_outside_the_published_edge_band_is_refused_and_stores_nothing() {
    let router = harness();
    let name = "edge-retention-band";
    let hub_device_arn = "arn:aws:iot:us-east-1:000000000000:thing/edge-band-hub";
    create_stream(
        &router,
        name,
        serde_json::json!({ "DataRetentionInHours": 24 }),
    )
    .await;
    poll_until_active(&router, name).await;

    let accepted = serde_json::json!({
        "HubDeviceArn": hub_device_arn,
        "RecorderConfig": {
            "MediaSourceConfig": {
                "MediaUriSecretArn":
                    "arn:aws:secretsmanager:us-east-1:000000000000:secret:camera-credentials",
                "MediaUriType": "RTSP_URI"
            }
        },
        "DeletionConfig": { "EdgeRetentionInHours": MAX_EDGE_RETENTION_IN_HOURS }
    });
    let answer = call(
        &router,
        "/startEdgeConfigurationUpdate",
        serde_json::json!({ "StreamName": name, "EdgeConfig": accepted.clone() }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"the accepted retention\": expected 200, got {} {:?}",
        answer.status, answer.body
    );

    for (case, retention) in [
        ("one hour below the band's floor", MIN_EDGE_RETENTION_IN_HOURS - 1),
        ("one hour above the band's ceiling", MAX_EDGE_RETENTION_IN_HOURS + 1),
    ] {
        let mut refused = accepted.clone();
        refused["DeletionConfig"]["EdgeRetentionInHours"] = serde_json::json!(retention);
        let answer = call(
            &router,
            "/startEdgeConfigurationUpdate",
            serde_json::json!({ "StreamName": name, "EdgeConfig": refused }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected the out-of-band retention {retention} to be refused with \
             400, got {} {:?}",
            answer.status, answer.body
        );
    }

    // The refusals wrote nothing: the stored configuration is still the accepted one, with
    // the documented default of the member it left out.
    let read = call(
        &router,
        "/describeEdgeConfiguration",
        serde_json::json!({ "StreamName": name }),
    )
    .await;
    assert_eq!(
        read.member("EdgeConfig").and_then(|config| config.get("DeletionConfig")),
        Some(&serde_json::json!({
            "EdgeRetentionInHours": MAX_EDGE_RETENTION_IN_HOURS,
            "DeleteAfterUpload": DEFAULT_DELETE_AFTER_UPLOAD
        })),
        "case \"the refusals leave the accepted configuration\": got {} {:?}",
        read.status,
        read.body
    );
}
