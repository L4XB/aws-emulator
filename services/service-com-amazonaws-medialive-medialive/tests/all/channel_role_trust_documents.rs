// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — superseded, in this same crate, by `tests/all/channel_role_trust.rs`.
//!
//! What it held — the trust-document forms a channel's role may carry, the ordering that
//! judges the role before any precondition on the resources the request references, and the
//! create that succeeds once corrected — is exactly what `tests/all/channel_role_trust.rs`
//! beside it now asserts, row for row and over the same pair of services on one engine, so
//! keeping both would be two copies of one rule.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
