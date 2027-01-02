// SPDX-License-Identifier: CC0-1.0

//! WHAT a receive that is already WAITING is answered with when the clock makes a message of
//! the queue available while it waits.
//!
//! RULE: a message the clock makes available is available at the instant the span that held it
//! runs out, and a receive waiting for a message is answered WITH it then rather than with the
//! empty success a wait that ran out answers — so one call spans the hold, whichever span it
//! was that held the message.
//!
//! Where it comes from:
//!
//! * "When a message is received from a queue, it becomes temporarily invisible to other
//!   consumers for the duration of the visibility timeout ... If the message is not deleted or
//!   its visibility timeout is not extended before the timeout expires, it becomes visible
//!   again and can be retrieved by other consumers"
//!   (`smithy_query(query="doc",shape="ReceiveMessageRequest",member="VisibilityTimeout")`).
//! * "Changes the visibility timeout of a specified message in a queue to a new value"
//!   (`smithy_query(query="operation",operation="ChangeMessageVisibility")`), which is the
//!   second way a span holding a message is set.
//! * "The length of time, in seconds, for which to delay a specific message"
//!   (`smithy_query(query="doc",shape="SendMessageRequest",member="DelaySeconds")`), which is
//!   the span that holds a message no consumer has been handed yet.
//! * "The duration (in seconds) for which the call waits for a message to arrive in the queue
//!   before returning. If a message is available, the call returns sooner than WaitTimeSeconds"
//!   (`smithy_query(query="doc",shape="ReceiveMessageRequest",member="WaitTimeSeconds")`) —
//!   which is what makes the waiting call, and not the one after it, the one that hands the
//!   message over.
//!
//! The rows differ along what the rule generalises over: which span held the message (the one a
//! receive asked for, the one a visibility change moved it to, the one a send delayed it by),
//! how long that span is, and how many messages it covers.
//!
//! Nothing here reads a clock or sleeps for a span: every row asserts WHAT the waiting call
//! answered, and its wait is generous enough that a loaded host delays that answer instead of
//! deciding it.

use serde_json::json;

use super::support;

/// How long the waiting receive of each row is willing to wait, in seconds: the top of the
/// documented `ReceiveMessageRequest$WaitTimeSeconds` range ("an integer from 0 to 20"), so the
/// answer is what the row asserts and the host's speed only decides when it arrives.
const WAIT_SECONDS: i64 = 20;

/// Which span holds the row's messages while the receive waits for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The hold the receive that handed them over asked for.
    TheReceivesHold,
    /// The span a `ChangeMessageVisibility` moved that hold to.
    AVisibilityChange,
    /// The delay the send put on the message, which no consumer has been handed yet.
    TheSendsDelay,
}

/// One row of the table.
struct Row {
    case: &'static str,
    held: Held,
    /// The span, in seconds — inside the documented `VisibilityTimeout` range ("an integer from
    /// 0 to 43,200") and the `DelaySeconds` range ("0 to 900"). Short, because the row waits for
    /// it to run out.
    seconds: i64,
    /// How many messages the row sends, so the span covers one message or several.
    messages: usize,
}

/// The rows: every span that holds a message, over the shapes the rule has to answer the same.
const ROWS: &[Row] = &[
    Row {
        case: "one message held by the span its receive asked for",
        held: Held::TheReceivesHold,
        seconds: 1,
        messages: 1,
    },
    Row {
        case: "two messages one receive held together",
        held: Held::TheReceivesHold,
        seconds: 2,
        messages: 2,
    },
    Row {
        case: "a message a visibility change moved to a span of its own",
        held: Held::AVisibilityChange,
        seconds: 1,
        messages: 1,
    },
    Row {
        case: "a message the send delayed, which no consumer has held",
        held: Held::TheSendsDelay,
        seconds: 1,
        messages: 1,
    },
];

/// The body the message at `position` of row `index` carries.
fn body(index: usize, position: usize) -> String {
    format!("row-{index}-message-{position}")
}

/// The bodies a receive reply handed over, in name order.
fn bodies(reply: &serde_json::Value) -> Vec<String> {
    let mut handed: Vec<String> = support::messages(reply)
        .iter()
        .map(|message| {
            message["Body"]
                .as_str()
                .unwrap_or_else(|| panic!("no Body in {message}"))
                .to_string()
        })
        .collect();
    handed.sort();
    handed
}

/// RULE: the receive that is waiting when the span holding a message runs out is the call that
/// hands that message over.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_receive_is_answered_with_the_message_the_clock_releases() {
    for (index, row) in ROWS.iter().enumerate() {
        let Row {
            case,
            held,
            seconds,
            messages,
        } = row;
        let router = support::emulator();
        let url = support::create_ok(&router, &format!("released-{index}"), &json!({})).await;

        for position in 0..*messages {
            let mut send = json!({ "QueueUrl": url, "MessageBody": body(index, position) });
            if *held == Held::TheSendsDelay {
                send["DelaySeconds"] = json!(seconds);
            }
            let _ = support::ok(&router, "SendMessage", send).await;
        }

        if *held != Held::TheSendsDelay {
            // The hold this receive asks for: the span itself for the row that keeps it, and a
            // long one for the row whose visibility change then moves it to a shorter one — so
            // what releases the message there is the change and not the original receive.
            let first_hold = match held {
                Held::AVisibilityChange => seconds + WAIT_SECONDS,
                _ => *seconds,
            };
            let handed = support::ok(
                &router,
                "ReceiveMessage",
                json!({
                    "QueueUrl": url,
                    "MaxNumberOfMessages": 10,
                    "WaitTimeSeconds": WAIT_SECONDS,
                    "VisibilityTimeout": first_hold,
                }),
            )
            .await;
            let expected: Vec<String> = (0..*messages).map(|at| body(index, at)).collect();
            assert_eq!(
                bodies(&handed),
                expected,
                "case {case:?}: expected one receive to hand over every message sent, got \
                 {handed}"
            );
            if *held == Held::AVisibilityChange {
                for message in support::messages(&handed) {
                    let _ = support::ok(
                        &router,
                        "ChangeMessageVisibility",
                        json!({
                            "QueueUrl": url,
                            "ReceiptHandle": message["ReceiptHandle"],
                            "VisibilityTimeout": seconds,
                        }),
                    )
                    .await;
                }
            }
        }

        // The waiting call: nothing is available to it when it is made, and the span holding
        // every message runs out while it waits — so THIS call is the one answered with them.
        let released = support::ok(
            &router,
            "ReceiveMessage",
            json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 10,
                "WaitTimeSeconds": WAIT_SECONDS,
                "MessageSystemAttributeNames": ["ApproximateReceiveCount"],
            }),
        )
        .await;
        let expected: Vec<String> = (0..*messages).map(|at| body(index, at)).collect();
        assert_eq!(
            bodies(&released),
            expected,
            "case {case:?}: expected the waiting receive to be answered with every released \
             message, got {released}"
        );
        // And each of them is the message that was held, handed over again: a message a
        // consumer already had counts that delivery too, and one the send merely delayed is
        // being handed over for the first time.
        let deliveries = match held {
            Held::TheSendsDelay => "1",
            _ => "2",
        };
        for message in support::messages(&released) {
            assert_eq!(
                message["Attributes"]["ApproximateReceiveCount"].as_str(),
                Some(deliveries),
                "case {case:?}: expected the released message to report {deliveries} \
                 deliveries, got {message}"
            );
        }
    }
}
