// SPDX-License-Identifier: CC0-1.0

//! WHEN a queue next owes a consumer a message it cannot hand over yet.
//!
//! A message a receive hands over "becomes temporarily invisible to other consumers for the
//! duration of the visibility timeout ... If the message is not deleted or its visibility
//! timeout is not extended before the timeout expires, it becomes visible again and can be
//! retrieved by other consumers" (`ReceiveMessageRequest$VisibilityTimeout`), and a message a
//! send delayed becomes available when that delay elapses. Both are instants the CLOCK owes:
//! at them, and not a moment later, the queue has a message to hand over.
//!
//! A consumer that is waiting for one — a long poll, which "waits for a message to arrive in
//! the queue before returning", and for which "if a message is available, the call returns
//! sooner than `WaitTimeSeconds`" — therefore has to be answered AT that instant. A send tells
//! every waiting consumer on its own ([`super::message_arrivals`]), because a send is news
//! nothing in the store could have predicted; the instants here are the opposite case, already
//! written on the messages themselves, so a waiting consumer reads them off the queue and waits
//! exactly until the nearest one instead of looking again on a cadence that can only find it
//! late.
//!
//! What the answer does NOT carry: the instant a message's retention period lapses. That
//! instant takes a message OUT of the queue ([`Queue::materialise_due`]); it never gives a
//! waiting consumer one to hand over, so a receive has nothing to wake up for.

use super::*;

impl Queue {
    /// The earliest FUTURE instant at which a message this queue holds becomes available to a
    /// consumer, or `None` when nothing it holds is waiting on the clock.
    ///
    /// Answered for a queue as it stands at `now`: the delay a send put on a message
    /// ([`StoredMessage::available_at`]) and the hold a delivery took on one
    /// ([`StoredMessage::invisible_until`]) are the two spans after which a message the queue
    /// could not hand over becomes one it can, so the nearest of them that is still ahead is
    /// when this queue next has something to give. An instant already reached is left out: the
    /// message it belongs to is available NOW, and a caller comparing this against the clock
    /// would otherwise be told to wait for a span that has already run.
    ///
    /// On a FIFO queue the same instants decide when a group blocked by a message in flight
    /// takes its next consumer, since what unblocks the group is that message's own hold
    /// lapsing ([`Queue::delivery_order`]).
    pub fn next_available_at(&self, now: SystemTime) -> Option<SystemTime> {
        self.messages
            .iter()
            .flat_map(|message| [Some(message.available_at), message.invisible_until])
            .flatten()
            .filter(|instant| *instant > now)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::super::{Queue, StoredMessage};

    /// The instant every row is written around, so each case states its instants as offsets
    /// from one fixed point rather than from a clock.
    const NOW: SystemTime = UNIX_EPOCH;

    /// `NOW` plus `seconds`.
    fn at(seconds: u64) -> SystemTime {
        NOW + Duration::from_secs(seconds)
    }

    /// One message of a test queue: available at `available_at`, and held until
    /// `invisible_until` where a delivery took a hold on it.
    fn message(
        id: &str,
        available_at: SystemTime,
        invisible_until: Option<SystemTime>,
    ) -> StoredMessage {
        StoredMessage {
            message_id: id.to_string(),
            body: id.to_string(),
            md5_of_body: String::new(),
            message_attributes: BTreeMap::new(),
            message_system_attributes: BTreeMap::new(),
            message_group_id: None,
            message_deduplication_id: None,
            sequence_number: None,
            sent_at: NOW,
            retention_from: NOW,
            arrived_at: NOW,
            sender_id: String::new(),
            available_at,
            invisible_until,
            visible_again_at: None,
            receive_count: 0,
            queue_receive_count: 0,
            first_received_at: None,
            last_received_at: None,
            dead_letter_source_arn: None,
            data_key: None,
        }
    }

    /// A queue holding `messages` and nothing else.
    fn queue_holding(messages: Vec<StoredMessage>) -> Queue {
        let mut queue = Queue::created(
            "us-east-1",
            "availability",
            BTreeMap::new(),
            BTreeMap::new(),
            NOW,
        );
        queue.messages.extend(messages);
        queue
    }

    /// One row: what the queue holds, and the instant it next owes a consumer a message.
    struct Row {
        case: &'static str,
        messages: Vec<StoredMessage>,
        expected: Option<SystemTime>,
    }

    /// RULE: the instant a queue next has a message to hand over is the nearest delay or
    /// visibility hold still ahead of it, and nothing at all when it holds no message waiting
    /// on the clock.
    #[test]
    fn the_next_availability_is_the_nearest_span_still_running() {
        let rows = vec![
            Row {
                case: "a queue holding no message",
                messages: Vec::new(),
                expected: None,
            },
            Row {
                case: "one message nothing holds",
                messages: vec![message("visible", NOW, None)],
                expected: None,
            },
            Row {
                case: "one message a delivery holds",
                messages: vec![message("in-flight", NOW, Some(at(20)))],
                expected: Some(at(20)),
            },
            Row {
                case: "two holds, the nearer one answered",
                messages: vec![
                    message("far", NOW, Some(at(30))),
                    message("near", NOW, Some(at(4))),
                ],
                expected: Some(at(4)),
            },
            Row {
                case: "a delayed message beside a held one",
                messages: vec![
                    message("delayed", at(2), None),
                    message("in-flight", NOW, Some(at(9))),
                ],
                expected: Some(at(2)),
            },
            Row {
                case: "a hold the clock has already reached",
                messages: vec![message("lapsed", NOW, Some(NOW))],
                expected: None,
            },
            Row {
                case: "a lapsed hold beside one still running",
                messages: vec![
                    message("lapsed", NOW, Some(NOW)),
                    message("held", NOW, Some(at(7))),
                ],
                expected: Some(at(7)),
            },
            Row {
                case: "a visible message beside a delayed one",
                messages: vec![
                    message("visible", NOW, None),
                    message("delayed", at(45), None),
                ],
                expected: Some(at(45)),
            },
        ];
        for row in rows {
            let Row {
                case,
                messages,
                expected,
            } = row;
            let queue = queue_holding(messages);
            let answered = queue.next_available_at(NOW);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected the next availability {expected:?}, got {answered:?}"
            );
        }
    }
}
