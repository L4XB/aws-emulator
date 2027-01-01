// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the streams whose
//! roles it resolved.
//!
//! It read that Firehose assumes every `RoleARN` a stream's configuration names — so it
//! resolves each of them against IAM when the stream is WRITTEN rather than when a record is
//! delivered, and refuses `CreateDeliveryStream` and `UpdateDestination` with HTTP 400
//! `InvalidArgumentException`, persisting nothing, unless the role exists in this account and
//! its trust policy lets `firehose.amazonaws.com` assume it — over the rows that span the trust
//! policy's shape, the role's path and account, whether it was ever created, and which member of
//! the configuration carries it.
//!
//! IAM, Amazon S3 and Kinesis Data Streams are all dependencies of the Firehose service crate
//! (that is how a stream's create resolves its role, its destination bucket and its source), so
//! that crate's own test target can mount the four services the rule spans on one engine: the
//! suite moved there, as
//! `services/service-com-amazonaws-firehose-firehose-20150804/tests/all/destination_role_resolution.rs`,
//! with every row and every assertion it had.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. `automod` declares it as an empty
//! module, which runs no test; the next change able to delete a file should delete it.
