// SPDX-License-Identifier: CC0-1.0

//! The writing of the two Avro containers an Apache Iceberg snapshot records its data files
//! in, for a service that commits data to such a table.
//!
//! A snapshot of an Iceberg table names a MANIFEST LIST, that list names one or more
//! MANIFESTS, and each manifest names the data files the snapshot reaches — so a reader that
//! resolves a table through its metadata document walks those two containers to find the
//! objects holding the rows. Both are Avro object container files whose entry schemas the
//! Iceberg table specification declares, so a writer that states a member differently writes
//! a table nothing can read.
//!
//! The SCHEMAS below are the workspace's one declaration of those two entry shapes — the Data
//! Catalog's own constants are these, so a service that writes such a container and the
//! readers that resolve a table through one cannot disagree about them — and the writers
//! beside them are the shared way to produce a container: a service hands over what its commit
//! holds ([`DataFileEntry`], [`ManifestFileEntry`]) and gets the bytes back. (The two services
//! that built these containers before this module existed still carry their own writers of the
//! same entries; each is theirs to move onto these in its own change.) Neither container
//! declares a collection, which is what lets a reader bound what one entry of a container
//! written with it holds ([`super::avro_container::bounded_read`]).

/// The Avro schema of a MANIFEST, as the Iceberg table specification's manifest-entry schema
/// declares it: one entry per data file, with the status the commit writing it gave the
/// entry, the snapshot and sequence number the file was added at, and the file itself.
pub const MANIFEST_ENTRY_SCHEMA: &str = r#"{
  "type": "record",
  "name": "manifest_entry",
  "fields": [
    { "name": "status", "type": "int", "field-id": 0 },
    { "name": "snapshot_id", "type": ["null", "long"], "default": null, "field-id": 1 },
    { "name": "sequence_number", "type": ["null", "long"], "default": null, "field-id": 3 },
    { "name": "file_sequence_number", "type": ["null", "long"], "default": null, "field-id": 4 },
    { "name": "data_file", "field-id": 2, "type": {
        "type": "record",
        "name": "r2",
        "fields": [
          { "name": "content", "type": "int", "field-id": 134 },
          { "name": "file_path", "type": "string", "field-id": 100 },
          { "name": "file_format", "type": "string", "field-id": 101 },
          { "name": "partition", "field-id": 102, "type": {
              "type": "record", "name": "r102", "fields": []
          } },
          { "name": "record_count", "type": "long", "field-id": 103 },
          { "name": "file_size_in_bytes", "type": "long", "field-id": 104 }
        ]
    } }
  ]
}"#;

/// The Avro schema of a MANIFEST LIST, as that specification's manifest-file schema declares
/// it: one entry per manifest a snapshot names, with the counts that manifest holds.
pub const MANIFEST_FILE_SCHEMA: &str = r#"{
  "type": "record",
  "name": "manifest_file",
  "fields": [
    { "name": "manifest_path", "type": "string", "field-id": 500 },
    { "name": "manifest_length", "type": "long", "field-id": 501 },
    { "name": "partition_spec_id", "type": "int", "field-id": 502 },
    { "name": "content", "type": "int", "field-id": 517 },
    { "name": "sequence_number", "type": "long", "field-id": 515 },
    { "name": "min_sequence_number", "type": "long", "field-id": 516 },
    { "name": "added_snapshot_id", "type": "long", "field-id": 503 },
    { "name": "added_files_count", "type": "int", "field-id": 504 },
    { "name": "existing_files_count", "type": "int", "field-id": 505 },
    { "name": "deleted_files_count", "type": "int", "field-id": 506 },
    { "name": "added_rows_count", "type": "long", "field-id": 512 },
    { "name": "existing_rows_count", "type": "long", "field-id": 513 },
    { "name": "deleted_rows_count", "type": "long", "field-id": 514 }
  ]
}"#;

/// The `content` of a DATA file, and of a manifest holding data files: Iceberg's own
/// file-content enumeration, in which zero is DATA — as against the delete files the other
/// values name.
pub const CONTENT_DATA: i32 = 0;

/// The `status` of a manifest entry whose file the commit writing it ADDED: Iceberg's own
/// manifest-entry status enumeration.
pub const STATUS_ADDED: i32 = 1;

/// The file format the writers of such a table in this emulator store a table's data files
/// in, as a manifest entry names one: Iceberg's own default (`write.format.default`).
pub const DATA_FILE_FORMAT: &str = "PARQUET";

/// The partition spec an entry written here belongs to: the unpartitioned spec, which is the
/// first spec of a table that partitions nothing.
const UNPARTITIONED_SPEC_ID: i32 = 0;

/// One data file a commit adds, as the manifest entry naming it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataFileEntry {
    /// Where the data object stands, as the location a reader fetches it by.
    pub file_path: String,
    /// How many rows it holds.
    pub record_count: i64,
    /// How many bytes it holds.
    pub file_size_in_bytes: i64,
    /// The snapshot the commit writing it made.
    pub snapshot_id: i64,
    /// The sequence number that commit reached.
    pub sequence_number: i64,
}

/// One manifest a snapshot names, as the manifest-list entry naming it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFileEntry {
    /// Where the manifest object stands.
    pub manifest_path: String,
    /// How many bytes that object holds.
    pub manifest_length: i64,
    /// How many data files it added, and the rows in them.
    pub added_files_count: i32,
    /// See [`Self::added_files_count`].
    pub added_rows_count: i64,
    /// The snapshot the commit that wrote the manifest made.
    pub added_snapshot_id: i64,
    /// The sequence number that commit reached.
    pub sequence_number: i64,
}

/// The MANIFEST container holding `entries`, or `None` when the Avro implementation refused
/// to write it.
#[must_use]
pub fn manifest(entries: &[DataFileEntry]) -> Option<Vec<u8>> {
    use ::apache_avro::types::Value;

    let schema = parsed(MANIFEST_ENTRY_SCHEMA)?;
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for entry in entries {
        let data_file = Value::Record(vec![
            ("content".to_string(), Value::Int(CONTENT_DATA)),
            (
                "file_path".to_string(),
                Value::String(entry.file_path.clone()),
            ),
            (
                "file_format".to_string(),
                Value::String(DATA_FILE_FORMAT.to_string()),
            ),
            ("partition".to_string(), Value::Record(Vec::new())),
            ("record_count".to_string(), Value::Long(entry.record_count)),
            (
                "file_size_in_bytes".to_string(),
                Value::Long(entry.file_size_in_bytes),
            ),
        ]);
        let written = Value::Record(vec![
            ("status".to_string(), Value::Int(STATUS_ADDED)),
            (
                "snapshot_id".to_string(),
                Value::Union(1, Box::new(Value::Long(entry.snapshot_id))),
            ),
            (
                "sequence_number".to_string(),
                Value::Union(1, Box::new(Value::Long(entry.sequence_number))),
            ),
            (
                "file_sequence_number".to_string(),
                Value::Union(1, Box::new(Value::Long(entry.sequence_number))),
            ),
            ("data_file".to_string(), data_file),
        ]);
        writer.append(written).ok()?;
    }
    writer.into_inner().ok()
}

/// The MANIFEST LIST container holding `entries` — every manifest the snapshot reaches, since
/// the list is the whole of the table's state and not the delta of one commit — or `None`
/// when the Avro implementation refused to write it.
#[must_use]
pub fn manifest_list(entries: &[ManifestFileEntry]) -> Option<Vec<u8>> {
    use ::apache_avro::types::Value;

    let schema = parsed(MANIFEST_FILE_SCHEMA)?;
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for entry in entries {
        let written = Value::Record(vec![
            (
                "manifest_path".to_string(),
                Value::String(entry.manifest_path.clone()),
            ),
            (
                "manifest_length".to_string(),
                Value::Long(entry.manifest_length),
            ),
            (
                "partition_spec_id".to_string(),
                Value::Int(UNPARTITIONED_SPEC_ID),
            ),
            ("content".to_string(), Value::Int(CONTENT_DATA)),
            (
                "sequence_number".to_string(),
                Value::Long(entry.sequence_number),
            ),
            (
                "min_sequence_number".to_string(),
                Value::Long(entry.sequence_number),
            ),
            (
                "added_snapshot_id".to_string(),
                Value::Long(entry.added_snapshot_id),
            ),
            (
                "added_files_count".to_string(),
                Value::Int(entry.added_files_count),
            ),
            ("existing_files_count".to_string(), Value::Int(0)),
            ("deleted_files_count".to_string(), Value::Int(0)),
            (
                "added_rows_count".to_string(),
                Value::Long(entry.added_rows_count),
            ),
            ("existing_rows_count".to_string(), Value::Long(0)),
            ("deleted_rows_count".to_string(), Value::Long(0)),
        ]);
        writer.append(written).ok()?;
    }
    writer.into_inner().ok()
}

/// One of the two schemas above, parsed by the Avro implementation itself.
fn parsed(document: &str) -> Option<::apache_avro::Schema> {
    ::apache_avro::Schema::parse_str(document).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of `member` in an Avro record, as the reader hands it back.
    fn member(entry: &::apache_avro::types::Value, name: &str) -> ::apache_avro::types::Value {
        let ::apache_avro::types::Value::Record(fields) = entry else {
            panic!("an entry of either container is a record, got {entry:?}");
        };
        fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| panic!("the entry carries no member {name}: {entry:?}"))
    }

    /// Every entry of the container `body`, read back by the Avro implementation.
    fn entries(body: &[u8], case: &str) -> Vec<::apache_avro::types::Value> {
        ::apache_avro::Reader::new(body)
            .unwrap_or_else(|error| panic!("case {case:?}: the container reads back: {error}"))
            .map(|entry| {
                entry.unwrap_or_else(|error| {
                    panic!("case {case:?}: every entry reads back: {error}")
                })
            })
            .collect()
    }

    /// RULE: a manifest holds one entry per data file the commit added, each naming that
    /// file, its counts and the commit that added it, and the container reads back through
    /// the Avro implementation.
    #[test]
    fn a_manifest_holds_one_entry_per_data_file() {
        // (case, the files the commit added)
        let rows: Vec<(&str, Vec<DataFileEntry>)> = vec![
            ("a commit that added no file", Vec::new()),
            (
                "a commit that added one file",
                vec![DataFileEntry {
                    file_path: "s3://warehouse/data/00000-1.parquet".to_string(),
                    record_count: 3,
                    file_size_in_bytes: 640,
                    snapshot_id: 11,
                    sequence_number: 1,
                }],
            ),
            (
                "a commit that added several files",
                vec![
                    DataFileEntry {
                        file_path: "s3://warehouse/data/00000-2.parquet".to_string(),
                        record_count: 1,
                        file_size_in_bytes: 512,
                        snapshot_id: 12,
                        sequence_number: 2,
                    },
                    DataFileEntry {
                        file_path: "s3://warehouse/data/00001-2.parquet".to_string(),
                        record_count: 500_000,
                        file_size_in_bytes: 9_000_000,
                        snapshot_id: 12,
                        sequence_number: 2,
                    },
                ],
            ),
        ];
        for (case, files) in rows {
            let body = manifest(&files)
                .unwrap_or_else(|| panic!("case {case:?}: the manifest is written"));
            let read = entries(&body, case);
            assert_eq!(
                read.len(),
                files.len(),
                "case {case:?}: expected {expected} entries, got {actual}",
                expected = files.len(),
                actual = read.len()
            );
            for (entry, file) in read.iter().zip(&files) {
                assert_eq!(
                    member(entry, "status"),
                    ::apache_avro::types::Value::Int(STATUS_ADDED),
                    "case {case:?}: expected the added status on {path}",
                    path = file.file_path
                );
                let data_file = member(entry, "data_file");
                assert_eq!(
                    member(&data_file, "file_path"),
                    ::apache_avro::types::Value::String(file.file_path.clone()),
                    "case {case:?}: expected the entry to name {path}",
                    path = file.file_path
                );
                assert_eq!(
                    member(&data_file, "record_count"),
                    ::apache_avro::types::Value::Long(file.record_count),
                    "case {case:?}: expected {records} records on {path}",
                    records = file.record_count,
                    path = file.file_path
                );
                assert_eq!(
                    member(&data_file, "file_format"),
                    ::apache_avro::types::Value::String(DATA_FILE_FORMAT.to_string()),
                    "case {case:?}: expected the format this emulator writes data files in"
                );
            }
        }
    }

    /// RULE: a manifest list holds one entry per manifest the snapshot reaches, carrying that
    /// manifest's own counts, and the container reads back through the Avro implementation.
    #[test]
    fn a_manifest_list_holds_one_entry_per_manifest() {
        // (case, the manifests the snapshot reaches)
        let rows: Vec<(&str, Vec<ManifestFileEntry>)> = vec![
            ("a snapshot reaching no manifest", Vec::new()),
            (
                "a snapshot reaching one manifest",
                vec![ManifestFileEntry {
                    manifest_path: "s3://warehouse/metadata/m0.avro".to_string(),
                    manifest_length: 1_024,
                    added_files_count: 1,
                    added_rows_count: 3,
                    added_snapshot_id: 11,
                    sequence_number: 1,
                }],
            ),
            (
                "a snapshot reaching the manifests of two commits",
                vec![
                    ManifestFileEntry {
                        manifest_path: "s3://warehouse/metadata/m0.avro".to_string(),
                        manifest_length: 1_024,
                        added_files_count: 1,
                        added_rows_count: 3,
                        added_snapshot_id: 11,
                        sequence_number: 1,
                    },
                    ManifestFileEntry {
                        manifest_path: "s3://warehouse/metadata/m1.avro".to_string(),
                        manifest_length: 2_048,
                        added_files_count: 2,
                        added_rows_count: 7,
                        added_snapshot_id: 12,
                        sequence_number: 2,
                    },
                ],
            ),
        ];
        for (case, manifests) in rows {
            let body = manifest_list(&manifests)
                .unwrap_or_else(|| panic!("case {case:?}: the manifest list is written"));
            let read = entries(&body, case);
            assert_eq!(
                read.len(),
                manifests.len(),
                "case {case:?}: expected {expected} entries, got {actual}",
                expected = manifests.len(),
                actual = read.len()
            );
            for (entry, held) in read.iter().zip(&manifests) {
                assert_eq!(
                    member(entry, "manifest_path"),
                    ::apache_avro::types::Value::String(held.manifest_path.clone()),
                    "case {case:?}: expected the entry to name {path}",
                    path = held.manifest_path
                );
                assert_eq!(
                    member(entry, "added_rows_count"),
                    ::apache_avro::types::Value::Long(held.added_rows_count),
                    "case {case:?}: expected {rows} rows on {path}",
                    rows = held.added_rows_count,
                    path = held.manifest_path
                );
                assert_eq!(
                    member(entry, "sequence_number"),
                    ::apache_avro::types::Value::Long(held.sequence_number),
                    "case {case:?}: expected sequence number {sequence} on {path}",
                    sequence = held.sequence_number,
                    path = held.manifest_path
                );
            }
        }
    }
}
