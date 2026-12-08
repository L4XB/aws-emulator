// SPDX-License-Identifier: CC0-1.0

//! The MEASURES a `$group` accumulates and the RANKING a later stage builds on them, over a
//! cluster's own data plane.
//!
//! THE RULE: every value a pipeline stage names is computed from an aggregation EXPRESSION,
//! wherever that expression sits — so an accumulator resolves its ARGUMENT over each member of
//! the group before accumulating it, a `$sort` after the group orders the groups by the value
//! the accumulator computed, and a `$project` member written as an expression emits what that
//! expression resolves to under the name the member gives it.
//!
//! The rows below span what the rule generalises over: which accumulator is applied
//! (`$sum`, `$avg`, `$min`, `$max`, `$first`, `$last`, `$push`, `$addToSet`), what its argument
//! is (arithmetic over two fields, a conditional, a string operator, a constant), which numeric
//! types the documents hold at the paths that argument names (int, long, double, and groups
//! mixing them), what the resolved value is (a number, a string, an array), whether the group
//! key is a bare path or a NESTED one, which direction the ranking runs, and whether the
//! projection's new name is a plain field or a nested path.
//!
//! Every assertion goes over a real connection to the address the control plane published for
//! the cluster; nothing reaches into the service's state.

use std::time::{Duration, Instant};

use ::bson::{doc, Bson, Document};

use crate::cluster_endpoint_own_address::{published, session_on};
use crate::cluster_lifecycle::{text, ClusterUnderTest, Docdb};
use crate::instance_data_plane::{ok, Session};

/// The master user the cluster under test is created with.
const MASTER_USERNAME: &str = "measureadmin";

/// Its password, which only this test and the credential derived from it ever see.
const MASTER_PASSWORD: &str = "a-Secret-59";

/// The database the rows below read and write.
const DATABASE: &str = "depot";

/// The collection they read and write.
const COLLECTION: &str = "shipments";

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

/// A cluster with one member, its endpoints served in the clear, and an authenticated session
/// on the address its control plane published.
async fn session(docdb: &Docdb, case: &'static str, identifier: &'static str) -> Session {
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
    let mut session = session_on(docdb, case, &writer, &port).await;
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

/// Run `stages` over the collection and answer the documents of the cursor's first batch.
async fn pipeline(session: &mut Session, case: &str, stages: Vec<Bson>) -> Vec<Document> {
    let reply = session
        .command(
            case,
            DATABASE,
            doc! { "aggregate": COLLECTION, "pipeline": stages, "cursor": {} },
        )
        .await;
    assert_eq!(
        ok(&reply),
        1.0,
        "case {case}: the pipeline must be served, got {reply:?}"
    );
    reply
        .get_document("cursor")
        .and_then(|cursor| cursor.get_array("firstBatch").cloned())
        .unwrap_or_else(|_| panic!("case {case}: the pipeline answers a cursor, got {reply:?}"))
        .iter()
        .map(|value| match value {
            Bson::Document(document) => document.clone(),
            other => panic!("case {case}: every result must be a document, got {other:?}"),
        })
        .collect()
}

/// What a row expects of the field `field`, read as a NUMBER: these rows are about the value an
/// accumulator computes, so a measure is compared by its value rather than by which of the
/// engine's numeric types carries it.
fn number(case: &str, row: &str, field: &str, document: &Document) -> f64 {
    match document.get(field) {
        Some(Bson::Int32(value)) => f64::from(*value),
        Some(Bson::Int64(value)) => *value as f64,
        Some(Bson::Double(value)) => *value,
        other => panic!("case {case} / {row}: {field} must be a number, got {other:?} in {document:?}"),
    }
}

/// Whether two measures are the same number, within the slack a binary float leaves.
fn same(got: f64, want: f64) -> bool {
    (got - want).abs() < 1e-9
}

/// The array of strings a row expects, as the reply carries it.
fn strings(expected: &[&str]) -> Vec<Bson> {
    expected
        .iter()
        .map(|text| Bson::String((*text).to_string()))
        .collect()
}

/// ONE group the pipeline must answer, and where in the ranking it must sit.
struct Group {
    /// The grouping key, emitted under a new name by the projection.
    site: &'static str,
    /// `$sum` over an arithmetic expression: the measure the ranking is built on.
    gross: f64,
    /// `$avg` over that same expression.
    mean: f64,
    /// `$max` and `$min` over it.
    largest: f64,
    smallest: f64,
    /// `$first` and `$last` over a string operator, which read the group in input order.
    earliest: &'static str,
    latest: &'static str,
    /// `$push` over a string operator: every member's value, in order.
    labels: &'static [&'static str],
    /// `$addToSet` over one: each distinct value once, in the order first seen.
    grades: &'static [&'static str],
    /// `$sum` over a CONSTANT, the form that counts members.
    lines: f64,
    /// `$sum` over a conditional, the form that counts the members a predicate holds for.
    flagged: f64,
    /// A projection's own computed field, over the values the group accumulated.
    spread: f64,
}

/// The documents the rows below are computed from: `boxes * perBox` is held as int*int, long*int
/// and int*double, so one group's measure is whole, another's fractional and a third's a single
/// member.
fn stored() -> Vec<Document> {
    vec![
        doc! { "_id": 1_i32, "hub": { "site": "west" }, "state": "paid", "boxes": 2_i32, "perBox": 20_i32, "grade": "gold", "sku": "w1" },
        doc! { "_id": 2_i32, "hub": { "site": "west" }, "state": "paid", "boxes": 3_i64, "perBox": 15_i32, "grade": "gold", "sku": "w2" },
        // Held, not paid: the `$match` before the group drops it, so neither its 891 nor its
        // grade may reach the west group.
        doc! { "_id": 3_i32, "hub": { "site": "west" }, "state": "held", "boxes": 9_i32, "perBox": 99_i32, "grade": "tin", "sku": "w3" },
        doc! { "_id": 4_i32, "hub": { "site": "east" }, "state": "paid", "boxes": 1_i32, "perBox": 12.5_f64, "grade": "tin", "sku": "e1" },
        doc! { "_id": 5_i32, "hub": { "site": "east" }, "state": "paid", "boxes": 3_i32, "perBox": 6.75_f64, "grade": "gold", "sku": "e2" },
        doc! { "_id": 6_i32, "hub": { "site": "north" }, "state": "paid", "boxes": 4_i32, "perBox": 5_i32, "grade": "tin", "sku": "n1" },
    ]
}

/// The groups the pipeline must answer, in the order the descending ranking puts them.
const RANKED: [Group; 3] = [
    Group {
        site: "west",
        // 2 * 20 and 3 * 15.
        gross: 85.0,
        mean: 42.5,
        largest: 45.0,
        smallest: 40.0,
        earliest: "W1",
        latest: "W2",
        labels: &["gold:w1", "gold:w2"],
        grades: &["GOLD"],
        lines: 2.0,
        flagged: 2.0,
        spread: 5.0,
    },
    Group {
        site: "east",
        // 1 * 12.5 and 3 * 6.75.
        gross: 32.75,
        mean: 16.375,
        largest: 20.25,
        smallest: 12.5,
        earliest: "E1",
        latest: "E2",
        labels: &["tin:e1", "gold:e2"],
        grades: &["TIN", "GOLD"],
        lines: 2.0,
        flagged: 1.0,
        spread: 7.75,
    },
    Group {
        site: "north",
        // 4 * 5, the only paid shipment of its site.
        gross: 20.0,
        mean: 20.0,
        largest: 20.0,
        smallest: 20.0,
        earliest: "N1",
        latest: "N1",
        labels: &["tin:n1"],
        grades: &["TIN"],
        lines: 1.0,
        flagged: 0.0,
        spread: 0.0,
    },
];

/// The `$group` stage every row is accumulated by: one accumulator per row of the table, each
/// over an EXPRESSION rather than a stored field.
fn group_stage() -> Bson {
    Bson::Document(doc! {
        "$group": {
            // A NESTED path as the grouping key.
            "_id": "$hub.site",
            "gross": { "$sum": { "$multiply": ["$boxes", "$perBox"] } },
            "mean": { "$avg": { "$multiply": ["$boxes", "$perBox"] } },
            "largest": { "$max": { "$multiply": ["$boxes", "$perBox"] } },
            "smallest": { "$min": { "$multiply": ["$boxes", "$perBox"] } },
            "earliest": { "$first": { "$toUpper": "$sku" } },
            "latest": { "$last": { "$toUpper": "$sku" } },
            "labels": { "$push": { "$concat": ["$grade", ":", "$sku"] } },
            "grades": { "$addToSet": { "$toUpper": "$grade" } },
            "lines": { "$sum": 1_i32 },
            "flagged": {
                "$sum": {
                    "$cond": [
                        { "$gt": [{ "$multiply": ["$boxes", "$perBox"] }, 20_i32] },
                        1_i32,
                        0_i32,
                    ],
                },
            },
        },
    })
}

#[tokio::test]
async fn a_group_accumulates_what_its_arguments_compute_and_a_sort_ranks_by_it() {
    let docdb = Docdb::new();
    let case = "paid shipments measured per hub";
    let mut session = session(&docdb, case, "measure-cluster").await;
    let documents = stored();
    let inserted = session
        .command(
            case,
            DATABASE,
            doc! { "insert": COLLECTION, "documents": documents.clone() },
        )
        .await;
    assert_eq!(
        (ok(&inserted), inserted.get_i32("n").ok()),
        (1.0, Some(i32::try_from(documents.len()).unwrap_or(i32::MAX))),
        "case {case}: the documents the pipeline reads must be stored, got {inserted:?}"
    );

    let ranked = pipeline(
        &mut session,
        case,
        vec![
            Bson::Document(doc! { "$match": { "state": "paid" } }),
            group_stage(),
            // The ranking is built on the measure the accumulator computed, over groups whose
            // measures are an int, a double and an int again.
            Bson::Document(doc! { "$sort": { "gross": -1_i32 } }),
            Bson::Document(doc! {
                "$project": {
                    "_id": 0_i32,
                    // The rename idiom: the grouping key under a name of its own ...
                    "site": "$_id",
                    // ... the same value under a NESTED name ...
                    "hub.site": "$_id",
                    // ... a field computed from what the group accumulated ...
                    "spread": { "$subtract": ["$largest", "$smallest"] },
                    // ... and the accumulated fields themselves, by inclusion flag.
                    "gross": 1_i32,
                    "mean": 1_i32,
                    "largest": 1_i32,
                    "smallest": 1_i32,
                    "earliest": 1_i32,
                    "latest": 1_i32,
                    "labels": 1_i32,
                    "grades": 1_i32,
                    "lines": 1_i32,
                    "flagged": 1_i32,
                },
            }),
        ],
    )
    .await;
    assert_eq!(
        ranked.len(),
        RANKED.len(),
        "case {case}: expected one group per hub with a paid shipment, got {ranked:?}"
    );
    for (rank, wanted) in RANKED.iter().enumerate() {
        let row = wanted.site;
        let got = &ranked[rank];
        assert_eq!(
            got.get_str("site").ok(),
            Some(row),
            "case {case} / {row}: the ranking puts it at {rank}, got {got:?}"
        );
        assert_eq!(
            got.get_document("hub")
                .ok()
                .and_then(|hub| hub.get_str("site").ok()),
            Some(row),
            "case {case} / {row}: a nested new name carries the same computed value, got {got:?}"
        );
        for (field, want) in [
            ("gross", wanted.gross),
            ("mean", wanted.mean),
            ("largest", wanted.largest),
            ("smallest", wanted.smallest),
            ("lines", wanted.lines),
            ("flagged", wanted.flagged),
            ("spread", wanted.spread),
        ] {
            let measure = number(case, row, field, got);
            assert!(
                same(measure, want),
                "case {case} / {row}: expected {field} {want}, got {measure} in {got:?}"
            );
        }
        for (field, want) in [("earliest", wanted.earliest), ("latest", wanted.latest)] {
            assert_eq!(
                got.get_str(field).ok(),
                Some(want),
                "case {case} / {row}: expected {field} {want:?}, got {got:?}"
            );
        }
        for (field, want) in [("labels", wanted.labels), ("grades", wanted.grades)] {
            assert_eq!(
                got.get_array(field).ok().cloned(),
                Some(strings(want)),
                "case {case} / {row}: expected {field} {want:?}, got {got:?}"
            );
        }
        assert!(
            !got.contains_key("_id"),
            "case {case} / {row}: the projection dropped _id, got {got:?}"
        );
    }

    // The SAME measures ranked the other way, which is the one thing the rows differ in: the
    // order follows the computed values and not the order the groups were formed in.
    let ascending = pipeline(
        &mut session,
        case,
        vec![
            Bson::Document(doc! { "$match": { "state": "paid" } }),
            group_stage(),
            Bson::Document(doc! { "$sort": { "gross": 1_i32 } }),
            // A projection of nothing but renames: every field of the output takes its value
            // from an expression.
            Bson::Document(doc! { "$project": { "_id": 0_i32, "site": "$_id", "total": "$gross" } }),
        ],
    )
    .await;
    let climbing: Vec<(Option<&str>, f64)> = ascending
        .iter()
        .map(|group| {
            (
                group.get_str("site").ok(),
                number(case, "ascending", "total", group),
            )
        })
        .collect();
    let wanted: Vec<(Option<&str>, f64)> = RANKED
        .iter()
        .rev()
        .map(|group| (Some(group.site), group.gross))
        .collect();
    assert_eq!(
        climbing.len(),
        wanted.len(),
        "case {case}: the ascending ranking must answer every group, got {ascending:?}"
    );
    for (at, (got, want)) in climbing.iter().zip(&wanted).enumerate() {
        assert!(
            got.0 == want.0 && same(got.1, want.1),
            "case {case} / ascending: at {at} expected {want:?}, got {got:?} in {ascending:?}"
        );
    }
}
