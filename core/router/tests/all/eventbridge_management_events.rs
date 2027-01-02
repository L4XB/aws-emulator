// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving family's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! It drove the two EventBridge endpoints' control-plane calls read back through
//! `cloudtrail:LookupEvents` over the assembled router: each API's own `eventSource`
//! (`events.amazonaws.com` for the classic bus API, `eventsv2.amazonaws.com` for the v2 one), the
//! `requestParameters` each call was dispatched with, and the classification each hands CloudTrail
//! for a refusal it answered. Both halves are read without this target:
//!
//! * WHAT each of those services records of a call it serves or refuses — its own event source and
//!   its own refusal classification among them — is that service's own crate suite,
//!   `services/service-com-amazonaws-eventbridge-awsevents/tests/all/management_event_recording.rs`
//!   and
//!   `services/service-com-amazonaws-eventbridgev2-awseventsv2/tests/all/management_event_recording.rs`,
//!   each linking its crate alone and reading the records out of the same shared log
//!   `cloudtrail:LookupEvents` reports, so the two sources and the two classifications are still
//!   stated where they are produced;
//! * THAT a serving service's records are reported by `cloudtrail:LookupEvents` over the
//!   assembled router is pinned by the siblings of this family that stay, among them
//!   [`crate::iam_management_events`], [`crate::ec2_management_events`],
//!   [`crate::ssm_management_events`] and [`crate::cloudtrail_s3_management_events`]; that the
//!   two endpoints sharing one SigV4 signing name are each claimed by exactly one service is
//!   [`crate::events_signing_name_routing`], which stays.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule its siblings already span is where that reach is bought most cheaply, which
//! is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose.
