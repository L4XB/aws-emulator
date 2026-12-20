// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — both halves of what it read are pinned by the crates
//! that own them.
//!
//! It delivered a Firehose stream into an Amazon OpenSearch Service domain whose fine-grained
//! access control is DELEGATED TO IAM (`AdvancedSecurityOptions` with
//! `InternalUserDatabaseEnabled` false and `MasterUserOptions$MasterUserARN` naming an AWS
//! principal), where the master presents an AWS credential alone, and read both that such a
//! master is served on the published address rather than answered the `401` reserved for a
//! request presenting no credential material, and that what the master installed decides the
//! producer: the documents the cluster took are indexed, and every document it refused is
//! written to the destination's Amazon S3 backup with `AmazonOpenSearchService-failed/`
//! appended to the backup's key prefix (`S3BackupMode`).
//!
//! The AUTHENTICATION half is read in the Amazon OpenSearch Service crate's
//! `fgac_iam_master_role_data_plane_contract`, over the spellings of the master principal, the
//! spellings of the grants in force and the routes the master walks, with a principal no mapping
//! binds refused the plugin's own `security_exception`; the DELIVERY half is read in the
//! Firehose crate's `opensearch_fgac_destination_delivery`, over a role a mapping binds and a
//! role nothing binds, with the mapping added in place making the same stream deliver. Both
//! crates' test targets link their own dependency closure rather than every service crate.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
