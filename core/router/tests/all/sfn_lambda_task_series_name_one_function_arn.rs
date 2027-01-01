// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a third driving of the per-function series rule its sibling and
//! the owning crates already pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: WHICH function a Step Functions `Task` state's work is accounted to — the
//! `AWS/States` per-function families carried under exactly the ARN the `Resource` named, work on
//! another function counted in another series and in neither the other's, a series nothing was
//! accounted in answering with no datapoint, and each read taken twice, once naming the series'
//! unit and once naming none.
//!
//! Who holds those rules now:
//!
//! * the per-function `AWS/States` families, their dimension and their magnitudes are Step
//!   Functions' own
//!   `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/lambda_task_function_metrics.rs`,
//!   which pins them with Step Functions, Lambda and CloudWatch on one engine over a wider table
//!   of outcomes, invocation counts and `Resource` forms — including that the per-function and
//!   per-state-machine dimensions never cross;
//! * that `Unit` only SELECTS among the units an observation was published with, so a read naming
//!   the series' unit and one naming none answer alike, is CloudWatch's own statistics-read suites,
//!   which own that member;
//! * the deployment, role, state machine and execution wait this suite borrowed belonged to
//!   `sfn_lambda_task_metric_attribution`, itself now a husk for the same reason.
//!
//! What is knowingly given up: two functions' series read side by side in one process. Each series
//! is still read against the store CloudWatch's own readers answer from, and the rule that decides
//! which series carries which work is pinned per function above.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A further driving of a rule the owning crate already pins over a wider
//! table is where that reach is bought most cheaply. It asserts nothing, on purpose; the next
//! change able to delete a path should remove this file.
