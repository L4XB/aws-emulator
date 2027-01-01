// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! The rule this suite held — that a record of an `sts:AssumeRole` names the role the session
//! was assumed of, and that a chained mint reports the transitive tags it came in with — is
//! pinned where it costs this crate's one test binary nothing:
//! `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/chained_assume_audit_record.rs`,
//! over the SHARED management-event log the recording service writes and CloudTrail reads.
//! CloudTrail's own filtering of that log by `ResourceName` and `ResourceType` is pinned by
//! its crate's `tests/all/recorded_resources_a_call_references.rs` and
//! `tests/all/trail_resource_identifier_forms.rs`, so nothing here needs two services.
//!
//! The file stays because this binary links every service crate and every suite of this
//! directory, and it had reached the x86-64 link limit: a suite of the records of one service
//! belongs in that service's own crate.
