// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It deployed the same estate as
//! [`crate::elbv2_stack_rule_priority_move_is_served_as_settled`] — whose header states the rule
//! about a deployed listener's rule priorities being one namespace — to ask what a colliding
//! priority is answered with. That suite owns the rule and the fixtures this file borrowed.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
