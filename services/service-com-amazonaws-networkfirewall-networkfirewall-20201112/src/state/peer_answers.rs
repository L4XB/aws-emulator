// SPDX-License-Identifier: CC0-1.0

//! The bound every ask this service makes of ANOTHER service is awaited under.
//!
//! A firewall operation answers from this service's own records; what it asks a peer service
//! ([`super::firewall_endpoints`], [`super::log_destinations`]) is one input to that answer,
//! and both of those modules already state what an ask the peer does not ANSWER means: nothing
//! is resolved, nothing is refused and the operation answers anyway. This module adds the
//! other half of that discipline — an ask that does not COME BACK is an ask that was not
//! answered either, so a handler's response can never wait on a peer indefinitely.
//!
//! Without it an operation has no answer to give at all while the ask is outstanding: the
//! record it already wrote is durable, the response it would serialize is decided, and the
//! caller still sees nothing — which is worse than the refusal or the success it was owed,
//! because a client cannot tell a slow answer from one that is never coming and every later
//! call on that resource queues behind it.

use std::future::Future;
use std::time::Duration;

/// How long an ask of another service of this emulator is awaited before it counts as
/// unanswered.
///
/// Every such ask is served IN PROCESS, over the callback seam
/// ([`smithy_server_runtime::OperationContext::callback`]): no socket is opened, no name is
/// resolved and no packet leaves the host, so an ask that is going to be answered is answered
/// in well under a millisecond. This bound is orders of magnitude above that — it is a
/// backstop for an ask that is not coming back, not a budget a healthy ask can run out of —
/// and far below the patience of a client waiting on the operation that made it.
const PEER_ANSWER_BOUND: Duration = Duration::from_secs(5);

/// Await `ask` under [`PEER_ANSWER_BOUND`], answering `None` when the bound passes first.
///
/// `what` is this service's own description of the ask, for the trace a passed bound leaves;
/// it never carries a caller value. Every caller reads `None` as the answer it already reads
/// a failed ask as, so a passed bound resolves nothing and refuses nothing.
pub async fn answered<T>(what: &str, ask: impl Future<Output = T>) -> Option<T> {
    match ::tokio::time::timeout(PEER_ANSWER_BOUND, ask).await {
        Ok(answer) => Some(answer),
        Err(_) => {
            ::tracing::warn!(
                what = %what,
                bound_seconds = PEER_ANSWER_BOUND.as_secs(),
                "another service of this emulator did not answer within the bound, so the ask \
                 counts as unanswered"
            );
            None
        }
    }
}
