// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving that put TWO rules together, each of which a named
//! sibling already carries, retired so this crate's one integration-test target stays inside the
//! link budget the x86-64 release is measured against: the merge gate refuses every fix while
//! that budget is exceeded, and a suite's compiled code is what exceeds it.
//!
//! What it held: one EventBridge rule carrying a Lambda target and a Step Functions target, whose
//! function leg did its work with the AWS SDK its managed Python runtime supplies, leaving its
//! evidence as objects in Amazon S3.
//!
//! Where each half is read now, in this crate and in the owning crates:
//! `events_rule_lambda_target_writes_the_detail_into_dynamodb` pins the single-target rule ->
//! function -> store chain, `events_fan_out_to_each_matched_target` the MULTIPLICITY of a
//! publication's targets, `sfn_lambda_task_handler_writes_objects` what a handler invoked by a
//! `Task` state can write, and the Lambda crate's own `handler_sdk_service_inventory` which
//! service tokens the bundled SDK answers to. What this file added was the two together — a
//! heterogeneous fan-out whose function leg's evidence is work the in-function SDK performed in
//! two other services — a COMBINATION of axes those suites each pin on their own.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
