// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! It drove CloudFormation control-plane calls read back through `cloudtrail:LookupEvents` over
//! the assembled router: the call's own `eventName`, the serving service's `eventSource`, the
//! parameters the request sent, what a mutating call answered as `responseElements`, the FAULT
//! SHAPE's name as `errorCode` where a query protocol answered the caller the shape's query
//! error code instead, and the request id each response named. Both halves are read without this
//! target, as this suite's own header already said of the first:
//!
//! * WHAT this service records of a call it serves or refuses, over every kind of call its front
//!   door serves, is
//!   `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone and reads the records out of the same shared log
//!   `cloudtrail:LookupEvents` reports;
//! * THAT a serving service's records are reported by `cloudtrail:LookupEvents` over the
//!   assembled router — the request-id join and a query-protocol service's fault-shape naming
//!   included — is pinned by the siblings of this family that stay, among them
//!   [`crate::iam_management_events`], [`crate::ec2_management_events`],
//!   [`crate::sts_management_events`] and [`crate::ssm_management_events`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule its siblings already span is where that reach is bought most cheaply, which
//! is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose.
