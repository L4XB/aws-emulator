// SPDX-License-Identifier: CC0-1.0

//! A SESv2 send's email event reaching the LAMBDA TARGET of an EventBridge rule on the
//! emulator a customer STARTS: the built binary, on its own TLS port, with request
//! authentication on and every call signed as an SDK signs it.
//!
//! The RULE pinned here: **a send through a configuration set carrying an `Enabled`
//! EventBridge event destination whose `MatchingEventTypes` names the event's type puts ONE
//! event on the bus that destination's `EventBusArn` names — `source` `aws.ses`, a
//! `detail-type` naming the email event — and EventBridge routes that envelope by its
//! CONTENT, so the Lambda target of a rule whose `EventPattern` matches it is invoked with it
//! while the target of a rule whose pattern names a `detail-type` the send does not produce is
//! not, each target's own resource-based policy having granted this service the invocation.**
//!
//! Every sibling suite of that pipeline — `crate::ses_event_destination_reaches_an_eventbridge_rule_target`,
//! `crate::ses_event_destination_fans_out_to_every_admitted_target` and
//! `crate::sesv2_eventbridge_rule_target_grant_boundary` — drives a router built inside the
//! test process, with authentication off, on a runtime the test chose. The emulator a client
//! runs is a different configuration of the same code: the credentials are verified, each call
//! arrives over its own TLS connection, the publication SESv2 makes and the handover
//! EventBridge makes are both signed with the credentials THAT process vends, and they are made
//! on the binary's own multi-thread runtime from tasks that outlive the send that produced them.
//! This suite is the one that pins the chain THERE, so an email-event pipeline that works
//! in-process and not on the started emulator is a failure a test reports rather than one only
//! a client sees. It is also the only suite that reads the relay queue the way a client watching
//! one does, with a WAIT on the receive, so a delivery that only ever arrives between two short
//! polls is caught here too.
//!
//! Starting the binary costs what starting the emulator costs, so ONE start is paid for and one
//! send is driven; what the rule generalises over — the recipient's reaction, the event types a
//! destination matches, and which document withholds a delivery — is spanned in process by the
//! three sibling suites above. The two legs read here are the two halves of the routing
//! decision over the SAME published event: the matching rule's target is invoked, and the
//! target of the rule patterned on an unproduced `detail-type` is not.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started, REGION};

/// The sender every send here is made from: an email-address identity, which SES verifies
/// through the message it sends to that address — a step this emulator owes its clock rather
/// than the DNS, so nothing has to be published for the identity to become usable.
const SENDER: &str = "reports@relay.example.com";

/// The recipient of the send: the mailbox-simulator address that accepts a message, so the
/// send produces its acceptance event and no failure — and one a SANDBOX account may send to.
const RECIPIENT: &str = "success@simulator.amazonses.com";

/// The `source` Amazon SES publishes a configuration set's email events under, which is what
/// each deployed rule matches on.
const SES_EVENT_SOURCE: &str = "aws.ses";

/// The `detail-type` of the SEND event this send produces, and one of the same source that it
/// does not: SES publishes `Email Clicked` for a recipient's click on a tracked link
/// (`EventType` `CLICK`), which no send here asks for.
const SENT_DETAIL_TYPE: &str = "Email Sent";
const UNPRODUCED_DETAIL_TYPE: &str = "Email Clicked";

/// The one `EventType` the configuration set's destination matches: the acceptance of a
/// message, which is the event a plain send produces.
const MATCHED_EVENT_TYPE: &str = "SEND";

/// The service principal EventBridge hands a resource-policy-governed target over as, and the
/// action such a handover performs.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The stack this suite deploys, and the names derived from it.
const STACK: &str = "started-sesv2-event-relay";

/// How long work the emulator owes — the deployment, the identity's verification, the
/// function becoming `Active`, the publication and the handover — is waited for, and how
/// often this suite looks while waiting. Every wait is on a CONDITION; the span is generous,
/// so a loaded host spends none of it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// How long the leg that must observe NOTHING keeps looking, and how long each look WAITS on
/// the empty queue — the wait a client watching a queue names, which is what makes this leg
/// read the queue the way the replayed client does. It is read AFTER the matching rule's
/// delivery has already been observed, so the withheld one had its chance.
const QUIET_BUDGET: Duration = Duration::from_secs(10);
const RECEIVE_WAIT_SECONDS: u32 = 2;

/// The handler the stack declares inline: it writes the whole envelope EventBridge handed it
/// to the relay queue the same stack declares, which is where the invocation is observed. The
/// queue is addressed by NAME through Amazon SQS's own `GetQueueUrl`, so the source carries
/// nothing the deployment had to compute.
const RELAY_SOURCE: &str = r#"
import json
import boto3


def lambda_handler(event, context):
    client = boto3.client("sqs")
    url = client.get_queue_url(QueueName="RELAY_QUEUE_NAME")["QueueUrl"]
    client.send_message(QueueUrl=url, MessageBody=json.dumps(event))
    return {"relayed": 1}
"#;

/// The template this suite deploys: the relay queue, the execution role the handler's own
/// write is judged against, and the function that writes the queue. The rules, their targets
/// and the grants are what this suite's own API calls add, as a client's own calls do.
fn template() -> String {
    let relay = format!("{STACK}-relay");
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Relay": {
                "Type": "AWS::SQS::Queue",
                "Properties": { "QueueName": relay },
            },
            "ConsumerRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "write-the-relay-queue",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["sqs:GetQueueUrl", "sqs:SendMessage"],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "Consumer": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": format!("{STACK}-consumer"),
                    "Role": { "Fn::GetAtt": ["ConsumerRole", "Arn"] },
                    "Runtime": "python3.12",
                    "Handler": "index.lambda_handler",
                    "Timeout": 30,
                    "Code": { "ZipFile": RELAY_SOURCE.replace("RELAY_QUEUE_NAME", &relay) },
                },
            },
        },
        "Outputs": {
            "RelayUrl": { "Value": { "Ref": "Relay" } },
            "FunctionName": { "Value": { "Ref": "Consumer" } },
            "FunctionArn": { "Value": { "Fn::GetAtt": ["Consumer", "Arn"] } },
        },
    })
    .to_string()
}

/// One SESv2 call (`restJson1`, in SESv2's own `/v2/email/…` path space) that must answer 200.
fn sesv2(emulator: &Started, case: &str, method: &str, path: &str, body: Option<Value>) -> Value {
    let payload = match &body {
        Some(body) => body.to_string().into_bytes(),
        None => Vec::new(),
    };
    let (status, text) = emulator.call(
        "ses",
        method,
        path,
        &[("content-type", "application/json")],
        payload,
    );
    let answered: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from SESv2 {method} {path}, got {status} with \
         {answered}; the log:\n{}",
        emulator.log()
    );
    answered
}

/// One EventBridge call (`awsJson1_1`, `AWSEvents.<Operation>`) that must answer 200.
fn events(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        "events",
        &format!("AWSEvents.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    let answered: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EventBridge {operation}, got {status} with \
         {answered}; the log:\n{}",
        emulator.log()
    );
    answered
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) that must answer 200.
fn sqs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    let answered: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon SQS {operation}, got {status} with \
         {answered}; the log:\n{}",
        emulator.log()
    );
    answered
}

/// A verified sending identity for [`SENDER`]: the create starts the verification and the
/// identity's own read reports when it is done, which is the CONDITION this waits on.
fn given_verified_sender(emulator: &Started, case: &str) {
    sesv2(
        emulator,
        case,
        "POST",
        "/v2/email/identities",
        Some(json!({ "EmailIdentity": SENDER })),
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = sesv2(
            emulator,
            case,
            "GET",
            &format!("/v2/email/identities/{SENDER}"),
            None,
        );
        if reported["VerifiedForSendingStatus"] == json!(true) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: SESv2 never reported {SENDER} verified for sending, last read \
             {reported}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// Poll `GetFunctionConfiguration` until Lambda first reports the function `Active` — "during
/// this time, you can't invoke or modify the function" (`CreateFunction`).
fn wait_until_active(emulator: &Started, case: &str, function: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, text) = emulator.call(
            "lambda",
            "GET",
            &format!("/2015-03-31/functions/{function}/configuration"),
            &[("content-type", "application/json")],
            Vec::new(),
        );
        let reported: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status == 200 && reported["State"] == json!("Active") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: Lambda never reported {function} Active, last read {status} with \
             {reported}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// The configuration set `STACK` carrying one EventBridge event destination on the account's
/// default bus, matching the acceptance of a message alone.
fn given_send_event_destination(emulator: &Started, case: &str, account: &str) {
    sesv2(
        emulator,
        case,
        "POST",
        "/v2/email/configuration-sets",
        Some(json!({ "ConfigurationSetName": STACK })),
    );
    sesv2(
        emulator,
        case,
        "POST",
        &format!("/v2/email/configuration-sets/{STACK}/event-destinations"),
        Some(json!({
            "EventDestinationName": "bus",
            "EventDestination": {
                "Enabled": true,
                "MatchingEventTypes": [MATCHED_EVENT_TYPE],
                "EventBridgeDestination": {
                    "EventBusArn": format!("arn:aws:events:{REGION}:{account}:event-bus/default"),
                },
            },
        })),
    );
}

/// A rule of the account's default bus matching this service's own event source and
/// `detail_type`, with `function_arn` as its one target and a grant on that function scoping
/// this service's invocation to the rule `PutRule` minted.
fn given_permitted_rule(
    emulator: &Started,
    case: &str,
    name: &str,
    detail_type: &str,
    function: (&str, &str),
) {
    let (function_name, function_arn) = function;
    let ruled = events(
        emulator,
        case,
        "PutRule",
        &json!({
            "Name": name,
            "State": "ENABLED",
            "EventPattern": json!({
                "source": [SES_EVENT_SOURCE],
                "detail-type": [detail_type],
            })
            .to_string(),
        }),
    );
    let rule_arn = ruled["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected PutRule to answer a RuleArn, got {ruled}"))
        .to_string();
    let targeted = events(
        emulator,
        case,
        "PutTargets",
        &json!({
            "Rule": name,
            "Targets": [{ "Id": "consumer", "Arn": function_arn }],
        }),
    );
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: expected the function target to be accepted, got {targeted}"
    );
    let (status, text) = emulator.call(
        "lambda",
        "POST",
        &format!("/2015-03-31/functions/{function_name}/policy"),
        &[("content-type", "application/json")],
        json!({
            "StatementId": format!("invoke-from-{name}"),
            "Action": INVOKE_ACTION,
            "Principal": EVENTS_PRINCIPAL,
            "SourceArn": rule_arn,
        })
        .to_string()
        .into_bytes(),
    );
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from Lambda AddPermission, got {status} with {text}"
    );
}

/// ONE look at the relay queue, with the WAIT a client watching a queue names: every envelope
/// it handed over, added to `held` and deleted so a later look does not see it twice.
fn look(emulator: &Started, case: &str, url: &str, held: &mut Vec<Value>) {
    let answered = sqs(
        emulator,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": RECEIVE_WAIT_SECONDS,
        }),
    );
    for message in answered["Messages"].as_array().cloned().unwrap_or_default() {
        let body = message["Body"].as_str().unwrap_or_default();
        held.push(serde_json::from_str::<Value>(body).unwrap_or_else(|error| {
            panic!("case {case:?}: a relayed event is not JSON ({error}): {body:?}")
        }));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                emulator,
                case,
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            );
        }
    }
}

/// How many envelopes of `held` are the `Email Sent` event this service's own source
/// published.
fn sent_events(held: &[Value]) -> usize {
    held.iter()
        .filter(|envelope| {
            envelope["source"] == json!(SES_EVENT_SOURCE)
                && envelope["detail-type"] == json!(SENT_DETAIL_TYPE)
        })
        .count()
}

/// The whole pipeline on the emulator a client starts: the send's acceptance event reaches the
/// matching rule's Lambda target, which writes the envelope it was handed to the relay queue,
/// and the target of the rule patterned on a `detail-type` this send does not produce is
/// handed nothing.
#[test]
fn a_sends_email_event_reaches_its_rules_lambda_target_on_a_started_emulator() {
    let case = "a SESv2 email event through an EventBridge destination on a started emulator";
    let emulator = Started::start();

    let outputs = deployed(&emulator, case, STACK, &template());
    let relay_url = output(&outputs, case, "RelayUrl");
    let function_name = output(&outputs, case, "FunctionName");
    let function_arn = output(&outputs, case, "FunctionArn");
    wait_until_active(&emulator, case, &function_name);

    // The account the published event's bus belongs to is the one the function's own ARN
    // names, so nothing here states an account id of its own.
    let account = function_arn
        .split(':')
        .nth(4)
        .unwrap_or_else(|| panic!("case {case:?}: {function_arn:?} names no account"))
        .to_string();

    given_verified_sender(&emulator, case);
    given_send_event_destination(&emulator, case, &account);
    // Both rules are GRANTED, so the only thing that can withhold a delivery is the pattern.
    for (suffix, detail_type) in [
        ("sent", SENT_DETAIL_TYPE),
        ("clicked", UNPRODUCED_DETAIL_TYPE),
    ] {
        given_permitted_rule(
            &emulator,
            case,
            &format!("{STACK}-{suffix}"),
            detail_type,
            (&function_name, &function_arn),
        );
    }

    let answered = sesv2(
        &emulator,
        case,
        "POST",
        "/v2/email/outbound-emails",
        Some(json!({
            "FromEmailAddress": SENDER,
            "ConfigurationSetName": STACK,
            "Destination": { "ToAddresses": [RECIPIENT] },
            "Content": { "Simple": {
                "Subject": { "Data": "a message under test" },
                "Body": { "Text": { "Data": "hello" } },
            }},
        })),
    );
    let message_id = answered["MessageId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !message_id.is_empty(),
        "case {case:?}: an accepted send must answer a MessageId, got {answered}"
    );

    // 1. The matching rule's target is invoked with the published event.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut held: Vec<Value> = Vec::new();
    while sent_events(&held) == 0 && Instant::now() < deadline {
        look(&emulator, case, &relay_url, &mut held);
    }
    assert_eq!(
        sent_events(&held),
        1,
        "case {case:?}: expected the matching rule's target to be handed the \
         {SENT_DETAIL_TYPE:?} event exactly once, got {held:?}; {} ; the emulator's log:\n{}",
        emulator.logged(&function_name),
        emulator.log()
    );
    let envelope = held
        .iter()
        .find(|envelope| envelope["detail-type"] == json!(SENT_DETAIL_TYPE))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        envelope["detail"]["mail"]["messageId"],
        json!(message_id),
        "case {case:?}: expected the relayed event to be of the send's own message, got \
         {envelope}"
    );
    assert_eq!(
        envelope["detail"]["eventType"],
        json!("Send"),
        "case {case:?}: expected the relayed envelope's detail to be the Send event, got \
         {envelope}"
    );

    // 2. The target of the rule patterned on an unproduced detail-type is handed nothing, and
    //    the matched event reaches the function once rather than again — read after the
    //    delivery above, so each had its chance.
    let quiet_until = Instant::now() + QUIET_BUDGET;
    while Instant::now() < quiet_until {
        look(&emulator, case, &relay_url, &mut held);
    }
    assert_eq!(
        sent_events(&held),
        1,
        "case {case:?}: expected the one {SENT_DETAIL_TYPE:?} event to reach the target exactly \
         once, got {held:?}"
    );
    assert!(
        !held
            .iter()
            .any(|envelope| envelope["detail-type"] == json!(UNPRODUCED_DETAIL_TYPE)),
        "case {case:?}: expected the rule patterned on {UNPRODUCED_DETAIL_TYPE:?} to hand its \
         target nothing, got {held:?}"
    );
}
