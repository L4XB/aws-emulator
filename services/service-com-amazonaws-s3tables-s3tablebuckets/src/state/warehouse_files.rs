// SPDX-License-Identifier: CC0-1.0

//! Where a table's own FILES stand, and what they are stored as: the keys its
//! data objects and its Iceberg manifests take under the table's warehouse
//! location, and the bound on what the commits of this service may leave there.
//!
//! A reader that followed `GetTableMetadataLocation$metadataLocation` walks from
//! the metadata document to the snapshot's manifest list, from there to the
//! manifests, and from there to the data objects holding the rows. Every one of
//! those objects has to really BE there for such a walk to end in the rows, so a
//! commit of this service stores each of them in the table's warehouse storage —
//! the same storage a client's own writes go to
//! ([`super::warehouse_objects`]) — under the keys named here, and a read of the
//! object store answers for them out of that one record.
//!
//! The metadata DOCUMENT itself is not stored: it is rendered from the table's
//! own metadata record ([`IcebergTableMetadata::document`]) at the location the
//! table currently points at, so a document a reader fetches and a document the
//! Iceberg catalog answers with can never differ.

use super::*;

/// The media type a data object of a table is stored under: the Apache Parquet
/// format, which is what every writer of such a table in this emulator stores a
/// table's rows in (`::service_common::iceberg_manifest::DATA_FILE_FORMAT`).
pub const DATA_FILE_CONTENT_TYPE: &str = "application/vnd.apache.parquet";

/// The media type a manifest and a manifest list are stored under: the Apache
/// Avro object container format, which is what the Iceberg table specification
/// writes both in.
pub const MANIFEST_CONTENT_TYPE: &str = "avro/binary";

/// What the objects a COMMIT of this service writes may hold between them, as
/// the budget the warehouse store measures a write against
/// ([`WarehouseBudget`]).
///
/// CHOSEN, not an AWS-published figure, and this service's OWN figures for the
/// objects IT writes — a client's writes through the object API are bounded by
/// that API's figures instead, each store measuring its own tally. A table's
/// storage grows by one data object per streamed write and two manifests per
/// commit, and a caller decides how many writes it makes, so this is what keeps
/// the store BOUNDED; the byte figure is sized well above the largest payload one
/// write carries ([`MAX_PUT_ROWS_PAYLOAD_BYTES`]).
pub const COMMITTED_WAREHOUSE_BUDGET: WarehouseBudget = WarehouseBudget {
    objects: 10_000,
    bytes: 512 * 1024 * 1024,
};

/// How this service states a write whose rows the table's storage has no room
/// for ([`COMMITTED_WAREHOUSE_BUDGET`]): the `ServiceUnavailableException` (HTTP
/// 503) the write models, which is the class of a failure that a later request
/// can succeed at — the storage frees nothing of itself, but the sentence says
/// what the caller may do. FIXED text: it names the class and takes nothing from
/// the request.
pub const TABLE_STORAGE_FULL_MESSAGE: &str =
    "The table cannot take more rows right now. Retry your request.";

/// The key a table's data object stands at: under the `data/` directory of its
/// warehouse, which is where the Iceberg writers of a table put one.
#[must_use]
pub fn data_file_key(data_file_id: &str) -> String {
    format!("data/00000-{data_file_id}.parquet")
}

/// The key the MANIFEST of one commit stands at: under the table's own
/// `metadata/` prefix, named for the commit that wrote it, as the Iceberg
/// writers name one.
#[must_use]
pub fn manifest_key(manifest_id: &str) -> String {
    format!("metadata/{manifest_id}-m0.avro")
}

/// The key the MANIFEST LIST of one snapshot stands at: beside the manifests,
/// named for the snapshot it belongs to. The LOCATION of that object is named
/// where the first commit of a table's data was written
/// ([`super::migration_commit::manifest_list_location`]), which both commits of
/// a table share.
#[must_use]
pub fn manifest_list_key(snapshot_id: i64, manifest_id: &str) -> String {
    format!("metadata/snap-{snapshot_id}-1-{manifest_id}.avro")
}

/// The location an object standing at `key` under `warehouse_location` is
/// reached by: the S3 URI a manifest entry names it with, and the address a
/// reader fetches it at.
#[must_use]
pub fn warehouse_object_location(warehouse_location: &str, key: &str) -> String {
    format!("{warehouse_location}/{key}")
}
