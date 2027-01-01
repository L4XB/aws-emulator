// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the deliveries it
//! committed.
//!
//! It read what a Firehose stream FED BY A KINESIS DATA STREAM commits into an Apache Iceberg
//! destination table of the Data Catalog — a data object under the table's own location, the
//! manifest and manifest list of the snapshot, a metadata file whose current snapshot accounts
//! for every published record, and the catalog row's `metadata_location` moved onto it — and
//! that a destination table the catalog holds no Iceberg metadata for is committed NOTHING and
//! never retro-fitted a metadata location, over the rows that span how the marker got onto the
//! row, the label that is only a label, and how the producer published.
//!
//! Kinesis Data Streams, IAM, Glue and Amazon S3 are all dependencies of the Firehose service
//! crate — that is how a source-fed Iceberg delivery of it reaches them — so that crate's own
//! test target can mount the five services the flow spans on one engine, exactly as
//! `core/router/src/lib.rs` mounts them: the suite moved there, as
//! `services/service-com-amazonaws-firehose-firehose-20150804/tests/all/source_fed_iceberg_commits.rs`,
//! with every row and every assertion it had.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release. `automod` declares it as an empty
//! module, which runs no test; the next change able to delete a file should delete it.
