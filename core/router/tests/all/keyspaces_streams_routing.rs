// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: its rows were MERGED into the suite beside it.
//!
//! What it held — a signed request for each of the two services that share the `cassandra`
//! signing name reaching exactly one of them on the ASSEMBLED router, answering neither
//! `AmbiguousService` nor `UnknownService` — is now driven, row for row, by the table in
//! [`crate::keyspaces_signing_name_routing`], which pins the same claim on the same
//! `build_router` assembly: the control plane's create, a read of a table nothing holds, a
//! read of what that create stored, and the streams consumer surface, each answered by the
//! OWNING service with its own status and a body fragment no other service's model could
//! produce. The two-service half of the split is pinned in
//! `services/service-com-amazonaws-keyspacesstreams-keyspacesstreams/tests/all/signing_name_routing.rs`.
//! So nothing this file asserted is unasserted now.
//!
//! It is merged away rather than kept because this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures: two suites assembling the whole router for one claim are where that reach is
//! bought most cheaply.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
