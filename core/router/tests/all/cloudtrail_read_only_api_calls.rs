// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ENABLED half of a rule its sibling spans whole, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! It drove what an `ENABLED` rule of CloudTrail's `AWS API Call via CloudTrail` channel is
//! matched against: the writes of the account's management calls reaching it and the reads
//! never doing, over a GLOBAL service with an XML protocol (CloudFront) and a REGIONAL one
//! with a JSON protocol (Amazon SQS), with the forms of the read spanned and the writes as the
//! control.
//!
//! That is the first row of [`crate::cloudtrail_management_event_rule_state`], which spans the
//! SAME rule over all three rule states — `ENABLED` with `expects_reads` false and
//! `expects_writes` true, the widest state with both true, `DISABLED` with neither, and a near
//! miss that proves the widest state bypasses no pattern — through the same five services over
//! one engine, driving the same CloudFront and Amazon SQS calls in the same forms.
//!
//! Its other leg — that each of those calls, read and write alike, is in event history under its
//! own name with its own `readOnly` stamp — is read in the CloudTrail crate's own
//! `services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/tests/all/management_event_lookup.rs`
//! and `event_history_of_every_served_call.rs`, whose test target links that crate alone, and
//! over the assembled router by [`crate::cloudtrail_iam_credential_write_audit`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A driving of a rule
//! another suite already spans whole is where that reach is bought most cheaply, which is why
//! this directory already keeps husks of exactly that kind. It asserts nothing, on purpose, and
//! is to be removed by any change that can delete a path.
