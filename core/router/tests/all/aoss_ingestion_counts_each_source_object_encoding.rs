// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links.
//!
//! It read what ONE source object of an ingestion holds and what the statistics then count,
//! over the same three services its sibling drives. They are mounted beside OpenSearch
//! Serverless on one engine in that crate's own test target, so the suite now lives at
//! `services/service-com-amazonaws-opensearchserverless-opensearchserverless/tests/all/\
//! ingestion_counts_each_source_object_encoding.rs`, whose test target links those three
//! crates rather than every service crate this crate's one integration-test target links,
//! whose compiled code has to stay inside the link budget.
