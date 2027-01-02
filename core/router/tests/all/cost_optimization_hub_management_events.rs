// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving of the CloudTrail management-event
//! rule over one more serving service, kept because `automod` declares one module per `.rs` file
//! beside it and the tool set that emptied this one can write a file but not remove it.
//!
//! What it held: Cost Optimization Hub control-plane calls read back through
//! `cloudtrail:LookupEvents` — each recorded under its own `eventName` with that service's
//! `eventSource`, the `Management` category, `readOnly` from the operation's own semantics, the
//! parameters the request carried, and a refused call carrying the fault shape's name as
//! `errorCode`.
//!
//! Who holds that rule now: the siblings of this family that stay, each driving it over a serving
//! service of its own — [`crate::iam_management_events`], [`crate::ec2_management_events`],
//! [`crate::kms_management_events`], [`crate::sts_management_events`],
//! [`crate::ssm_management_events`] (which adds the `@sensitive` redaction and the refusal taken
//! at the request boundary), [`crate::cloudtrail_s3_management_events`] and
//! [`crate::sfn_management_events`] (which adds the assumed-role session identity) — and the
//! per-record shape of each serving service's own recording, which lives in that service's crate.
//! What this file added was the same rule driven again over one more service.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving of a rule siblings already pin is the coverage that costs
//! that binary the most and buys the least. The next change able to delete a path should delete
//! this one.
