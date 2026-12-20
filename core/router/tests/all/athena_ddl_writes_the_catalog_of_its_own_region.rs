// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove WHICH Data Catalog a DDL statement submitted to Athena writes — the catalog of the
//! Region the submission was served in, read back, listed and dropped through Glue's own
//! endpoint in that Region. The Glue crate is a dependency of the Athena crate (Athena's
//! `AwsDataCatalog` IS that catalog), so both services mount on one engine inside that crate's
//! own test target, where the suite now is, as
//! `services/service-com-amazonaws-athena-amazonathena/tests/all/\
//! ddl_writes_the_catalog_of_its_own_region.rs` — same rule, same rows, same reads.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite one service
//! crate can state end to end belongs in that crate.
