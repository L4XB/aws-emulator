// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the crate whose own test target mounts
//! every service it needs.
//!
//! What it held — what a topic rule does when the role its action names does not allow the call
//! that action makes: nothing reaches the action's target, and the rule's `errorAction` is handed
//! the rule-failure report naming the action's shape, the target as the action configured it and
//! the access-denied sentence about the role's SESSION, over the table of action kinds, grants and
//! role paths that rule generalises over — now lives, assertion for assertion and row for row, as
//! `services/service-com-amazonaws-iot-awsiotservice/tests/all/topic_rule_denied_action_is_reported.rs`.
//!
//! It moved because the five services it mounts — the IoT control plane, the IoT data plane,
//! Amazon DynamoDB, Amazon S3 and IAM — are all in THAT crate's own test closure: its
//! `topic_rule_dynamodb_actions` and `bulk_thing_registration` suites already mount them on one
//! engine, in the shape `core/router/src/lib.rs` mounts them in, so the claim this file's header
//! made (that only the assembled target can see both sides) was not true of it. There the two
//! shared readers it used are the crate's own (`topic_rule_kinesis_action`'s percent encoder and
//! XML reader) instead of copies.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release can
//! link.
