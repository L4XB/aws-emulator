// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate pins, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a file
//! it cannot declare.
//!
//! What it held: that a STANDARD execution is driven to the terminal status its definition and
//! the work of its states decide — `SUCCEEDED` once the chain's last state ends, `FAILED` under
//! the error name the failed work reported, `TIMED_OUT` only for the definition's own
//! `TimeoutSeconds`, and the quota on the work one execution may do failing a definition whose
//! loop its data never leaves — however many states the chain carries and however long
//! interpreting them takes.
//!
//! Who holds that rule now: this file's own header already said it — the crate-local
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/definition_decides_the_outcome.rs`
//! pins it for the same definitions, with
//! `tests/all/execution_history_outcomes.rs` for the status each ending reaches and
//! `tests/all/lambda_task_control_flow.rs` for a chain whose state outcomes are computed by a
//! handler really running in Lambda — that crate's own test target mounts Lambda, IAM and
//! CloudWatch Logs beside Step Functions on one engine, so caller code in another service is
//! reachable there too.
//!
//! What is knowingly given up: the same chain driven over the assembled router with its handlers
//! deployed from a CloudFormation stack. The rule turns on the definition and the work, neither
//! of which that vehicle decides.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a rule the owning crate already pins is where
//! that reach is bought most cheaply. It asserts nothing, on purpose; the next change able to
//! delete a path should remove this file.
