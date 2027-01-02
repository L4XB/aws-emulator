// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! It drove AWS Glue DataBrew's control-plane calls read back through
//! `cloudtrail:LookupEvents` over the assembled router: the call's own `eventName`, the serving
//! service's `eventSource`, `readOnly`, the members the request carried as `requestParameters`,
//! what a served mutation answered as `responseElements`, and the fault shape's name beside the
//! sentence a refused call was answered with. Both halves are read without this target:
//!
//! * WHAT this service records of a call it serves or refuses — every member, both outcomes and
//!   the operations that are recorded as nothing — is
//!   `services/service-com-amazonaws-databrew-awsgluedatabrew/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone and reads the records out of the same shared log
//!   `cloudtrail:LookupEvents` reports;
//! * THAT a serving service's records are reported by `cloudtrail:LookupEvents` over the
//!   assembled router, under either lookup attribute a client audits with, is pinned by the
//!   siblings of this family that stay — among them [`crate::iam_management_events`],
//!   [`crate::ec2_management_events`], [`crate::ssm_management_events`] and
//!   [`crate::cloudtrail_s3_management_events`] — which drive it over the query, the
//!   `awsJson1_1` and the `restJson1` protocols alike.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule its siblings already span is where that reach is bought most cheaply, which
//! is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose.
