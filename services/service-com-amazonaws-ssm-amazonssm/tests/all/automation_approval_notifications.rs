// SPDX-License-Identifier: CC0-1.0

//! A waiting approval publishes once to the topic resolved for this execution.

use serde_json::json;

use crate::automation_step_actions::{at_rest, read, runbook, started, step, text};
use crate::ops_item_notifications::{
    drain, given_topic_with_a_queue, notified_at_least, router_with_sns_and_sqs,
};
use crate::parameter_store::call;

#[tokio::test]
async fn each_approval_notifies_its_resolved_topic_once() {
    let router = router_with_sns_and_sqs();
    let name = "CollectorApprovalNotices";
    let (left, first) = given_topic_with_a_queue(&router, name, "Automation-First").await;
    let (right, second) = given_topic_with_a_queue(&router, name, "Automation-Second").await;
    runbook(
        &router,
        name,
        &json!({
            "schemaVersion": "0.3",
            "parameters": {
                "Topic": {"type": "String"},
                "Request": {"type": "String"}
            },
            "mainSteps": [{
                "name": "review",
                "action": "aws:approve",
                "inputs": {"NotificationArn": "{{ Topic }}", "Message": "{{ Request }}"}
            }]
        }),
    )
    .await;
    for (topic, own, other, request) in [
        (&left, &first, &second, "Review the first change"),
        (&right, &second, &first, "Review the second change"),
    ] {
        let id = started(
            &router,
            name,
            &json!({"DocumentName": name, "Parameters": {"Topic": [topic], "Request": [request]}}),
        )
        .await;
        let notices = notified_at_least(&router, name, own, 1).await;
        let waiting = read(&router, name, &id).await;
        assert_eq!(text(&waiting, "AutomationExecutionStatus"), "Waiting");
        let gate = step(&waiting, "review");
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0]["Message"], request);
        assert_eq!(notices[0]["AutomationExecutionId"], id);
        assert_eq!(notices[0]["StepExecutionId"], gate["StepExecutionId"]);
        assert_eq!(notices[0]["StepName"], "review");
        assert_eq!(
            read(&router, name, &id).await["AutomationExecutionStatus"],
            "Waiting"
        );
        let (status, body) = call(
            &router,
            "SendAutomationSignal",
            &json!({"AutomationExecutionId": id, "SignalType": "Approve"}),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let done = at_rest(&router, name, &id).await;
        assert_eq!(text(&done, "AutomationExecutionStatus"), "Success");
        assert!(drain(&router, name, own).await.is_empty());
        assert!(drain(&router, name, other).await.is_empty());
    }
}
