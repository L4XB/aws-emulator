// SPDX-License-Identifier: CC0-1.0

//! The DATA a migration commits into its destination table.
//!
//! A migration does not only report states: "the migration creates the table
//! during planning and commits data to it as it runs", and a sync "migrates the
//! changes in the source table since the previous start or sync, such as added
//! and deleted source objects, into the destination table". So a migration that
//! ends in success has put the records of the source objects its plan covered
//! into the table it created, and from that instant the table is described by an
//! Iceberg metadata document: `GetTableMetadataLocation` reports where that
//! document stands, and the document's current snapshot summarises the records
//! the table holds.
//!
//! Three facts about such a commit are this module's own:
//!
//! * WHAT is committed is what the SOURCE holds. The records are counted where
//!   the source objects stand, by reading them in the format the Data Catalog
//!   records for the table ([`super::migration_source`]), and the migration's
//!   record carries that count — so the snapshot summarises data that really
//!   exists at the source rather than a figure made up here. A migration whose
//!   source could not be read at all has nothing to commit and commits nothing.
//! * The destination table's SCHEMA is the source table's own, written in the
//!   Iceberg vocabulary ([`migrated_schema`]): a migration infers the
//!   destination schema from the source table it reads.
//! * WHEN it is committed is what the CLOCK owes. The commit belongs to the
//!   instant the migration reached success, so it is materialised by the
//!   operations that read or write a migration, at that instant, and made ONCE
//!   ([`Migration::owes_a_data_commit`]) — two reads of a migration nobody
//!   updated answer the same document.
//!
//! A sync of a table that already holds data commits a FURTHER snapshot of it:
//! the table's metadata moves to a new file, the file it was described by before
//! is logged on the new one, and the snapshot states what the commit added or
//! deleted beside what the table holds after it.

use super::*;

impl ComAmazonawsS3tablesS3tablebucketsState {
    /// Commit the data the migration `migration_id` migrated into its
    /// destination table.
    ///
    /// The commit is recorded against the migration first and whatever it is
    /// able to commit second, so it is attempted once however it goes: a
    /// migration whose planning produced no counts (its source could not be
    /// read) has nothing to commit, and neither has one whose destination table
    /// is no longer resident.
    pub(super) fn commit_migrated_data(&mut self, migration_id: &str) {
        let Some(migration) = self.migrations.get(migration_id) else {
            return;
        };
        let at = migration.state_updated_at;
        let table_arn = migration.table_arn.clone();
        let planned = migration.planned_source_objects();
        let columns = migration.source_columns.clone();
        if let Some(migration) = self.migrations.get_mut(migration_id) {
            migration.committed_at = Some(at);
        }
        let Some(counts) = planned else {
            return;
        };
        // Everything the commit MINTS is minted before the table is taken, since
        // minting reads the store: the file the new description is written to,
        // the snapshot the data is committed as, and the token that names the
        // table's new state.
        let metadata_id = self.mint_metadata_id();
        let snapshot_id = self.mint_snapshot_id();
        let manifest_id = self.mint_metadata_id();
        let version_token = self.mint_version_token();
        let account = ::engine::emulator_account_id().to_string();
        let Some(table) = self.table_by_arn_mut(&table_arn) else {
            return;
        };
        let warehouse_location = table.warehouse_location.clone();
        let table_uuid = table_uuid_of(&table.table_arn);
        let mut metadata = match table.iceberg.clone() {
            // The table's FIRST metadata file: nothing had described the table's
            // data before this commit, so the document is written from the
            // schema the migration inferred for it.
            None => IcebergTableMetadata {
                table_uuid,
                location: warehouse_location.clone(),
                last_updated_ms: epoch_millis(at),
                current_schema_id: INITIAL_SCHEMA_ID,
                schemas: vec![migrated_schema(&columns)],
                default_spec_id: INITIAL_SPEC_ID,
                partition_specs: vec![IcebergPartitionSpecRecord {
                    spec_id: INITIAL_SPEC_ID,
                    fields: Vec::new(),
                }],
                sort_orders: vec![IcebergSortOrderRecord::unsorted()],
                default_sort_order_id: UNSORTED_ORDER_ID,
                properties: CREATED_TABLE_PROPERTIES
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
                metadata_log: Vec::new(),
                metadata_version: 0,
                snapshots: Vec::new(),
                current_snapshot_id: None,
                snapshot_log: Vec::new(),
                last_sequence_number: 0,
            },
            // A table something has already described: the commit writes the
            // next metadata file for it and logs the one it replaces, exactly as
            // a commit through the catalog does.
            Some(held) => {
                let mut next = held.clone();
                next.metadata_version = held.metadata_version.saturating_add(1);
                if let Some(previous) = table.metadata_location.clone() {
                    next.record_previous_metadata_file(previous, held.last_updated_ms);
                }
                next
            }
        };
        metadata.commit_data_snapshot(
            snapshot_id,
            manifest_list_location(&warehouse_location, snapshot_id, &manifest_id),
            counts.records,
            counts.planned,
            at,
        );
        table.metadata_location = Some(metadata_location(
            &warehouse_location,
            metadata.metadata_version,
            &metadata_id,
        ));
        table.iceberg = Some(metadata);
        // The commit CHANGES the table — it is at a new metadata file holding
        // data it did not hold before — so the table's version token names that
        // new state and the record carries who changed it and when.
        table.version_token = version_token;
        table.record_modification(account, at);
    }

    /// A fresh `snapshot-id` for a commit to a table.
    ///
    /// The Iceberg table specification identifies a snapshot by a 64-bit number,
    /// so the bytes this store mints a value from are read as one — positive,
    /// since the specification reserves the negative value
    /// [`NO_CURRENT_SNAPSHOT`] for a table that holds no snapshot.
    pub fn mint_snapshot_id(&mut self) -> i64 {
        let entropy = self.mint_entropy("table-snapshot");
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&entropy[..8]);
        // The top bit is dropped rather than wrapped, so the value is one a
        // 64-bit signed id holds, and zero is lifted to the first id a snapshot
        // can carry.
        let minted = u64::from_be_bytes(bytes) & (u64::MAX >> 1);
        i64::try_from(minted).unwrap_or(i64::MAX).max(1)
    }
}

/// The schema a migration infers for its destination table: the source table's
/// own columns, in the order the catalog declares them, numbered from one as the
/// Iceberg table specification numbers a schema's fields.
///
/// Every field is OPTIONAL: a Data Catalog column holds no value wherever a
/// record carried none, and the catalog states no required-ness per column, so
/// nothing about the source says a column is required.
#[must_use]
pub fn migrated_schema(columns: &[SourceTableColumn]) -> IcebergSchemaRecord {
    IcebergSchemaRecord {
        schema_id: INITIAL_SCHEMA_ID,
        fields: columns
            .iter()
            .enumerate()
            .map(|(position, column)| IcebergField {
                id: i32::try_from(position.saturating_add(1)).unwrap_or(i32::MAX),
                name: column.name.clone(),
                field_type: ::serde_json::Value::from(iceberg_field_type(&column.data_type)),
                required: false,
                doc: None,
            })
            .collect(),
        identifier_field_ids: Vec::new(),
    }
}

/// The Iceberg type the Data Catalog type `declared` is written as in a table's
/// metadata document.
///
/// Iceberg and Hive take their primitive names from the same vocabulary but do
/// not spell every one of them the same way: Hive's `bigint` is Iceberg's
/// `long`, Hive's `tinyint`, `smallint`, `int` and `integer` are all Iceberg's
/// 32-bit `int`, and Hive's `char(n)` and `varchar(n)` are Iceberg's `string`.
/// The names the two DO share (`string`, `float`, `double`, `boolean`, `date`,
/// `timestamp`, `binary`, `decimal(p, s)`) are carried through, which is also
/// what a declaration outside this reading is: the document then states the type
/// the catalog was given rather than one nothing declared. A parameter list is
/// kept, because `decimal(10,2)` names a different type from `decimal(38,0)`.
#[must_use]
pub fn iceberg_field_type(declared: &str) -> String {
    let declared = declared.trim().to_ascii_lowercase();
    let base: String = declared
        .split_once('(')
        .map_or(declared.as_str(), |(base, _)| base)
        .trim()
        .to_string();
    match base.as_str() {
        "bigint" => "long".to_string(),
        "tinyint" | "smallint" | "int" | "integer" => "int".to_string(),
        "char" | "varchar" => "string".to_string(),
        _ => declared,
    }
}

/// The last segment of a table's ARN, which is the id the service minted for the
/// table: the UUID that identifies it for the life of the record whatever it is
/// renamed to, and therefore the `table-uuid` its metadata carries.
fn table_uuid_of(table_arn: &str) -> String {
    table_arn
        .rsplit('/')
        .next()
        .unwrap_or(table_arn)
        .to_string()
}

/// Where a commit writes the manifest list naming one snapshot's data files:
/// under the table's own metadata prefix, named for the snapshot it belongs to,
/// as the Iceberg writers name one.
///
/// Held here, where the first commit of a table's data was written, and shared
/// with the other commit of it ([`super::channel_commit`]): both name the
/// manifest list of a snapshot the same way, which is the one key
/// ([`manifest_list_key`]) under the table's warehouse.
#[must_use]
pub fn manifest_list_location(
    warehouse_location: &str,
    snapshot_id: i64,
    manifest_id: &str,
) -> String {
    warehouse_object_location(
        warehouse_location,
        &manifest_list_key(snapshot_id, manifest_id),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a source column is written into the destination table's schema under
    /// its own name, numbered from one, optional, and typed in the Iceberg
    /// vocabulary — the names Iceberg spells differently from the Data Catalog
    /// mapped to Iceberg's, every other declaration carried through as declared.
    ///
    /// The rows span the vocabulary: SOURCE for the mapping is the Iceberg table
    /// specification's primitive types beside the Hive type names
    /// `com.amazonaws.glue#Column$Type` carries.
    #[test]
    fn a_source_column_is_written_as_its_iceberg_type() {
        // (the type the catalog declares, the type the document states)
        let rows: &[(&str, &str)] = &[
            ("string", "string"),
            ("STRING", "string"),
            ("char(3)", "string"),
            ("varchar(255)", "string"),
            ("int", "int"),
            ("integer", "int"),
            ("tinyint", "int"),
            ("smallint", "int"),
            ("bigint", "long"),
            ("float", "float"),
            ("double", "double"),
            ("boolean", "boolean"),
            ("date", "date"),
            ("timestamp", "timestamp"),
            ("binary", "binary"),
            ("decimal(10,2)", "decimal(10,2)"),
            ("array<string>", "array<string>"),
        ];
        for (declared, expected) in rows {
            let mapped = iceberg_field_type(declared);
            assert_eq!(
                mapped, *expected,
                "case {declared:?}: expected the Iceberg type {expected:?}, got {mapped:?}"
            );
        }
        let columns: Vec<SourceTableColumn> = rows
            .iter()
            .enumerate()
            .map(|(position, (declared, _))| SourceTableColumn {
                name: format!("column_{position}"),
                data_type: (*declared).to_string(),
            })
            .collect();
        let schema = migrated_schema(&columns);
        assert_eq!(
            schema.schema_id, INITIAL_SCHEMA_ID,
            "case the schema of a migrated table: expected the first schema id \
             {INITIAL_SCHEMA_ID}, got {actual}",
            actual = schema.schema_id
        );
        for (position, (declared, expected)) in rows.iter().enumerate() {
            let field = &schema.fields[position];
            let id = i32::try_from(position + 1).unwrap_or(i32::MAX);
            assert_eq!(
                field.id, id,
                "case the field of {declared:?}: expected field id {id}, got {actual}",
                actual = field.id
            );
            assert_eq!(
                field.name,
                format!("column_{position}"),
                "case the field of {declared:?}: expected the source column's own name, got \
                 {actual:?}",
                actual = field.name
            );
            assert!(
                !field.required,
                "case the field of {declared:?}: expected an optional field, got a required one"
            );
            assert_eq!(
                field.field_type,
                ::serde_json::Value::from(*expected),
                "case the field of {declared:?}: expected the type {expected:?}, got {actual}",
                actual = field.field_type
            );
        }
    }

    /// RULE: a commit states what it did beside what the table holds after it —
    /// records that arrived are added, records that went are deleted, and the
    /// total is what the table holds — and the snapshot it writes becomes the
    /// table's current one.
    ///
    /// The rows span what the rule generalises over: a first commit, a commit
    /// that adds to one, a commit that adds nothing, and a commit whose source
    /// holds fewer records than the table does.
    #[test]
    fn a_commit_summarises_what_it_moved_and_what_the_table_holds() {
        /// (case, the records and data files committed, the summary expected)
        type Row<'a> = (&'a str, (u64, u64), &'a [(&'a str, &'a str)]);
        let rows: &[Row<'_>] = &[
            (
                "the first commit to a table that held nothing",
                (3, 1),
                &[
                    ("operation", "append"),
                    ("added-records", "3"),
                    ("total-records", "3"),
                    ("added-data-files", "1"),
                    ("total-data-files", "1"),
                ],
            ),
            (
                "a commit carrying the records of a further source object",
                (5, 2),
                &[
                    ("operation", "append"),
                    ("added-records", "2"),
                    ("total-records", "5"),
                    ("added-data-files", "1"),
                    ("total-data-files", "2"),
                ],
            ),
            (
                "a commit that found the source exactly as it left it",
                (5, 2),
                &[
                    ("operation", "append"),
                    ("added-records", "0"),
                    ("total-records", "5"),
                    ("added-data-files", "0"),
                    ("total-data-files", "2"),
                ],
            ),
            (
                "a commit whose source lost an object",
                (2, 1),
                &[
                    ("operation", "delete"),
                    ("added-records", "0"),
                    ("deleted-records", "3"),
                    ("total-records", "2"),
                    ("added-data-files", "0"),
                    ("deleted-data-files", "1"),
                    ("total-data-files", "1"),
                ],
            ),
        ];
        let mut metadata = IcebergTableMetadata {
            table_uuid: "11111111-2222-3333-4444-555555555555".to_string(),
            location: "s3://11111111-2222-3333-4444-555555555555--table-s3".to_string(),
            last_updated_ms: 0,
            schemas: vec![migrated_schema(&[SourceTableColumn {
                name: "item_id".to_string(),
                data_type: "bigint".to_string(),
            }])],
            current_schema_id: INITIAL_SCHEMA_ID,
            partition_specs: vec![IcebergPartitionSpecRecord {
                spec_id: INITIAL_SPEC_ID,
                fields: Vec::new(),
            }],
            default_spec_id: INITIAL_SPEC_ID,
            sort_orders: vec![IcebergSortOrderRecord::unsorted()],
            default_sort_order_id: UNSORTED_ORDER_ID,
            properties: ::std::collections::BTreeMap::new(),
            metadata_log: Vec::new(),
            metadata_version: 0,
            snapshots: Vec::new(),
            current_snapshot_id: None,
            snapshot_log: Vec::new(),
            last_sequence_number: 0,
        };
        for (position, (case, (records, files), expected)) in rows.iter().enumerate() {
            let snapshot_id = i64::try_from(position + 1).unwrap_or(1);
            let parent = metadata.current_snapshot_id;
            metadata.commit_data_snapshot(
                snapshot_id,
                format!("s3://warehouse/metadata/snap-{snapshot_id}.avro"),
                *records,
                *files,
                SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(60 * 60),
            );
            let snapshot = metadata
                .current_snapshot()
                .unwrap_or_else(|| panic!("case {case:?}: the commit leaves a current snapshot"));
            assert_eq!(
                snapshot.snapshot_id, snapshot_id,
                "case {case:?}: expected the committed snapshot to be current, got {actual}",
                actual = snapshot.snapshot_id
            );
            assert_eq!(
                snapshot.parent_snapshot_id, parent,
                "case {case:?}: expected the parent {parent:?}, got {actual:?}",
                actual = snapshot.parent_snapshot_id
            );
            let sequence = i64::try_from(position + 1).unwrap_or(1);
            assert_eq!(
                snapshot.sequence_number, sequence,
                "case {case:?}: expected sequence number {sequence}, got {actual}",
                actual = snapshot.sequence_number
            );
            let summary: Vec<(String, String)> = snapshot
                .summary
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let mut wanted: Vec<(String, String)> = expected
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            wanted.sort();
            assert_eq!(
                summary, wanted,
                "case {case:?}: expected the summary {wanted:?}, got {summary:?}"
            );
            // And the document a reader of the table sees states the same
            // snapshot as its current one.
            let document = metadata.document();
            assert_eq!(
                document["current-snapshot-id"],
                ::serde_json::Value::from(snapshot_id),
                "case {case:?}: expected the document to state the committed snapshot, got \
                 {document}"
            );
            assert_eq!(
                document["refs"]["main"]["snapshot-id"],
                ::serde_json::Value::from(snapshot_id),
                "case {case:?}: expected the main branch at the committed snapshot, got {document}"
            );
            assert_eq!(
                document["snapshot-log"].as_array().map(Vec::len),
                Some(position + 1),
                "case {case:?}: expected one log entry per commit, got {document}"
            );
        }
    }
}
