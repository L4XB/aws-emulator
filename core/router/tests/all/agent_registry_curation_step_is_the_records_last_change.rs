// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — the Agent Registry CONTROL plane's curation step being the record's stored
//! last change, reported afterwards by both of the planes that read the record — needs the
//! Agent Registry control and data planes and nothing else: every registry and record it
//! read was authored through the control plane's own operations, and every assertion was
//! about what those two planes answer. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/tests/all/curation_step_is_the_records_last_change.rs`,
//! where both planes are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now. It is
//! the fourth suite of this family to move for the same reason; its siblings
//! [`crate::agent_registry_approved_revision_outlives_an_edit`],
//! [`crate::agent_registry_page_size_constraint_refusal`] and
//! [`crate::agent_registry_search_filterable_fields`] went before it.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures — a binary that does not link blocks every release: a suite that
//! needs ONE service's planes belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
