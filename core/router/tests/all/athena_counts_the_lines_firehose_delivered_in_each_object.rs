// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, so it now lives in that crate.
//!
//! What it held — attributing the rows of a Data Catalog table back to the DELIVERED OBJECT
//! they were read out of: a Firehose delivery stream lands its buffer under a key prefix, a
//! Glue table is registered at that prefix, and `SELECT "$path", count(*) … GROUP BY 1`
//! answers one row per object present under the location, carrying that object's
//! `s3://<bucket>/<key>` URI and the number of records it holds, whichever buffering hint
//! flushed it and however deep the prefix — needs Athena, Glue, Firehose, Amazon S3 and IAM.
//! Three of those are already in the Athena crate's own dependency closure (it depends on the
//! Glue, Amazon S3 and IAM crates, because its `AwsDataCatalog` IS the Glue Data Catalog and a
//! table's data IS the objects at its location), and Firehose is now a dev-dependency beside
//! them, so all five mount on one router over one shared engine inside that crate's own test
//! target exactly as `core/router/src/lib.rs` mounts them.
//!
//! It moved, assertion for assertion and row for row, into
//! `services/service-com-amazonaws-athena-amazonathena/tests/all/delivered_object_row_attribution.rs`,
//! where it sits beside that crate's other suites over the same catalog — so nothing it
//! asserted is unasserted now. The helpers it took from two sibling router suites (the signed
//! send, the `awsJson1_1` call, the IAM role with its trust and identity policies, and the two
//! object-store reads) moved with it; those siblings keep their own copies and are untouched.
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
