// SPDX-License-Identifier: CC0-1.0

//! What ONE look at a queue hands over — the rule every wait that collects a fan-out of
//! deliveries rests on.
//!
//! "The maximum number of messages to return. Amazon SQS never returns more messages than
//! this value" (`ReceiveMessageRequest$MaxNumberOfMessages`), and the messages it does return
//! are the ones it makes "temporarily invisible to other consumers for the duration of the
//! visibility timeout" (`ReceiveMessageRequest$VisibilityTimeout`) — the visible messages it
//! did not hand over are left where they are, for the next look.
//!
//! Which is why a wait for SEVERAL deliveries has to keep everything one look hands it, and
//! has to look again rather than give up on the first look that is empty: a look that asks
//! for ten and keeps one hides the other nine for the queue's whole visibility timeout, so a
//! wait for a fan-out that happened to land between two looks of its own would time out on
//! deliveries that had already been made.
//!
//! Driven over the wire through the notification harness's router
//! ([`super::object_event_notifications`]) and read with the same collecting helpers every S3
//! notification suite reads its deliveries with, so what is pinned is what a consumer of that
//! queue is handed. The queue is seeded with `SendMessage` rather than with object changes,
//! because what these rows are about is the LOOK and not which change owed the delivery: a
//! seeded queue holds its messages before the first look, so neither row turns on the order
//! two deliveries happened to be made in.

use serde_json::{json, Value};

use super::object_event_notifications::{Emulator, MAX_MESSAGES_PER_RECEIVE};

/// One row: how many messages sit on the queue before anything looks at it.
struct Row {
    case: &'static str,
    queued: u32,
}

/// The table spans the fan-out sizes the rule generalises over: a single delivery, the pair a
/// two-event change owes (a restore's initiation and its completion), a fan-out of several,
/// exactly as many as one look may hand over, and more than that — the row where the bound
/// decides what is left for the next look.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a single delivery",
            queued: 1,
        },
        Row {
            case: "the pair a two-event change owes",
            queued: 2,
        },
        Row {
            case: "a fan-out of several",
            queued: 5,
        },
        Row {
            case: "exactly as many as one look may hand over",
            queued: MAX_MESSAGES_PER_RECEIVE,
        },
        Row {
            case: "more than one look may hand over",
            queued: MAX_MESSAGES_PER_RECEIVE + 2,
        },
    ]
}

/// The body the `index`th seeded delivery carries: a document, because what a notification
/// destination receives is JSON and the harness parses every body it is handed as such.
fn body(index: u32) -> Value {
    json!({ "delivery": index })
}

/// Put `count` messages on `url`, in order, and answer the documents they carry.
async fn send_all(emulator: &Emulator, case: &str, url: &str, count: u32) -> Vec<Value> {
    let mut sent = Vec::new();
    for index in 0..count {
        let document = body(index);
        let answer = emulator
            .sqs(
                "SendMessage",
                &json!({ "QueueUrl": url, "MessageBody": document.to_string() }),
            )
            .await;
        assert!(
            answer["MessageId"].as_str().is_some(),
            "case {case:?}: seeding the queue must answer a MessageId, got {answer}"
        );
        sent.push(document);
    }
    sent
}

/// RULE: a look that asks for ONE message is handed one, and the messages it did not hand
/// over stay visible — so looking again reaches every delivery on the queue, each exactly
/// once.
#[tokio::test]
async fn looking_one_at_a_time_reaches_every_delivery_exactly_once() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let url = emulator.create_queue(&format!("look-bound-queue-{index}")).await;
        let sent = send_all(&emulator, case, &url, row.queued).await;

        let mut taken: Vec<Value> = Vec::new();
        for look in 0..row.queued {
            let message = emulator.delivered(&url).await.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: look {look} of {} must be handed a message, got {taken:?} \
                     before it",
                    row.queued
                )
            });
            taken.push(message);
        }
        assert_eq!(
            taken, sent,
            "case {case:?}: expected every seeded delivery, got {taken:?}"
        );

        // And none of them twice: what a look handed over is invisible, so a further wait
        // finds nothing at all.
        let late = emulator.nothing_delivered(&url).await;
        assert!(
            late.is_empty(),
            "case {case:?}: expected nothing further once every delivery was taken, got {late:?}"
        );
    }
}

/// RULE: one look may hand over SEVERAL messages at once — up to the number it asked for —
/// so a caller that keeps only the first of them loses the rest for the queue's visibility
/// timeout; the visible messages past that bound are left for the next look.
#[tokio::test]
async fn one_look_hands_over_every_visible_delivery_up_to_the_bound() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let url = emulator
            .create_queue(&format!("look-bound-batch-queue-{index}"))
            .await;
        let sent = send_all(&emulator, case, &url, row.queued).await;

        let first = emulator
            .received_up_to(&url, MAX_MESSAGES_PER_RECEIVE)
            .await;
        let bound = usize::try_from(MAX_MESSAGES_PER_RECEIVE).unwrap_or(usize::MAX);
        let expected_first = sent.len().min(bound);
        assert_eq!(
            first.len(),
            expected_first,
            "case {case:?}: one look must hand over {expected_first} of the {} seeded \
             deliveries, got {first:?}",
            sent.len()
        );
        assert_eq!(
            first,
            sent[..expected_first],
            "case {case:?}: expected the look to hand over the deliveries it was sent, got \
             {first:?}"
        );

        // Whatever the bound left behind is still there: the look did not hand it over, so
        // nothing hid it.
        let rest = emulator
            .received_up_to(&url, MAX_MESSAGES_PER_RECEIVE)
            .await;
        assert_eq!(
            rest,
            sent[expected_first..],
            "case {case:?}: expected the next look to be handed what the bound left, got \
             {rest:?}"
        );
    }
}
