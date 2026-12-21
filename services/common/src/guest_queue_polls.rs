// SPDX-License-Identifier: CC0-1.0

//! What the QUEUE POLLS of one program this process runs may spend of THIS HOST's clock
//! between them.
//!
//! # The rule this module implements
//!
//! A program a client ships to a machine — the script a managed node's Run Command invocation
//! performs, the handler a function runs — is RUN INSIDE the call that performs it, on a
//! thread of this process. A queue worker is a LOOP, and every pass of it asks Amazon SQS for
//! "the duration (in seconds) for which the call waits for a message to arrive in the queue
//! before returning" (`ReceiveMessage$WaitTimeSeconds`, whose valid values are 1 to 20). On
//! AWS that wait costs the producer's own time, because the message may be sent from anywhere
//! at any instant inside it; in this process it costs the CALLER's: a loop of empty passes
//! waited out in full holds the run — and with it the invocation the client is reading, and the
//! call that performs it — for the SUM of the waits the loop asked for, however quickly the
//! queue answered each of them.
//!
//! The wait is still made, because a message that arrives WHILE a poll is in flight belongs to
//! that poll, and the queue of this emulator raises its arrival signal the instant a send
//! lands. So what the wait has to cover here is a send ALREADY ON ITS WAY when the poll was
//! made, which is work of this process, rather than the span a caller asked for. That is what
//! this bounds: the polls of ONE run draw their wait from one allowance
//! ([`GuestPollBudget`]), and a poll that finds it spent asks for no wait at all and is
//! answered what the queue holds at that instant — "if no messages are available and the wait
//! time expires, the call returns successfully with an empty list of messages".
//!
//! It is ONE rule, so it lives here once rather than per service and per transport: a program
//! that polls through the AWS CLI ([`crate::aws_sqs_cli`]) and one that polls through the SDK
//! its interpreter supplies draw from the SAME allowance, so neither way of writing the same
//! worker holds a caller's request for longer than the other.
//!
//! Nothing here performs a call, opens a socket or reads a clock: it answers how long a wait
//! may be and rewrites the member that states it.

use ::std::sync::atomic::{AtomicU32, Ordering};
use ::std::sync::Arc;
use ::std::time::Duration;

/// The AWS signing name of the service whose receive carries such a wait, which is how a
/// dispatcher names the called service.
const QUEUE_SIGNING_NAME: &str = "sqs";

/// The operation that carries it.
const RECEIVE_MESSAGE: &str = "ReceiveMessage";

/// The input member that states it (`ReceiveMessageRequest$WaitTimeSeconds`).
const WAIT_MEMBER: &str = "WaitTimeSeconds";

/// The longest wait a receive may ask the service for: "Valid values: 1 to 20"
/// (`ReceiveMessage$WaitTimeSeconds`), the range the service refuses a value outside of
/// (`InvalidParameterValue`) before anything waits on it.
///
/// So it is also the most any poll can be waiting for, which is what a caller of this module
/// bounds the span it waits for one call by: a value above it is not a wait at all, it is a
/// refusal.
pub const LONGEST_RECEIVE_WAIT_SECONDS: u32 = 20;

/// How long the polls of ONE run may wait of THIS HOST's clock between them, by default.
///
/// THE EMULATOR's number, not an AWS duration: see the module docs. It is above the span a send
/// already in flight in this process takes to land and to raise the queue's arrival signal —
/// which is the only thing a wait can still deliver here — and far below the sum of the waits a
/// worker's loop asks for, so a client reading the invocation that loop runs in is not kept
/// waiting for passes that answered at once.
pub const DEFAULT_POLL_BUDGET: Duration = Duration::from_secs(1);

/// The allowance the queue polls of one run share.
#[derive(Debug)]
pub struct GuestPollBudget {
    /// What is left of it, in whole seconds — the unit the member that states a wait is
    /// counted in.
    seconds_left: AtomicU32,
}

impl GuestPollBudget {
    /// The allowance one run starts with: `total`, counted in whole seconds.
    #[must_use]
    pub fn of(total: Duration) -> Arc<Self> {
        Arc::new(Self {
            seconds_left: AtomicU32::new(u32::try_from(total.as_secs()).unwrap_or(u32::MAX)),
        })
    }

    /// The allowance a run of this process is given by default ([`DEFAULT_POLL_BUDGET`]).
    #[must_use]
    pub fn for_one_run() -> Arc<Self> {
        Self::of(DEFAULT_POLL_BUDGET)
    }

    /// How long a poll that asked to wait `asked` seconds may really wait, drawn from what is
    /// left — `0` once the allowance is spent, which is a poll answered with what the queue
    /// holds at that instant.
    pub fn drawn(&self, asked: u32) -> u32 {
        let mut left = self.seconds_left.load(Ordering::Relaxed);
        loop {
            let taken = asked.min(left);
            match self.seconds_left.compare_exchange_weak(
                left,
                left.saturating_sub(taken),
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return taken,
                Err(held) => left = held,
            }
        }
    }
}

/// `body` with the wait a receive asks for held to what `budget` leaves — `None` for every
/// other call, for a receive that asked for no wait at all, for one the whole wait is still
/// allowed for, and for one asking for longer than a receive may ask
/// ([`LONGEST_RECEIVE_WAIT_SECONDS`]), where the document the caller wrote travels exactly as it
/// wrote it.
///
/// A wait outside the range the service documents is deliberately left alone: it is a value that
/// service refuses before anything waits on it, so holding it would turn a refusal into a call
/// this emulator served and would hide a line a client's own run against the service would fail
/// on.
///
/// `signing_name` and `operation` are how the dispatcher names the called operation, so a
/// dispatcher that reaches every service of this emulator asks this of each call and rewrites
/// only the one that carries such a wait.
#[must_use]
pub fn held_wait(
    signing_name: &str,
    operation: &str,
    body: &str,
    budget: &GuestPollBudget,
) -> Option<String> {
    if signing_name != QUEUE_SIGNING_NAME || operation != RECEIVE_MESSAGE {
        return None;
    }
    let mut document: ::serde_json::Value = ::serde_json::from_str(body).ok()?;
    let members = document.as_object_mut()?;
    let asked = members.get(WAIT_MEMBER).and_then(wait_seconds)?;
    if asked == 0 || asked > LONGEST_RECEIVE_WAIT_SECONDS {
        return None;
    }
    let allowed = budget.drawn(asked);
    if allowed >= asked {
        return None;
    }
    members.insert(WAIT_MEMBER.to_string(), ::serde_json::json!(allowed));
    Some(document.to_string())
}

/// The seconds a value stating such a wait names, SATURATED rather than dropped where it names
/// more than a count of seconds can hold — a wait no receive may ask for is still a wait this
/// module has an answer for, and dropping it would leave the one case that asked for the most
/// unheld. `None` only for a value that states no number of seconds at all, which is a document
/// the called service refuses rather than one this holds.
fn wait_seconds(value: &::serde_json::Value) -> Option<u32> {
    if let Some(seconds) = value.as_u64() {
        return Some(u32::try_from(seconds).unwrap_or(u32::MAX));
    }
    if let Some(seconds) = value.as_str().and_then(|text| text.parse::<u64>().ok()) {
        return Some(u32::try_from(seconds).unwrap_or(u32::MAX));
    }
    let seconds = value.as_f64().filter(|seconds| seconds.is_finite())?;
    Some(if seconds <= 0.0 {
        0
    } else if seconds >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            seconds as u32
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the polls of one run draw from ONE allowance, so a loop's passes together cannot
    /// wait longer than it however many passes it makes — and each pass is answered what the
    /// queue holds rather than being refused.
    #[test]
    fn the_polls_of_one_run_draw_from_one_allowance() {
        let rows: &[(&str, Duration, &[u32], &[u32])] = &[
            // case, allowance, what each pass asked for, what each pass may wait
            ("one pass inside the allowance", Duration::from_secs(2), &[1], &[1]),
            ("one pass past it", Duration::from_secs(2), &[20], &[2]),
            (
                "a loop whose passes together outlast it",
                Duration::from_secs(2),
                &[20, 20, 20],
                &[2, 0, 0],
            ),
            (
                "a loop spending it a pass at a time",
                Duration::from_secs(3),
                &[1, 1, 1, 1],
                &[1, 1, 1, 0],
            ),
            ("no allowance at all", Duration::ZERO, &[20], &[0]),
            ("a pass asking for no wait", Duration::from_secs(2), &[0], &[0]),
        ];
        for (case, allowance, asked, expected) in rows {
            let budget = GuestPollBudget::of(*allowance);
            let drawn: Vec<u32> = asked.iter().map(|pass| budget.drawn(*pass)).collect();
            assert_eq!(
                drawn.as_slice(),
                *expected,
                "case {case:?}: expected the passes to be allowed {expected:?}, got {drawn:?}"
            );
        }
    }

    /// RULE: only the call that carries such a wait is rewritten, and only when the allowance
    /// leaves less than it asked for.
    #[test]
    fn only_a_receive_past_the_allowance_is_held() {
        let rows: &[(&str, &str, &str, &str, Option<&str>)] = &[
            // case, signing name, operation, body, the body the call travels with
            (
                "a receive past the allowance",
                "sqs",
                "ReceiveMessage",
                r#"{"QueueUrl":"https://q/one","WaitTimeSeconds":20}"#,
                Some(r#"{"QueueUrl":"https://q/one","WaitTimeSeconds":2}"#),
            ),
            (
                "a receive inside it",
                "sqs",
                "ReceiveMessage",
                r#"{"QueueUrl":"https://q/one","WaitTimeSeconds":1}"#,
                None,
            ),
            (
                "a receive asking for no wait",
                "sqs",
                "ReceiveMessage",
                r#"{"QueueUrl":"https://q/one"}"#,
                None,
            ),
            (
                "another operation of the same service",
                "sqs",
                "SendMessage",
                r#"{"QueueUrl":"https://q/one","WaitTimeSeconds":20}"#,
                None,
            ),
            (
                "another service entirely",
                "s3",
                "ReceiveMessage",
                r#"{"QueueUrl":"https://q/one","WaitTimeSeconds":20}"#,
                None,
            ),
            (
                "a wait longer than a receive may ask for, which the service refuses",
                "sqs",
                "ReceiveMessage",
                r#"{"QueueUrl":"https://q/one","WaitTimeSeconds":2147483647}"#,
                None,
            ),
            (
                "a wait no count of seconds can hold, which the service refuses too",
                "sqs",
                "ReceiveMessage",
                r#"{"QueueUrl":"https://q/one","WaitTimeSeconds":99999999999999}"#,
                None,
            ),
            (
                "a body that is no document",
                "sqs",
                "ReceiveMessage",
                "not a document",
                None,
            ),
        ];
        for (case, signing_name, operation, body, expected) in rows {
            let budget = GuestPollBudget::of(Duration::from_secs(2));
            let held = held_wait(signing_name, operation, body, &budget);
            let held_members: Option<::serde_json::Value> =
                held.as_deref().map(|text| ::serde_json::from_str(text).expect("a document"));
            let expected_members: Option<::serde_json::Value> = expected
                .map(|text| ::serde_json::from_str(text).expect("a document"));
            assert_eq!(
                held_members, expected_members,
                "case {case:?}: expected {expected:?}, got {held:?}"
            );
        }
    }
}
