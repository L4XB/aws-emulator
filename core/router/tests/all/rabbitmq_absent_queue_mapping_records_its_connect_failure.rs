// SPDX-License-Identifier: CC0-1.0

//! Moved: this suite needed CloudFormation, Amazon MQ, AWS Lambda, Secrets Manager, IAM and
//! CloudWatch Logs — every one of them already mounted beside CloudFormation by the crate that
//! owns the resource providers under test — so it lives at
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rabbitmq_absent_queue_mapping_records_its_connect_failure.rs`,
//! where the suite's own router mounts them exactly as that crate's other suites mount the
//! services owning their declared types (`cloudformation_provisions_mq_brokers`,
//! `mq_broker_published_attributes`). Every assertion it made is made there, in the same order
//! and over the same template.
//!
//! Nothing is left here: a target of this crate links EVERY service crate and every suite beside
//! it, and its compiled code has to stay inside the link budget, so a suite the owning crate can
//! serve belongs in that crate rather than in this one.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test; the next change
//! to touch this directory should delete it.
