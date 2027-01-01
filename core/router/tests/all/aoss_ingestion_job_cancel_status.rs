// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links.
//!
//! It asked what an ingestion job's STATUS admits of a `CancelIngestionJob`, over a source the
//! Amazon S3 this emulator serves answers for. Amazon S3 is mounted beside OpenSearch
//! Serverless on one engine in that crate's own test target, so the suite now lives at
//! `services/service-com-amazonaws-opensearchserverless-opensearchserverless/tests/all/\
//! ingestion_job_cancel_status.rs`, whose test target links those two crates rather than every
//! service crate this crate's one integration-test target links, whose compiled code has to
//! stay inside the link budget.
