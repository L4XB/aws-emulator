// SPDX-License-Identifier: CC0-1.0

//! The FILES of an Amazon S3 Tables table, as a reader and a writer of the
//! object store see them.
//!
//! A table bucket keeps its tables' data and metadata in Amazon S3, under the
//! warehouse location each table reports (`GetTable$warehouseLocation`), and the
//! control plane hands a client the location of the table's current Iceberg
//! metadata document inside it (`GetTableMetadataLocation$metadataLocation`). A
//! client that follows either pointer RESOLVES it here: it writes and reads the
//! objects those locations name, through this API, which is how every Iceberg
//! engine stages a table's data files and how every reader reaches the table's
//! own description of them.
//!
//! The warehouse storage serves the OBJECT data plane and nothing else:
//!
//! * a WRITE of an object under a warehouse location is stored, and a later read
//!   of that address answers the bytes it stored ([`write_table_file`],
//!   [`read_table_file`]);
//! * a request that would ENUMERATE what stands there, or REMOVE an object from
//!   it, is refused by the handler that serves it — the method for the first and
//!   the action for the second — against the one question such a request asks
//!   about the address ([`addresses_table_storage`]), so the files stay exactly
//!   as the writes left them. Those refusals are the storage's own restriction
//!   and are answered whoever asks, which is what tells a client a restricted
//!   warehouse from a bucket that is not there.
//!
//! Which objects stand there is not this service's to decide: S3 Tables owns the
//! tables, their metadata documents and the files written under their warehouses,
//! so every answer here is read out of THAT service's store in the shared engine
//! ([`tables_store::ComAmazonawsS3tablesS3tablebucketsState::table_by_warehouse_location`]).
//! The table's metadata document is rendered exactly as an Iceberg catalog read of
//! the same table renders it. Nothing is copied into this service's records, so a
//! table whose metadata moved — a commit, an `UpdateTableMetadataLocation` — is
//! read at its new location and no longer at the old one, and a table that was
//! dropped answers for nothing at all.
//!
//! Only the FILES are answered for here. A table bucket's CONTROL plane is S3
//! Tables' own — such a bucket is no bucket of this store, so this service lists
//! none of them, holds no configuration or policy for one and creates nothing in
//! one — and every other request addressed to such a name is answered exactly as
//! it was: about a bucket this store does not hold.
//!
//! LOCK ORDER: the calls below take the S3 Tables store and NOT this service's
//! own, so a handler calls one before it takes its own guard — this service
//! locks S3 then S3 Tables, never the other way round
//! ([`super::metadata_table_provisioning`]).

use std::time::SystemTime;

use ::service_com_amazonaws_s3tables_s3tablebuckets::state as tables_store;

/// The suffix the name of a table bucket's storage carries: "Bucket names must
/// not end with the suffix `--table-s3`" is a general purpose bucket naming
/// rule, so a name ending in it is a table bucket's storage and never a general
/// purpose bucket of this store.
const TABLE_BUCKET_SUFFIX: &str = "--table-s3";

/// The media type an Iceberg table metadata document is stored with: the document
/// is JSON, which is what a reader handed the object has to parse it as.
const METADATA_DOCUMENT_CONTENT_TYPE: &str = "application/json";

/// The permission a READ of a table's data takes, as S3 Tables names the action
/// ("Actions, resources, and condition keys for Amazon S3 Tables" publishes
/// `s3tables:GetTableData` as the permission to read a table's data): the files
/// below are that data and its description, so a caller the policies in force do
/// not allow that action is refused rather than handed them.
const TABLE_DATA_READ_OPERATION: &str = "GetTableData";

/// The permission a WRITE of a table's data takes, from the same published list
/// (`s3tables:PutTableData` is the permission to write a table's data): storing a
/// file under a table's warehouse is that write, so a caller the policies in
/// force do not allow it is refused with nothing stored.
const TABLE_DATA_WRITE_OPERATION: &str = "PutTableData";

/// One file of a table, as a read of the object store answers for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableFile {
    /// The bytes the object holds.
    pub body: Vec<u8>,
    /// The media type they are stored under.
    pub content_type: String,
    /// When the table this file describes last changed, which is when the file
    /// was written.
    pub last_modified: SystemTime,
    /// The entity tag of those bytes, computed the way this service computes the
    /// tag of any other object ([`super::object_etag`]).
    pub etag: String,
}

/// What a read addressed to a table bucket's storage is answered with.
///
/// The three answers are the three a read of any object store has, and they are
/// kept apart because a client branches on which it got: the storage is there and
/// holds the file, the storage is there and the caller may not reach it, or the
/// storage is there and holds nothing at the address. A name that is no table
/// bucket's storage at all is none of them — it is the `None` the resolution
/// answers, which the handler answers about as it answers about any bucket this
/// store does not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadTableFile {
    /// The file standing at the address.
    Served(TableFile),
    /// The sentence a caller who may not reach it is refused with.
    Refused(String),
    /// Nothing stands at the address, in storage that is there: the key is
    /// absent, not the bucket.
    Absent,
}

/// The warehouse location the bucket name `bucket` is the storage of, and `None`
/// for a name that is no table bucket's storage.
///
/// "Bucket names must not end with the suffix `--table-s3`" is a general purpose
/// bucket naming rule, so a name ending in it is a table bucket's storage and
/// never a general purpose bucket of this store — and the location the tables
/// report for it is that name as an S3 URI.
fn warehouse_location_of(bucket: &str) -> Option<String> {
    bucket
        .ends_with(TABLE_BUCKET_SUFFIX)
        .then(|| format!("s3://{bucket}"))
}

/// The table whose files stand in the bucket `bucket`, resolved to what a
/// decision about this request needs of it — its ARN and the resource-based
/// documents in force on it — and `None` for a name that is no table bucket's
/// storage or names a table this store does not hold.
///
/// What the CLOCK already owed the tables is materialised first: a migration that
/// reached success committed its data into the table it created at that instant,
/// whether or not anybody asked, and the storage this call is about is where that
/// commit left the table.
///
/// Call it with the handler's `&*self.engine` and NO guard of this service's own
/// store held (see the lock order in the module docs); the guard it takes is
/// released before it returns.
fn addressed_table<Eng: Send + Sync + 'static>(
    engine: &Eng,
    bucket: &str,
) -> Option<AddressedTable> {
    let warehouse_location = warehouse_location_of(bucket)?;
    let tables = tables_store::service_state(engine)?;
    let mut store = tables.lock();
    store.advance_migrations_due(SystemTime::now());
    let table = store.table_by_warehouse_location(&warehouse_location)?;
    Some(AddressedTable {
        table_arn: table.table_arn.clone(),
        policies: table
            .policy
            .clone()
            .into_iter()
            .chain(bucket_policy(&store, table))
            .collect(),
        warehouse_location,
    })
}

/// Whether `bucket` names the storage of a table this store holds — the one
/// question the operations that neither read nor write a file ask about such an
/// address, since the storage answers them with its own restriction rather than
/// with what it holds.
///
/// A name shaped like a table bucket's storage that names no table is storage
/// that is not there at all, so it is `false`: the handler answers about the
/// bucket's absence, exactly as it answers about any name this store does not
/// hold.
pub fn addresses_table_storage<Eng: Send + Sync + 'static>(engine: &Eng, bucket: &str) -> bool {
    addressed_table(engine, bucket).is_some()
}

/// What the object `key` of the bucket `bucket` is answered with, for the caller
/// of `ctx` — and `None` for a name that is not a table bucket's storage of a
/// table this store holds, which the handler answers about as it answers about
/// any bucket this store does not hold.
///
/// A key the storage holds nothing at is [`ReadTableFile::Absent`] rather than
/// `None`: the storage is there, so the handler answers about the KEY being
/// absent and not about the bucket.
///
/// WHO is asking is decided before any byte of the file is answered, because a
/// table bucket's storage is never public: a request presenting no credential at
/// all speaks for nobody and is refused, and a request that presents one is
/// authorized by the service that OWNS the table, against the permission a read
/// of a table's data takes and the policies in force on that table and on the
/// table bucket holding it
/// ([`tables_store::authorization::refusal`]). The refusal is a sentence the
/// handler answers on its own access-denied channel.
///
/// Call it with the handler's `&*self.engine`, BEFORE this service's own store is
/// locked (see the lock order in the module docs).
pub fn read_table_file<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
    key: &str,
) -> Option<ReadTableFile> {
    let addressed = addressed_table(engine, bucket)?;
    let tables = tables_store::service_state(engine)?;
    // What the CLOCK already owed the table's CHANNEL is materialised before the
    // read: the rows a `PutRows` write buffered reached the table at the instant
    // their commit fell due, whether or not anybody asked, and the manifests that
    // commit wrote are among the files this read answers for. The table's own
    // Region is the one its AWS KMS key is resolved in, since the ARN carries it,
    // so the answer does not depend on which endpoint asked; the stores it needs
    // are taken one at a time, so it is asked with none held.
    tables_store::settle_due_channel_commit(
        engine,
        tables_store::arn_region(&addressed.table_arn).unwrap_or_default(),
        &addressed.table_arn,
        SystemTime::now(),
    );
    let file = {
        let store = tables.lock();
        let table = store.table_by_warehouse_location(&addressed.warehouse_location)?;
        held_file(table, &addressed.warehouse_location, key)
    };
    // Asked with NO store guard of either service held, as that decision
    // requires: it reads the calling principal and the documents in force on it
    // out of the STS and IAM stores.
    if let Some(message) = refusal(engine, ctx, &addressed, TABLE_DATA_READ_OPERATION) {
        return Some(ReadTableFile::Refused(message));
    }
    Some(match file {
        Some(file) => ReadTableFile::Served(file),
        None => ReadTableFile::Absent,
    })
}

/// What a WRITE addressed to a table bucket's storage is answered with.
///
/// As with a read, a name that is no table bucket's storage at all is none of
/// them — it is the `None` the resolution answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteTableFile {
    /// The bytes stand at the address, under this entity tag.
    Stored { etag: String },
    /// The sentence a caller who may not write the table's data is refused with;
    /// nothing was stored.
    Refused(String),
    /// The write would take this emulator past the memory it bounds its object
    /// store by; nothing was stored. The handler answers it exactly as it answers
    /// a write of its own buckets that reaches the same bound.
    StoreFull,
}

/// Store `body` at the object `key` of the bucket `bucket`, for the caller of
/// `ctx` — and `None` for a name that is not a table bucket's storage of a table
/// this store holds, which the handler answers about as it answers about any
/// bucket this store does not hold.
///
/// A table's warehouse storage serves object writes: a client stages a table's
/// data files there, so the bytes are STORED on the table they belong to and a
/// later read of the same address answers them ([`read_table_file`]). The write
/// is answered with the entity tag of the bytes that were stored, which is what
/// the caller reports.
///
/// WHO is asking is decided before anything is stored, by the same rule a read is
/// decided by and against the permission a WRITE of a table's data takes: a
/// request presenting no credential speaks for nobody and is refused, and a
/// refused write stores nothing.
///
/// The write is BOUNDED by the same figures that bound an object of this
/// service's own buckets, because it is the same API and the same process
/// memory: what ONE object may be ([`super::MAX_STORED_BODY_BYTES`]), judged
/// before any byte of it is digested, and what every warehouse may hold between
/// them — the store's own count and byte budgets
/// ([`super::MAX_STORED_VERSIONS_TOTAL`] and [`super::MAX_RETAINED_BYTES_TOTAL`]),
/// measured by the store that holds the warehouses under the one guard the write
/// lands in. Each store measures its OWN tally against those figures, so the two
/// are bounded alike rather than out of one shared tally. Past either, nothing is
/// stored.
///
/// Call it with the handler's `&*self.engine`, BEFORE this service's own store is
/// locked (see the lock order in the module docs).
pub fn write_table_file<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
    key: &str,
    body: Vec<u8>,
    content_type: Option<&str>,
) -> Option<WriteTableFile> {
    let addressed = addressed_table(engine, bucket)?;
    if let Some(message) = refusal(engine, ctx, &addressed, TABLE_DATA_WRITE_OPERATION) {
        return Some(WriteTableFile::Refused(message));
    }
    // What ONE object may BE, asked BEFORE the digest below walks all of its
    // bytes — the work that size buys is what the ceiling bounds, exactly as it
    // does for a write into a bucket of this store.
    if body.len() > super::MAX_STORED_BODY_BYTES {
        return Some(WriteTableFile::StoreFull);
    }
    // S3 never infers a type from the key: a write that names no `Content-Type`
    // stores the default this service stores for one of its own objects, so a
    // later read of this file reports that rather than a type nobody sent.
    let content_type = content_type
        .unwrap_or(super::DEFAULT_CONTENT_TYPE)
        .to_string();
    let etag = super::object_etag(&body);
    let tables = tables_store::service_state(engine)?;
    // The payload is MOVED into the store: one write holds it once, and nothing
    // of it is copied under the guard.
    let stored = tables.lock().put_warehouse_object(
        &addressed.warehouse_location,
        key,
        tables_store::WarehouseObject {
            body,
            content_type,
            written_at: SystemTime::now(),
        },
        tables_store::WarehouseBudget {
            objects: super::MAX_STORED_VERSIONS_TOTAL,
            bytes: super::MAX_RETAINED_BYTES_TOTAL,
        },
    );
    match stored {
        tables_store::WarehouseWrite::Stored => Some(WriteTableFile::Stored { etag }),
        tables_store::WarehouseWrite::BudgetReached => Some(WriteTableFile::StoreFull),
        // The table went away between the two guards: its storage went with it, so
        // the write stored nothing and the handler answers about the absence
        // rather than reporting a write it did not make.
        tables_store::WarehouseWrite::NoSuchStorage => None,
    }
}

/// The file a table holds at `key` under `warehouse_location`, and `None` for a
/// key nothing stands at.
///
/// Two kinds of file stand under a warehouse location. One a WRITE put there
/// ([`write_table_file`]) is answered as the bytes it stored, since an object
/// write names the whole object. Otherwise the table's CURRENT metadata document
/// stands at the location the table is currently described by, rendered from the
/// record: a location the table's metadata no longer stands at names a file that
/// is not there any more, and a table nothing has written a metadata document for
/// has none at all.
fn held_file(
    table: &tables_store::Table,
    warehouse_location: &str,
    key: &str,
) -> Option<TableFile> {
    if let Some(stored) = table.warehouse_objects.get(key) {
        return Some(TableFile {
            etag: super::object_etag(&stored.body),
            content_type: stored.content_type.clone(),
            last_modified: stored.written_at,
            body: stored.body.clone(),
        });
    }
    if table.metadata_location.as_deref() != Some(format!("{warehouse_location}/{key}").as_str()) {
        return None;
    }
    let document = table.iceberg.as_ref()?.document();
    let body = ::serde_json::to_vec(&document).ok()?;
    Some(TableFile {
        etag: super::object_etag(&body),
        content_type: METADATA_DOCUMENT_CONTENT_TYPE.to_string(),
        last_modified: table.last_changed_at(),
        body,
    })
}

/// The sentence a caller that may not perform `operation` on the addressed
/// table's data is refused with, and `None` for one that may.
///
/// A table bucket's storage is never public, so a request presenting no
/// credential at all speaks for nobody and is refused; one that presents a
/// credential is decided by the service that OWNS the table, against the
/// permission the action takes and the policies in force on the table and on the
/// table bucket holding it.
///
/// Asked with NO store guard of either service held, as that decision requires:
/// it reads the calling principal and the documents in force on it out of the STS
/// and IAM stores.
fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    addressed: &AddressedTable,
    operation: &str,
) -> Option<String> {
    if super::request_is_anonymous(ctx.parts()) {
        return Some(super::ACCESS_DENIED_MESSAGE.to_string());
    }
    tables_store::authorization::refusal(
        engine,
        ctx,
        operation,
        &addressed.table_arn,
        &addressed.policies,
    )
}

/// The resource-based document in force on the table bucket that holds `table`,
/// when it carries one: a table's permission is decided against its own policy
/// and the policy of the bucket holding it together, which is the pair every
/// operation of that service decides on.
fn bucket_policy(
    store: &tables_store::ComAmazonawsS3tablesS3tablebucketsState,
    table: &tables_store::Table,
) -> Option<String> {
    store
        .table_buckets
        .values()
        .find(|bucket| bucket.bucket_id == table.table_bucket_id)
        .and_then(|bucket| bucket.policy.clone())
}

/// The table a request addressed, and what the decision about that request is
/// taken from, held while the guard is given up so the authorization decision is
/// taken with no store locked.
#[derive(Debug, Clone)]
struct AddressedTable {
    /// The location the table's files stand under — the table's own
    /// `warehouseLocation`.
    warehouse_location: String,
    /// The ARN of the table, which is the resource the decision is about.
    table_arn: String,
    /// Every resource-based document in force on it: the table's own and the one
    /// the table bucket holding it carries.
    policies: Vec<String>,
}
