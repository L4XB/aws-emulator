// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, for the reason its sibling
//! `cloudtrail_sts_chained_assume_role_audit.rs` states: this binary links every service
//! crate and every suite of this directory, and it had reached the x86-64 link limit.
//!
//! What this suite held — the same audit record, asked of the started binary with request
//! authentication on — is pinned over the shared management-event log in
//! `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/chained_assume_audit_record.rs`,
//! which drives a chained assume made WITH the credential the previous hop vended.
