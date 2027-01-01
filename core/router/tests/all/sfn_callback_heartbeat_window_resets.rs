// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the ASSEMBLED emulator, of a rule the
//! OWNING crate pins over a wider table, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a `.waitForTaskToken` task whose Lambda worker reports progress inside the
//! window its state declared, beside the identical wiring whose worker reports none — so
//! `HeartbeatSeconds` bounds the IDLE span between two reports and not the span the work takes,
//! the reporting row reaching `SUCCEEDED` however long its run took and the silent one failing
//! `States.Timeout` one window after the hand-over.
//!
//! Who holds that rule now: this file's own header already said it —
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/callback_heartbeat_window.rs`
//! is what SPANS the class (the number of heartbeats, the window's length, the work after the
//! last of them and the whole-duration bound beside it), with
//! `tests/all/callback_heartbeat_window_after_work.rs`,
//! `tests/all/callback_heartbeat_window_holder.rs`,
//! `tests/all/callback_heartbeat_window_per_token.rs` and
//! `tests/all/callback_heartbeat_timeout_event_family.rs` beside it for the holder, the
//! per-token window and the history the timeout writes.
//!
//! What is knowingly given up: that pair run end to end over the assembled router with the
//! worker deployed from a CloudFormation stack. The rule turns on the idle span, which the
//! suites above measure against the same interpreter.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a rule the owning crate already pins over a
//! wider table is where that reach is bought most cheaply, and a suite that deploys a worker
//! through CloudFormation and runs it carries one of the largest bodies in this directory. It
//! asserts nothing, on purpose; the next change able to delete a path should remove this file.
