// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty — the way the other empty suite files beside it are
//! (`opensearch_fresh_domain_readiness_and_upgrade`,
//! `opensearch_access_policy_deny_overrides_an_identity_grant`): `automod` declares it as a
//! module of this target with nothing in it.
//!
//! What it drove — what an ingestion READS out of its Amazon S3 source and indexes into the
//! domain it belongs to: the counts a bulk job and a stream account for, the documents the
//! domain's own data plane then serves under each object's key, the failure index a refused
//! object is recorded in, the source failure code a bucket the object store holds nothing under
//! establishes, and a stream's one-time initial scan followed by the notifications its queue
//! delivers — needs this service beside Amazon S3 and Amazon SQS on ONE shared engine. The
//! owning crate's own test target mounts all three (its `Emulator::with_ingestion_sources`), so
//! the rows moved, row for row and assertion for assertion, to
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! ingestion_from_amazon_s3.rs`, beside `ingestion_streams_and_jobs.rs`, which owns the control
//! plane of the same resources — so nothing this file asserted is unasserted now.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside the
//! size the merge gate may link: a binary that does not link blocks every release. The fixer
//! tool set that wrote this can write a file but not remove one, and the next change able to
//! delete a path should delete it.
