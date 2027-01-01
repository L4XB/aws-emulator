// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, through CloudWatch's discovery call, of series
//! rules the OWNING crates each pin over wider tables, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: WHICH `AWS/States` series a Step Functions Lambda `Task` publishes, read both
//! ways a client comes to chart one (`ListMetrics` and then `GetMetricStatistics`) — the
//! per-function family existing under `LambdaFunctionArn` for exactly the invocations a `Task`
//! state's own `Resource` NAMED, the per-execution family existing under `StateMachineArn` for
//! every execution, the invoked function's `AWS/Lambda` `Invocations` series existing for exactly
//! the invocations Lambda admitted, and discovery and reading agreeing about all three.
//!
//! Who holds those rules now, each in the crate that owns the series:
//!
//! * which `AWS/States` series a Lambda `Task` publishes and under which dimension — including
//!   that a `Resource` naming one of this service's integration tokens names no function and so
//!   publishes none of the per-function family — is Step Functions' own
//!   `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/lambda_task_function_metrics.rs`,
//!   over a wider table of outcomes, invocation counts and `Resource` forms, with Step Functions,
//!   Lambda and CloudWatch mounted on one engine;
//! * that a function's `AWS/Lambda` `Invocations` series counts exactly the invocations Lambda
//!   performed, whatever surface started them, is Lambda's own
//!   `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/invocation_count_series.rs`;
//! * that a series nothing was accounted in answers with no datapoint rather than refusing, and
//!   that a listed series is a series a read answers for, are CloudWatch's own discovery and read
//!   suites, which span the catalogue a `ListMetrics` answer is of.
//!
//! What is knowingly given up: the discovery call and the read call made against ONE run in a
//! single process, with CloudFormation as the vehicle that turns a handler written out in a suite
//! into a deployment package. The rule depends on neither.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A second driving of rules the owning crates already pin over wider tables
//! is where that reach is bought most cheaply, and a suite that stands a whole CloudFormation
//! estate up carries one of the largest bodies in this directory. It asserts nothing, on purpose;
//! the next change able to delete a path should remove this file.
