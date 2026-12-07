// SPDX-License-Identifier: CC0-1.0

//! The MEMBERS of an `update` statement an elastic cluster's shard-key screening reads, and what
//! a statement whose member the shared command layer will not take as a document is answered
//! with.
//!
//! RULE: the shard-key screening of a sharded write reads a statement's `q` and `u` exactly as
//! the command layer that RUNS the statement reads them — an absent or null member as the empty
//! document, which that layer applies as the empty document too — and judges nothing about a
//! member carrying any other value, because that value is what the command itself is refused for
//! (`ok: 0`, `FailedToParse`, "<member> must be an object"). So one command gets one answer:
//! whether the collection is sharded decides which shard-key rules a statement is held to, never
//! whether a member the command layer refuses becomes a success carrying a shard-key write error
//! instead.
//!
//! The rows span what the rule generalises over: which member carries the value (`q`, `u`), what
//! it carries (an aggregation pipeline, a string, a number, a boolean, an array of values),
//! whether the statement upserts, whether the write can be replayed (a transaction number), and
//! whether the collection is sharded.
//!
//! Every assertion goes over a real socket the core opened for the cluster, dialled at the
//! address the control plane published; nothing reaches into the service's state.

use ::bson::{doc, Bson, Document};

use crate::cluster_mongo_data_plane::{
    errmsg, first_batch, member, ok, write_error_sentences, write_errors, Emulator, Session,
    ADMIN_PASSWORD, ADMIN_USER, SCRAM_SHA_1,
};

/// The database the suite's collections live in.
const DATABASE: &str = "shop";

/// The collection the suite shards, and the field it is sharded on.
const SHARDED: &str = "keyed";
const SHARD_KEY: &str = "tenant";

/// A collection of the same cluster nobody sharded, which the same statement is sent to.
const UNSHARDED: &str = "carts";

/// The code a command the endpoint could not read as the command it names is refused with, and
/// the name the engine publishes for it.
const FAILED_TO_PARSE: i32 = 9;
const FAILED_TO_PARSE_NAME: &str = "FailedToParse";

/// The sentence a change that would move a stored document's shard key is refused with on a write
/// the cluster cannot replay — fixed text carrying no part of the request.
const NOT_REPLAYABLE: &str = "Must run update to shard key field in a multi-statement \
                              transaction or with retryWrites: true.";

/// One row of the member table: the case, the member that carries the value, and the value it
/// carries.
type MemberRow = (&'static str, &'static str, Bson);

/// A cluster with `shop.keyed` sharded on `tenant` and a document in it, plus an unsharded
/// `shop.carts` holding one too, and an authenticated session on its endpoint.
async fn cluster_with_a_sharded_collection(emulator: &Emulator, case: &str, name: &str) -> Session {
    let created = emulator
        .create_cluster(case, name, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let endpoint = member(case, &created, "clusterEndpoint");
    let mut session = Session::open(emulator, case, &endpoint).await;
    session
        .authenticate(case, SCRAM_SHA_1, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let sharded = session
        .command(
            case,
            "admin",
            doc! { "shardCollection": format!("{DATABASE}.{SHARDED}"), "key": { SHARD_KEY: "hashed" } },
        )
        .await;
    assert_eq!(
        ok(&sharded),
        1.0,
        "case {case}: the collection under test must be sharded, got {sharded:?}"
    );
    for collection in [SHARDED, UNSHARDED] {
        let stored = session
            .command(
                case,
                DATABASE,
                doc! {
                    "insert": collection,
                    "documents": [ doc! { SHARD_KEY: "acme", "total": 1_i32 } ],
                },
            )
            .await;
        assert_eq!(
            stored.get_i32("n").ok(),
            Some(1),
            "case {case}: the document of {collection} must be stored, got {stored:?}"
        );
    }
    session
}

/// RULE: a statement whose `q` or `u` carries a value the command layer will not take as a
/// document is answered with that layer's refusal of the whole command — the same answer whether
/// the collection is sharded or not — and never with a shard-key write error of a successful
/// command.
#[::tokio::test(flavor = "multi_thread")]
async fn a_statement_member_that_is_no_document_is_refused_sharded_or_not() {
    let emulator = Emulator::new();
    let mut session =
        cluster_with_a_sharded_collection(&emulator, "statement members", "members-elastic").await;
    // What a driver or a shell may put in these members besides a document: an
    // aggregation-pipeline change (an array of stages, which the wire version this endpoint
    // publishes lets a driver send), and the scalars a malformed command carries.
    let rows: Vec<MemberRow> = vec![
        (
            "an aggregation-pipeline change",
            "u",
            Bson::Array(vec![Bson::Document(
                doc! { "$set": { "total": 2_i32 } },
            )]),
        ),
        ("a string change", "u", Bson::String("$set".to_string())),
        ("a number change", "u", Bson::Int32(7)),
        ("a boolean change", "u", Bson::Boolean(true)),
        (
            "an array filter",
            "q",
            Bson::Array(vec![Bson::Document(doc! { SHARD_KEY: "acme" })]),
        ),
        ("a string filter", "q", Bson::String(SHARD_KEY.to_string())),
        ("a number filter", "q", Bson::Double(3.5)),
    ];
    for (case, carrier, value) in rows {
        for upsert in [false, true] {
            for retryable in [false, true] {
                let case = format!("{case}, upsert {upsert}, retryable {retryable}");
                // Both members well formed, and then the one under test overwritten: whichever
                // it is, the command layer refuses the command for it.
                let mut statement = doc! {
                    "q": doc! { SHARD_KEY: "acme" },
                    "u": doc! { "$set": { "total": 2_i32 } },
                    "upsert": upsert,
                };
                statement.insert(carrier.to_string(), value.clone());
                let mut answers: Vec<Document> = Vec::new();
                for collection in [SHARDED, UNSHARDED] {
                    let mut command = doc! {
                        "update": collection,
                        "updates": [ Bson::Document(statement.clone()) ],
                    };
                    if retryable {
                        // What a driver sends a write it may send again under: the number that
                        // identifies it within its session.
                        command.insert("txnNumber", 1_i64);
                    }
                    let reply = session.command(&case, DATABASE, command).await;
                    assert_eq!(
                        ok(&reply),
                        0.0,
                        "case {case}: expected {collection} to refuse the command, got {reply:?}"
                    );
                    assert_eq!(
                        reply.get_i32("code").ok(),
                        Some(FAILED_TO_PARSE),
                        "case {case}: expected {collection} to answer the parse code \
                         {FAILED_TO_PARSE}, got {reply:?}"
                    );
                    assert_eq!(
                        reply.get_str("codeName").ok(),
                        Some(FAILED_TO_PARSE_NAME),
                        "case {case}: expected {collection} to answer the parse code name, got \
                         {reply:?}"
                    );
                    assert_eq!(
                        errmsg(&reply),
                        format!("{carrier} must be an object"),
                        "case {case}: expected {collection} to name the member that is no \
                         object, got {reply:?}"
                    );
                    assert_eq!(
                        write_errors(&reply),
                        Vec::new(),
                        "case {case}: expected {collection} to report no write error about a \
                         command it did not run, got {reply:?}"
                    );
                    answers.push(reply);
                }
                let sharded = &answers[0];
                let unsharded = &answers[1];
                assert_eq!(
                    sharded, unsharded,
                    "case {case}: expected the sharded collection to answer exactly as the \
                     unsharded one does, got {sharded:?} and {unsharded:?}"
                );
            }
        }
    }
    // Nothing was written: every document of either collection is the one the setup stored.
    for collection in [SHARDED, UNSHARDED] {
        let case = format!("after the refusals of {collection}");
        let found = session
            .command(&case, DATABASE, doc! { "find": collection })
            .await;
        let stored = first_batch(&case, &found);
        assert_eq!(
            stored.len(),
            1,
            "case {case}: expected the refused commands to have written nothing, got {stored:?}"
        );
        assert_eq!(
            stored[0].get_i32("total").ok(),
            Some(1),
            "case {case}: expected the stored document to be untouched, got {stored:?}"
        );
    }
}

/// RULE: an absent or null `u` is the EMPTY document the command layer applies — a whole-document
/// replacement — so a sharded collection holds it to the shard-key rule it breaks (it would leave
/// the stored document without the key it is distributed by, which only a replayable write may
/// do) and an unsharded collection applies it.
#[::tokio::test(flavor = "multi_thread")]
async fn an_absent_or_null_change_is_the_empty_replacement() {
    let emulator = Emulator::new();
    let mut session =
        cluster_with_a_sharded_collection(&emulator, "empty changes", "empty-elastic").await;
    // The two ways a statement carries no change at all, which the command layer reads the same.
    // Each row writes to a document of its own in the unsharded collection, selected by the value
    // it carries at the same field, so no row depends on what another one replaced.
    let rows: Vec<(&str, Option<Bson>, &str)> = vec![
        ("an absent change", None, "globex"),
        ("a null change", Some(Bson::Null), "initech"),
    ];
    for (case, change, tenant) in rows {
        let mut statement = doc! { "q": doc! { SHARD_KEY: tenant } };
        if let Some(change) = change.clone() {
            statement.insert("u".to_string(), change);
        }
        let stored = session
            .command(
                case,
                DATABASE,
                doc! {
                    "insert": UNSHARDED,
                    "documents": [ doc! { SHARD_KEY: tenant, "total": 1_i32 } ],
                },
            )
            .await;
        assert_eq!(
            stored.get_i32("n").ok(),
            Some(1),
            "case {case}: the document this row replaces must be stored, got {stored:?}"
        );
        let reply = session
            .command(
                case,
                DATABASE,
                doc! {
                    "update": SHARDED,
                    "updates": [ Bson::Document(statement.clone()) ],
                },
            )
            .await;
        assert_eq!(
            ok(&reply),
            1.0,
            "case {case}: expected the command to be served, got {reply:?}"
        );
        assert_eq!(
            write_errors(&reply),
            vec![(0, 20)],
            "case {case}: expected the statement to be screened out as a replacement dropping \
             the shard key, got {reply:?}"
        );
        assert_eq!(
            write_error_sentences(&reply),
            vec![NOT_REPLAYABLE.to_string()],
            "case {case}: expected the write error to say {NOT_REPLAYABLE:?}, got {reply:?}"
        );
        // The same statement against the collection nobody sharded: the command layer applies the
        // empty replacement, which is what makes the screening above about the shard key and not
        // about the member.
        let applied = session
            .command(
                case,
                DATABASE,
                doc! {
                    "update": UNSHARDED,
                    "updates": [ Bson::Document(statement) ],
                },
            )
            .await;
        assert_eq!(
            ok(&applied),
            1.0,
            "case {case}: expected the unsharded update to be served, got {applied:?}"
        );
        assert_eq!(
            applied.get_i32("n").ok(),
            Some(1),
            "case {case}: expected the unsharded statement to match the stored document, got \
             {applied:?}"
        );
    }
    // The sharded collection's document still carries the key it was distributed by; the
    // unsharded one was replaced by the empty document, keeping only its identifier.
    let found = session
        .command("after the empty changes", DATABASE, doc! { "find": SHARDED })
        .await;
    let stored = first_batch("after the empty changes", &found);
    assert_eq!(
        stored.len(),
        1,
        "after the empty changes: expected the one stored document, got {stored:?}"
    );
    assert!(
        stored[0].get(SHARD_KEY).is_some(),
        "after the empty changes: expected the stored document to keep its shard key, got \
         {stored:?}"
    );
    let found = session
        .command(
            "after the empty changes",
            DATABASE,
            doc! { "find": UNSHARDED },
        )
        .await;
    let stored = first_batch("after the empty changes", &found);
    let replaced = stored
        .iter()
        .filter(|document| document.get(SHARD_KEY).is_none() && document.get("total").is_none())
        .count();
    assert_eq!(
        replaced, 2,
        "after the empty changes: expected the document each statement selected to have been \
         replaced by the empty document, got {stored:?}"
    );
}

/// RULE: the shard-key rules a sharded collection's statements are held to are unchanged — a
/// statement whose members ARE documents is still judged, and a batch is still screened entry by
/// entry — so deferring a member the command layer refuses takes nothing else out of the
/// screening.
#[::tokio::test(flavor = "multi_thread")]
async fn a_document_change_is_still_judged_against_the_shard_key() {
    let emulator = Emulator::new();
    let mut session =
        cluster_with_a_sharded_collection(&emulator, "still judged", "judged-elastic").await;
    // The rows span the change: one altering the key, one unsetting it, one replacing the
    // document without it, and one leaving it alone.
    let rows: Vec<(&str, Document, Option<i32>)> = vec![
        (
            "a change of the shard key itself",
            doc! { "$set": { SHARD_KEY: "globex" } },
            Some(20),
        ),
        (
            "a change unsetting the shard key",
            doc! { "$unset": { SHARD_KEY: "" } },
            Some(20),
        ),
        (
            "a replacement dropping the shard key",
            doc! { "total": 4_i32 },
            Some(20),
        ),
        (
            "a change of another field",
            doc! { "$set": { "total": 5_i32 } },
            None,
        ),
    ];
    for (case, change, refused) in rows {
        let reply = session
            .command(
                case,
                DATABASE,
                doc! {
                    "update": SHARDED,
                    "updates": [ doc! { "q": doc! { SHARD_KEY: "acme" }, "u": change } ],
                },
            )
            .await;
        assert_eq!(
            ok(&reply),
            1.0,
            "case {case}: expected the command to be served, got {reply:?}"
        );
        let expected: Vec<(i32, i32)> = refused.map(|code| vec![(0, code)]).unwrap_or_default();
        assert_eq!(
            write_errors(&reply),
            expected,
            "case {case}: expected write errors {expected:?}, got {reply:?}"
        );
    }
}
