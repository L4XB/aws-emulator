// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It watched an execution's status changes reach an EventBridge rule's Amazon SQS target on the
//! started binary. That delivery is stated and spanned by the suites beside it that own it —
//! [`crate::sfn_status_change_scoped_queue_grant_on_a_started_emulator`] on the started binary,
//! [`crate::sfn_status_change_owed_until_the_bus_takes_it`] and
//! [`crate::sfn_status_change_without_a_further_step_functions_call`] for what is owed and when —
//! so what this file held was a second driving of their rule.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
