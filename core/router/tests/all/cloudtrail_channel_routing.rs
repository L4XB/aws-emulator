// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a routing claim its sibling makes and refusals the OWNING
//! crate pins, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! It drove the CloudTrail Lake CHANNEL operations through the WHOLE router under the dotted
//! target prefix an SDK sends, asserting each reached the CloudTrail handler and answered that
//! operation's own modelled refusal rather than the dispatcher's `NotImplemented`,
//! `AmbiguousService` or `UnknownService`. Its two halves are read without this target:
//!
//! * that an `awsJson1_1` `X-Amz-Target` carrying CloudTrail's dotted prefix is claimed by
//!   exactly one service of the FULLY assembled router, and answers that service's own modelled
//!   status rather than a routing error, is the sibling
//!   [`crate::cloudtrail_sdk_target_routing`], which drives that claim over a create, three
//!   reads of one resource, a trail read and a listing, under both the SDK's prefix and the
//!   model's own;
//! * that `GetChannel` and `UpdateChannel` answer `ChannelNotFoundException` for a well-formed
//!   identifier naming no channel and `ChannelARNInvalidException` for one that can name none —
//!   the rows this suite stated — is pinned over far more identifier forms by the owning
//!   crate's own
//!   `services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/tests/all/channel_lifecycle.rs`,
//!   `channel_updates.rs`, `channel_deletion.rs`, `channel_arn_identifier_alphabet.rs` and
//!   `channel_error_envelope.rs`, whose test target links that crate alone.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A driving whose halves are
//! each read elsewhere is where that reach is bought most cheaply, which is why this directory
//! already keeps husks of exactly that kind. It asserts nothing, on purpose, and is to be
//! removed by any change that can delete a path.
