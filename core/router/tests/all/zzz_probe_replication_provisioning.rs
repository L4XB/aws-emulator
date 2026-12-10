// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It probed the provisioning a replication sequence rests on, in two halves, each of which is
//! now stated where it belongs:
//!
//! * that a just-created IAM role is usable AT ONCE — a session of it minted by `sts:AssumeRole`
//!   signs a request that is served on the FIRST attempt, judged by that role's permissions and
//!   nothing else, on an emulator that VERIFIES request signatures — is
//!   `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/just_created_role_is_usable_at_once.rs`,
//!   a table over whether the role's own document allows the call it then makes, in the crate
//!   that mints the session;
//! * that Amazon S3's replication acts as that role and the copies a rule calls for are made
//!   without a settling wait is [`crate::s3_replication_under_its_configured_role`]'s and
//!   [`crate::s3_replication_prefix_rules_route_each_object_by_its_filter`]'s.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
