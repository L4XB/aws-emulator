// SPDX-License-Identifier: CC0-1.0

//! The FORM a universal target is written in, driven over the real `restJson1` front door.
//!
//! A universal target names an API OPERATION rather than a resource — "EventBridge
//! Scheduler supports templated target that invoke common API operations, as well as
//! universal targets that you can customize to invoke over 6,000 API operations across
//! more than 270 services" (`smithy_query(query="shape",
//! shape="com.amazonaws.scheduler#Target")`) — and `Target.Arn` is a plain `@length
//! 1..1600` string with no `@pattern` (`smithy_query(query="shape",
//! shape="com.amazonaws.scheduler#TargetArn")`), so the form of that ARN and of the
//! request it is handed are the SERVICE's own checks, made when the schedule is written.
//!
//! Two rules, each over a TABLE of values rather than one recorded request:
//!
//! * the ARN names a CALL and not a resource, so it states neither a Region nor an
//!   account; one that states either names no call, and what it then names is a resource of
//!   this very service, which is no service a schedule has a target for — so the write is
//!   refused 400 `ValidationException` naming that service, with nothing written;
//! * `Target.Input` IS that call's request — "the text, or well-formed JSON, passed to
//!   the target […] the input must be a well-formed JSON" (`Target$Input`) — so text that
//!   is no JSON document could never be handed over as one, and such a write is refused
//!   too, in the sentence this service states a payload that is no document in.
//!
//! Both are asserted on BOTH operations that write a schedule (`CreateSchedule` and
//! `UpdateSchedule`), because both carry `Target`: an update may not move a stored
//! schedule onto a target a create would have refused. A refused create leaves nothing
//! behind, and a refused update leaves the stored schedule as it was.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{call, error_code, error_message, scheduler_router};

/// The pair every row's universal target names, unless the row is about naming another:
/// a queue's own send, written as the AWS SDK family names it.
const SEND_MESSAGE: &str = "aws-sdk:sqs:sendMessage";

/// A request that `sendMessage` could be made from, for the rows whose case is the ARN
/// rather than the payload: the members that operation's own request requires
/// (`smithy_query(query="operation", operation="SendMessage")` on Amazon SQS's model).
const SEND_MESSAGE_REQUEST: &str =
    r#"{"QueueUrl":"https://sqs.eu-west-2.amazonaws.com/000000000000/orders","MessageBody":"hi"}"#;

/// The expression and the window every row shares: the suite is about the target.
fn schedule_body(target: Value) -> Value {
    json!({
        "ScheduleExpression": "rate(5 minutes)",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "Target": target,
    })
}

/// A target naming `arn`, carrying `input` as the request its occurrence hands over.
fn target(arn: &str, input: &str) -> Value {
    json!({
        "Arn": arn,
        "RoleArn": "arn:aws:iam::000000000000:role/r",
        "Input": input,
    })
}

/// The schedule later rows update, and the target it is written with — a universal target
/// in the form this service takes, so a refused update is read against a target that was
/// accepted.
const BASELINE_ARN: &str = "arn:aws:scheduler:::aws-sdk:sqs:sendMessage";

/// Write the schedule the update rows are driven against, and answer its name.
async fn seeded_schedule(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/schedules/{name}"),
        Some(schedule_body(target(BASELINE_ARN, SEND_MESSAGE_REQUEST))),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateSchedule {name} must succeed, got {status} {body}"
    );
    name.to_string()
}

/// One row: the target a write states, and whether the write is accepted.
struct Row {
    case: &'static str,
    arn: String,
    input: &'static str,
    accepted: bool,
}

/// Drive `rows` through `CreateSchedule` and `UpdateSchedule`: an accepted row is written
/// and reads back with the target it stated, a refused one is answered 400
/// `ValidationException` and leaves nothing behind (create) or leaves the stored schedule
/// on its own target (update).
async fn assert_target_form_rule(rows: Vec<Row>, seed: &str) {
    let router = scheduler_router();
    let seeded = seeded_schedule(&router, seed).await;

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("{seed}-created-{index}");
        let body = schedule_body(target(&row.arn, row.input));
        let (status, answer) = call(
            &router,
            "POST",
            &format!("/schedules/{name}"),
            Some(body.clone()),
        )
        .await;
        let (read_status, read) = call(&router, "GET", &format!("/schedules/{name}"), None).await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: CreateSchedule must accept {}, got {status} {answer}",
                row.arn
            );
            assert_eq!(
                (read_status, read["Target"]["Arn"].as_str()),
                (200, Some(row.arn.as_str())),
                "case {case:?}: the schedule must read back on its own target, got \
                 {read_status} {read}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: CreateSchedule must refuse {}, got {status} {answer}",
                row.arn
            );
            assert_eq!(
                (read_status, error_code(&read).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: a refused create writes nothing, got {read_status} {read}"
            );
        }

        let (status, answer) = call(
            &router,
            "PUT",
            &format!("/schedules/{seeded}"),
            Some(body.clone()),
        )
        .await;
        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateSchedule must accept {}, got {status} {answer}",
                row.arn
            );
            // Put the baseline back, so the next row's refused update is read against a
            // schedule this row did not move.
            let (status, answer) = call(
                &router,
                "PUT",
                &format!("/schedules/{seeded}"),
                Some(schedule_body(target(BASELINE_ARN, SEND_MESSAGE_REQUEST))),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: restoring the baseline must succeed, got {status} {answer}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: UpdateSchedule must refuse {}, got {status} {answer}",
                row.arn
            );
            let (status, read) =
                call(&router, "GET", &format!("/schedules/{seeded}"), None).await;
            assert_eq!(
                (status, read["Target"]["Arn"].as_str()),
                (200, Some(BASELINE_ARN)),
                "case {case:?}: a refused update leaves the stored target as it was, got \
                 {status} {read}"
            );
        }
    }
}

/// A universal target's ARN states neither a Region nor an account: the rows differ along
/// which of the two fields is filled, along the label each is filled with, and along the
/// pair the ARN names.
#[tokio::test]
async fn a_universal_target_arn_states_neither_a_region_nor_an_account() {
    // (case, the Region field, the account field, whether the write is accepted)
    let fields: [(&str, &str, &str, bool); 7] = [
        ("neither field, which is the form of a call", "", "", true),
        ("a Region field", "eu-west-2", "", false),
        ("a Region field of another Region", "us-east-1", "", false),
        ("an account field", "", "000000000000", false),
        ("an account field of another account", "", "111122223333", false),
        ("both fields", "eu-west-2", "000000000000", false),
        ("a Region label of another partition", "cn-north-1", "", false),
    ];
    let rows = fields
        .into_iter()
        .map(|(case, region, account, accepted)| Row {
            case,
            arn: format!("arn:aws:scheduler:{region}:{account}:{SEND_MESSAGE}"),
            input: SEND_MESSAGE_REQUEST,
            accepted,
        })
        .chain([
            Row {
                // The same form naming ANOTHER service's operation: the fields are the
                // ARN's own, so what they say does not depend on the pair.
                case: "a Region field under another service's operation",
                arn: "arn:aws:scheduler:eu-west-2::aws-sdk:sns:publish".to_string(),
                input: r#"{"TopicArn":"arn:aws:sns:eu-west-2:000000000000:t","Message":"hi"}"#,
                accepted: false,
            },
            Row {
                // A TEMPLATED target names a resource, which lives in a Region and in an
                // account, so it is held to none of this.
                case: "a queue, which is a templated target",
                arn: "arn:aws:sqs:eu-west-2:000000000000:orders".to_string(),
                input: "a plain text body",
                accepted: true,
            },
        ])
        .collect();
    assert_target_form_rule(rows, "utarn").await;

    // The refusal names the SERVICE the value's own namespace field states, which is what
    // tells a caller that the resource it pointed at is no target at all.
    let router = scheduler_router();
    let regional = format!("arn:aws:scheduler:eu-west-2::{SEND_MESSAGE}");
    let (status, answer) = call(
        &router,
        "POST",
        "/schedules/utarn-quoted",
        Some(schedule_body(target(&regional, SEND_MESSAGE_REQUEST))),
    )
    .await;
    assert_eq!(
        (status, error_message(&answer).as_str()),
        (400, "scheduler is not a supported service for a target."),
        "expected the regional form refused as a target of this service, got {status} {answer}"
    );
}

/// A universal target's `Input` is the named operation's own request, so it has to be a
/// JSON document: the rows differ along the FORM of the payload — a document, one whose
/// text stops before it is closed, and text that is no document at all.
#[tokio::test]
async fn a_universal_targets_input_states_a_json_document() {
    // (case, the Input, whether the write is accepted)
    let payloads: [(&str, &str, bool); 6] = [
        ("the operation's own request", SEND_MESSAGE_REQUEST, true),
        (
            // Which MEMBERS the request has to carry is the resolution beside this rule;
            // every one of these documents carries them.
            "a request stating its members in another order",
            r#"{"MessageBody":"hi","QueueUrl":"https://sqs.eu-west-2.amazonaws.com/000000000000/orders"}"#,
            true,
        ),
        (
            "a request whose document spans lines",
            "{\n  \"QueueUrl\": \"https://sqs.eu-west-2.amazonaws.com/000000000000/orders\",\n  \"MessageBody\": \"hi\"\n}",
            true,
        ),
        (
            // The payload cut before its last brace: a document that stops is no document.
            "a request whose text stops before it is closed",
            r#"{"QueueUrl":"https://sqs.eu-west-2.amazonaws.com/000000000000/orders","MessageBody":"hi""#,
            false,
        ),
        ("text that is no document at all", "send it please", false),
        (
            "a document whose second line states no value",
            "{\n  \"QueueUrl\": oops\n}",
            false,
        ),
    ];
    let rows = payloads
        .into_iter()
        .map(|(case, input, accepted)| Row {
            case,
            arn: BASELINE_ARN.to_string(),
            input,
            accepted,
        })
        .collect();
    assert_target_form_rule(rows, "utjson").await;

    // A payload that states no document is refused in the sentence this service states a
    // payload that is no document in: its own statement about the target's input, and the
    // position in the submitted text at which the reading stopped. The document itself is not
    // echoed into the clause.
    let router = scheduler_router();
    let (status, answer) = call(
        &router,
        "POST",
        "/schedules/utjson-sentence",
        Some(schedule_body(target(BASELINE_ARN, "send it please"))),
    )
    .await;
    assert_eq!(
        (status, error_message(&answer).as_str()),
        (
            400,
            "JSON syntax error in input for the target: [Source: REDACTED \
             (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled); line: 1, column: 1]"
        ),
        "expected the service's sentence for an Input that is no document, got {status} {answer}"
    );
}
