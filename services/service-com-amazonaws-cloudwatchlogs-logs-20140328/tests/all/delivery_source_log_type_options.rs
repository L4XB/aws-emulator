// SPDX-License-Identifier: CC0-1.0

//! WHICH `logType` options a `PutDeliverySource` refusal lists, and in which order.
//!
//! The rule under test: a `logType` no sender of this delivery plane emits is refused with the
//! options the resource's own service DOES emit, listed ASCENDING — the set is a property of the
//! sending service (the service namespace of `resourceArn`), and the order is a property of the
//! listing rather than of either catalogue the set is built from, so no publishing order can
//! move it.
//!
//! Two halves of that set are pinned together here, because a list that is not the set the put
//! ADMITS is worse than no list at all: every type a row lists is accepted by a put over that
//! row's resource and read back, and a type outside the row's set is refused — with the
//! service/log-source sentence when some OTHER sender emits it, and with the option list when no
//! sender does.
//!
//! The rows span what the rule generalises over: senders emitting one type and several, a sender
//! whose set is NOT in the order either catalogue holds it in (the event-bus sender, whose
//! ascending list opens with the type the catalogues name last), a type the sender emits that
//! publishes no delivery template, and the ARN forms those resources take.
//!
//! Source for every set below: the `logType` member of `PutDeliverySourceRequest`
//! (`smithy_query(query="doc",shape="PutDeliverySourceRequest",member="logType")`), which names
//! the types each service emits, plus the TRACES an event bus and an agentic runtime vend and the
//! TRACE-level event-bus logs that doc snapshot does not name
//! (`crate::harness` drives the same emulator a client reaches, so a set that is not computed
//! from the catalogues cannot pass).

use serde_json::{json, Value};

use crate::harness::{Logs, REGION};

/// The operations under test: the put the rule governs, and the read that shows what it stored.
const PUT: &str = "PutDeliverySource";
const GET: &str = "GetDeliverySource";

/// The code this surface refuses a parameter it will not take under.
const VALIDATION: &str = "ValidationException";

/// The sentence a type ANOTHER sender emits is refused with: entirely fixed, naming neither the
/// type nor the options.
const SERVICE_NOT_ALLOWED: &str = "This service is not allowed for this LogSource.";

/// One sending resource: the ARN a put names it by, and every `logType` its service emits, in
/// the ascending order a refusal lists them in.
struct Sender {
    /// What this row varies, named in every assertion.
    label: &'static str,
    resource_arn: &'static str,
    log_types: &'static [&'static str],
}

/// The senders under test, one resource each.
fn senders() -> Vec<Sender> {
    vec![
        Sender {
            // "For Amazon EventBridge Event Bus (Custom), the valid values are INFO_LOGS and
            // ERROR_LOGS" — plus the TRACES the newer event bus vends to a trace destination and
            // the TRACE-level logs of an event bus, which that snapshot does not name. The
            // catalogues hold TRACES first; ascending puts it third, which is what this row
            // pins.
            label: "an EventBridge event bus",
            resource_arn: "arn:aws:events:eu-west-2:123456789012:event-bus/orders",
            log_types: &["ERROR_LOGS", "INFO_LOGS", "TRACES", "TRACE_LOGS"],
        },
        Sender {
            // "For Amazon Web Services Amplify, the valid values are ACCESS_LOGS and WAF_LOGS."
            label: "an Amplify app",
            resource_arn: "arn:aws:amplify:eu-west-2:123456789012:apps/d1example",
            log_types: &["ACCESS_LOGS", "WAF_LOGS"],
        },
        Sender {
            // "For Application Load Balancer, the valid values are ALB_ACCESS_LOGS,
            // ALB_CONNECTION_LOGS, and ALB_HEALTH_CHECK_LOGS. [...] For Network Load Balancer,
            // the valid value is NLB_ACCESS_LOGS." — one service namespace, so one set.
            label: "a load balancer",
            resource_arn:
                "arn:aws:elasticloadbalancing:eu-west-2:123456789012:loadbalancer/app/web/50dc6c49",
            log_types: &[
                "ALB_ACCESS_LOGS",
                "ALB_CONNECTION_LOGS",
                "ALB_HEALTH_CHECK_LOGS",
                "NLB_ACCESS_LOGS",
            ],
        },
        Sender {
            // "For Amazon Bedrock AgentCore Runtime, the valid values are APPLICATION_LOGS,
            // USAGE_LOGS, and TRACES" — one namespace across every AgentCore resource.
            label: "a Bedrock AgentCore runtime",
            resource_arn: "arn:aws:bedrock-agentcore:eu-west-2:123456789012:runtime/abcd1234",
            log_types: &["APPLICATION_LOGS", "TRACES", "USAGE_LOGS"],
        },
        Sender {
            // "For Amazon S3, the valid value is S3_SERVER_ACCESS_LOGS" — an ARN with neither
            // Region nor account.
            label: "an S3 bucket",
            resource_arn: "arn:aws:s3:::vended-logs-source",
            log_types: &["S3_SERVER_ACCESS_LOGS"],
        },
    ]
}

/// Values that name no log source of this delivery plane at all, inside the published bounds of
/// `LogType` (`@length` 1..255, `@pattern ^[\w]*$`).
fn no_log_source_at_all(a_legal_type: &str) -> Vec<String> {
    vec![
        "NOT_A_LOG_TYPE".to_string(),
        // A type is matched exactly, so one differing from a legal one only in case names no
        // log source either.
        a_legal_type.to_lowercase(),
        "L".to_string(),
        "L".repeat(255),
    ]
}

/// The whole message such a value is refused with: the fixed sentence, and the sender's options
/// as its one variable part.
fn options_message(supported: &[&str]) -> String {
    format!(
        "Provided LogType is not valid. Supported options are [{}].",
        supported.join(", ")
    )
}

/// The `deliverySource` a response carries.
fn reported(operation: &str, body: &Value, response: &Value) -> Value {
    response.get("deliverySource").cloned().unwrap_or_else(|| {
        panic!("{operation} {body}: the response must carry deliverySource, got {response}")
    })
}

/// RULE: a type no sender emits is refused with the sending service's own options, ascending.
#[tokio::test]
async fn an_unknown_log_type_is_refused_with_the_senders_options_ascending() {
    let logs = Logs::new();

    for (index, sender) in senders().iter().enumerate() {
        // The row's set is the ascending one, so a list built from it by the rule is the list
        // the refusal must state.
        let mut ascending = sender.log_types.to_vec();
        ascending.sort_unstable();
        assert_eq!(
            ascending.as_slice(),
            sender.log_types,
            "case {:?}: the row states the sender's set ascending, got {:?}",
            sender.label,
            sender.log_types
        );
        let expected = options_message(sender.log_types);

        for (attempt, log_type) in no_log_source_at_all(sender.log_types[0])
            .into_iter()
            .enumerate()
        {
            let case = (sender.label, log_type.clone());
            let (code, message) = logs
                .refusal_in_region(
                    REGION,
                    PUT,
                    &json!({
                        "name": format!("options-{index}-{attempt}"),
                        "resourceArn": sender.resource_arn,
                        "logType": log_type,
                    }),
                )
                .await;
            assert_eq!(
                code, VALIDATION,
                "case {case:?}: expected {VALIDATION}, got {code} / {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE (the other half): every option such a refusal lists is a type the put ADMITS for that
/// resource — the list states what the caller may send — and the source it stores reports it
/// back.
#[tokio::test]
async fn every_listed_option_is_a_log_type_the_put_stores() {
    let logs = Logs::new();

    for (index, sender) in senders().iter().enumerate() {
        for (attempt, log_type) in sender.log_types.iter().enumerate() {
            let case = (sender.label, *log_type);
            let name = format!("admitted-{index}-{attempt}");
            let body = json!({
                "name": name,
                "resourceArn": sender.resource_arn,
                "logType": log_type,
            });
            let response = logs.ok_in_region(REGION, PUT, &body).await;
            let put_reported = reported(PUT, &body, &response);
            assert_eq!(
                put_reported.get("logType").and_then(Value::as_str),
                Some(*log_type),
                "case {case:?}: the put reports the logType it stored, got {put_reported}"
            );

            let read = logs
                .ok_in_region(REGION, GET, &json!({"name": name}))
                .await;
            let read_reported = reported(GET, &body, &read);
            assert_eq!(
                read_reported,
                crate::harness::delivery_source_as_read(&put_reported),
                "case {case:?}: the read-back reports the stored source, got {read_reported}"
            );
        }
    }
}

/// RULE: a type that IS a log source of this plane, emitted by another sender, is refused as the
/// pairing it is — the fixed sentence, with no option list — whichever sender it is sent to.
#[tokio::test]
async fn a_log_type_of_another_sender_is_refused_as_the_pairing() {
    let logs = Logs::new();
    let senders = senders();

    for (index, sender) in senders.iter().enumerate() {
        let others: Vec<&str> = senders
            .iter()
            .flat_map(|other| other.log_types.iter().copied())
            .filter(|log_type| !sender.log_types.contains(log_type))
            .collect();
        for (attempt, log_type) in others.iter().enumerate() {
            let case = (sender.label, *log_type);
            let (code, message) = logs
                .refusal_in_region(
                    REGION,
                    PUT,
                    &json!({
                        "name": format!("pairing-{index}-{attempt}"),
                        "resourceArn": sender.resource_arn,
                        "logType": log_type,
                    }),
                )
                .await;
            assert_eq!(
                code, VALIDATION,
                "case {case:?}: expected {VALIDATION}, got {code} / {message:?}"
            );
            assert_eq!(
                message, SERVICE_NOT_ALLOWED,
                "case {case:?}: expected {SERVICE_NOT_ALLOWED:?}, got {message:?}"
            );
        }
    }
}
