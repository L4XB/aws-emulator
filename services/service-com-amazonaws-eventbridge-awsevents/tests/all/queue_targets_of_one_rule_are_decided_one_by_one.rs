// SPDX-License-Identifier: CC0-1.0

//! ONE rule, SEVERAL queue targets and ONE publication: each target's own document decides
//! its own delivery, end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.<Operation>`) through the real `MultiServiceRouter` with Amazon
//! SQS beside EventBridge on one engine — so every verdict is read where a consumer of a
//! dead-letter queue reads it: off the message attributes of the parked copies on the ONE
//! queue the failing targets share.
//!
//! The RULE asserted here: a delivery to a queue target is the `sqs:SendMessage` this
//! service makes as its own principal and no role ("for Lambda functions, Amazon SNS topics
//! and Amazon SQS queues, EventBridge relies on resource-based policies", `PutTargets`), so
//! each target of a matched rule is decided against ITS OWN queue's document — a withheld
//! sibling does not withhold the others, and a granted one does not admit them. Amazon SQS
//! does not disclose a queue it will not let the caller write to: it models no authorization
//! failure on `SendMessage` at all (`smithy_query(query="operation", operation="SendMessage",
//! model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`)
//! and answers every send the documents in force over the queue leave ungranted under its
//! not-found code (`QueueDoesNotExist`, `awsQueryError`
//! `AWS.SimpleQueueService.NonExistentQueue` at HTTP 400) carrying the fixed sentence that
//! states the absence and the want of access without saying which holds. So the dead letter
//! is stamped with the class that answer's own code belongs to (`NO_RESOURCE`), and WHAT the
//! queue's document said is no part of it: a queue carrying no document at all and one whose
//! document denies the send read the SAME class under the SAME sentence, differing only in
//! the id of their own refused call. Such an answer is the same however often it is asked
//! for, so nothing retries the handover: each letter carries the four attribution attributes
//! and no retry accounting whatever the target's `RetryPolicy` allows.
//!
//! What this suite adds to the per-target suites beside it
//! (`tests/all/queue_withholding_reads_one_answer.rs` for the forms the withholding takes,
//! `tests/all/queue_target_with_no_policy_dead_letter_wording.rs` for the answer's own text)
//! is the FAN-OUT: the rows are targets of one rule rather than one target per emulator, so
//! the per-target attribution, the identity of the two answers and the granted sibling's
//! delivery are read off ONE publication, and the dead-letter queue they share is the only
//! thing that says which target each failure belonged to.
//!
//! The rows span what the rule generalises over rather than the one recorded case: the FORM
//! in which the target's document withholds the send (no document at all, an explicit `Deny`
//! alone, a grant of another action, a grant of the send to another service principal), the
//! `RetryPolicy` the target carries (both bounds at their published maxima, both at their
//! published minima, none at all) and whether the target's document grants the send, the last
//! being the control that keeps the table from passing by failing every delivery.
//!
//! The condition-free statements the rows write are IAM's own, because a queue's `Policy` is
//! an IAM policy document
//! (`smithy_query(query="doc", shape="com.amazonaws.sqs#QueueAttributeName")`).
//!
//! The harness (the router with EventBridge, Amazon SQS and the services a target lives in,
//! on one engine) is `tests/all/target_dispatch.rs`'s, and the answer's own text is stated
//! from that suite's literals rather than read from the implementation.

use std::collections::{BTreeSet, HashSet};

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{
    rule_arn, DEFAULT_EVENT_BUS_NAME, SERVICE_PRINCIPAL,
};

use crate::target_dispatch::{
    answered_request_id, drain, emulator, given_queue, given_queue_with_policy, given_rule,
    granting_events, is_request_id, not_disclosed_answer_head, publish, sqs, Emulator, DETAIL_TYPE,
    REGION, SOURCE,
};

/// The rule whose targets every assertion below is about.
const RULE: &str = "sibling-queue-targets";

/// The IAM action a delivery to a queue target performs on that queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The class EventBridge dead-letters a send no document in force over the queue granted
/// under: the one that answer's own not-found code belongs to. Written out here rather than
/// imported so a wrong constant in the implementation cannot make a row pass.
const NO_RESOURCE: &str = "NO_RESOURCE";

/// The attributes "EventBridge adds … to the dead-letter message" for a delivery nothing
/// retried: the rule and the target the delivery failed for, and the class and the answer of
/// the failure. A RETRIED delivery carries its retry accounting beside them, which a withheld
/// send — answered the same however often it is asked for — has none of.
const ATTRIBUTION_ATTRIBUTES: [&str; 4] = ["ERROR_CODE", "ERROR_MESSAGE", "RULE_ARN", "TARGET_ARN"];

/// The published bounds of a target's `RetryPolicy`
/// (`smithy_query(query="shape", shape="RetryPolicy")`: `MaximumRetryAttempts`
/// `@range(min: 0, max: 185)`, `MaximumEventAgeInSeconds` `@range(min: 60, max: 86400)`).
const MAX_RETRY_ATTEMPTS: i64 = 185;
const MIN_RETRY_ATTEMPTS: i64 = 0;
const MAX_EVENT_AGE_SECONDS: i64 = 86_400;
const MIN_EVENT_AGE_SECONDS: i64 = 60;

/// A statement list wrapped as a policy document.
fn document(statements: Value) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// A statement about `action` by the service principal `principal` on `resource`, with the
/// effect `effect`.
fn statement(effect: &str, principal: &str, action: &str, resource: &str) -> Value {
    json!({
        "Effect": effect,
        "Principal": {"Service": principal},
        "Action": action,
        "Resource": resource,
    })
}

/// An explicit `Deny` of this service's send and nothing else.
fn denying_only(queue_arn: &str) -> String {
    document(json!([statement(
        "Deny",
        SERVICE_PRINCIPAL,
        SEND_MESSAGE,
        queue_arn
    )]))
}

/// A grant of another action of the same service, so no statement is about the send.
fn granting_another_action(queue_arn: &str) -> String {
    document(json!([statement(
        "Allow",
        SERVICE_PRINCIPAL,
        "sqs:ReceiveMessage",
        queue_arn
    )]))
}

/// A grant of the send to another service principal, so no statement is about this caller.
fn granting_another_principal(queue_arn: &str) -> String {
    document(json!([statement(
        "Allow",
        "s3.amazonaws.com",
        SEND_MESSAGE,
        queue_arn
    )]))
}

/// What a row's target carries as its `RetryPolicy`.
#[derive(Clone, Copy, Debug)]
enum Retry {
    /// None at all, so the documented defaults apply.
    Defaulted,
    /// Both bounds at their published maxima, which is the most retrying a target can ask
    /// for.
    Maxima,
    /// Both bounds at their published minima.
    Minima,
}

impl Retry {
    /// The member a target carries for this policy, or `None` where it carries none.
    fn member(self) -> Option<Value> {
        match self {
            Self::Defaulted => None,
            Self::Maxima => Some(json!({
                "MaximumRetryAttempts": MAX_RETRY_ATTEMPTS,
                "MaximumEventAgeInSeconds": MAX_EVENT_AGE_SECONDS,
            })),
            Self::Minima => Some(json!({
                "MaximumRetryAttempts": MIN_RETRY_ATTEMPTS,
                "MaximumEventAgeInSeconds": MIN_EVENT_AGE_SECONDS,
            })),
        }
    }
}

/// One target of the rule: the case, the document its queue carries (`None` for a queue
/// carrying none at all), the retry allowance it asks for, and whether its document grants
/// this service's send.
struct Target {
    case: &'static str,
    policy: Option<fn(&str) -> String>,
    retry: Retry,
    granted: bool,
}

/// The string value of the message attribute `name`.
fn attribute(message: &Value, name: &str) -> String {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Every attribute name the message carries.
fn attribute_names(message: &Value) -> BTreeSet<String> {
    message["MessageAttributes"]
        .as_object()
        .map(|attributes| attributes.keys().cloned().collect())
        .unwrap_or_default()
}

/// The queue one target names, carrying that target's document already.
async fn given_target(emulator: &Emulator, index: usize, target: &Target) -> (String, String) {
    let policy: Option<&dyn Fn(&str) -> String> = target
        .policy
        .as_ref()
        .map(|written| written as &dyn Fn(&str) -> String);
    given_queue_with_policy(emulator, &format!("sibling-target-{index}"), policy).await
}

/// The envelope `message` carries, as the `(source, detail-type)` it was published under.
fn envelope(message: &Value) -> (String, String) {
    let body = message["Body"].as_str().unwrap_or_default();
    let envelope: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    (
        envelope["source"].as_str().unwrap_or_default().to_string(),
        envelope["detail-type"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// RULE: every target of a matched rule is decided against its own queue's document, and
/// every send those documents leave ungranted is dead-lettered under the resource class with
/// the one answer Amazon SQS gives a caller it will not disclose the queue to — whatever form
/// the withholding takes and whatever retrying the target asks for — while the sibling whose
/// document grants the send receives the event.
#[tokio::test]
async fn each_queue_target_of_one_rule_is_decided_against_its_own_document() {
    let targets = [
        Target {
            case: "a target carrying no document at all",
            policy: None,
            retry: Retry::Maxima,
            granted: false,
        },
        Target {
            case: "a target whose document denies the send and states nothing else",
            policy: Some(denying_only),
            retry: Retry::Maxima,
            granted: false,
        },
        Target {
            case: "a target whose document grants another action of the same service",
            policy: Some(granting_another_action),
            retry: Retry::Minima,
            granted: false,
        },
        Target {
            case: "a target whose document grants the send to another service principal",
            policy: Some(granting_another_principal),
            retry: Retry::Defaulted,
            granted: false,
        },
        Target {
            case: "a target whose document grants this service's send",
            policy: Some(granting_events),
            retry: Retry::Maxima,
            granted: true,
        },
    ];

    let emulator = emulator();
    let (dead_letter_url, dead_letter_arn) = given_queue(&emulator, "sibling-dlq").await;

    // One rule, one target per row, ONE dead-letter queue between them: what each failure
    // belonged to is then only readable off the letter's own attribution attributes.
    let mut queues = Vec::with_capacity(targets.len());
    let mut written = Vec::with_capacity(targets.len());
    for (index, target) in targets.iter().enumerate() {
        let (url, arn) = given_target(&emulator, index, target).await;
        let mut member = json!({
            "Id": format!("t{index}"),
            "Arn": &arn,
            "DeadLetterConfig": { "Arn": &dead_letter_arn },
        });
        if let Some(retry) = target.retry.member() {
            member["RetryPolicy"] = retry;
        }
        written.push(member);
        queues.push((url, arn));
    }
    given_rule(&emulator, RULE, json!(written)).await;

    publish(&emulator).await;

    // Each target's own queue: the granted one holds the published envelope, and every
    // withheld one holds nothing, because its own document decided its own delivery.
    for (target, (url, _)) in targets.iter().zip(&queues) {
        let case = target.case;
        let received = drain(&emulator, url).await;
        if target.granted {
            assert_eq!(
                received.len(),
                1,
                "case {case:?}: expected the granted target to receive the one published \
                 event, got {received:?}"
            );
            let carried = envelope(&received[0]);
            assert_eq!(
                carried,
                (SOURCE.to_string(), DETAIL_TYPE.to_string()),
                "case {case:?}: expected the delivered envelope to carry the published source \
                 and detail type, got {carried:?}"
            );
        } else {
            assert!(
                received.is_empty(),
                "case {case:?}: expected a withheld delivery to leave its target queue empty, \
                 got {received:?}"
            );
        }
    }

    let withheld: Vec<(&Target, &(String, String))> = targets
        .iter()
        .zip(&queues)
        .filter(|(target, _)| !target.granted)
        .collect();
    let parked = drain(&emulator, &dead_letter_url).await;
    assert_eq!(
        parked.len(),
        withheld.len(),
        "expected one dead letter for each withheld target and none for the granted one, got \
         {parked:?}"
    );

    let head = not_disclosed_answer_head();
    let expected_names: BTreeSet<String> = ATTRIBUTION_ATTRIBUTES
        .iter()
        .map(|name| (*name).to_string())
        .collect();
    let mut ids = Vec::with_capacity(withheld.len());
    for (target, (_, arn)) in &withheld {
        let case = target.case;
        let letters: Vec<&Value> = parked
            .iter()
            .filter(|message| &attribute(message, "TARGET_ARN") == arn)
            .collect();
        assert_eq!(
            letters.len(),
            1,
            "case {case:?}: expected exactly one dead letter naming {arn} as its target, got \
             {letters:?}"
        );
        let letter = letters[0];
        // The class and the answer say nothing about WHICH delivery failed, and a withheld
        // send accounts for no retry: the four attribution attributes are the whole of what
        // such a letter carries.
        let names = attribute_names(letter);
        assert_eq!(
            names, expected_names,
            "case {case:?}: expected the dead letter to carry {expected_names:?} and nothing \
             else, got {names:?} in {letter:?}"
        );
        let class = attribute(letter, "ERROR_CODE");
        assert_eq!(
            class, NO_RESOURCE,
            "case {case:?}: expected the dead-letter ERROR_CODE {NO_RESOURCE:?}, got {class:?} \
             in {letter:?}"
        );
        let named_rule = attribute(letter, "RULE_ARN");
        let expected_rule = rule_arn(REGION, DEFAULT_EVENT_BUS_NAME, RULE);
        assert_eq!(
            named_rule, expected_rule,
            "case {case:?}: expected RULE_ARN to name the invoking rule {expected_rule:?}, got \
             {named_rule:?}"
        );
        let carried = envelope(letter);
        assert_eq!(
            carried,
            (SOURCE.to_string(), DETAIL_TYPE.to_string()),
            "case {case:?}: expected the parked body to be the envelope the target would have \
             received, got {carried:?}"
        );
        // The ANSWER is that one fixed sentence inside its metadata block, whose only varying
        // part is the id of this delivery's own refused call: every row reads it, so the form
        // the withholding took is not disclosed by it either.
        let reported = attribute(letter, "ERROR_MESSAGE");
        let id = answered_request_id(&reported, &head).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected {head:?} then the id of the refused call, got \
                 {reported:?}"
            )
        });
        assert!(
            is_request_id(&id),
            "case {case:?}: expected a request id in the 8-4-4-4-12 form, got {id:?}"
        );
        ids.push(id);
    }

    // Each refused send is its own call, so no two letters name one id — which is what makes
    // the deliveries of one publication distinguishable on the queue they share.
    let distinct: HashSet<&String> = ids.iter().collect();
    assert_eq!(
        distinct.len(),
        ids.len(),
        "expected each refused call its own id, got {ids:?}"
    );
}

/// RULE: the queue a withheld delivery was dead-lettered for is there all along — a document
/// that DENIES the send withheld it, and replacing that document with a grant has the very
/// same queue receive the next matching event, with nothing else changed.
#[tokio::test]
async fn a_denying_targets_queue_receives_once_its_document_grants_the_send() {
    let case = "a target queue whose explicit Deny is replaced by a grant";
    let emulator = emulator();
    let (dead_letter_url, dead_letter_arn) = given_queue(&emulator, "regranted-deny-dlq").await;
    let (target_url, target_arn) =
        given_queue_with_policy(&emulator, "regranted-deny-target", Some(&denying_only)).await;
    given_rule(
        &emulator,
        RULE,
        json!([{
            "Id": "denied",
            "Arn": &target_arn,
            "DeadLetterConfig": { "Arn": &dead_letter_arn },
            "RetryPolicy": {
                "MaximumRetryAttempts": MAX_RETRY_ATTEMPTS,
                "MaximumEventAgeInSeconds": MAX_EVENT_AGE_SECONDS,
            },
        }]),
    )
    .await;

    publish(&emulator).await;

    let parked = drain(&emulator, &dead_letter_url).await;
    assert_eq!(
        parked.len(),
        1,
        "case {case:?}: expected one dead letter while the document denies the send, got \
         {parked:?}"
    );
    let class = attribute(&parked[0], "ERROR_CODE");
    assert_eq!(
        class, NO_RESOURCE,
        "case {case:?}: expected the dead-letter ERROR_CODE {NO_RESOURCE:?}, got {class:?} in \
         {:?}",
        parked[0]
    );

    let (status, body) = sqs(
        &emulator,
        "SetQueueAttributes",
        &json!({
            "QueueUrl": &target_url,
            "Attributes": { "Policy": granting_events(&target_arn) },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SetQueueAttributes answered {status} {body}"
    );

    publish(&emulator).await;

    let received = drain(&emulator, &target_url).await;
    assert_eq!(
        received.len(),
        1,
        "case {case:?}: expected the same queue to receive the next event once its document \
         grants the send, got {received:?}"
    );
    let parked = drain(&emulator, &dead_letter_url).await;
    assert!(
        parked.is_empty(),
        "case {case:?}: expected a delivery that went through to park nothing, got {parked:?}"
    );
}
