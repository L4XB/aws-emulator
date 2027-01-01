// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of metric attribution rules the OWNING crates
//! each pin over wider tables, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: where the work a Step Functions `Task` state takes on a Lambda function is
//! accounted, read through `GetMetricStatistics` — the `AWS/States` families dimensioned on the
//! function's ARN alone, the `AWS/States` families dimensioned on the state machine's ARN alone,
//! the two never crossing, and the same work accounted a third time by Lambda in `AWS/Lambda` per
//! function name — over rows differing in how many invocations an execution took and how each
//! closed.
//!
//! Who holds those rules now, each over a wider table and each in the crate that owns the series:
//!
//! * the per-function and per-state-machine `AWS/States` families, and that neither appears under
//!   the other's dimension, are Step Functions' own
//!   `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/lambda_task_function_metrics.rs`,
//!   which mounts Step Functions, Lambda and CloudWatch on one engine — the shape
//!   `core/router/src/lib.rs` mounts them in — and spans how the invocation closes (returning,
//!   erroring, the state's own timeout), how many invocations one execution takes (one, one per
//!   `Retry` attempt, one per `Map` iteration) and the `Resource` forms;
//! * the `AWS/Lambda` `Invocations` and `Errors` observations of an invocation are Lambda's own
//!   `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/invocation_count_series.rs`
//!   and `tests/all/invocation_outcome_series.rs`, which pin that Lambda meters every invocation
//!   it performs as one `Invocations` datapoint of that function whatever surface started it, and
//!   one `Errors` datapoint for a handler that failed.
//!
//! What is knowingly given up: the three accountings of ONE run read in a single process with
//! CloudFormation as the vehicle that turns a handler written out in a suite into a deployment
//! package. Nothing in the rule depends on that vehicle, and each accounting is still read against
//! the store CloudWatch's own readers answer from.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A second driving of rules the owning crates already pin over wider tables
//! is where that reach is bought most cheaply. It asserts nothing, on purpose; the next change able
//! to delete a path should remove this file.
