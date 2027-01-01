// SPDX-License-Identifier: CC0-1.0

//! The ORDER a request body writes its members in decides nothing, end to end over HTTP.
//!
//! A JSON object is unordered, so a client may write the members of an experiment report
//! configuration in any order it likes and the service has to read every one of them. This
//! suite probes exactly that for the configuration, because every rule this service applies
//! to a report configuration is applied to the STORED record
//! (`src/state/template_element_rules.rs`): a member the codec did not read would be a member
//! no rule could judge and no read could report.
//!
//! The rows are the two orders that differ — the windows written before the nested members
//! and after them — driven with a RAW body, because a body built from a serialising map is
//! written in that map's own order rather than in the one under test.

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::experiment_lifecycle::{signed_for, emulator, FALLBACK_REGION};

/// The report configuration every row sends, with `members` written in the row's own order.
fn create_body(token: &str, members: &str) -> String {
    format!(
        r#"{{
            "clientToken": "{token}",
            "description": "the member-order suite's template",
            "roleArn": "arn:aws:iam::000000000000:role/fis-member-order",
            "stopConditions": [{{ "source": "none" }}],
            "targets": {{}},
            "actions": {{
                "wait": {{ "actionId": "aws:fis:wait", "parameters": {{ "duration": "PT5M" }} }}
            }},
            "experimentReportConfiguration": {{ {members} }}
        }}"#
    )
}

/// The members of the report configuration, as text, so a row decides their order.
const WINDOWS: &str = r#""preExperimentDuration": "PT20M", "postExperimentDuration": "PT30M""#;
/// See [`WINDOWS`].
const NESTED: &str = r#""outputs": { "s3Configuration": { "bucketName": "fis-member-order" } },
    "dataSources": {
        "cloudWatchDashboards": [
            { "dashboardIdentifier": "arn:aws:cloudwatch::000000000000:dashboard/fis" }
        ]
    }"#;

/// `POST` a raw body to `uri` and read the status and the JSON answer.
async fn post_raw(router: &MultiServiceRouter, uri: &str, body: String) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "fis.us-east-1.amazonaws.com")
        .header("authorization", signed_for(FALLBACK_REGION))
        .header("content-type", "application/json")
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let answer = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, answer)
}

/// RULE: every member of an experiment report configuration is read, stored and reported
/// back, in whichever order the request body wrote them.
#[tokio::test]
async fn every_report_configuration_member_is_read_whatever_order_the_body_writes_them_in() {
    // (case, the members of the configuration in the row's own order)
    let rows: [(&str, String); 2] = [
        ("the windows last", format!("{NESTED}, {WINDOWS}")),
        ("the windows first", format!("{WINDOWS}, {NESTED}")),
    ];
    for (case, members) in rows {
        let router = emulator();
        let (status, created) = post_raw(
            &router,
            "/experimentTemplates",
            create_body("member-order", &members),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateExperimentTemplate, got {status} with \
             {created:?}"
        );
        let id = created["experimentTemplate"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no experimentTemplate.id in {created:?}"))
            .to_string();

        let request = ::http::Request::builder()
            .method("GET")
            .uri(format!("/experimentTemplates/{id}"))
            .header("host", "fis.us-east-1.amazonaws.com")
            .header("authorization", signed_for(FALLBACK_REGION))
            .body(Bytes::new())
            .expect("the test request is well formed");
        let response = router.dispatch(request).await;
        let read: Value =
            serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);

        for answer in [&created, &read] {
            let configuration = &answer["experimentTemplate"]["experimentReportConfiguration"];
            assert_eq!(
                configuration["preExperimentDuration"].as_str(),
                Some("PT20M"),
                "case {case:?}: expected the pre-experiment window, got {configuration:?}"
            );
            assert_eq!(
                configuration["postExperimentDuration"].as_str(),
                Some("PT30M"),
                "case {case:?}: expected the post-experiment window, got {configuration:?}"
            );
            assert_eq!(
                configuration["outputs"]["s3Configuration"]["bucketName"].as_str(),
                Some("fis-member-order"),
                "case {case:?}: expected the output bucket, got {configuration:?}"
            );
            assert_eq!(
                configuration["dataSources"]["cloudWatchDashboards"][0]["dashboardIdentifier"]
                    .as_str(),
                Some("arn:aws:cloudwatch::000000000000:dashboard/fis"),
                "case {case:?}: expected the dashboard data source, got {configuration:?}"
            );
        }
    }
}
