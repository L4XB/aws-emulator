// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of `Map` rules the OWNING crate pins over wider
//! tables, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: a `Map` state whose item work is a Lambda invocation, over BOTH members the
//! Amazon States Language lets a `Map` name its processor by — the current `ItemProcessor` and
//! the earlier `Iterator`, which names the same work — settling `SUCCEEDED` with one result per
//! item, each the result of that item's own processor run, in the items' own order, and with
//! `DescribeExecution` reporting neither `error` nor `cause`.
//!
//! Who holds those rules now, each in the crate that owns them:
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/definition_alternative_field_groups.rs`
//! (that the two members name the same work, over the field groups a definition may write),
//! `tests/all/execution_interpreter.rs` (a `Map`'s output being one result per item in the
//! items' own order, `Map` nested in `Map` included), `tests/all/map_runs.rs` and
//! `tests/all/inline_map_activity_workers.rs` (one processor run per element, the work really
//! performed per item) — that crate's own test target mounts Lambda beside Step Functions on one
//! engine, so item work performed by a function is reachable there too. That
//! `MaxConcurrency` really bounds how many items have work in flight at one instant stays beside
//! this file in [`crate::sfn_map_items_run_their_work_together`].
//!
//! What is knowingly given up: both processor members driven over the assembled router with the
//! item handler deployed from a CloudFormation stack. Neither the member spelling nor the
//! per-item result depends on that vehicle.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A driving of rules the owning crate already pins over wider tables
//! is where that reach is bought most cheaply. It asserts nothing, on purpose; the next change
//! able to delete a path should remove this file.
