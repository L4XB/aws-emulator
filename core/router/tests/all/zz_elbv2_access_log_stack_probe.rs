// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a stack-declared load balancer's ACCESS LOG delivery a second time, over the estate
//! and the readers [`crate::elbv2_stack_enabled_access_logs_verify_their_destination`] already
//! keeps: that suite states the rule and owns the fixtures this file borrowed, so what was here
//! was another driving of it through the heaviest harness in this target.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
