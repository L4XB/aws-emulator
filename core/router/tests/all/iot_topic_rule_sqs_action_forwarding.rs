// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the crate whose own test target mounts
//! every service it needs.
//!
//! What it held — what a message published to the AWS IoT data plane does (the `sqs` action of
//! every enabled topic rule whose filter and statement select it, in the form `useBase64` asks
//! for and under the action's own role, with nothing sent for an action whose role bars the
//! send, whose `queueUrl` is a template or whose queue Amazon SQS refuses) and who may publish
//! it at all (the identity-based decision each call of that plane is taken under, read back as
//! the state a refused call did not change) — now lives, assertion for assertion and row for
//! row, as
//! `services/service-com-amazonaws-iot-awsiotservice/tests/all/topic_rule_sqs_action_forwarding.rs`.
//!
//! It moved because the four services it mounts — the IoT control plane, the IoT data plane,
//! Amazon SQS and IAM — are all in THAT crate's own test closure: its `topic_rule_sqs_action_queue_type`
//! and `data_endpoint_mqtt_transport` suites already mount them on one engine, in the shape
//! `core/router/src/lib.rs` mounts them in, so the claim this file's header made (that only the
//! assembled target can see the hop) was not true of it. There the two shared readers it used are
//! the crate's own (`topic_rule_kinesis_action`'s percent encoder and XML reader) instead of
//! copies.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release can
//! link.
