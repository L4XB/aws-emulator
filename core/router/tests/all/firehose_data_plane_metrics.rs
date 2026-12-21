// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate whose data plane it meters.
//!
//! It read the `AWS/Firehose` series a delivery stream publishes about its own data plane —
//! `IncomingRecords` / `IncomingBytes` for what a put accepted and the `DeliveryToS3.*` series
//! for what the delivery wrote — beside the objects the delivery left in Amazon S3 and the IAM
//! answer that decides whether the destination role may write them. All three of those services
//! are dependencies of the Firehose service crate, because that is how a delivery of it reaches
//! them, so that crate's own test target can mount them on one engine: the suite moved there
//! verbatim, as
//! `services/service-com-amazonaws-firehose-firehose-20150804/tests/all/data_plane_metrics.rs`,
//! with both of its tests, every row and every assertion it had.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
