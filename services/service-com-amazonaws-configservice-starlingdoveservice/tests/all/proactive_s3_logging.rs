// SPDX-License-Identifier: CC0-1.0

//! A proactive evaluation must never replace a different proposal for the same bucket.
use crate::config_setup_and_rule_loop::{
    settled_evaluation_summary, with_recorder_and_channel, Emulator,
};
use serde_json::{json, Value};
use std::time::Duration;

async fn install(api: &Emulator, name: &str, params: Value) {
    api.ok(
        "PutConfigRule",
        &json!({"ConfigRule": {
            "ConfigRuleName": name,
            "Source": {"Owner":"AWS","SourceIdentifier":"S3_BUCKET_LOGGING_ENABLED"},
            "InputParameters": params.to_string(),
            "Scope":{"ComplianceResourceTypes":["AWS::S3::Bucket"]},
            "EvaluationModes":[{"Mode":"PROACTIVE"}]
        }}),
    )
    .await;
}

async fn propose(api: &Emulator, route: Option<(&str, &str)>) -> String {
    let mut document = json!({"BucketName":"local-source"});
    if let Some((destination, prefix)) = route {
        document["LoggingConfiguration"] =
            json!({"DestinationBucketName":destination,"LogFilePrefix":prefix});
    }
    api.ok(
        "StartResourceEvaluation",
        &json!({
            "EvaluationMode":"PROACTIVE", "EvaluationTimeout":2,
            "ResourceDetails":{
                "ResourceType":"AWS::S3::Bucket","ResourceId":"local-source",
                "ResourceConfiguration":document.to_string()
            }
        }),
    )
    .await["ResourceEvaluationId"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn verdict(api: &Emulator, id: &str, expected: &str) -> Vec<Value> {
    let value = settled_evaluation_summary(api, "S3 proposal", id, Duration::from_secs(5)).await;
    assert_eq!(value["EvaluationStatus"]["Status"], "SUCCEEDED", "{value}");
    assert_eq!(value["Compliance"], expected);
    assert_eq!(value["ResourceEvaluationId"], id);
    let response = api
        .ok(
            "GetComplianceDetailsByResource",
            &json!({"ResourceEvaluationId":id}),
        )
        .await;
    let rows = response["EvaluationResults"].as_array().unwrap().clone();
    for row in &rows {
        assert_eq!(
            row["EvaluationResultIdentifier"]["ResourceEvaluationId"],
            id
        );
        assert_eq!(
            row["EvaluationResultIdentifier"]["EvaluationResultQualifier"]["EvaluationMode"],
            "PROACTIVE"
        );
    }
    rows
}

#[tokio::test]
async fn proposals_are_isolated_by_execution_even_after_a_rule_update() {
    let api = Emulator::new();
    with_recorder_and_channel(&api).await;
    install(
        &api,
        "logging",
        json!({"targetBucket":"local-archive","targetPrefix":"access/"}),
    )
    .await;
    let mut ids = Vec::new();
    for route in [
        Some(("local-archive", "access/")),
        None,
        Some(("elsewhere", "access/")),
        Some(("local-archive", "access")),
    ] {
        let id = propose(&api, route).await;
        assert!(!ids.contains(&id));
        ids.push(id);
    }
    install(&api, "logging", json!({"targetBucket":"elsewhere"})).await;
    ids.push(propose(&api, Some(("elsewhere", "other"))).await);
    for (index, id) in ids.iter().enumerate().rev() {
        let expected = if index == 0 || index == 4 {
            "COMPLIANT"
        } else {
            "NON_COMPLIANT"
        };
        let rows = verdict(&api, id, expected).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["ComplianceType"], expected);
    }
    let live = api
        .ok(
            "GetComplianceDetailsByResource",
            &json!({"ResourceType":"AWS::S3::Bucket","ResourceId":"local-source"}),
        )
        .await;
    assert_eq!(live["EvaluationResults"], json!([]));
}

#[tokio::test]
async fn individual_verdicts_survive_rollup_and_filtering() {
    let api = Emulator::new();
    with_recorder_and_channel(&api).await;
    install(&api, "destination", json!({"targetBucket":"local-archive"})).await;
    install(&api, "prefix", json!({"targetPrefix":"audit/"})).await;
    let id = propose(&api, Some(("local-archive", "access/"))).await;
    let rows = verdict(&api, &id, "NON_COMPLIANT").await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["ComplianceType"], "COMPLIANT");
    assert_eq!(rows[1]["ComplianceType"], "NON_COMPLIANT");
    let filtered = api
        .ok(
            "GetComplianceDetailsByResource",
            &json!({"ResourceEvaluationId":id,"ComplianceTypes":["NON_COMPLIANT"]}),
        )
        .await;
    assert_eq!(filtered["EvaluationResults"], json!([rows[1]]));
}

#[tokio::test]
async fn an_unsupported_rule_cannot_inherit_a_spurious_success() {
    let api = Emulator::new();
    with_recorder_and_channel(&api).await;
    install(&api, "logging", json!({"targetPrefix":"access/"})).await;
    api.ok(
        "PutConfigRule",
        &json!({"ConfigRule": {
            "ConfigRuleName": "unimplemented",
            "Source": {"Owner":"AWS","SourceIdentifier":"REQUIRED_TAGS"},
            "EvaluationModes":[{"Mode":"PROACTIVE"}]
        }}),
    )
    .await;
    let id = propose(&api, Some(("local-archive", "access/"))).await;
    let result = settled_evaluation_summary(&api, "mixed", &id, Duration::from_secs(5)).await;
    assert_eq!(result["EvaluationStatus"]["Status"], "FAILED");
    assert!(result["EvaluationStatus"]["FailureReason"]
        .as_str()
        .unwrap()
        .contains("timed out"));
}

#[tokio::test]
async fn proposals_cannot_report_a_rule_scoped_to_a_different_bucket() {
    let api = Emulator::new();
    with_recorder_and_channel(&api).await;
    api.ok("PutConfigRule", &json!({"ConfigRule": {
        "ConfigRuleName": "different",
        "Source": {"Owner":"AWS","SourceIdentifier":"S3_BUCKET_LOGGING_ENABLED"},
        "Scope":{"ComplianceResourceTypes":["AWS::S3::Bucket"],"ComplianceResourceId":"another-source"},
        "EvaluationModes":[{"Mode":"PROACTIVE"}]
    }})).await;
    let id = propose(&api, None).await;
    let rows = verdict(&api, &id, "NOT_APPLICABLE").await;
    assert!(rows.is_empty());
}

#[tokio::test]
async fn destination_defaults_to_source_and_prefix_defaults_to_empty() {
    let api = Emulator::new();
    with_recorder_and_channel(&api).await;
    install(&api, "same-bucket", json!({"targetBucket":"local-source"})).await;
    install(&api, "other-prefix", json!({"targetPrefix":"audit/"})).await;
    let request = json!({
        "EvaluationMode":"PROACTIVE", "EvaluationTimeout":2,
        "ResourceDetails":{
            "ResourceType":"AWS::S3::Bucket","ResourceId":"local-source",
            "ResourceConfiguration":json!({"BucketName":"local-source","LoggingConfiguration":{}}).to_string()
        }
    });
    let started = api.ok("StartResourceEvaluation", &request).await;
    let rows = verdict(
        &api,
        started["ResourceEvaluationId"].as_str().unwrap(),
        "NON_COMPLIANT",
    )
    .await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["ComplianceType"], "NON_COMPLIANT");
    assert_eq!(rows[1]["ComplianceType"], "COMPLIANT");
}
