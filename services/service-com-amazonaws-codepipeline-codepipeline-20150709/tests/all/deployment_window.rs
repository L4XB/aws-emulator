// SPDX-License-Identifier: CC0-1.0

//! Verify local calendars at exact driver instants, then check artifact delivery
//! through the regular pipeline and S3 operations on both sides of the gate.

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, source_stage, wait_for_terminal,
    Emulator,
};
use chrono::{DateTime, Utc};
use serde_json::json;
use service_com_amazonaws_codepipeline_codepipeline_20150709::ops::types::{
    Condition, RuleDeclaration, RuleTypeId,
};
use service_com_amazonaws_codepipeline_codepipeline_20150709::state::rules::{
    evaluate_conditions, ConditionOutcome, RuleExecutionLog, CONDITION_TYPE_BEFORE_ENTRY,
};
use std::collections::BTreeMap;

const WEEK: &str = "0 * 9-16 ? * MON-FRI *";
const ZONE: &str = "America/New_York";

fn evaluate(cron: &str, zone: &str, instant: &str) -> String {
    let condition = Condition {
        result: Some("FAIL".into()),
        rules: Some(vec![RuleDeclaration {
            name: "LocalTime".into(),
            rule_type_id: RuleTypeId {
                category: "Rule".into(),
                owner: Some("AWS".into()),
                provider: "DeploymentWindow".into(),
                version: Some("1".into()),
            },
            configuration: Some(
                [
                    ("Cron".into(), cron.into()),
                    ("TimeZone".into(), zone.into()),
                ]
                .into_iter()
                .collect(),
            ),
            ..Default::default()
        }]),
    };
    let mut log = RuleExecutionLog::new();
    let at = instant.parse::<DateTime<Utc>>().unwrap().into();
    let outcome = evaluate_conditions(
        &mut log,
        "release",
        "run",
        1,
        "Publish",
        CONDITION_TYPE_BEFORE_ENTRY,
        &[condition],
        &BTreeMap::new(),
        at,
    );
    let status = log["release"][0].status.clone();
    assert_eq!(
        matches!(outcome,ConditionOutcome::Met{ref result,..} if result=="FAIL"),
        status == "Failed"
    );
    status
}

#[test]
fn local_boundaries_weekends_and_seasonal_offsets() {
    for (time, inside) in [
        ("2026-03-06T13:59:59Z", false),
        ("2026-03-06T14:00:00Z", true),
        ("2026-03-06T21:59:59Z", true),
        ("2026-03-06T22:00:00Z", false),
        ("2026-03-07T17:00:00Z", false),
        ("2026-03-08T17:00:00Z", false),
        ("2026-03-09T12:59:59Z", false),
        ("2026-03-09T13:00:00Z", true),
        ("2026-03-09T20:59:59Z", true),
        ("2026-03-09T21:00:00Z", false),
        ("2026-10-30T13:00:00Z", true),
        ("2026-11-02T13:00:00Z", false),
        ("2026-11-02T14:00:00Z", true),
        ("2026-11-02T22:00:00Z", false),
    ] {
        assert_eq!(
            evaluate(WEEK, ZONE, time),
            if inside { "Succeeded" } else { "Failed" },
            "{time}"
        );
    }
    for utc in ["2026-11-01T05:30:14Z", "2026-11-01T06:30:14Z"] {
        assert_eq!(evaluate("* 30 1 ? * SUN", ZONE, utc), "Succeeded");
    }
    for utc in ["2026-03-08T06:59:59Z", "2026-03-08T07:00:00Z"] {
        assert_eq!(evaluate("0 * 2 ? * SUN", ZONE, utc), "Failed");
    }
}

#[test]
fn ranges_steps_special_dates_and_out_of_scope_calendars() {
    for (cron, time, expected) in [
        (
            "0 0-59 9,10,11,12,13,14,15,16 ? * mon-fri",
            "2026-03-09T13:43:01Z",
            "Succeeded",
        ),
        ("0 * * ? * * 2001", "2026-03-09T14:00:00Z", "Failed"),
        ("0 * * ? * * 2198,2199", "2199-06-14T18:00:00Z", "Succeeded"),
        (
            "0 0/15 * ? * * 2024-2030/2",
            "2026-03-09T14:15:58Z",
            "Succeeded",
        ),
        ("0 * * ? * * 2024-2030/2", "2027-03-09T14:15:58Z", "Failed"),
        ("0 0 11 L-3 FEB ?", "2028-02-26T16:00:00Z", "Succeeded"),
        ("0 0 11 L FEB ?", "2028-02-29T16:00:01Z", "Succeeded"),
        ("0 0 11 ? MAR 2#2", "2026-03-09T15:00:01Z", "Succeeded"),
        ("0 * * ? * * 2026,9999", "2026-03-09T14:15:58Z", "Abandoned"),
        ("0 * * ? * * 2024/0", "2026-03-09T14:15:58Z", "Abandoned"),
        (
            "0 * * ? * * 2026 extra",
            "2026-03-09T14:15:58Z",
            "Abandoned",
        ),
        ("0 * * 1 * MON", "2026-03-09T14:15:58Z", "Abandoned"),
    ] {
        assert_eq!(evaluate(cron, ZONE, time), expected, "{cron} at {time}");
    }
    assert_eq!(
        evaluate(WEEK, "Region/Unknown", "2026-03-09T14:00:00Z"),
        "Abandoned"
    );
}

#[tokio::test]
async fn entry_window_suppresses_delivery_only_on_the_closed_path() {
    for (year, expected, delivered) in [("*", "Succeeded", true), ("2001", "Failed", false)] {
        let api = Emulator::new();
        let name = "timed-release";
        for bucket in [
            artifact_bucket(name).as_str(),
            "source-bucket",
            "deploy-bucket",
        ] {
            api.bucket(bucket).await;
        }
        let data = b"release document";
        api.put_object("source-bucket", "approved.zip", data).await;
        let mut publish = deploy_stage("Publish", "Candidate", "deploy-bucket", "sent.zip", false);
        publish["beforeEntry"] = json!({"conditions":[{"result":"FAIL","rules":[{
            "name":"Hours","ruleTypeId":{"category":"Rule","owner":"AWS","provider":"DeploymentWindow","version":"1"},
            "configuration":{"Cron":format!("0 * * ? * * {year}"),"TimeZone":ZONE}
        }]}]});
        let mut pipeline = declaration(
            name,
            json!([
                source_stage("source-bucket", "approved.zip", "Candidate"),
                publish
            ]),
            Some("QUEUED"),
        );
        pipeline["pipeline"]["pipelineType"] = json!("V2");
        api.ok("CreatePipeline", &pipeline).await;
        let id = creation_run(&api, name).await;
        let response = wait_for_terminal(&api, name, &id).await;
        assert_eq!(
            response["pipelineExecution"]["status"], expected,
            "{response}"
        );
        let records = api
            .ok("ListRuleExecutions", &json!({"pipelineName":name}))
            .await;
        let values = records["ruleExecutionDetails"].as_array().unwrap();
        assert_eq!(values.len(), 1);
        assert_eq!(values[0]["pipelineExecutionId"], id);
        assert_eq!(values[0]["stageName"], "Publish");
        assert_eq!(values[0]["status"], expected);
        let (code, body) = api.get_object("deploy-bucket", "sent.zip").await;
        if delivered {
            assert_eq!(code, 200);
            assert_eq!(body, data);
        } else {
            assert_eq!(code, 404);
            let actions = api
                .ok("ListActionExecutions", &json!({"pipelineName":name}))
                .await;
            let attempted = actions["actionExecutionDetails"].as_array().unwrap();
            assert!(attempted
                .iter()
                .any(|a| a["stageName"] == "Source" && a["status"] == "Succeeded"));
            assert!(
                attempted.iter().all(|a| a["stageName"] != "Publish"),
                "{actions}"
            );
        }
    }
}
