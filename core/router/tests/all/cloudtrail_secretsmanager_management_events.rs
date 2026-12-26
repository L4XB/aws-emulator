// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! It drove a Secrets Manager call read back out of event history: the call's own `eventName`,
//! that service's `eventSource`, `eventCategory` `Management`, `readOnly` from the operation's
//! semantics, the dispatched members as `requestParameters`, a refused call's `errorCode` and
//! sentence, and no secret material in any record. Both halves are read without this target:
//!
//! * which Secrets Manager operations are recorded, as which kind, and which members their
//!   records never carry, is
//!   `services/service-com-amazonaws-secretsmanager-secretsmanager/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone;
//! * that such records are reported by `cloudtrail:LookupEvents` over the ASSEMBLED router,
//!   with the member set a record carries at each document, with credential material left out
//!   of the document entirely rather than placeheld, in the Region the serving service files
//!   its events in, and with every page of the lookup walked, is
//!   [`crate::cloudtrail_iam_credential_write_audit`], beside
//!   [`crate::cloudtrail_lambda_management_events`],
//!   [`crate::cloudtrail_s3_management_events`] and
//!   [`crate::cloudtrail_cognito_idp_unsigned_sign_in_audit`] for the other serving services and
//!   wire protocols.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule other suites already span is where that reach is bought most cheaply,
//! which is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose, and is to be removed by any change that can delete a path.
