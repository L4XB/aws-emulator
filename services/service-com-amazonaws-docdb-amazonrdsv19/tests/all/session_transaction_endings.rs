// SPDX-License-Identifier: CC0-1.0

//! How a session's TRANSACTION ends, and what the number it used serves afterwards — over a
//! cluster's own data plane, with a change stream watching the collection it wrote.
//!
//! THE RULE: a transaction number of a logical session is in progress from the command that
//! starts it until the one that ends it; while it is open its writes are visible to that session
//! alone, a commit lands all of them at once and an abort discards all of them. Once the number
//! has ended, the only command it still serves is the commit of a transaction that COMMITTED —
//! the retry a client that lost its reply sends — and every other command naming it is refused
//! as naming no transaction in progress, as is any command naming a number the session has
//! already moved past.
//!
//! A change stream is the second reader every row is checked against: a namespace publishes its
//! changes once `modifyChangeStreams` has turned them on for it — which it may be before the
//! namespace holds anything — and what reaches the stream is what was COMMITTED, in the order it
//! was committed, so an aborted transaction publishes nothing.
//!
//! The rows below span what the rule generalises over: how the transaction ended (commit,
//! abort), which command follows it (a read, a write, a commit, an abort, a command naming an
//! older number), which write forms it took (`$inc`, `$set`, an insert, a delete, an upsert),
//! how many statements it carried, and who reads — the session itself, another session, or the
//! change stream.
//!
//! Every assertion goes over a real connection to the address the control plane published for
//! the cluster; nothing reaches into the service's state.

use std::time::{Duration, Instant};

use ::bson::{doc, Bson, Document};

use crate::cluster_endpoint_own_address::{published, session_on};
use crate::cluster_lifecycle::{text, ClusterUnderTest, Docdb};
use crate::instance_data_plane::{code, ok, Session};

/// The master user the cluster under test is created with.
const MASTER_USERNAME: &str = "ledgeradmin";

/// Its password, which only this test and the credential derived from it ever see.
const MASTER_PASSWORD: &str = "a-Secret-67";

/// The database the rows below read and write.
const DATABASE: &str = "bank";

/// The collection they read and write.
const COLLECTION: &str = "accounts";

/// The database a server command — turning change streams on, ending a transaction — is sent to.
const ADMIN: &str = "admin";

/// The error code a command naming no in-progress transaction is refused with, and the name of
/// the class it belongs to.
const NO_SUCH_TRANSACTION: (i32, &str) = (251, "NoSuchTransaction");

/// The error code a command naming a transaction number the session has moved past is refused
/// with.
const TRANSACTION_TOO_OLD: (i32, &str) = (225, "TransactionTooOld");

/// How long [`poll_until_available`] keeps looking: far longer than the window the service owes
/// a new resource, so a loaded or slow host cannot decide the outcome.
const AVAILABLE_DEADLINE: Duration = Duration::from_secs(60);

/// Describe `instance` until the service reports it `available`.
///
/// A new member is created `creating` and the clock owes it `available`; the service never
/// sleeps for that, so a test that needs the settled member looks again until the CONDITION
/// holds rather than waiting a fixed time.
async fn poll_until_available(docdb: &Docdb, case: &str, instance: &str) {
    let deadline = Instant::now() + AVAILABLE_DEADLINE;
    loop {
        let xml = docdb
            .ok(case, "DescribeDBInstances", &[("DBInstanceIdentifier", instance)])
            .await;
        if text(&xml, "DBInstanceStatus") == "available" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: {instance} never reached `available`, last answer {xml}"
        );
        // Inside the poll loop: look again shortly rather than spinning the CPU. Each test runs
        // on its own thread, so blocking it is harmless.
        std::thread::sleep(Duration::from_millis(10));
    }
}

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
    let member = cluster.member(1);
    cluster.create_member(docdb, &member, &[]).await;
    poll_until_available(docdb, case, &member).await;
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

/// Send `command` and assert it was refused with `(code, codeName)`.
async fn refused(
    session: &mut Session,
    case: &str,
    what: &str,
    database: &str,
    command: Document,
    expected: (i32, &str),
) {
    let reply = session.command(case, database, command).await;
    assert_eq!(
        (ok(&reply), code(&reply), reply.get_str("codeName").ok()),
        (0.0, expected.0, Some(expected.1)),
        "case {case}: {what} must be refused with {expected:?}, got {reply:?}"
    );
}

/// `command` with the session, transaction number and `autocommit: false` that place it inside a
/// transaction — and `startTransaction` where it is the command that opens one.
fn inside_transaction(
    mut command: Document,
    lsid: &Document,
    number: i64,
    starting: bool,
) -> Document {
    command.insert("lsid", lsid.clone());
    command.insert("txnNumber", number);
    command.insert("autocommit", false);
    if starting {
        command.insert("startTransaction", true);
    }
    command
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

/// The balances the collection holds, as `(id, balance)` ordered by id — read either inside a
/// transaction or outside every one of them, which is the difference the rows turn on.
async fn balances(
    session: &mut Session,
    case: &str,
    what: &str,
    transaction: Option<(&Document, i64)>,
) -> Vec<(String, f64)> {
    let mut command = doc! { "find": COLLECTION, "filter": {}, "sort": { "_id": 1_i32 } };
    if let Some((lsid, number)) = transaction {
        command = inside_transaction(command, lsid, number, false);
    }
    let reply = served(session, case, what, DATABASE, command).await;
    batch(case, what, &reply)
        .iter()
        .map(|account| {
            let balance = match account.get("balance") {
                Some(Bson::Int32(value)) => f64::from(*value),
                Some(Bson::Int64(value)) => *value as f64,
                Some(Bson::Double(value)) => *value,
                other => panic!("case {case}: {what} answers a numeric balance, got {other:?}"),
            };
            (
                account.get_str("_id").unwrap_or_default().to_string(),
                balance,
            )
        })
        .collect()
}

/// Read the events the change stream has for us, asking again until it has delivered `wanted` of
/// them or the stream has nothing left to give.
///
/// A batch that carries nothing is not the end of a stream — it stays open — so what ends the
/// loop is the events themselves, and a generous number of asks stands in for "the stream has no
/// more", never for a wait on the clock.
async fn drain(session: &mut Session, case: &str, cursor: i64, wanted: usize) -> Vec<Document> {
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
            doc! { "getMore": cursor, "collection": COLLECTION },
        )
        .await;
        let delivered = batch(case, "a getMore on the change stream", &reply);
        if delivered.is_empty() {
            break;
        }
        events.extend(delivered);
    }
    events
}

/// `(operationType, documentKey._id)` of an event, which is what the committed order is asserted
/// on.
fn shape(event: &Document) -> (String, Option<Bson>) {
    (
        event.get_str("operationType").unwrap_or_default().to_string(),
        event
            .get_document("documentKey")
            .ok()
            .and_then(|key| key.get("_id").cloned()),
    )
}

/// Every command a transaction number serves once it has ENDED, one row each: a read, a write, an
/// abort and a commit. `commit_again` is what the commit is answered with — `None` where it is
/// served, which is the one command a COMMITTED number still takes.
async fn probe_the_ended_number(
    session: &mut Session,
    case: &str,
    ending: &str,
    lsid: &Document,
    number: i64,
    commit_again: Option<(i32, &str)>,
) {
    let rows: [(&str, &str, Document); 3] = [
        (
            "a read",
            DATABASE,
            doc! { "find": COLLECTION, "filter": {} },
        ),
        (
            "a write",
            DATABASE,
            doc! {
                "update": COLLECTION,
                "updates": [{ "q": { "_id": "ada" }, "u": { "$inc": { "balance": 1_i32 } } }],
            },
        ),
        ("an abort", ADMIN, doc! { "abortTransaction": 1_i32 }),
    ];
    for (what, database, command) in rows {
        refused(
            session,
            case,
            &format!("{what} naming the transaction {ending} ended"),
            database,
            inside_transaction(command, lsid, number, false),
            NO_SUCH_TRANSACTION,
        )
        .await;
    }
    let commit = inside_transaction(doc! { "commitTransaction": 1_i32 }, lsid, number, false);
    match commit_again {
        None => {
            served(
                session,
                case,
                &format!("the commit of the transaction {ending} ended, sent again"),
                ADMIN,
                commit,
            )
            .await;
        }
        Some(expected) => {
            refused(
                session,
                case,
                &format!("a commit of the transaction {ending} ended"),
                ADMIN,
                commit,
                expected,
            )
            .await;
        }
    }
}

#[tokio::test]
async fn a_transaction_number_serves_nothing_but_its_own_commit_once_it_has_ended() {
    let docdb = Docdb::new();
    let case = "one session's transactions over a watched ledger";
    let (host, port) = cluster(&docdb, case, "ledger-cluster").await;
    let mut inside = session(&docdb, case, &host, &port).await;
    let mut outside = session(&docdb, case, &host, &port).await;

    // A namespace is turned on BEFORE it holds anything: what the command records is the
    // namespace, not a collection that has to exist for it.
    served(
        &mut outside,
        case,
        "modifyChangeStreams over a collection that does not exist yet",
        ADMIN,
        doc! {
            "modifyChangeStreams": 1_i32,
            "database": DATABASE,
            "collection": COLLECTION,
            "enable": true,
        },
    )
    .await;
    served(
        &mut outside,
        case,
        "the accounts the transactions below move money between",
        DATABASE,
        doc! {
            "insert": COLLECTION,
            "documents": [
                { "_id": "ada", "balance": 100_i32 },
                { "_id": "bob", "balance": 40_i32 },
            ],
        },
    )
    .await;
    let opened = served(
        &mut outside,
        case,
        "opening a change stream over the collection",
        DATABASE,
        doc! {
            "aggregate": COLLECTION,
            "pipeline": [{ "$changeStream": { "fullDocument": "updateLookup" } }],
            "cursor": {},
        },
    )
    .await;
    let stream = opened
        .get_document("cursor")
        .and_then(|cursor| cursor.get_i64("id"))
        .unwrap_or_else(|_| panic!("case {case}: the stream answers a cursor id, got {opened:?}"));
    assert_ne!(
        stream, 0,
        "case {case}: a change stream's cursor stays open, got {opened:?}"
    );

    let lsid = doc! { "id": ::bson::Binary {
        subtype: ::bson::spec::BinarySubtype::Uuid,
        bytes: (41_u8..=56).collect(),
    } };
    let before = balances(&mut outside, case, "the read before any transaction", None).await;
    assert_eq!(
        before,
        vec![("ada".to_string(), 100.0), ("bob".to_string(), 40.0)],
        "case {case}: the ledger starts at what the seeding insert wrote"
    );

    // The FIRST transaction: two statements of different write forms, ended by a commit.
    served(
        &mut inside,
        case,
        "the $inc that starts the first transaction",
        DATABASE,
        inside_transaction(
            doc! {
                "update": COLLECTION,
                "updates": [{ "q": { "_id": "ada" }, "u": { "$inc": { "balance": -25_i32 } } }],
            },
            &lsid,
            1,
            true,
        ),
    )
    .await;
    served(
        &mut inside,
        case,
        "the insert inside the first transaction",
        DATABASE,
        inside_transaction(
            doc! { "insert": COLLECTION, "documents": [{ "_id": "cyd", "balance": 25_i32 }] },
            &lsid,
            1,
            false,
        ),
    )
    .await;
    assert_eq!(
        balances(
            &mut inside,
            case,
            "the read inside the open transaction",
            Some((&lsid, 1))
        )
        .await,
        vec![
            ("ada".to_string(), 75.0),
            ("bob".to_string(), 40.0),
            ("cyd".to_string(), 25.0)
        ],
        "case {case}: a transaction reads the documents as of its start plus its own writes"
    );
    assert_eq!(
        balances(&mut outside, case, "the read beside the open transaction", None).await,
        before,
        "case {case}: another session sees nothing of an open transaction's writes"
    );
    assert_eq!(
        drain(&mut outside, case, stream, 1).await,
        Vec::<Document>::new(),
        "case {case}: an open transaction publishes no change"
    );
    served(
        &mut inside,
        case,
        "the commit of the first transaction",
        ADMIN,
        inside_transaction(doc! { "commitTransaction": 1_i32 }, &lsid, 1, false),
    )
    .await;
    let committed = vec![
        ("ada".to_string(), 75.0),
        ("bob".to_string(), 40.0),
        ("cyd".to_string(), 25.0),
    ];
    assert_eq!(
        balances(&mut outside, case, "the read after the commit", None).await,
        committed,
        "case {case}: a commit lands every write its transaction took"
    );
    let events = drain(&mut outside, case, stream, 2).await;
    assert_eq!(
        events.iter().map(shape).collect::<Vec<(String, Option<Bson>)>>(),
        vec![
            ("update".to_string(), Some(Bson::String("ada".to_string()))),
            ("insert".to_string(), Some(Bson::String("cyd".to_string()))),
        ],
        "case {case}: a commit publishes its writes in the order it took them, got {events:?}"
    );

    // A number ended by a COMMIT: every command but the commit itself is refused, and the commit
    // is served, because a client that lost the reply must be able to ask once more.
    probe_the_ended_number(&mut inside, case, "a commit", &lsid, 1, None).await;
    assert_eq!(
        balances(&mut outside, case, "the read after the probes", None).await,
        committed,
        "case {case}: probing an ended transaction number changes nothing"
    );

    // The SECOND transaction: three more write forms, ended by an abort.
    served(
        &mut inside,
        case,
        "the $set that starts the second transaction",
        DATABASE,
        inside_transaction(
            doc! {
                "update": COLLECTION,
                "updates": [{ "q": { "_id": "bob" }, "u": { "$set": { "balance": 0_i32 } } }],
            },
            &lsid,
            2,
            true,
        ),
    )
    .await;
    served(
        &mut inside,
        case,
        "the delete inside the second transaction",
        DATABASE,
        inside_transaction(
            doc! { "delete": COLLECTION, "deletes": [{ "q": { "_id": "cyd" }, "limit": 1_i32 }] },
            &lsid,
            2,
            false,
        ),
    )
    .await;
    served(
        &mut inside,
        case,
        "the upsert inside the second transaction",
        DATABASE,
        inside_transaction(
            doc! {
                "update": COLLECTION,
                "updates": [{
                    "q": { "_id": "dee" },
                    "u": { "$set": { "balance": 7_i32 } },
                    "upsert": true,
                }],
            },
            &lsid,
            2,
            false,
        ),
    )
    .await;
    assert_eq!(
        balances(
            &mut inside,
            case,
            "the read inside the second transaction",
            Some((&lsid, 2))
        )
        .await,
        vec![
            ("ada".to_string(), 75.0),
            ("bob".to_string(), 0.0),
            ("dee".to_string(), 7.0)
        ],
        "case {case}: a transaction reads its own $set, delete and upsert"
    );
    served(
        &mut inside,
        case,
        "the abort of the second transaction",
        ADMIN,
        inside_transaction(doc! { "abortTransaction": 1_i32 }, &lsid, 2, false),
    )
    .await;
    assert_eq!(
        balances(&mut outside, case, "the read after the abort", None).await,
        committed,
        "case {case}: an abort discards every write its transaction took"
    );
    assert_eq!(
        drain(&mut outside, case, stream, 1).await,
        Vec::<Document>::new(),
        "case {case}: an aborted transaction publishes no change"
    );

    // A number ended by an ABORT: the commit is refused with the rest, because there is nothing
    // left to land.
    probe_the_ended_number(
        &mut inside,
        case,
        "an abort",
        &lsid,
        2,
        Some(NO_SUCH_TRANSACTION),
    )
    .await;

    // The session carries on: a NEWER number starts cleanly over the documents the commit left.
    served(
        &mut inside,
        case,
        "the $inc that starts the third transaction",
        DATABASE,
        inside_transaction(
            doc! {
                "update": COLLECTION,
                "updates": [{ "q": { "_id": "ada" }, "u": { "$inc": { "balance": 5_i32 } } }],
            },
            &lsid,
            3,
            true,
        ),
    )
    .await;
    served(
        &mut inside,
        case,
        "the commit of the third transaction",
        ADMIN,
        inside_transaction(doc! { "commitTransaction": 1_i32 }, &lsid, 3, false),
    )
    .await;
    assert_eq!(
        balances(&mut outside, case, "the read after the third commit", None).await,
        vec![
            ("ada".to_string(), 80.0),
            ("bob".to_string(), 40.0),
            ("cyd".to_string(), 25.0)
        ],
        "case {case}: the transaction after an aborted one lands on the committed documents"
    );
    let last = drain(&mut outside, case, stream, 1).await;
    assert_eq!(
        last.iter().map(shape).collect::<Vec<(String, Option<Bson>)>>(),
        vec![("update".to_string(), Some(Bson::String("ada".to_string())))],
        "case {case}: the stream delivers the third commit and nothing of the abort, got {last:?}"
    );

    // And a command naming a number the session has moved PAST is refused as too old, whether or
    // not it asks to start one.
    for (what, starting) in [("a write", false), ("a start", true)] {
        refused(
            &mut inside,
            case,
            &format!("{what} naming an older transaction number"),
            DATABASE,
            inside_transaction(
                doc! {
                    "update": COLLECTION,
                    "updates": [{ "q": { "_id": "ada" }, "u": { "$inc": { "balance": 1_i32 } } }],
                },
                &lsid,
                1,
                starting,
            ),
            TRANSACTION_TOO_OLD,
        )
        .await;
    }
}
