// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — both halves of what it read are pinned by the crates
//! that own them.
//!
//! It delivered a Firehose stream into an Amazon OpenSearch Service domain whose fine-grained
//! access control is enabled, and read that the CLUSTER's own security configuration decides
//! what the destination's delivery role may write: the documents the cluster took are indexed
//! into the index the destination's `IndexRotationPeriod` names, and every document it refused
//! — the mappings' refusal or the security configuration's — is written to the destination's
//! Amazon S3 backup with `AmazonOpenSearchService-failed/` appended to the key prefix
//! (`S3BackupMode`), while `PutRecordBatch` accepts the whole batch either way.
//!
//! The delivery half is read in the Firehose crate's `opensearch_fgac_destination_delivery`,
//! over a role a mapping binds and a role nothing binds, with the mapping added in place making
//! the same stream deliver; the CLUSTER's own verdicts — which security role permits which
//! index pattern, and what a principal bound to a role that does not cover the index is served —
//! are read in the Amazon OpenSearch Service crate's own `fgac_field_level_security_rules`,
//! `fgac_master_role_probe` and `fgac_signed_requests_on_the_published_listener`, each on the
//! address the domain publishes. Both crates' test targets link their own dependency closure
//! rather than every service crate.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
