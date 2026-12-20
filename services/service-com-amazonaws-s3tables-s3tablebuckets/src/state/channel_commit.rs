// SPDX-License-Identifier: CC0-1.0

//! The rows a CHANNEL commits into its table: how the table comes to hold them.
//!
//! `PutRows` writes rows to a table's channel, where they are buffered until the
//! channel commits them "to the table" ([`super::channels`]). What that commit
//! leaves behind is this module's concern: the rows reach the TABLE's data, so
//! from that instant the table's Iceberg metadata document describes it as
//! holding them — a further snapshot of the table, exactly as the data a
//! migration commits into it is ([`super::migration_commit`]) and as a commit
//! through the catalog is. Without it a write would report rows accepted that
//! nothing in the table ever holds.
//!
//! Three facts about such a commit are this module's own:
//!
//! * WHEN it happens is what the CLOCK owes. The buffer is due in the table at
//!   the instant the channel's record names ([`Channel::commits_at`]), whether or
//!   not anybody asked, so the operations that report or change the table's data
//!   materialise it ([`settle_due_channel_commit`]) at THAT instant rather than
//!   at the instant they were called — two reads of a table nobody wrote to
//!   answer the same document. A channel that cannot commit at all keeps
//!   buffering, which is what its own record then reports.
//! * WHAT it commits is what the writes ACCEPTED: the rows the channel buffered,
//!   standing in the data objects each write encoded them into
//!   ([`PendingDataFile`]), so the manifest entry of an object states that
//!   object's own counts and the snapshot's summary states what the table holds
//!   after the commit — never a figure made up here. A table carrying no metadata
//!   document has nothing describing its data for a snapshot to join, so the rows
//!   reach the channel's committed count and the document is left absent rather
//!   than written from a schema nothing declared.
//! * The objects a reader WALKS are written by the commit: the manifest naming
//!   the data objects of this batch, and the manifest list naming every manifest
//!   the table consists of ([`super::commit_objects`]), both stored in the
//!   table's warehouse storage ([`super::warehouse_objects`]) — so a client that
//!   follows `GetTableMetadataLocation` to the document, the document to the
//!   snapshot's manifest list, that list to its manifests and those to their
//!   data objects finds exactly the rows it wrote.

use std::time::SystemTime;

use super::*;

impl ComAmazonawsS3tablesS3tablebucketsState {
    /// Carry out the commit the CLOCK has already made due on the channel of the
    /// table `table_arn`, as of `at`: the rows the channel buffered reach the
    /// table, and the table's data is described as holding them.
    ///
    /// `blocked` is whether the channel can commit at all
    /// ([`channel_failure`]) — while it cannot, nothing falls due and the rows
    /// stay buffered.
    ///
    /// IDEMPOTENT: the commit is made at the instant it was owed and the buffer
    /// it moved is then empty, so asking twice leaves one snapshot.
    pub fn commit_due_channel_rows(&mut self, table_arn: &str, at: SystemTime, blocked: bool) {
        if blocked {
            return;
        }
        // What the clock owes this channel: the instant its buffer was due in the
        // table, the rows that buffer holds, and the data objects those rows
        // stand in.
        let owed = self
            .table_by_arn(table_arn)
            .and_then(|table| table.channel.as_ref())
            .and_then(|channel| {
                let due = channel.commits_at?;
                (at >= due).then(|| (due, channel.buffered_rows, channel.pending_files.clone()))
            });
        let Some((due, rows, pending)) = owed.filter(|(_, rows, _)| *rows > 0) else {
            return;
        };
        // A table nothing has described yet carries no document for the commit's
        // snapshot to join: the rows are committed into the channel's own record
        // and no metadata file is written for them.
        if self
            .table_by_arn(table_arn)
            .is_none_or(|table| table.iceberg.is_none())
        {
            if let Some(channel) = self
                .table_by_arn_mut(table_arn)
                .and_then(|table| table.channel.as_mut())
            {
                channel.settled(due, false);
            }
            return;
        }
        // A buffer whose rows this service could not encode into a data object —
        // a table whose schema declares a column that is no leaf of one
        // ([`super::data_files`]) — has no object for a manifest to name, so its
        // rows STAY buffered: a snapshot naming a manifest list that reaches
        // nothing would report a commit nothing made.
        if pending.is_empty() {
            ::tracing::warn!(
                table_arn,
                buffered_rows = rows,
                "the rows this table's channel buffered stay buffered: the table's columns are \
                 not ones a data object is written against",
            );
            return;
        }

        // Everything the commit MINTS is minted before the table is taken, since
        // minting reads the store: the file the new description is written to,
        // the snapshot the rows are committed as, and the token that names the
        // table's new state. The two Avro objects of the commit are named for
        // the commit itself ([`super::commit_objects`]).
        let metadata_id = self.mint_metadata_id();
        let snapshot_id = self.mint_snapshot_id();
        let version_token = self.mint_version_token();
        let account = ::engine::emulator_account_id().to_string();
        let Some(table) = self.table_by_arn(table_arn) else {
            // Unreachable: the table was resident a few lines above and this call
            // holds the store.
            return;
        };
        let Some(held) = table.iceberg.clone() else {
            return;
        };
        let warehouse_location = table.warehouse_location.clone();
        // The sequence number this commit reaches, which is the one the snapshot
        // it writes carries ([`IcebergTableMetadata::commit_data_snapshot`]).
        let sequence_number = held.last_sequence_number.saturating_add(1);
        let Some(objects) = committed_objects(
            &warehouse_location,
            &table.manifests,
            &pending,
            snapshot_id,
            sequence_number,
        ) else {
            return;
        };
        let manifest_list_location =
            warehouse_object_location(&warehouse_location, &objects.manifest_list.0);
        // The objects a reader walks are stored FIRST, into the same warehouse
        // storage a client's own writes go to and under the same kind of budget:
        // a commit whose manifests the storage has no room for writes nothing at
        // all, so the table never points at a manifest list that is not there and
        // the rows stay buffered until one can be written.
        for (key, body) in [objects.manifest, objects.manifest_list] {
            let written = self.put_warehouse_object(
                &warehouse_location,
                &key,
                WarehouseObject {
                    body,
                    content_type: MANIFEST_CONTENT_TYPE.to_string(),
                    written_at: due,
                },
                COMMITTED_WAREHOUSE_BUDGET,
            );
            if written != WarehouseWrite::Stored {
                ::tracing::warn!(
                    table_arn,
                    key,
                    ?written,
                    "the commit of this table's channel stored nothing: the rows stay buffered",
                );
                return;
            }
        }
        let Some(table) = self.table_by_arn_mut(table_arn) else {
            return;
        };
        // The rows reach the table at the instant the commit was owed, which is
        // also the instant the snapshot below is made at.
        if let Some(channel) = table.channel.as_mut() {
            channel.settled(due, false);
        }
        let mut metadata = held.clone();
        // The commit writes the NEXT metadata file for the table and logs the one
        // it replaces, exactly as a commit through the catalog does.
        metadata.metadata_version = held.metadata_version.saturating_add(1);
        if let Some(previous) = table.metadata_location.clone() {
            metadata.record_previous_metadata_file(previous, held.last_updated_ms);
        }
        metadata.commit_data_snapshot(
            snapshot_id,
            manifest_list_location,
            held.total_records().saturating_add(rows),
            // The data objects the writes of this batch wrote, beside the files
            // the table already held.
            held.total_data_files()
                .saturating_add(pending.len() as u64),
            due,
        );
        table.manifests = objects.manifests;
        table.metadata_location = Some(metadata_location(
            &warehouse_location,
            metadata.metadata_version,
            &metadata_id,
        ));
        table.iceberg = Some(metadata);
        // The commit CHANGES the table — it is at a new metadata file holding
        // rows it did not hold before — so the table's version token names that
        // new state and the record carries who changed it and when.
        table.version_token = version_token;
        table.record_modification(account, due);
    }
}

/// Materialise the channel commit the clock owes the table `table_arn`, for an
/// operation of `region` that is about to report or change that table's data,
/// and answer what blocks that channel from committing at all.
///
/// The one place the two stores are read in the order the channel contract needs
/// them: the key the table is encrypted under comes from THIS service's store,
/// whether AWS KMS can answer for it is asked with no guard of this store held
/// ([`channel_failure`]), and the commit is applied under the guard again. An
/// engine this service is not mounted on, and a table it holds no record of,
/// answer that nothing blocks a channel — the caller's own lookup is what states
/// such a table is absent.
pub fn settle_due_channel_commit<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    table_arn: &str,
    at: SystemTime,
) -> Option<ChannelErrorCode> {
    let state = service_state(engine)?;
    let encryption = {
        let store = state.lock();
        let bucket_arn = store.tables_by_arn.get(table_arn)?.table_bucket_arn.clone();
        let table = store.table_by_arn(table_arn)?;
        effective_table_encryption(
            table.encryption.as_ref(),
            store
                .table_buckets
                .get(&bucket_arn)
                .and_then(|bucket| bucket.encryption.as_ref()),
        )
    };
    let blocked = channel_failure(engine, region, &encryption);
    state
        .lock()
        .commit_due_channel_rows(table_arn, at, blocked.is_some());
    blocked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table bucket, a namespace and one Iceberg table whose schema declares
    /// `columns`, built through this store's own constructors, with the table's
    /// ARN.
    ///
    /// The table is created as a migration's destination (which is the one
    /// constructor that makes a table from inside the store) and the metadata
    /// document its create would have written is then put on it, so the table
    /// reads exactly as one created with a `metadata` document does.
    fn table_with_columns(
        store: &mut ComAmazonawsS3tablesS3tablebucketsState,
        bucket: &str,
        columns: &[(&str, &str)],
    ) -> String {
        let now = SystemTime::UNIX_EPOCH;
        let bucket_arn = store
            .ensure_service_managed_namespace("us-east-1", bucket, "events", now)
            .expect("the table bucket and its namespace are created");
        let table_arn = store
            .create_migration_table(
                &bucket_arn,
                "events",
                "clicks",
                None,
                None,
                ::std::collections::BTreeMap::new(),
                now,
            )
            .expect("the namespace was just created");
        let metadata_id = store.mint_metadata_id();
        let table = store
            .table_by_arn_mut(&table_arn)
            .expect("the table was just created");
        let warehouse_location = table.warehouse_location.clone();
        table.metadata_location = Some(metadata_location(&warehouse_location, 0, &metadata_id));
        table.iceberg = Some(IcebergTableMetadata {
            table_uuid: metadata_id,
            location: warehouse_location,
            last_updated_ms: 0,
            schemas: vec![IcebergSchemaRecord {
                schema_id: INITIAL_SCHEMA_ID,
                fields: columns
                    .iter()
                    .enumerate()
                    .map(|(position, (name, declared))| IcebergField {
                        id: i32::try_from(position + 1).unwrap_or(1),
                        name: (*name).to_string(),
                        field_type: ::serde_json::Value::from(*declared),
                        required: false,
                        doc: None,
                    })
                    .collect(),
                identifier_field_ids: Vec::new(),
            }],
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
        });
        table_arn
    }

    /// RULE: a channel's buffer commits to the table as a new snapshot — a new
    /// metadata file beside the one it supersedes, whose current snapshot
    /// summarises the rows the writes wrote and names the manifest list reaching
    /// their data objects — and nothing commits before its instant or while the
    /// channel cannot commit.
    #[test]
    fn a_due_buffer_commits_as_a_snapshot_of_the_table() {
        let mut store = ComAmazonawsS3tablesS3tablebucketsState::default();
        let table_arn = table_with_columns(&mut store, "streamed", &[("reading_id", "long")]);
        let opened = SystemTime::UNIX_EPOCH;
        let first = metadata_location_of(&store, &table_arn);

        // Two writes, each leaving its own data object in the channel.
        {
            let table = store
                .table_by_arn_mut(&table_arn)
                .expect("the table just created");
            let channel = table
                .channel
                .get_or_insert_with(|| Channel::opened(DEFAULT_CHANNEL_ID.to_string(), opened));
            channel.record_data_file(
                PendingDataFile {
                    location: "s3://warehouse/data/00000-a.parquet".to_string(),
                    records: 3,
                    size_bytes: 640,
                },
                opened,
            );
            channel.record_data_file(
                PendingDataFile {
                    location: "s3://warehouse/data/00000-b.parquet".to_string(),
                    records: 2,
                    size_bytes: 512,
                },
                opened,
            );
        }

        // (case, the instant the commit is materialised at, whether the channel
        // is blocked, the records the table then holds)
        let rows: Vec<(&str, SystemTime, bool, u64)> = vec![
            ("before the instant", opened, false, 0),
            (
                "blocked, after the instant",
                opened + CHANNEL_COMMIT_DELAY,
                true,
                0,
            ),
            (
                "at the instant, with nothing blocking it",
                opened + CHANNEL_COMMIT_DELAY,
                false,
                5,
            ),
            (
                "again, after the commit",
                opened + CHANNEL_COMMIT_DELAY + CHANNEL_COMMIT_DELAY,
                false,
                5,
            ),
        ];
        for (case, at, failing, expected) in rows {
            store.commit_due_channel_rows(&table_arn, at, failing);
            let table = store
                .table_by_arn(&table_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the table is resident"));
            let held = table
                .iceberg
                .as_ref()
                .map_or(0, IcebergTableMetadata::total_records);
            assert_eq!(
                held, expected,
                "case {case:?}: expected the table to hold {expected} records, got {held}"
            );
        }

        // The committed table: a new metadata file, one append snapshot holding
        // every row written, and the manifest list and manifest standing in the
        // table's warehouse storage.
        let table = store
            .table_by_arn(&table_arn)
            .expect("the table is resident");
        let location = table
            .metadata_location
            .clone()
            .expect("the committed table points at a metadata file");
        assert_ne!(
            Some(location.clone()),
            first,
            "the commit must write a metadata file other than the one it superseded"
        );
        let metadata = table.iceberg.as_ref().expect("the table carries metadata");
        let snapshot = metadata
            .current_snapshot()
            .expect("the commit leaves a current snapshot");
        assert_eq!(
            snapshot.summary.get(SUMMARY_OPERATION).map(String::as_str),
            Some(SNAPSHOT_APPEND_OPERATION),
            "expected an append snapshot, got {summary:?}",
            summary = snapshot.summary
        );
        assert_eq!(
            snapshot.counted(SUMMARY_TOTAL_RECORDS),
            5,
            "expected the snapshot to summarise every row written, got {summary:?}",
            summary = snapshot.summary
        );
        assert_eq!(
            snapshot.counted(SUMMARY_TOTAL_DATA_FILES),
            2,
            "expected the snapshot to summarise both data objects, got {summary:?}",
            summary = snapshot.summary
        );
        let warehouse_location = table.warehouse_location.clone();
        let object_at = |location: &str| {
            location
                .strip_prefix(&format!("{warehouse_location}/"))
                .and_then(|key| table.warehouse_objects.get(key))
                .cloned()
        };
        let list = object_at(&snapshot.manifest_list).unwrap_or_else(|| {
            panic!(
                "the snapshot's manifest list stands in the warehouse: {list}",
                list = snapshot.manifest_list
            )
        });
        assert_eq!(
            list.content_type, MANIFEST_CONTENT_TYPE,
            "expected the manifest list to be stored as an Avro container, got {actual}",
            actual = list.content_type
        );
        // And the manifest the list names, with the entries of both objects.
        let entries = ::apache_avro::Reader::new(&list.body[..])
            .expect("the manifest list reads back")
            .count();
        assert_eq!(
            entries, 1,
            "expected one manifest in the list of a table committed to once, got {entries}"
        );
        assert_eq!(
            table.manifests.len(),
            1,
            "expected the table to hold the manifest the commit wrote, got {actual}",
            actual = table.manifests.len()
        );
        let manifest = object_at(&table.manifests[0].manifest_path)
            .expect("the manifest stands in the warehouse");
        let files = ::apache_avro::Reader::new(&manifest.body[..])
            .expect("the manifest reads back")
            .count();
        assert_eq!(
            files, 2,
            "expected one manifest entry per data object the commit added, got {files}"
        );
        // The buffer is empty once its rows are in the table.
        let channel = table.channel.as_ref().expect("the channel is open");
        assert_eq!(
            (channel.buffered_rows, channel.committed_rows),
            (0, 5),
            "expected every buffered row to have been committed, got {actual:?}",
            actual = (channel.buffered_rows, channel.committed_rows)
        );
        assert!(
            channel.pending_files.is_empty(),
            "expected the committed data objects to leave the buffer, got {actual:?}",
            actual = channel.pending_files
        );
    }

    /// Where the table `table_arn` currently points.
    fn metadata_location_of(
        store: &ComAmazonawsS3tablesS3tablebucketsState,
        table_arn: &str,
    ) -> Option<String> {
        store
            .table_by_arn(table_arn)
            .and_then(|table| table.metadata_location.clone())
    }

    /// RULE: a buffer whose rows stand in no data object stays BUFFERED — a
    /// table whose schema declares a column that is no leaf of one has nothing
    /// for a manifest to name, so no snapshot claims its rows and the table is
    /// left exactly as it was.
    #[test]
    fn a_buffer_standing_in_no_data_object_stays_buffered() {
        let mut store = ComAmazonawsS3tablesS3tablebucketsState::default();
        // `decimal(10, 2)` is a column type `CreateTable` admits and no leaf of
        // a data object, so a write to such a table buffers its count alone.
        let table_arn = table_with_columns(&mut store, "undescribed", &[("amount", "decimal(10, 2)")]);
        let now = SystemTime::UNIX_EPOCH;
        let first = metadata_location_of(&store, &table_arn);
        {
            let table = store
                .table_by_arn_mut(&table_arn)
                .expect("the table was just created");
            let channel = table
                .channel
                .get_or_insert_with(|| Channel::opened(DEFAULT_CHANNEL_ID.to_string(), now));
            channel.record_write(4, now);
        }
        store.commit_due_channel_rows(&table_arn, now + CHANNEL_COMMIT_DELAY, false);
        let table = store
            .table_by_arn(&table_arn)
            .expect("the table is resident");
        assert_eq!(
            table.metadata_location, first,
            "expected the table to be left at the metadata file it was described by, got \
             {location:?}",
            location = table.metadata_location
        );
        assert!(
            table
                .iceberg
                .as_ref()
                .is_some_and(|metadata| metadata.current_snapshot().is_none()),
            "expected no snapshot to claim the rows"
        );
        let channel = table.channel.as_ref().expect("the channel is open");
        assert_eq!(
            (channel.buffered_rows, channel.committed_rows),
            (4, 0),
            "expected the rows to stay buffered rather than count as committed, got {actual:?}",
            actual = (channel.buffered_rows, channel.committed_rows)
        );
    }
}
