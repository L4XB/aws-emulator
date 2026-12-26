// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! sibling pins under the very same event source, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove Lambda Core's control-plane calls read back out of event history beside a call of
//! the classic Lambda control plane, which audits under the same `eventSource`: the published
//! `eventName` of each operation, `readOnly` from the operations the model declares
//! `@readonly`, no `errorCode` for a served call, the Region, the caller's account and the
//! dispatched members as `requestParameters`. Both halves are read without this target:
//!
//! * which Lambda Core calls are management events, and with which class, is
//!   `services/service-com-amazonaws-lambdacore-lambdacoreapiservice/tests/all/runtime_calls_are_management_events.rs`,
//!   whose test target links that crate alone;
//! * that records made under `lambda.amazonaws.com` are reported by `cloudtrail:LookupEvents`
//!   over the ASSEMBLED router — each operation's own published `eventName`, each record's own
//!   `eventID`, each `requestParameters` naming only the resource its call addressed, with every
//!   page of the lookup walked and the data events of the same window in none of its pages — is
//!   the sibling [`crate::cloudtrail_lambda_management_events`], which drives that same event
//!   source over three of the API versions Lambda binds.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule its sibling already spans is where that reach is bought most cheaply,
//! which is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose, and is to be removed by any change that can delete a path.
