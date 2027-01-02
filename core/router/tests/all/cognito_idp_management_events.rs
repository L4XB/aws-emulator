// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of the event-history rule its
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! It drove Amazon Cognito user-pool administration read back through `cloudtrail:LookupEvents`
//! over the assembled router: a served call, one its handler refused and one the authorization
//! gate in front of the operation refused, each joined to its caller's response by the request id
//! that response named. Both halves are read without this target:
//!
//! * WHAT this service records of each of those three outcomes is
//!   `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone and reads the records out of the same shared log
//!   `cloudtrail:LookupEvents` reports; the unsigned sign-in half of the same audit question is
//!   [`crate::cloudtrail_cognito_idp_unsigned_sign_in_audit`], which stays;
//! * THAT a serving service's records are reported by `cloudtrail:LookupEvents` over the
//!   assembled router — an authorization refusal and the request-id join included — is pinned by
//!   the siblings of this family that stay, among them [`crate::iam_management_events`],
//!   [`crate::ssm_management_events`] and [`crate::cloudtrail_s3_management_events`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule its siblings already span is where that reach is bought most cheaply, which
//! is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose.
