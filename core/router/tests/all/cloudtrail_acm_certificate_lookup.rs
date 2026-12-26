// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! It drove AWS Certificate Manager's control-plane calls read back through
//! `cloudtrail:LookupEvents`: retrievable by the `EventName` the operation is published under
//! and by the `ResourceName` of the certificate the call acted on, carrying that service's
//! `eventSource`, the certificate ARN, `readOnly` from the operation's semantics, a refused
//! call's code and sentence, and the export passphrase in no record at all. Both halves are
//! read without this target:
//!
//! * what each ACM record CARRIES — the half this suite's own header named — is
//!   `services/service-com-amazonaws-acm-certificatemanager/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone;
//! * that such records are reported by `cloudtrail:LookupEvents` over the ASSEMBLED router, by
//!   `EventName` and by `ResourceName`, with withheld material absent from the document
//!   entirely and every page of the lookup walked, is
//!   [`crate::cloudtrail_iam_credential_write_audit`] and
//!   [`crate::cloudtrail_lambda_management_events`]; what a `ResourceName` lookup selects is the
//!   CloudTrail crate's own `tests/all/recorded_resources_a_call_references.rs`.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule other suites already span is where that reach is bought most cheaply,
//! which is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose, and is to be removed by any change that can delete a path.
