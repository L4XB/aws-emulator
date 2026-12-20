// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — every rule it read is pinned by the Firehose crate's
//! own source-retrieval family, which mounts the same five services on one engine.
//!
//! It created a `KinesisStreamAsSource` stream, narrowed the permissions in force on the role
//! its `KinesisStreamSourceConfiguration` names, and read what the retrieval then took and what
//! it reported: a read the role may not make retrieves nothing and is reported as one event
//! carrying `errorCode` `Kinesis.AccessDenied` in the log group and stream the destination's
//! `CloudWatchLoggingOptions` name, a grant stated in place restores the retrieval, and a
//! permitted sibling of the refused stream still delivers.
//!
//! Those rules are now read over the same five services —  Kinesis Data Streams, IAM, Firehose,
//! Amazon S3 and CloudWatch Logs, on ONE engine exactly as `core/router/src/lib.rs` mounts them
//! — in the crate that owns them, whose test target links that crate's own dependency closure
//! instead of every service crate:
//!
//! * `kinesis_source_read_refusal` (which call the role withholds, how the permissions withhold
//!   it, and the grant added in place that makes the next attempt deliver);
//! * `source_role_decides_the_retrieval` (that the SOURCE configuration's role and no other
//!   role the stream names decides the read);
//! * `source_refusal_report_channel` (the channel and the wording the refusal is reported
//!   through);
//! * `kinesis_source_role_authorization` (the grant FORMS a role carries, and the
//!   under-permissioned stream beside its permitted sibling over one source).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
