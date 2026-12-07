// SPDX-License-Identifier: CC0-1.0

//! The SNS NOTIFICATION ENVELOPE a CloudFormation-deployed alarm's action puts on the subscribed
//! queue, and that the estate's PHYSICAL NAMES — the alarm's included — are no part of it.
//!
//! The RULE under test: **a metric alarm moved into `ALARM` executes the `AlarmActions` configured
//! for that state, so each SNS topic ARN among them is published the alarm's notification and
//! hands it to every confirmed subscription — an `sqs` subscription receiving one SQS message
//! whose `Body` is the SNS notification envelope (`Type` = `Notification`, `TopicArn` = the topic
//! that published it, `MessageId` = that publish's own id) and whose `Message` is the alarm
//! document naming the alarm and the state it moved to. Which NAME the alarm, the topic and the
//! queue carry is no part of that rule: an estate whose identifiers CloudFormation generated
//! behaves exactly as one whose template spells them out, and the alarm's generated physical name
//! is the name CloudWatch holds, the name `SetAlarmState` drives and the name the notification
//! reports.**
//!
//! Sources: "when the updated state differs from the previous value, the action configured for the
//! appropriate state is invoked. For example, if your alarm is configured to send an Amazon SNS
//! message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS
//! message"
//! (`smithy_query(query="operation",operation="SetAlarmState",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`),
//! and "the actions to execute when this alarm transitions to the ALARM state from any other
//! state. Each action is specified as an Amazon Resource Name (ARN). Valid Values: Amazon SNS
//! actions: arn:aws:sns:region:account-id:sns-topic-name"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions",model_path=…)`).
//!
//! Four services have to agree for that to hold, and each row drives all four over their own wires
//! through the whole mounted service set: CloudFormation provisions the queue, the topic, the
//! subscription, the queue policy and the alarm; CloudWatch publishes; SNS fans the notification
//! out; SQS holds what arrived.
//!
//! What only this pair of suites reaches, beside
//! [`crate::cloudwatch_cfn_alarm_action_topic_policy`] (which names every resource and reads only
//! the document INSIDE the envelope) and
//! [`crate::cloudwatch_cfn_alarm_notification_on_a_started_emulator`] (which leaves the queue's
//! and the topic's names to CloudFormation but always DECLARES the alarm's):
//!
//! * **The ALARM's own name is CloudFormation's.** A row that declares no `AlarmName` is driven by
//!   the physical id `DescribeStackResources` reports for the alarm, so an alarm the provisioner
//!   created under another name — or one `Ref` resolves to while CloudWatch holds nothing — is a
//!   failure a test reports rather than one only a client sees.
//! * **The whole ENVELOPE the subscriber reads.** A consumer of such a queue routes on the
//!   envelope's `Type` and `TopicArn` before it ever parses `Message`, so both are asserted here;
//!   no sibling suite reads either.
//!
//! This suite's rows differ along the first axis the rule generalises over: whether the template
//! spells the queue's, the topic's and the alarm's names out or leaves all three to
//! CloudFormation. [`crate::cloudwatch_cfn_unnamed_alarm_notification_grant`] drives the second —
//! the grant the topic's own document makes — over the driver this file exports.
//!
//! Both estates are deployed before either alarm is forced, so each row's alarm is forced with the
//! other row's estate already standing. Nothing waits out a span: every wait is on the CONDITION,
//! bounded by a generous deadline.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element, outputs_of, physical_ids_of};

/// The Region the whole estate lives in, and so the Region the stacks belong to.
const REGION: &str = "us-west-2";

/// CloudWatch's `X-Amz-Target` prefix and its signing name (`sigv4Name: monitoring`).
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";

/// The service principal SNS performs its delivery to a subscribed queue as, which that queue's
/// own policy has to allow.
const SNS_PRINCIPAL: &str = "sns.amazonaws.com";

/// The `Type` every SNS notification envelope carries, which is what a consumer of such a queue
/// routes on before it parses anything else.
const NOTIFICATION_TYPE: &str = "Notification";

/// The state every row forces its alarm into, and so the state its notification must report.
pub(crate) const ALARM: &str = "ALARM";

/// How long a row waits for a stack to settle, for a history item or for a delivery, and how often
/// it looks again. Generous, so a loaded host delays a row instead of deciding it.
pub(crate) const DEADLINE: Duration = Duration::from_secs(120);
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The whole emulator over one engine, exactly as the binary assembles it.
///
/// `pub(crate)` with the rest of this estate driver: the sibling suite that drives the grant axis
/// builds the same estate, and a suite that spelled these wires again would be asserting something
/// slightly different from this one.
pub(crate) fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(engine);
    // Signature verification is the front door's concern, not this suite's.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` whose credential scope names `service` in [`REGION`], which is what
/// routes the request.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One `awsQuery` form call, answering the HTTP status and the body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One CloudFormation call, which must answer 200.
async fn cfn(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "cloudformation", "2010-05-15", action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudFormation {action}, got {status} with {body}"
    );
    body
}

/// One `X-Amz-Target` RPC call, which must answer 200.
async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// One CloudWatch call (`awsJson1_0`).
pub(crate) async fn cw(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(
        router,
        case,
        CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_TARGET_PREFIX,
        operation,
        body,
    )
    .await
}

/// One Amazon SQS call (`awsJson1_0`).
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    rpc(router, case, "sqs", "AmazonSQS", operation, body).await
}

/// What the document a row's stack declares for its topic grants.
///
/// The action names are Amazon SNS's own as a POLICY spells them — `SNS:<action>`, where
/// `Publish`, `Subscribe` and `GetTopicAttributes` are three of that service's operations
/// (`smithy_query(query="list_operations",model_path="services/service-com-amazonaws-sns-amazonsimplenotificationservice/smithy-model/com-amazonaws-sns-amazonsimplenotificationservice.json")`)
/// and `Receive` is one of the permission-only actions a topic policy may name beside them.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Grant {
    /// The stack declares no topic policy at all, so the one the topic came up with stands.
    Undeclared,
    /// A least-privilege action list that omits the publish.
    WithoutPublish,
    /// That same list with the publish added.
    WithPublish,
    /// Every action of the service, through an action wildcard.
    Wildcard,
}

impl Grant {
    /// The `Action` member the row's `AWS::SNS::TopicPolicy` declares, or `None` for a row whose
    /// stack declares no topic policy.
    fn actions(self) -> Option<Value> {
        match self {
            Self::Undeclared => None,
            Self::WithoutPublish => Some(json!([
                "SNS:Subscribe",
                "SNS:Receive",
                "SNS:GetTopicAttributes"
            ])),
            Self::WithPublish => Some(json!([
                "SNS:Subscribe",
                "SNS:Receive",
                "SNS:GetTopicAttributes",
                "SNS:Publish"
            ])),
            Self::Wildcard => Some(json!("SNS:*")),
        }
    }

    /// How many notifications the queue subscribed to the topic receives: one where the document
    /// in force grants the publish, none where it withholds it.
    pub(crate) fn delivered(self) -> usize {
        match self {
            Self::WithoutPublish => 0,
            Self::Undeclared | Self::WithPublish | Self::Wildcard => 1,
        }
    }
}

/// One row: how the estate is identified and what the document in force on its topic grants.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    /// The row's own suffix, so no two rows share a stack, an alarm or a physical name.
    pub(crate) suffix: &'static str,
    /// Whether the template spells the queue's, the topic's and the alarm's names out.
    pub(crate) named: bool,
    pub(crate) grant: Grant,
}

impl Row {
    pub(crate) fn stack(&self) -> String {
        format!("deployed-alarm-envelope-{}", self.suffix)
    }
}

/// The template a row deploys: a queue, a topic the queue is subscribed to, the queue policy that
/// lets SNS write to it, an alarm whose `AlarmActions` is that topic, and — where the row's grant
/// declares one — the topic policy that decides the alarm's publish.
///
/// A row that is not `named` declares no `QueueName`, no `TopicName` and no `AlarmName`, so all
/// three resources are deployed under the physical names CloudFormation generates. Every reference
/// between the resources is an intrinsic (`Ref`, `Fn::GetAtt`), including the ones NESTED inside
/// the two policy documents, and the queue policy's grant is scoped to the publishing topic with
/// `aws:SourceArn` — the form AWS documents for a queue behind a topic — so the delivery is
/// decided against a CONDITIONED statement rather than a bare allow.
fn template(row: &Row) -> String {
    let mut queue = json!({"Type": "AWS::SQS::Queue"});
    let mut topic = json!({"Type": "AWS::SNS::Topic"});
    let mut alarm_properties = json!({
        "Namespace": "Custom/DeployedEnvelope",
        "MetricName": "check",
        "Statistic": "Average",
        "Period": 60,
        "EvaluationPeriods": 1,
        "Threshold": 1,
        "ComparisonOperator": "GreaterThanThreshold",
        "TreatMissingData": "notBreaching",
        "AlarmActions": [{"Ref": "Topic"}],
    });
    if row.named {
        queue["Properties"] = json!({"QueueName": format!("{}-queue", row.stack())});
        topic["Properties"] = json!({"TopicName": format!("{}-topic", row.stack())});
        alarm_properties["AlarmName"] = json!(format!("{}-alarm", row.stack()));
    }
    let mut resources = json!({
        "Queue": queue,
        "Topic": topic,
        "Subscription": {
            "Type": "AWS::SNS::Subscription",
            "Properties": {
                "TopicArn": {"Ref": "Topic"},
                "Protocol": "sqs",
                "Endpoint": {"Fn::GetAtt": ["Queue", "Arn"]},
            },
        },
        "QueuePolicy": {
            "Type": "AWS::SQS::QueuePolicy",
            "Properties": {
                "Queues": [{"Ref": "Queue"}],
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Sid": "AllowTheTopicToSend",
                        "Effect": "Allow",
                        "Principal": {"Service": SNS_PRINCIPAL},
                        "Action": "sqs:SendMessage",
                        "Resource": {"Fn::GetAtt": ["Queue", "Arn"]},
                        "Condition": {"ArnEquals": {"aws:SourceArn": {"Ref": "Topic"}}},
                    }],
                },
            },
        },
        "Alarm": {"Type": "AWS::CloudWatch::Alarm", "Properties": alarm_properties},
    });
    if let Some(actions) = row.grant.actions() {
        resources["TopicPolicy"] = json!({
            "Type": "AWS::SNS::TopicPolicy",
            "Properties": {
                "Topics": [{"Ref": "Topic"}],
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Sid": "DeclaredByTheStack",
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Action": actions,
                        "Resource": {"Ref": "Topic"},
                    }],
                },
            },
        });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an alarm, the topic it notifies and the queue subscribed to that topic",
        "Resources": resources,
        "Outputs": {
            "QueueUrl": {"Value": {"Ref": "Queue"}},
            "TopicArn": {"Value": {"Ref": "Topic"}},
        },
    })
    .to_string()
}

/// What one row's deployment published: the queue a notification arrives on, the topic the alarm's
/// action names, and the physical name the alarm carries.
pub(crate) struct Deployed {
    pub(crate) queue_url: String,
    pub(crate) topic_arn: String,
    pub(crate) alarm: String,
}

/// Deploy one row's stack, wait for it to settle, and read what the estate is identified by —
/// including, for a row that declares no `AlarmName`, the physical name CloudFormation gave the
/// alarm, which every later call drives.
pub(crate) async fn deploy(router: &MultiServiceRouter, row: &Row) -> Deployed {
    let case = row.case;
    let stack = row.stack();
    let body = template(row);
    cfn(
        router,
        case,
        "CreateStack",
        &[("StackName", &stack), ("TemplateBody", &body)],
    )
    .await;
    let giving_up_at = Instant::now() + DEADLINE;
    let described = loop {
        let described = cfn(router, case, "DescribeStacks", &[("StackName", &stack)]).await;
        let settled = opt_element(&described, "StackStatus")
            .is_none_or(|status| status != "CREATE_IN_PROGRESS");
        if settled || Instant::now() >= giving_up_at {
            break described;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    let status = opt_element(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        status, "CREATE_COMPLETE",
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {status:?} in {described}"
    );

    let outputs = outputs_of(&described);
    let queue_url = outputs
        .get("QueueUrl")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl output in {described}"));
    let topic_arn = outputs
        .get("TopicArn")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no TopicArn output in {described}"));

    // The name the ALARM carries is CloudFormation's own account of it: the physical id of the
    // `AWS::CloudWatch::Alarm` resource.
    let resources = cfn(
        router,
        case,
        "DescribeStackResources",
        &[("StackName", &stack)],
    )
    .await;
    let alarm = physical_ids_of(&resources)
        .get("Alarm")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no physical id for the alarm in {resources}"));
    if row.named {
        assert_eq!(
            alarm,
            format!("{stack}-alarm"),
            "case {case:?}: a declared AlarmName is the alarm's physical id, got {alarm:?}"
        );
    } else {
        assert!(
            alarm.starts_with(&stack) && alarm.len() > stack.len(),
            "case {case:?}: a generated alarm name is the stack's name and more, got {alarm:?}"
        );
    }

    // The alarm the stack declared really exists in CloudWatch, under that name and with the
    // stack's topic as its action: the force below acts on the resource that service holds rather
    // than on anything CloudFormation reports for itself.
    let held = cw(
        router,
        case,
        "DescribeAlarms",
        &json!({"AlarmNames": [&alarm]}),
    )
    .await;
    assert_eq!(
        held["MetricAlarms"][0]["AlarmName"].as_str(),
        Some(alarm.as_str()),
        "case {case:?}: CloudWatch must hold the alarm the stack declared, got {held}"
    );
    assert_eq!(
        held["MetricAlarms"][0]["AlarmActions"][0].as_str(),
        Some(topic_arn.as_str()),
        "case {case:?}: the alarm's action must name the topic the stack created, got {held}"
    );

    Deployed {
        queue_url,
        topic_arn,
        alarm,
    }
}

/// Force the alarm `name` into `ALARM`, the transition that fires its `AlarmActions`.
pub(crate) async fn force_into_alarm(router: &MultiServiceRouter, case: &str, name: &str) {
    cw(
        router,
        case,
        "SetAlarmState",
        &json!({
            "AlarmName": name,
            "StateValue": ALARM,
            "StateReason": "forced by the deployed-envelope suites",
        }),
    )
    .await;
}

/// The `HistoryData` document of the newest `Action` item the alarm `name` recorded, once it has
/// recorded one: the record is written as the action completes, so this reads it the way a client
/// polling the history does — and it is what makes a row expecting NOTHING honest, the dispatcher
/// having executed or refused the action by the time the item exists.
pub(crate) async fn settled_action_record(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Value {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let history = cw(
            router,
            case,
            "DescribeAlarmHistory",
            &json!({"AlarmName": name, "HistoryItemType": "Action"}),
        )
        .await;
        let data = history["AlarmHistoryItems"][0]["HistoryData"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if let Ok(record) = serde_json::from_str::<Value>(&data) {
            return record;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the alarm {name} must record the action it executed, got {history}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every message waiting on the queue at `url`, each as the envelope its `Body` carried.
pub(crate) async fn arrived(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    )
    .await;
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            let body = message["Body"].as_str().unwrap_or_default();
            serde_json::from_str(body).unwrap_or_else(|error| {
                panic!("case {case:?}: the body is not the SNS envelope ({error}): {body}")
            })
        })
        .collect()
}

/// Look at the queue at `url` until `wanted` envelopes have arrived or the deadline passes, reading
/// it at least once — so a row expecting NOTHING has really read the queue rather than asserting
/// about a queue nobody looked at.
pub(crate) async fn arrived_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    let mut held = arrived(router, case, url).await;
    while held.len() < wanted && Instant::now() < giving_up_at {
        tokio::time::sleep(LOOK_AGAIN).await;
        held.extend(arrived(router, case, url).await);
    }
    held
}

/// The ENVELOPE a delivered notification arrived in, member by member: what a consumer routes on,
/// then the alarm document inside it.
pub(crate) fn assert_envelope(case: &str, envelope: &Value, estate: &Deployed) {
    assert_eq!(
        envelope["Type"].as_str(),
        Some(NOTIFICATION_TYPE),
        "case {case:?}: the body must be an SNS notification envelope, got {envelope}"
    );
    assert_eq!(
        envelope["TopicArn"].as_str(),
        Some(estate.topic_arn.as_str()),
        "case {case:?}: the envelope must name the topic that published it, got {envelope}"
    );
    assert!(
        envelope["MessageId"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "case {case:?}: the envelope must carry the published message's id, got {envelope}"
    );
    let inner_text = envelope["Message"].as_str().unwrap_or_default();
    let inner: Value = serde_json::from_str(inner_text).unwrap_or_else(|error| {
        panic!("case {case:?}: the message is not an alarm document ({error}): {inner_text}")
    });
    assert_eq!(
        inner["AlarmName"].as_str(),
        Some(estate.alarm.as_str()),
        "case {case:?}: the notification must name the alarm that produced it, got {inner}"
    );
    assert_eq!(
        inner["NewStateValue"].as_str(),
        Some(ALARM),
        "case {case:?}: the notification must carry the state moved to, got {inner}"
    );
}

/// RULE: a deployed alarm forced into `ALARM` hands the subscribed queue one SNS notification
/// envelope naming the topic that published it and carrying the alarm document — whether the
/// template spelled the estate's names out or left every one of them, the alarm's included, to
/// CloudFormation.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deployed_alarms_notification_envelope_reaches_its_queue_under_either_naming() {
    let rows = [
        Row {
            case: "a template spelling the queue's, the topic's and the alarm's names out",
            suffix: "named",
            named: true,
            grant: Grant::Undeclared,
        },
        Row {
            case: "a template leaving all three names to CloudFormation",
            suffix: "generated",
            named: false,
            grant: Grant::Undeclared,
        },
    ];

    let router = router();
    // Both estates stand before either alarm is forced, so each row is forced beside the other.
    let mut deployments: Vec<Deployed> = Vec::new();
    for row in &rows {
        deployments.push(deploy(&router, row).await);
    }
    for (row, estate) in rows.iter().zip(&deployments) {
        force_into_alarm(&router, row.case, &estate.alarm).await;
    }

    for (row, estate) in rows.iter().zip(&deployments) {
        let case = row.case;
        let record = settled_action_record(&router, case, &estate.alarm).await;
        assert_eq!(
            record["actionState"].as_str(),
            Some("Succeeded"),
            "case {case:?}: an executed action is recorded as Succeeded, got {record}"
        );
        let held = arrived_until(&router, case, &estate.queue_url, 1).await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected one notification on the subscribed queue, got {held:?}"
        );
        assert_envelope(case, &held[0], estate);
    }
}
