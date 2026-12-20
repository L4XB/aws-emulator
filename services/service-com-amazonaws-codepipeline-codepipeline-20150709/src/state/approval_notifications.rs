// SPDX-License-Identifier: CC0-1.0

//! Manual approval transitions delivered to matching Developer Tools notification rules.
//! https://docs.aws.amazon.com/dtconsole/latest/userguide/concepts.html
//! https://docs.aws.amazon.com/codepipeline/latest/userguide/detect-state-changes-cloudwatch-events.html
//! Only standard, unencrypted, same-account SNS targets are modeled here.

use super::events::{StateChange, ACTION_EXECUTION_STATE_CHANGE, EVENT_SOURCE};
use aws_smithy_runtime_api::client::http::HttpConnector;
use aws_smithy_types::{body::SdkBody, date_time::Format, DateTime};
use serde_json::{json, Value};
use service_common::iam_authorization::{resource_decision, Decision, Request};
use smithy_server_runtime::EmbeddedEmulator;

const SERVICE: &str = "codestar-notifications";

fn event(change: &StateChange) -> Option<&'static str> {
    let kind = &change.detail["type"];
    if change.detail_type != ACTION_EXECUTION_STATE_CHANGE
        || kind["category"] != "Approval"
        || kind["owner"] != "AWS"
        || kind["provider"] != "Manual"
    {
        return None;
    }
    match change.detail["state"].as_str()? {
        "STARTED" => Some("codepipeline-pipeline-manual-approval-needed"),
        "SUCCEEDED" => Some("codepipeline-pipeline-manual-approval-succeeded"),
        "FAILED" => Some("codepipeline-pipeline-manual-approval-failed"),
        _ => None,
    }
}

// Read the regional rule catalog through its public API. The service may be
// absent from a partial router. No failure here changes the approval outcome.
async fn read(callback: &EmbeddedEmulator, region: &str, path: &str, body: Value) -> Option<Value> {
    let host = format!("{SERVICE}.{region}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .body(serde_json::to_vec(&body).ok()?)
        .ok()?;
    service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        SERVICE,
        region,
        callback,
    )
    .await
    .ok()?;
    let (parts, bytes) = request.into_parts();
    let req = http::Request::from_parts(parts, SdkBody::from(bytes::Bytes::from(bytes)));
    let req = aws_smithy_runtime_api::http::Request::try_from(req).ok()?;
    let response = HttpConnector::call(&callback.http_connector(), req)
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    serde_json::from_slice(response.body().bytes()?).ok()
}

fn grants_publish(policy: &str, topic: &str, rule: &str) -> bool {
    let principals = ["codestar-notifications.amazonaws.com".to_owned()];
    let context = [
        ("aws:SourceArn".to_owned(), rule.to_owned()),
        (
            "aws:SourceAccount".to_owned(),
            engine::emulator_account_id().to_owned(),
        ),
    ];
    let keys = ["aws:SourceArn", "aws:SourceAccount"];
    let req = Request::new("sns:Publish", topic, &principals)
        .with_context(&context)
        .with_published_keys(&keys);
    resource_decision(policy, &req) == Decision::Allowed
}

fn notification(change: &StateChange, region: &str, rule: &Value, id: &str) -> Option<Value> {
    if rule["Status"] != "ENABLED"
        || rule["Resource"] != change.pipeline_arn
        || !rule["EventTypes"]
            .as_array()?
            .iter()
            .any(|entry| entry["EventTypeId"] == id)
    {
        return None;
    }
    let mut extra = json!({});
    match rule["DetailType"].as_str()? {
        "BASIC" => (),
        "FULL" => {
            // Local routers have no AWS console. Preserve the resolved manual
            // prompt while omitting console links and approval parameters.
            if let Some(data) = change.approval_summary.as_ref() {
                extra["customData"] = json!(data);
            }
        }
        _ => return None,
    }
    let time = DateTime::from_millis(change.at)
        .fmt(Format::DateTime)
        .ok()?;
    Some(json!({
        "account":engine::emulator_account_id(),
        "region":region,
        "time":time,
        "source":EVENT_SOURCE,
        "detailType":change.detail_type,
        "notificationRuleArn":rule["Arn"],
        "resources":[change.pipeline_arn],
        "detail":change.detail,
        "additionalAttributes":extra,
    }))
}

async fn deliver(callback: &EmbeddedEmulator, region: &str, rule: &Value, message: &Value) {
    let Some(targets) = rule["Targets"].as_array() else {
        return;
    };
    let Some(arn) = rule["Arn"].as_str() else {
        return;
    };
    let client = service_common::sns_client::sns_client(callback, region);
    for target in targets {
        if target["TargetType"] != "SNS" || target["TargetStatus"] != "ACTIVE" {
            continue;
        }
        let Some(address) = target["TargetAddress"].as_str() else {
            continue;
        };
        let Some(topic) = service_common::arn::parse(address) else {
            continue;
        };
        if topic.vendor != "sns"
            || topic.region != region
            || topic.account != engine::emulator_account_id()
            || topic.resource.contains(':')
            || topic.resource.ends_with(".fifo")
        {
            continue;
        }
        let Ok(found) = client
            .get_topic_attributes()
            .topic_arn(address)
            .send()
            .await
        else {
            continue;
        };
        let Some(attrs) = found.attributes() else {
            continue;
        };
        if attrs
            .get("KmsMasterKeyId")
            .is_some_and(|key| !key.is_empty())
            || !attrs
                .get("Policy")
                .is_some_and(|p| grants_publish(p, address, arn))
        {
            continue;
        }
        if client
            .publish()
            .topic_arn(address)
            .message(message.to_string())
            .send()
            .await
            .is_err()
        {
            tracing::warn!("Failed to deliver a manual approval notice");
        }
    }
}

/// Each transition is removed from the pipeline queue once. Use its source
/// ARN for the Region even when a different regional call drains the queue.
pub(super) async fn publish(callback: &EmbeddedEmulator, change: &StateChange) {
    let Some(id) = event(change) else { return };
    let Some(pipeline) = service_common::arn::parse(&change.pipeline_arn) else {
        return;
    };
    if pipeline.vendor != "codepipeline" || pipeline.account != engine::emulator_account_id() {
        return;
    }
    let region = pipeline.region;
    let mut request = json!({"Filters":[{"Name":"RESOURCE","Value":change.pipeline_arn},
        {"Name":"EVENT_TYPE_ID","Value":id}],"MaxResults":100});
    let mut seen = std::collections::BTreeSet::new();
    loop {
        let Some(page) = read(callback, region, "listNotificationRules", request.clone()).await
        else {
            return;
        };
        let Some(rules) = page["NotificationRules"].as_array() else {
            return;
        };
        let count = seen.len();
        for row in rules {
            let Some(arn) = row["Arn"].as_str() else {
                continue;
            };
            if !seen.insert(arn.to_owned()) {
                continue;
            }
            let Some(rule) = read(
                callback,
                region,
                "describeNotificationRule",
                json!({"Arn":arn}),
            )
            .await
            else {
                continue;
            };
            if rule["Arn"] == arn {
                if let Some(notice) = notification(change, region, &rule, id) {
                    deliver(callback, region, &rule, &notice).await;
                }
            }
        }
        let Some(next) = page["NextToken"].as_str() else {
            break;
        };
        if next.is_empty() || seen.len() == count {
            break;
        }
        request["NextToken"] = json!(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: &str = "us-east-1";

    fn action(state: &str) -> StateChange {
        StateChange {
            detail_type: ACTION_EXECUTION_STATE_CHANGE,
            pipeline_arn: engine::emulator_arn("codepipeline", REGION, "daily-release"),
            at: 1_700_000_000_000,
            approval_summary: Some("review the manifest".to_owned()),
            detail: json!({"state":state,"stage":"Verify","action":"Approve",
                           "type":{"owner":"AWS","category":"Approval","provider":"Manual"}}),
        }
    }

    #[test]
    fn only_native_manual_transitions_are_eligible() {
        for (state, suffix) in [
            ("STARTED", "needed"),
            ("FAILED", "failed"),
            ("SUCCEEDED", "succeeded"),
        ] {
            let item = action(state);
            assert_eq!(
                event(&item).unwrap(),
                format!("codepipeline-pipeline-manual-approval-{suffix}")
            );
        }
        assert!(event(&action("ABANDONED")).is_none());
        for (field, substitute) in [
            ("category", "Source"),
            ("owner", "Custom"),
            ("provider", "Other"),
        ] {
            let mut item = action("STARTED");
            item.detail["type"][field] = json!(substitute);
            assert!(event(&item).is_none());
        }
    }

    #[test]
    fn basic_differs_from_full_and_the_raw_bus_payload_is_untouched() {
        let item = action("STARTED");
        let id = event(&item).unwrap();
        let mut rule = json!({"Status":"ENABLED","DetailType":"BASIC","Resource":item.pipeline_arn,
                               "Arn":engine::emulator_arn(SERVICE,REGION,"notificationrule/one"),
                               "EventTypes":[{"EventTypeId":id}]});
        let basic = notification(&item, REGION, &rule, id).unwrap();
        assert_eq!(basic["detailType"], ACTION_EXECUTION_STATE_CHANGE);
        assert!(basic.get("detail-type").is_none());
        assert_eq!(basic["notificationRuleArn"], rule["Arn"]);
        assert_eq!(basic["resources"], json!([item.pipeline_arn]));
        assert_eq!(basic["additionalAttributes"], json!({}));
        assert!(!basic.to_string().contains("review the manifest"));
        rule["DetailType"] = json!("FULL");
        let full = notification(&item, REGION, &rule, id).unwrap();
        assert_eq!(
            full["additionalAttributes"]["customData"],
            "review the manifest"
        );
        assert_eq!(full["detail"], basic["detail"]);
        assert_eq!(full["detail"], item.detail);
        for (key, value) in [
            ("Resource", json!("unrelated")),
            ("EventTypes", json!([])),
            ("Status", json!("DISABLED")),
            ("DetailType", json!("UNKNOWN")),
        ] {
            let mut other = rule.clone();
            other[key] = value;
            assert!(notification(&item, REGION, &other, id).is_none());
        }
    }

    #[test]
    fn publication_requires_a_matching_service_rule_and_target() {
        let topic = engine::emulator_arn("sns", REGION, "reviewers");
        let rule = engine::emulator_arn(SERVICE, REGION, "notificationrule/one");
        let policy = json!({"Version":"2012-10-17","Statement":[{
            "Effect":"Allow","Principal":{"Service":"codestar-notifications.amazonaws.com"},
            "Action":"sns:Publish","Resource":topic,
            "Condition":{"ArnEquals":{"aws:SourceArn":rule}}}]})
        .to_string();
        assert!(grants_publish(&policy, &topic, &rule));
        assert!(!grants_publish(&policy, &topic, &format!("{rule}-other")));
        assert!(!grants_publish(&policy, &format!("{topic}-other"), &rule));
        assert!(!grants_publish(
            &policy.replace(
                "codestar-notifications.amazonaws.com",
                "events.amazonaws.com"
            ),
            &topic,
            &rule
        ));
    }
}
