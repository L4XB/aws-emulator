// SPDX-License-Identifier: CC0-1.0

//! The cross-ACCOUNT replication suite that lived here now lives in the crate whose rule it
//! pins, as
//! `services/service-com-amazonaws-secretsmanager-secretsmanager/tests/all/secretsmanager_cross_account_replica_replication.rs`.
//!
//! It is carried there unchanged. Both services it drives — Secrets Manager, which holds the
//! link, and KMS, which mints the customer managed key a cross-account replica must name — are
//! mounted on one engine by that crate's own suites already, so nothing about what it asserts
//! depends on living in the router's binary, which links every service crate and every suite
//! beside it.
