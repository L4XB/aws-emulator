// SPDX-License-Identifier: CC0-1.0

//! Whether a SESv2 email event reaches the LAMBDA TARGET of an EventBridge rule the client
//! wired through the services' own APIs — `events PutRule`/`PutTargets` and `lambda
//! AddPermission` rather than a deployed stack — and whether the two documents that can
//! withhold that delivery do withhold it.
//!
//! The RULE pinned here: **for each email event an accepted send produces, every event
//! destination of the configuration set the message named that is `Enabled` and whose
//! `MatchingEventTypes` names that event's type publishes ONE event onto the bus its
//! `EventBridgeDestination.EventBusArn` names — `source` `aws.ses` and a `detail-type` naming
//! the email event — and EventBridge then routes that envelope by its CONTENT, so the targets
//! of every rule whose `EventPattern` matches it are handed it and each invocation is decided
//! on its own against the documents in force over that target: a Lambda target is invoked
//! exactly when its own resource-based policy grants `lambda:InvokeFunction` to
//! `events.amazonaws.com` for the invoking rule, and a rule whose pattern names a
//! `detail-type` the send does not produce hands its own targets nothing.**
//!
//! What this suite adds to its siblings — `crate::ses_event_destination_reaches_an_eventbridge_rule_target`
//! (the positive path over a table of recipient reactions) and
//! `crate::ses_event_destination_fans_out_to_every_admitted_target` (the fan-out across
//! several rules and targets of ONE deployed stack) — is the way a client WITHOUT a stack
//! wires the same pipeline: the configuration set carries `MatchingEventTypes` naming the
//! acceptance alone, the rule is created by `PutRule` and its target by `PutTargets`, and the
//! grant is the one `AddPermission` writes SCOPED BY `aws:SourceArn` to the ARN that
//! `PutRule` answered. Those are the forms a client's own calls take, and none of them is
//! exercised together with a SESv2 publication anywhere else.
//!
//! Six crates have to agree for the rule to hold (SESv2 publishes the email event,
//! EventBridge matches each rule and decides each handover, Lambda decides the invocation
//! against the function's policy and then RUNS the handler, CloudFormation provisions the
//! relay queue and the function, IAM holds the execution role the handler's own write is
//! judged against, and Amazon SQS holds what it wrote), so the suite lives here and runs over
//! the whole `build_router` service set.
//!
//! The two tests differ along what the rule generalises over: WHICH document withholds the
//! delivery — the target's own missing grant, and a rule's pattern that names another
//! `detail-type` — and, for the grant, whether it was in place before the event or added
//! after it.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::query_wire::outputs_of;
use crate::ses_event_destination_reaches_an_eventbridge_rule_target::{
    execution_role, given_verified_sender, router, send, wait_until_active, BUDGET,
    EVENTS_PRINCIPAL, INVOKE_ACTION, ROLE_NAME, SES_EVENT_SOURCE,
};
use crate::sns_lambda_subscription_permission_boundary::{
    cloudformation, drain, lambda, ACCOUNT, CREATE_COMPLETE, LOOK_INTERVAL,
};

/// The Region every request here is signed for — the one the shared callers above sign for.
const REGION: &str = "us-east-1";

/// The recipient of every send: the simulator mailbox that accepts the message, so the send
/// produces its acceptance event and no failure.
const RECIPIENT: &str = "success@simulator.amazonses.com";

/// The `detail-type` of the SEND event each send here produces, which a matching rule's
/// pattern names, and one of the same source that NONE of these sends produces — SES
/// publishes it for a recipient's click on a tracked link (`EventType` `CLICK`), which no
/// send here asks for.
const SENT_DETAIL_TYPE: &str = "Email Sent";
const UNPRODUCED_DETAIL_TYPE: &str = "Email Clicked";

/// The one `EventType` the configuration set's destination matches: the acceptance of a
/// message, which is the event a plain send produces.
const MATCHED_EVENT_TYPE: &str = "SEND";

/// How long a leg that must observe NOTHING keeps looking before concluding nothing came.
/// Generous relative to the publication it is reading the absence of, which the sibling
/// suites observe within milliseconds, and never a bound on how fast this host runs: what
/// each leg finally asserts is a COUNT over everything the queue carried, so a slow host
/// makes the window quieter rather than the assertion weaker.
const QUIET_BUDGET: Duration = Duration::from_secs(5);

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

/// One SigV4 `Authorization` whose credential scope names `signing_name`, which is what
/// routes the request. The signature is never checked: this router runs with request
/// authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One EventBridge call (`awsJson1_1`, `AWSEvents.<Operation>`) that must answer 200.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header("authorization", authorization("events"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from EventBridge {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// One SESv2 call (`restJson1`, SESv2's own `/v2/email/…` path space) that must answer 200.
async fn sesv2_ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Value,
) -> Value {
    let host = format!("email.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .header("authorization", authorization("ses"))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from SESv2 {method} {path}, got {status} with {parsed}"
    );
    parsed
}

/// The configuration set `set`, carrying one EventBridge event destination on the account's
/// default bus whose `MatchingEventTypes` names the acceptance alone.
async fn given_send_event_destination(router: &MultiServiceRouter, case: &str, set: &str) {
    sesv2_ok(
        router,
        case,
        "POST",
        "/v2/email/configuration-sets",
        json!({ "ConfigurationSetName": set }),
    )
    .await;
    sesv2_ok(
        router,
        case,
        "POST",
        &format!("/v2/email/configuration-sets/{set}/event-destinations"),
        json!({
            "EventDestinationName": "bus",
            "EventDestination": {
                "Enabled": true,
                "MatchingEventTypes": [MATCHED_EVENT_TYPE],
                "EventBridgeDestination": {
                    "EventBusArn": format!("arn:aws:events:{REGION}:{ACCOUNT}:event-bus/default"),
                },
            },
        }),
    )
    .await;
}

/// The template one test deploys: the relay queue and the function that writes it, and
/// nothing else — the rule, its target and the grant are what the test's own API calls add.
fn template(stack: &str) -> String {
    let relay = relay_queue(stack);
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Relay": {
                "Type": "AWS::SQS::Queue",
                "Properties": { "QueueName": relay },
            },
            "Consumer": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": function_name(stack),
                    "Role": format!("arn:aws:iam::{ACCOUNT}:role/{ROLE_NAME}"),
                    "Runtime": "python3.12",
                    "Handler": "index.lambda_handler",
                    "Timeout": 30,
                    "Code": { "ZipFile": RELAY_SOURCE.replace("RELAY_QUEUE_NAME", &relay) },
                },
            },
        },
        "Outputs": { "RelayUrl": { "Value": { "Ref": "Relay" } } },
    })
    .to_string()
}

/// The names one test's resources carry, each derived from its stack so two tests never
/// share one.
fn relay_queue(stack: &str) -> String {
    format!("{stack}-relay")
}
fn function_name(stack: &str) -> String {
    format!("{stack}-consumer")
}

/// Deploy `stack`, wait for every resource it declares to be ready, and answer the relay
/// queue's URL beside the ARN Lambda assigned the function.
async fn given_the_relay(router: &MultiServiceRouter, case: &str, stack: &str) -> (String, String) {
    execution_role(router).await;
    cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &template(stack))],
    )
    .await;
    let (status, described) = wait_for_stack_status(router, stack, CREATE_COMPLETE).await;
    assert_eq!(
        status, CREATE_COMPLETE,
        "case {case:?}: expected the stack to deploy, got {status} with {described}"
    );
    let relay_url = outputs_of(&described)
        .get("RelayUrl")
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish RelayUrl, got {described}")
        });
    let function = function_name(stack);
    wait_until_active(router, case, &function).await;
    let (_, reported) = lambda(
        router,
        "GET",
        &format!("/2015-03-31/functions/{function}/configuration"),
        None,
    )
    .await;
    let function_arn = reported["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected Lambda to report a FunctionArn, got {reported}")
        })
        .to_string();
    (relay_url, function_arn)
}

/// A rule of the account's default bus matching this service's own event source and
/// `detail_type`, with `function_arn` as its one target, as a client's own calls create it.
/// Answers the ARN `PutRule` minted for it, which is what a grant scopes itself to.
async fn given_rule_targeting(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    detail_type: &str,
    function_arn: &str,
) -> String {
    let ruled = events(
        router,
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
    )
    .await;
    let rule_arn = ruled["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected PutRule to answer a RuleArn, got {ruled}"))
        .to_string();
    let targeted = events(
        router,
        case,
        "PutTargets",
        &json!({
            "Rule": name,
            "Targets": [{ "Id": "consumer", "Arn": function_arn }],
        }),
    )
    .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: expected the function target to be accepted, got {targeted}"
    );
    rule_arn
}

/// Grant this service `lambda:InvokeFunction` on `function`, scoped by `aws:SourceArn` to the
/// rule `rule_arn` names — the statement a client writes for an EventBridge rule's target.
async fn grant_invoke_from(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    statement_id: &str,
    rule_arn: &str,
) {
    let (status, answered) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{function}/policy"),
        Some(json!({
            "StatementId": statement_id,
            "Action": INVOKE_ACTION,
            "Principal": EVENTS_PRINCIPAL,
            "SourceArn": rule_arn,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from Lambda AddPermission, got {status} with {answered}"
    );
}

/// Add every envelope waiting on the relay queue to `held`, parsed.
async fn collect(router: &MultiServiceRouter, case: &str, url: &str, held: &mut Vec<Value>) {
    for body in drain(router, url).await {
        held.push(serde_json::from_str::<Value>(&body).unwrap_or_else(|error| {
            panic!("case {case:?}: a relayed event is not JSON ({error}): {body:?}")
        }));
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

/// Drain the relay queue until it has carried the `Email Sent` event, reporting every
/// envelope seen. The wait is on that CONDITION, never on a span.
async fn wait_for_the_sent_event(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    held: &mut Vec<Value>,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        collect(router, case, url, held).await;
        if sent_events(held) > 0 || Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Keep draining the relay queue for [`QUIET_BUDGET`] and add everything it carried to
/// `held`, so a leg that must observe nothing reads what did arrive if anything did.
async fn drain_for_the_quiet_window(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    held: &mut Vec<Value>,
) {
    let deadline = Instant::now() + QUIET_BUDGET;
    while Instant::now() < deadline {
        collect(router, case, url, held).await;
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE, first half: the TARGET's own resource-based policy decides the delivery — a function
/// carrying no grant for this service is never invoked with the published email event, and the
/// grant a client adds afterwards (scoped by `aws:SourceArn` to the rule that invokes it)
/// admits the next send's event.
#[tokio::test]
async fn a_rule_targets_missing_invoke_grant_withholds_the_email_event() {
    let case = "a rule whose Lambda target carries no invoke grant, then one that does";
    let stack = "sesv2-eb-grant";
    let (router, engine) = router();
    let (relay_url, function_arn) = given_the_relay(&router, case, stack).await;
    let function = function_name(stack);
    let rule_arn = given_rule_targeting(
        &router,
        case,
        &format!("{stack}-rule"),
        SENT_DETAIL_TYPE,
        &function_arn,
    )
    .await;

    given_verified_sender(&router, &engine, case).await;
    given_send_event_destination(&router, case, stack).await;

    // The send whose event the rule matches while the function's policy admits nothing: the
    // event is published and routed, and the handover is withheld, so nothing is relayed.
    send(&router, case, stack, RECIPIENT).await;
    let mut held: Vec<Value> = Vec::new();
    drain_for_the_quiet_window(&router, case, &relay_url, &mut held).await;
    assert!(
        held.is_empty(),
        "case {case:?}: expected the target carrying no grant for {EVENTS_PRINCIPAL} never to be \
         invoked, got {held:?}"
    );

    // The same rule and the same target, once the grant is in place: the next send's event is
    // handed over, which is what tells a withheld delivery apart from an event that was never
    // published at all.
    grant_invoke_from(&router, case, &function, "events-invoke", &rule_arn).await;
    send(&router, case, stack, RECIPIENT).await;
    wait_for_the_sent_event(&router, case, &relay_url, &mut held).await;
    assert_eq!(
        sent_events(&held),
        1,
        "case {case:?}: expected the grant just added to admit exactly the next send's \
         {SENT_DETAIL_TYPE:?} event, got {held:?}"
    );
    let envelope = held
        .iter()
        .find(|envelope| envelope["detail-type"] == json!(SENT_DETAIL_TYPE))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        envelope["detail"]["eventType"],
        json!("Send"),
        "case {case:?}: expected the relayed envelope's detail to be the Send event, got \
         {envelope}"
    );
}

/// RULE, second half: the matching is the RULE's — a permitted target of a rule whose pattern
/// names a `detail-type` the send does not produce is handed nothing, while the permitted
/// target of a rule whose pattern matches the same send's event is handed it.
#[tokio::test]
async fn a_rule_pattern_naming_another_detail_type_withholds_the_email_event() {
    let case = "two permitted rules over one send, one patterned on an unproduced detail-type";
    let stack = "sesv2-eb-pattern";
    let (router, engine) = router();
    let (relay_url, function_arn) = given_the_relay(&router, case, stack).await;
    let function = function_name(stack);

    // Both rules are GRANTED, so the only thing that can withhold a delivery is the pattern.
    for (index, detail_type) in [UNPRODUCED_DETAIL_TYPE, SENT_DETAIL_TYPE]
        .into_iter()
        .enumerate()
    {
        let rule_arn = given_rule_targeting(
            &router,
            case,
            &format!("{stack}-rule-{index}"),
            detail_type,
            &function_arn,
        )
        .await;
        grant_invoke_from(
            &router,
            case,
            &function,
            &format!("events-invoke-{index}"),
            &rule_arn,
        )
        .await;
    }

    given_verified_sender(&router, &engine, case).await;
    given_send_event_destination(&router, case, stack).await;

    send(&router, case, stack, RECIPIENT).await;
    let mut held: Vec<Value> = Vec::new();
    wait_for_the_sent_event(&router, case, &relay_url, &mut held).await;
    assert_eq!(
        sent_events(&held),
        1,
        "case {case:?}: expected the matching rule's target to be handed the \
         {SENT_DETAIL_TYPE:?} event exactly once, got {held:?}"
    );
    // The window is read AFTER that delivery, so the mismatched rule had its chance.
    drain_for_the_quiet_window(&router, case, &relay_url, &mut held).await;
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
