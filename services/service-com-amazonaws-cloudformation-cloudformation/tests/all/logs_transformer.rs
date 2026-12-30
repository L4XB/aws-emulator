// SPDX-License-Identifier: CC0-1.0

//! Verify a transformer's complete lifecycle through CloudFormation and the owning Logs service.

use crate::harness::{call, member, settled_stack, xml_text, REGION};
use crate::logs_group_children_resources::logs;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// One empty engine carrying only the two services involved in this resource.
pub(crate) fn router() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

async fn add_group(api: &MultiServiceRouter, group: &str) {
    let (status, doc) = logs(api, "CreateLogGroup", &json!({"logGroupName": group})).await;
    assert_eq!(status, 200, "{doc}");
}

fn template(group: &str, target: &str) -> Value {
    json!({
        "Resources": {"Processor": {
            "Type": "AWS::Logs::Transformer",
            "Properties": {
                "LogGroupIdentifier": group,
                "TransformerConfig": [
                    {"ParseJSON": {"Source": "@message"}},
                    {"RenameKeys": {"Entries": [{"Key": "raw", "RenameTo": target}]}},
                    {"TypeConverter": {"Entries": [{"Key": target, "Type": "double"}]}}
                ]
            }
        }},
        "Outputs": {"Destination": {"Value": {"Ref": "Processor"}}}
    })
}

async fn submit(api: &MultiServiceRouter, action: &str, body: &Value) -> String {
    let (code, response) = call(
        api,
        action,
        &[
            member("StackName", "transforms"),
            member("TemplateBody", &body.to_string()),
        ],
    )
    .await;
    assert_eq!(code, 200, "{response}");
    settled_stack(action, api, REGION, "transforms").await
}

async fn config(api: &MultiServiceRouter, group: &str) -> Value {
    let (status, body) = logs(api, "GetTransformer", &json!({"logGroupIdentifier": group})).await;
    assert_eq!(status, 200, "{body}");
    body["transformerConfig"].clone()
}

#[tokio::test]
async fn service_follows_stack_updates_replacement_and_removal() {
    let api = router();
    let a = "/demo/daily";
    let b = "/demo/nightly";
    add_group(&api, a).await;
    add_group(&api, b).await;
    for (action, group, key, status) in [
        ("CreateStack", a, "length", "CREATE_COMPLETE"),
        ("UpdateStack", a, "depth", "UPDATE_COMPLETE"),
        ("UpdateStack", b, "depth", "UPDATE_COMPLETE"),
    ] {
        let stack = submit(&api, action, &template(group, key)).await;
        assert_eq!(
            xml_text(&stack, "StackStatus").as_deref(),
            Some(status),
            "{stack}"
        );
        assert_eq!(xml_text(&stack, "OutputValue").as_deref(), Some(group));
        let active = config(&api, group).await;
        assert_eq!(active.as_array().unwrap().len(), 3);
        assert_eq!(active[0]["parseJSON"]["source"], "@message");
        assert_eq!(active[1]["renameKeys"]["entries"][0]["renameTo"], key);
        assert_eq!(
            active[2]["typeConverter"]["entries"][0],
            json!({"key": key, "type": "double"})
        );
        assert_eq!(
            config(&api, if group == a { b } else { a }).await,
            json!([])
        );
    }
    let (code, response) = call(&api, "DeleteStack", &[member("StackName", "transforms")]).await;
    assert_eq!(code, 200, "{response}");
    settled_stack("delete", &api, REGION, "transforms").await;
    assert_eq!(config(&api, b).await, json!([]));
}

#[tokio::test]
async fn a_stack_does_not_overwrite_an_existing_transformer() {
    let api = router();
    let group = "/demo/shared";
    add_group(&api, group).await;
    let (code, response) = logs(&api, "PutTransformer", &json!({
        "logGroupIdentifier": group, "transformerConfig": [{"parseJSON": {"source": "@message"}}]
    })).await;
    assert_eq!(code, 200, "{response}");
    let baseline = config(&api, group).await;
    assert_eq!(baseline.as_array().unwrap().len(), 1);
    let stack = submit(&api, "CreateStack", &template(group, "new")).await;
    assert_eq!(
        xml_text(&stack, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "{stack}"
    );
    assert_eq!(config(&api, group).await, baseline);
}

#[tokio::test]
async fn rejected_processor_fails_the_stack() {
    let api = router();
    let group = "/demo/invalid";
    add_group(&api, group).await;
    let mut invalid = template(group, "wrong");
    invalid["Resources"]["Processor"]["Properties"]["TransformerConfig"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    let stack = submit(&api, "CreateStack", &invalid).await;
    assert_eq!(
        xml_text(&stack, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "{stack}"
    );
    assert_eq!(config(&api, group).await, json!([]));
}

#[tokio::test]
async fn a_bad_second_processor_rolls_back_its_predecessor() {
    let api = router();
    let a = "/demo/first";
    let b = "/demo/second";
    add_group(&api, a).await;
    add_group(&api, b).await;
    let mut body = template(a, "length");
    let mut second = template(b, "weight")["Resources"]["Processor"].clone();
    second["DependsOn"] = json!("Processor");
    second["Properties"]["TransformerConfig"][1]["RenameKeys"]["Entries"][0]["UnknownProperty"] =
        json!(true);
    body["Resources"]["Second"] = second;
    let stack = submit(&api, "CreateStack", &body).await;
    assert_eq!(
        xml_text(&stack, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "{stack}"
    );
    let (code, events) = call(
        &api,
        "DescribeStackEvents",
        &[member("StackName", "transforms")],
    )
    .await;
    assert_eq!(code, 200, "{events}");
    assert!(
        events.contains("<ResourceStatus>CREATE_COMPLETE</ResourceStatus>"),
        "{events}"
    );
    assert_eq!(config(&api, a).await, json!([]));
    assert_eq!(config(&api, b).await, json!([]));
}
