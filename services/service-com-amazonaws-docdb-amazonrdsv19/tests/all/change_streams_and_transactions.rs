// SPDX-License-Identifier: CC0-1.0

//! The CHANGES a cluster publishes and the TRANSACTIONS one session runs, over a cluster's own
//! data plane.
//!
//! Two rules, one per test below.
//!
//! A CHANGE STREAM is a cursor over the changes a cluster's collections are undergoing: it
//! delivers every change committed to the namespaces it covers, in the order they were
//! committed, and it stays open over a collection that is not changing. A namespace publishes
//! its changes once `modifyChangeStreams` has turned them on for it, which
//! `$listChangeStreams` reports back.
//!
//! A TRANSACTION's writes are invisible to every reader outside it until it commits, and an
//! abort discards them: a transaction reads the documents as of the instant it started plus its
//! own writes, and its commit lands exactly the writes it took, in the order it took them.
//!
//! The tables below span what each rule generalises over: for the stream, which operation the
//! change was (insert, update, delete, drop), which SCOPE it was opened over (one collection,
//! a whole database), what it delivers beside the change (`fullDocument`), whether a stage
//! after `$changeStream` filters it, and whether it was resumed from a token it was handed; for
//! the transaction, which writes it took, how it ended (commit, abort), how many statements it
//! carried, and who reads — a second session on the cluster, or the transaction itself.
//!
//! Every assertion goes over a real connection to the address the control plane published for
//! the cluster; nothing reaches into the service's state.

use ::bson::{doc, Bson, Document};

use crate::cluster_endpoint_own_address::{published, session_on};
use crate::cluster_lifecycle::{let_the_clock_catch_up, ClusterUnderTest, Docdb};
use crate::instance_data_plane::{code, ok, Session};

/// The master user a cluster under test is created with.
const MASTER_USERNAME: &str = "streamadmin";

/// Its password, which only this test and the credential derived from it ever see.
const MASTER_PASSWORD: &str = "a-Secret-73";

/// The database the rows below read and write.
const DATABASE: &str = "shop";

/// The database a server command — turning change streams on, committing a transaction — is
/// sent to.
const ADMIN: &str = "admin";

/// A cluster with one member, its endpoints served in the clear, and the pair its control plane
/// published for it.
async fn cluster(docdb: &Docdb, case: &'static str, identifier: &'static str) -> (String, String) {
    let cluster = ClusterUnderTest {
        case,
        identifier,
        port: None,
        master_user: Some((MASTER_USERNAME, MASTER_PASSWORD)),
        plaintext: true,
    };
    cluster.create(docdb).await;
    cluster
        .create_member(docdb, &cluster.member(1), &[])
        .await;
    let_the_clock_catch_up();
    let (writer, _reader, port) = published(docdb, case, identifier).await;
    (writer, port)
}

/// An authenticated session on the published pair, which is what a client of the cluster opens.
async fn session(docdb: &Docdb, case: &str, host: &str, port: &str) -> Session {
    let mut session = session_on(docdb, case, host, port).await;
    let authenticated = session
        .authenticate(case, MASTER_USERNAME, MASTER_PASSWORD)
        .await;
    assert_eq!(
        ok(&authenticated),
        1.0,
        "case {case}: the master user must authenticate the session, got {authenticated:?}"
    );
    session
}

/// Send `command` and assert it was served, answering the reply.
async fn served(
    session: &mut Session,
    case: &str,
    what: &str,
    database: &str,
    command: Document,
) -> Document {
    let reply = session.command(case, database, command).await;
    assert_eq!(
        ok(&reply),
        1.0,
        "case {case}: {what} must be served, got {reply:?}"
    );
    reply
}

/// The documents of a reply's cursor batch.
fn batch(case: &str, what: &str, reply: &Document) -> Vec<Document> {
    let cursor = reply
        .get_document("cursor")
        .unwrap_or_else(|_| panic!("case {case}: {what} answers a cursor, got {reply:?}"));
    let batch = cursor
        .get_array("firstBatch")
        .or_else(|_| cursor.get_array("nextBatch"))
        .unwrap_or_else(|_| panic!("case {case}: {what} answers a batch, got {reply:?}"));
    batch
        .iter()
        .map(|value| match value {
            Bson::Document(document) => document.clone(),
            other => panic!("case {case}: {what} answers documents, got {other:?}"),
        })
        .collect()
}

/// The id of a reply's cursor.
fn cursor_id(case: &str, what: &str, reply: &Document) -> i64 {
    reply
        .get_document("cursor")
        .and_then(|cursor| cursor.get_i64("id"))
        .unwrap_or_else(|_| panic!("case {case}: {what} answers a cursor id, got {reply:?}"))
}

/// Read the events a change stream has for us, asking again until it has delivered `wanted` of
/// them or the stream has nothing left to give.
///
/// A batch that carries nothing is not the end of a stream — it stays open — so what ends the
/// loop is the events themselves, and a generous number of asks stands in for "the stream has
/// no more", never for a wait on the clock.
async fn drain(
    session: &mut Session,
    case: &str,
    cursor: i64,
    collection: &str,
    wanted: usize,
) -> Vec<Document> {
    let mut events: Vec<Document> = Vec::new();
    for _ask in 0..64 {
        if events.len() >= wanted {
            break;
        }
        let reply = served(
            session,
            case,
            "a getMore on the change stream",
            DATABASE,
            doc! { "getMore": cursor, "collection": collection },
        )
        .await;
        let delivered = batch(case, "a getMore on the change stream", &reply);
        assert_ne!(
            cursor_id(case, "a getMore on the change stream", &reply),
            0,
            "case {case}: a change stream's cursor stays open, got {reply:?}"
        );
        if delivered.is_empty() {
            break;
        }
        events.extend(delivered);
    }
    events
}

/// `(operationType, documentKey._id)` of an event, which is what its order is asserted on.
fn shape(event: &Document) -> (String, Option<Bson>) {
    (
        event
            .get_str("operationType")
            .unwrap_or_default()
            .to_string(),
        event
            .get_document("documentKey")
            .ok()
            .and_then(|key| key.get("_id").cloned()),
    )
}

#[tokio::test]
async fn a_change_stream_delivers_every_committed_change_in_order() {
    // RULE: a change stream delivers the changes committed to the namespaces it covers, in the
    // order they were committed, and its cursor stays open. The rows span the operation types,
    // the scope the stream was opened over, what it delivers beside the change and whether a
    // stage after `$changeStream` filters it.
    let docdb = Docdb::new();
    let case = "a stream over one collection";
    let (host, port) = cluster(&docdb, case, "stream-cluster").await;
    let mut writer = session(&docdb, case, &host, &port).await;

    // A namespace publishes its changes once this command turns them on, and
    // `$listChangeStreams` reads back exactly what it wrote.
    served(
        &mut writer,
        case,
        "modifyChangeStreams",
        ADMIN,
        doc! { "modifyChangeStreams": 1_i32, "database": DATABASE, "collection": "orders", "enable": true },
    )
    .await;
    let listed = served(
        &mut writer,
        case,
        "$listChangeStreams",
        ADMIN,
        doc! { "aggregate": 1_i32, "pipeline": [{ "$listChangeStreams": {} }], "cursor": {} },
    )
    .await;
    assert_eq!(
        batch(case, "$listChangeStreams", &listed),
        vec![doc! { "database": DATABASE, "collection": "orders", "status": "enabled" }],
        "case {case}: the namespaces that publish their changes must read back, got {listed:?}"
    );

    // The stream is opened BEFORE the writes, because it delivers what happens after it was
    // opened.
    let opened = served(
        &mut writer,
        case,
        "opening a change stream",
        DATABASE,
        doc! {
            "aggregate": "orders",
            "pipeline": [{ "$changeStream": { "fullDocument": "updateLookup" } }],
            "cursor": {},
        },
    )
    .await;
    let stream = cursor_id(case, "opening a change stream", &opened);
    assert!(
        stream != 0 && batch(case, "opening a change stream", &opened).is_empty(),
        "case {case}: a stream opens on an empty batch and an open cursor, got {opened:?}"
    );

    // The writes, in the order the stream must deliver them: one of each kind the stream
    // reports.
    served(
        &mut writer,
        case,
        "the insert",
        DATABASE,
        doc! { "insert": "orders", "documents": [{ "_id": 1_i32, "item": "widget", "quantity": 2_i32 }] },
    )
    .await;
    served(
        &mut writer,
        case,
        "a second insert",
        DATABASE,
        doc! { "insert": "orders", "documents": [{ "_id": 2_i32, "item": "cog", "quantity": 1_i32 }] },
    )
    .await;
    served(
        &mut writer,
        case,
        "the update",
        DATABASE,
        doc! {
            "update": "orders",
            "updates": [{
                "q": { "_id": 1_i32 },
                "u": { "$set": { "quantity": 5_i32, "spec": { "colour": "red" } }, "$unset": { "item": "" } },
            }],
        },
    )
    .await;
    served(
        &mut writer,
        case,
        "an update inside a document the first one added",
        DATABASE,
        doc! {
            "update": "orders",
            "updates": [{ "q": { "_id": 1_i32 }, "u": { "$set": { "spec.colour": "blue" } } }],
        },
    )
    .await;
    served(
        &mut writer,
        case,
        "the delete",
        DATABASE,
        doc! { "delete": "orders", "deletes": [{ "q": { "_id": 2_i32 }, "limit": 1_i32 }] },
    )
    .await;

    let events = drain(&mut writer, case, stream, "orders", 5).await;
    let order: Vec<(String, Option<Bson>)> = events.iter().map(shape).collect();
    assert_eq!(
        order,
        vec![
            ("insert".to_string(), Some(Bson::Int32(1))),
            ("insert".to_string(), Some(Bson::Int32(2))),
            ("update".to_string(), Some(Bson::Int32(1))),
            ("update".to_string(), Some(Bson::Int32(1))),
            ("delete".to_string(), Some(Bson::Int32(2))),
        ],
        "case {case}: the stream must deliver the changes in commit order, got {events:?}"
    );

    // What each event carries, one row per operation type.
    let inserted = &events[0];
    assert_eq!(
        inserted.get_document("fullDocument").ok().cloned(),
        Some(doc! { "_id": 1_i32, "item": "widget", "quantity": 2_i32 }),
        "case {case}: an insert carries the document it added, got {inserted:?}"
    );
    assert_eq!(
        inserted
            .get_document("ns")
            .ok()
            .map(|namespace| (namespace.get_str("db").unwrap_or_default().to_string(),
                namespace.get_str("coll").unwrap_or_default().to_string())),
        Some((DATABASE.to_string(), "orders".to_string())),
        "case {case}: every event names the namespace it happened in, got {inserted:?}"
    );
    assert!(
        inserted.get("clusterTime").is_some() && inserted.get_document("_id").is_ok(),
        "case {case}: every event carries its time and its resume token, got {inserted:?}"
    );
    let updated = &events[2];
    let description = updated
        .get_document("updateDescription")
        .unwrap_or_else(|_| panic!("case {case}: an update carries what it changed, got {updated:?}"));
    assert_eq!(
        description.get_document("updatedFields").ok().cloned(),
        Some(doc! { "quantity": 5_i32, "spec": { "colour": "red" } }),
        "case {case}: a field an update set carries the value it was set to, got {description:?}"
    );
    assert_eq!(
        description.get_array("removedFields").ok().cloned(),
        Some(vec![Bson::String("item".to_string())]),
        "case {case}: the fields an update unset are reported too, got {description:?}"
    );
    // A change INSIDE a document the collection already held names the field by its PATH, which
    // is what tells a client which field changed rather than which document held it.
    let nested = &events[3];
    assert_eq!(
        nested
            .get_document("updateDescription")
            .and_then(|description| description.get_document("updatedFields").cloned())
            .ok(),
        Some(doc! { "spec.colour": "blue" }),
        "case {case}: a nested field an update set is named by its path, got {nested:?}"
    );
    assert_eq!(
        nested.get_document("fullDocument").ok().cloned(),
        Some(doc! { "_id": 1_i32, "quantity": 5_i32, "spec": { "colour": "blue" } }),
        "case {case}: a stream asked for the document as it is now carries it, got {nested:?}"
    );
    let deleted = &events[4];
    assert!(
        deleted.get("fullDocument").is_none(),
        "case {case}: a delete leaves only the key of the document that is gone, got {deleted:?}"
    );

    // RESUMING from a token the stream handed over delivers the changes after that one, and
    // nothing before it.
    let token = events[1]
        .get_document("_id")
        .unwrap_or_else(|_| panic!("case {case}: every event carries a resume token"))
        .clone();
    let resumed = served(
        &mut writer,
        case,
        "resuming a change stream",
        DATABASE,
        doc! {
            "aggregate": "orders",
            "pipeline": [{ "$changeStream": { "resumeAfter": token } }],
            "cursor": {},
        },
    )
    .await;
    let resumed_cursor = cursor_id(case, "resuming a change stream", &resumed);
    let mut after: Vec<Document> = batch(case, "resuming a change stream", &resumed);
    after.extend(drain(&mut writer, case, resumed_cursor, "orders", 3).await);
    assert_eq!(
        after.iter().map(shape).collect::<Vec<(String, Option<Bson>)>>(),
        vec![
            ("update".to_string(), Some(Bson::Int32(1))),
            ("update".to_string(), Some(Bson::Int32(1))),
            ("delete".to_string(), Some(Bson::Int32(2))),
        ],
        "case {case}: a resumed stream carries on after the token it was given, got {after:?}"
    );

    // A stage AFTER `$changeStream` is run over the events, which is how a client narrows a
    // stream to the operations it cares about.
    let filtered = served(
        &mut writer,
        case,
        "a filtered change stream",
        DATABASE,
        doc! {
            "aggregate": "orders",
            "pipeline": [
                { "$changeStream": { "resumeAfter": events[0].get_document("_id").expect("a token").clone() } },
                { "$match": { "operationType": "delete" } },
            ],
            "cursor": {},
        },
    )
    .await;
    let filtered_cursor = cursor_id(case, "a filtered change stream", &filtered);
    let mut narrowed: Vec<Document> = batch(case, "a filtered change stream", &filtered);
    narrowed.extend(drain(&mut writer, case, filtered_cursor, "orders", 1).await);
    assert_eq!(
        narrowed.iter().map(shape).collect::<Vec<(String, Option<Bson>)>>(),
        vec![("delete".to_string(), Some(Bson::Int32(2)))],
        "case {case}: the stages after $changeStream run over its events, got {narrowed:?}"
    );

    // A namespace nothing turned change streams on for publishes nothing, however much is
    // written to it — which is what makes `modifyChangeStreams` the record it is.
    let quiet = served(
        &mut writer,
        case,
        "a stream over a namespace that publishes nothing",
        DATABASE,
        doc! { "aggregate": "invoices", "pipeline": [{ "$changeStream": {} }], "cursor": {} },
    )
    .await;
    let quiet_cursor = cursor_id(case, "a quiet change stream", &quiet);
    served(
        &mut writer,
        case,
        "a write to the quiet namespace",
        DATABASE,
        doc! { "insert": "invoices", "documents": [{ "_id": 9_i32 }] },
    )
    .await;
    assert_eq!(
        drain(&mut writer, case, quiet_cursor, "invoices", 1).await,
        Vec::<Document>::new(),
        "case {case}: a namespace nothing enabled publishes no change"
    );
}

#[tokio::test]
async fn a_stream_over_a_whole_database_covers_every_collection_it_publishes() {
    // RULE, over the SCOPE a stream is opened with: a stream over a whole database covers every
    // collection of it that publishes its changes, and one turned on for a database covers the
    // collections it holds — including ones created after it was turned on.
    let docdb = Docdb::new();
    let case = "a stream over a database";
    let (host, port) = cluster(&docdb, case, "scope-cluster").await;
    let mut writer = session(&docdb, case, &host, &port).await;
    served(
        &mut writer,
        case,
        "modifyChangeStreams over a whole database",
        ADMIN,
        doc! { "modifyChangeStreams": 1_i32, "database": DATABASE, "collection": "", "enable": true },
    )
    .await;
    let opened = served(
        &mut writer,
        case,
        "opening a database-wide change stream",
        DATABASE,
        doc! { "aggregate": 1_i32, "pipeline": [{ "$changeStream": {} }], "cursor": {} },
    )
    .await;
    let stream = cursor_id(case, "opening a database-wide change stream", &opened);
    for collection in ["orders", "invoices"] {
        served(
            &mut writer,
            case,
            "a write to one of the database's collections",
            DATABASE,
            doc! { "insert": collection, "documents": [{ "_id": 1_i32, "where": collection }] },
        )
        .await;
    }
    // A collection of ANOTHER database is outside the scope, so nothing of it is delivered.
    served(
        &mut writer,
        case,
        "a write to another database",
        "warehouse",
        doc! { "insert": "orders", "documents": [{ "_id": 1_i32 }] },
    )
    .await;
    let events = drain(&mut writer, case, stream, "orders", 2).await;
    let namespaces: Vec<String> = events
        .iter()
        .filter_map(|event| event.get_document("ns").ok())
        .map(|namespace| {
            format!(
                "{}.{}",
                namespace.get_str("db").unwrap_or_default(),
                namespace.get_str("coll").unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(
        namespaces,
        vec![
            format!("{DATABASE}.orders"),
            format!("{DATABASE}.invoices")
        ],
        "case {case}: a database-wide stream covers its own collections and no others, got \
         {events:?}"
    );

    // Turning a namespace back OFF stops it publishing: the record is what decides, not the
    // stream that was already open.
    served(
        &mut writer,
        case,
        "modifyChangeStreams turning the database off",
        ADMIN,
        doc! { "modifyChangeStreams": 1_i32, "database": DATABASE, "collection": "", "enable": false },
    )
    .await;
    served(
        &mut writer,
        case,
        "a write after the stream was turned off",
        DATABASE,
        doc! { "insert": "orders", "documents": [{ "_id": 2_i32 }] },
    )
    .await;
    assert_eq!(
        drain(&mut writer, case, stream, "orders", 1).await,
        Vec::<Document>::new(),
        "case {case}: a namespace that no longer publishes delivers nothing"
    );
}

#[tokio::test]
async fn a_transaction_s_writes_are_invisible_until_it_commits() {
    // RULE: the writes a transaction takes are invisible to every reader outside it until it
    // commits, and an abort discards them. The rows span which writes the transaction took
    // (insert, update, delete), how it ended (commit, abort) and who reads — a second session
    // on the cluster, and the transaction itself.
    let docdb = Docdb::new();
    let case = "a committed transaction and an aborted one";
    let (host, port) = cluster(&docdb, case, "transaction-cluster").await;
    let mut inside = session(&docdb, case, &host, &port).await;
    let mut outside = session(&docdb, case, &host, &port).await;

    // What the transaction reads as of the instant it starts.
    served(
        &mut inside,
        case,
        "the documents the transaction starts over",
        DATABASE,
        doc! {
            "insert": "accounts",
            "documents": [
                { "_id": "ada", "balance": 100_i32 },
                { "_id": "bob", "balance": 50_i32 },
                { "_id": "cyd", "balance": 10_i32 },
            ],
        },
    )
    .await;

    let lsid = doc! { "id": ::bson::Binary {
        subtype: ::bson::spec::BinarySubtype::Uuid,
        bytes: (1_u8..=16).collect(),
    } };

    /// How many accounts a session sees with a balance of `balance`.
    async fn balances(session: &mut Session, case: &str, what: &str) -> Vec<Document> {
        let reply = served(
            session,
            case,
            what,
            DATABASE,
            doc! { "find": "accounts", "filter": {}, "sort": { "_id": 1_i32 } },
        )
        .await;
        batch(case, what, &reply)
    }

    let before = balances(&mut outside, case, "the read before the transaction").await;

    // The transaction: three writes of different kinds, each carrying the session and number
    // it belongs to, the first of them starting it.
    served(
        &mut inside,
        case,
        "the update that starts the transaction",
        DATABASE,
        doc! {
            "update": "accounts",
            "updates": [{ "q": { "_id": "ada" }, "u": { "$inc": { "balance": -40_i32 } } }],
            "lsid": lsid.clone(),
            "txnNumber": 1_i64,
            "startTransaction": true,
            "autocommit": false,
        },
    )
    .await;
    served(
        &mut inside,
        case,
        "an insert inside the transaction",
        DATABASE,
        doc! {
            "insert": "accounts",
            "documents": [{ "_id": "dee", "balance": 40_i32 }],
            "lsid": lsid.clone(),
            "txnNumber": 1_i64,
            "autocommit": false,
        },
    )
    .await;
    served(
        &mut inside,
        case,
        "a delete inside the transaction",
        DATABASE,
        doc! {
            "delete": "accounts",
            "deletes": [{ "q": { "_id": "cyd" }, "limit": 1_i32 }],
            "lsid": lsid.clone(),
            "txnNumber": 1_i64,
            "autocommit": false,
        },
    )
    .await;

    // The transaction reads its OWN writes.
    let within = served(
        &mut inside,
        case,
        "a read inside the transaction",
        DATABASE,
        doc! {
            "find": "accounts",
            "filter": {},
            "sort": { "_id": 1_i32 },
            "lsid": lsid.clone(),
            "txnNumber": 1_i64,
            "autocommit": false,
        },
    )
    .await;
    assert_eq!(
        batch(case, "a read inside the transaction", &within)
            .iter()
            .map(|account| (
                account.get_str("_id").unwrap_or_default().to_string(),
                account.get_i32("balance").unwrap_or_default()
            ))
            .collect::<Vec<(String, i32)>>(),
        vec![
            ("ada".to_string(), 60),
            ("bob".to_string(), 50),
            ("dee".to_string(), 40)
        ],
        "case {case}: a transaction reads the documents as of its start plus its own writes, \
         got {within:?}"
    );

    // And every reader OUTSIDE it sees nothing of them while it is open.
    assert_eq!(
        balances(&mut outside, case, "the read while the transaction is open").await,
        before,
        "case {case}: an open transaction's writes are invisible outside it"
    );

    // A command naming a transaction nothing is running is refused rather than served outside
    // one.
    let orphaned = inside
        .command(
            case,
            DATABASE,
            doc! {
                "find": "accounts",
                "filter": {},
                "lsid": lsid.clone(),
                "txnNumber": 7_i64,
                "autocommit": false,
            },
        )
        .await;
    assert_eq!(
        (ok(&orphaned), code(&orphaned)),
        (0.0, 251),
        "case {case}: a command naming no in-progress transaction must be refused, got \
         {orphaned:?}"
    );
    // And a command the engine does not run inside a transaction is refused by name.
    let ddl = inside
        .command(
            case,
            DATABASE,
            doc! {
                "create": "ledger",
                "lsid": lsid.clone(),
                "txnNumber": 1_i64,
                "autocommit": false,
            },
        )
        .await;
    assert_eq!(
        (ok(&ddl), code(&ddl)),
        (0.0, 263),
        "case {case}: a command the engine does not run in a transaction must be refused, got \
         {ddl:?}"
    );

    // The commit lands exactly the writes the transaction took.
    served(
        &mut inside,
        case,
        "the commit",
        ADMIN,
        doc! {
            "commitTransaction": 1_i32,
            "lsid": lsid.clone(),
            "txnNumber": 1_i64,
            "autocommit": false,
        },
    )
    .await;
    assert_eq!(
        balances(&mut outside, case, "the read after the commit").await
            .iter()
            .map(|account| (
                account.get_str("_id").unwrap_or_default().to_string(),
                account.get_i32("balance").unwrap_or_default()
            ))
            .collect::<Vec<(String, i32)>>(),
        vec![
            ("ada".to_string(), 60),
            ("bob".to_string(), 50),
            ("dee".to_string(), 40)
        ],
        "case {case}: a committed transaction's writes are what every reader sees"
    );

    // An ABORTED transaction leaves nothing behind, whatever it wrote.
    served(
        &mut inside,
        case,
        "the insert that starts the second transaction",
        DATABASE,
        doc! {
            "insert": "accounts",
            "documents": [{ "_id": "eve", "balance": 5_i32 }],
            "lsid": lsid.clone(),
            "txnNumber": 2_i64,
            "startTransaction": true,
            "autocommit": false,
        },
    )
    .await;
    served(
        &mut inside,
        case,
        "a delete inside the second transaction",
        DATABASE,
        doc! {
            "delete": "accounts",
            "deletes": [{ "q": { "_id": "ada" }, "limit": 1_i32 }],
            "lsid": lsid.clone(),
            "txnNumber": 2_i64,
            "autocommit": false,
        },
    )
    .await;
    served(
        &mut inside,
        case,
        "the abort",
        ADMIN,
        doc! {
            "abortTransaction": 1_i32,
            "lsid": lsid.clone(),
            "txnNumber": 2_i64,
            "autocommit": false,
        },
    )
    .await;
    let after_abort = balances(&mut outside, case, "the read after the abort").await;
    assert_eq!(
        after_abort
            .iter()
            .map(|account| account.get_str("_id").unwrap_or_default().to_string())
            .collect::<Vec<String>>(),
        vec!["ada".to_string(), "bob".to_string(), "dee".to_string()],
        "case {case}: an abort discards every write its transaction took, got {after_abort:?}"
    );
    // A command inside a transaction that has been aborted is refused, because that
    // transaction's number is done.
    let after = inside
        .command(
            case,
            DATABASE,
            doc! {
                "find": "accounts",
                "filter": {},
                "lsid": lsid.clone(),
                "txnNumber": 2_i64,
                "autocommit": false,
            },
        )
        .await;
    assert_eq!(
        (ok(&after), code(&after)),
        (0.0, 251),
        "case {case}: an aborted transaction serves nothing more, got {after:?}"
    );
}

#[tokio::test]
async fn a_transaction_publishes_its_changes_when_it_commits() {
    // RULE, where the two meet: a transaction's writes reach a change stream at the instant it
    // COMMITS, in the order it took them — a stream is a cursor over what has been committed,
    // so an open transaction's writes are no more visible to it than to any other reader, and
    // an aborted one's never are.
    let docdb = Docdb::new();
    let case = "a transaction and a stream over its collection";
    let (host, port) = cluster(&docdb, case, "committed-cluster").await;
    let mut inside = session(&docdb, case, &host, &port).await;
    let mut watcher = session(&docdb, case, &host, &port).await;
    served(
        &mut watcher,
        case,
        "modifyChangeStreams",
        ADMIN,
        doc! { "modifyChangeStreams": 1_i32, "database": DATABASE, "collection": "ledger", "enable": true },
    )
    .await;
    let opened = served(
        &mut watcher,
        case,
        "opening a change stream",
        DATABASE,
        doc! { "aggregate": "ledger", "pipeline": [{ "$changeStream": {} }], "cursor": {} },
    )
    .await;
    let stream = cursor_id(case, "opening a change stream", &opened);

    let lsid = doc! { "id": ::bson::Binary {
        subtype: ::bson::spec::BinarySubtype::Uuid,
        bytes: (17_u8..=32).collect(),
    } };
    for (at, entry) in ["first", "second"].iter().enumerate() {
        let mut command = doc! {
            "insert": "ledger",
            "documents": [{ "_id": i32::try_from(at).unwrap_or_default(), "entry": *entry }],
            "lsid": lsid.clone(),
            "txnNumber": 1_i64,
            "autocommit": false,
        };
        if at == 0 {
            command.insert("startTransaction", true);
        }
        served(&mut inside, case, "a write inside the transaction", DATABASE, command).await;
    }
    // Nothing is published while the transaction is open.
    assert_eq!(
        drain(&mut watcher, case, stream, "ledger", 1).await,
        Vec::<Document>::new(),
        "case {case}: an open transaction publishes no change"
    );
    served(
        &mut inside,
        case,
        "the commit",
        ADMIN,
        doc! {
            "commitTransaction": 1_i32,
            "lsid": lsid.clone(),
            "txnNumber": 1_i64,
            "autocommit": false,
        },
    )
    .await;
    let events = drain(&mut watcher, case, stream, "ledger", 2).await;
    assert_eq!(
        events.iter().map(shape).collect::<Vec<(String, Option<Bson>)>>(),
        vec![
            ("insert".to_string(), Some(Bson::Int32(0))),
            ("insert".to_string(), Some(Bson::Int32(1))),
        ],
        "case {case}: a commit publishes the transaction's writes in the order it took them, \
         got {events:?}"
    );
}
