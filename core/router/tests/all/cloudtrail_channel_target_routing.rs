// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a SINGLE-SERVICE suite whose two halves are already pinned,
//! one by the owning crate and one by its router sibling.
//!
//! It created a CloudTrail Lake channel through the fully assembled router and read it back
//! through the same router. Only ONE service served either call, so what it drove is read
//! without this target:
//!
//! * that `CreateChannel` mints a channel its `GetChannel` reports — the create/read round
//!   trip out of the one registry — is
//!   `services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/tests/all/channel_lifecycle.rs`,
//!   whose test target links that crate alone;
//! * that an `awsJson1_1` `X-Amz-Target` naming a CloudTrail channel operation is claimed by
//!   exactly one service of the FULLY assembled router, and answers that service's own
//!   modelled refusal rather than a routing error, is the sibling
//!   [`crate::cloudtrail_channel_routing`], which still runs here because the claim it makes
//!   is about every service mounted beside CloudTrail.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A suite that
//! needs one service is where that reach is bought most cheaply. It asserts nothing, on
//! purpose, and is kept only because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
