// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, so it now lives in that crate.
//!
//! What it held — reading back through Athena what a Firehose delivery stream wrote: the Data
//! Catalog table registered over the stream's destination prefix resolved, every object the
//! delivery left under that prefix (its nested, date-partitioned keys included) scanned, each
//! JSON member held as the column's DECLARED type with a non-convertible scalar NULL for that
//! column alone, and a relation the catalog does not hold failing the execution with Athena's
//! own not-found category, type and sentence — needs Athena, Glue, Firehose, Amazon S3 and IAM.
//! Three of those are already in the Athena crate's own dependency closure (it depends on the
//! Glue, Amazon S3 and IAM crates, because its `AwsDataCatalog` IS the Glue Data Catalog and a
//! table's data IS the objects at its location), and Firehose is now a dev-dependency beside
//! them, so all five mount on one router over one shared engine inside that crate's own test
//! target exactly as `core/router/src/lib.rs` mounts them.
//!
//! It moved, assertion for assertion and row for row, into
//! `services/service-com-amazonaws-athena-amazonathena/tests/all/delivered_scalar_declared_types.rs`,
//! where it shares the router, the signed send and the IAM delivery role with the sibling suite
//! over the same four services
//! (`.../tests/all/delivered_object_row_attribution.rs`) rather than keeping a second copy of
//! them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures:
//! a binary that does not link blocks every release, so a suite the services of one crate's
//! own closure can state end to end belongs in that crate.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
