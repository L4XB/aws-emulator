// SPDX-License-Identifier: CC0-1.0

//! The EXPRESSIONS an aggregation pipeline computes with, over a cluster's own data plane.
//!
//! THE RULE: a pipeline stage computes its values from aggregation EXPRESSIONS — a
//! `$`-prefixed string is the field at that path, a document whose one field name is
//! `$`-prefixed is that operator applied to the operands beside it, and anything else is the
//! literal it is — and that reading holds wherever an expression appears: the key of a
//! `$group`, the argument of one of its accumulators, a computed field of a `$project` or an
//! `$addFields`, the document a `$replaceRoot` promotes. So a stage answers the value the
//! expression COMPUTES, never the document the client wrote it as, and an operator this
//! endpoint does not compute is refused by name rather than resolved to something else.
//!
//! The table below spans what the rule generalises over: which stage the expression sits in,
//! which operator it names (arithmetic, comparison, boolean, conditional, string, array, the
//! accumulators), how many operands it takes, whether a path it names is one the document
//! holds, and whether the value it resolves to is a number, a string, an array or a document.
//! The recorded case — a pipeline that matches, groups with sums, sorts and renames — is one
//! row of it.
//!
//! Every assertion goes over a real connection to the address the control plane published for
//! the cluster; nothing reaches into the service's state.

use ::bson::{doc, Bson, Document};

use crate::cluster_endpoint_own_address::{published, session_on};
use crate::cluster_lifecycle::{let_the_clock_catch_up, ClusterUnderTest, Docdb};
use crate::instance_data_plane::{code, ok, Session};

/// The master user the cluster under test is created with.
const MASTER_USERNAME: &str = "pipelineadmin";

/// Its password, which only this test and the credential derived from it ever see.
const MASTER_PASSWORD: &str = "a-Secret-41";

/// The database the rows below read and write.
const DATABASE: &str = "shop";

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
    cluster
        .create_member(docdb, &cluster.member(1), &[])
        .await;
    let_the_clock_catch_up();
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

/// Store `documents` in `collection`, which every row reads back through a pipeline.
async fn store(session: &mut Session, case: &str, collection: &str, documents: Vec<Document>) {
    let inserted = session
        .command(
            case,
            DATABASE,
            doc! { "insert": collection, "documents": documents.clone() },
        )
        .await;
    assert_eq!(
        (ok(&inserted), inserted.get_i32("n").ok()),
        (1.0, Some(i32::try_from(documents.len()).unwrap_or(i32::MAX))),
        "case {case}: the documents the pipeline reads must be stored, got {inserted:?}"
    );
}

/// Run `pipeline` over `collection` and answer the documents of its first batch.
async fn pipeline(
    session: &mut Session,
    case: &str,
    collection: &str,
    stages: Vec<Bson>,
) -> Vec<Document> {
    let reply = session
        .command(
            case,
            DATABASE,
            doc! { "aggregate": collection, "pipeline": stages, "cursor": {} },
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

#[tokio::test]
async fn a_group_accumulates_the_values_its_expressions_compute() {
    // RULE: an accumulator's argument is an EXPRESSION resolved once per member of the group,
    // so `{ $sum: { $multiply: [...] } }` sums the products it computes rather than reading a
    // field that does not exist — and a `$project` field written as an expression takes the
    // value that expression resolves to, which is what renames a group's key.
    let docdb = Docdb::new();
    let case = "paid orders grouped by region";
    let mut session = session(&docdb, case, "group-cluster").await;
    store(
        &mut session,
        case,
        "orders",
        vec![
            doc! { "_id": 1_i32, "region": "east", "status": "paid", "price": 20_i32, "quantity": 2_i32 },
            doc! { "_id": 2_i32, "region": "west", "status": "paid", "price": 15_i32, "quantity": 3_i32 },
            doc! { "_id": 3_i32, "region": "east", "status": "open", "price": 99_i32, "quantity": 9_i32 },
            doc! { "_id": 4_i32, "region": "north", "status": "paid", "price": 10_i32, "quantity": 1_i32 },
            doc! { "_id": 5_i32, "region": "east", "status": "paid", "price": 5_i32, "quantity": 6_i32 },
            doc! { "_id": 6_i32, "region": "west", "status": "paid", "price": 40_i32, "quantity": 1_i32 },
        ],
    )
    .await;

    let grouped = pipeline(
        &mut session,
        case,
        "orders",
        vec![
            Bson::Document(doc! { "$match": { "status": "paid" } }),
            Bson::Document(doc! {
                "$group": {
                    "_id": "$region",
                    "revenue": { "$sum": { "$multiply": ["$price", "$quantity"] } },
                    "orders": { "$sum": 1_i32 },
                    "ids": { "$push": "$_id" },
                },
            }),
            Bson::Document(doc! { "$sort": { "revenue": -1_i32 } }),
            Bson::Document(doc! {
                "$project": {
                    "_id": 0_i32,
                    "region": "$_id",
                    "revenue": 1_i32,
                    "orders": 1_i32,
                    "ids": 1_i32,
                },
            }),
        ],
    )
    .await;
    let expected = [
        doc! { "revenue": 85_i32, "orders": 2_i32, "ids": [2_i32, 6_i32], "region": "west" },
        doc! { "revenue": 70_i32, "orders": 2_i32, "ids": [1_i32, 5_i32], "region": "east" },
        doc! { "revenue": 10_i32, "orders": 1_i32, "ids": [4_i32], "region": "north" },
    ];
    assert_eq!(
        grouped.len(),
        expected.len(),
        "case {case}: expected one document per region, got {grouped:?}"
    );
    for (at, wanted) in expected.iter().enumerate() {
        let got = &grouped[at];
        for (field, value) in wanted {
            assert_eq!(
                got.get(field),
                Some(value),
                "case {case}: group {at} must carry {field} as {value:?}, got {got:?}"
            );
        }
        assert!(
            !got.contains_key("_id"),
            "case {case}: the projection dropped _id, got {got:?}"
        );
    }

    // The accumulators over the SAME group, each a row of the same rule: the argument is an
    // expression and the accumulator is applied to what it resolved to.
    let accumulated = pipeline(
        &mut session,
        case,
        "orders",
        vec![Bson::Document(doc! {
            "$group": {
                "_id": { "$cond": [{ "$eq": ["$status", "paid"] }, "billed", "pending"] },
                "lines": { "$sum": 1_i32 },
                "biggest": { "$max": { "$multiply": ["$price", "$quantity"] } },
                "smallest": { "$min": { "$multiply": ["$price", "$quantity"] } },
                "mean": { "$avg": "$quantity" },
                "regions": { "$addToSet": "$region" },
                "missing": { "$sum": "$discount" },
            },
        })],
    )
    .await;
    let billed = accumulated
        .iter()
        .find(|group| group.get_str("_id").ok() == Some("billed"))
        .unwrap_or_else(|| panic!("case {case}: the $cond key must group the paid orders, got {accumulated:?}"));
    for (field, value) in [
        ("lines", Bson::Int32(5)),
        ("biggest", Bson::Int32(45)),
        ("smallest", Bson::Int32(10)),
        ("mean", Bson::Double(2.6)),
        // A field no document holds resolves to nothing, so a sum over it is zero rather than
        // a refusal.
        ("missing", Bson::Int32(0)),
    ] {
        assert_eq!(
            billed.get(field),
            Some(&value),
            "case {case}: the billed group must carry {field} as {value:?}, got {billed:?}"
        );
    }
    let regions = billed
        .get_array("regions")
        .unwrap_or_else(|_| panic!("case {case}: $addToSet must answer an array, got {billed:?}"));
    assert_eq!(
        regions.len(),
        3,
        "case {case}: the paid orders are spread over three regions, got {regions:?}"
    );
}

#[tokio::test]
async fn every_operator_answers_the_value_it_computes() {
    // RULE, one row per operator: a one-field document whose name is `$`-prefixed is that
    // operator applied to its operands. The rows span the operator FAMILIES (arithmetic,
    // comparison, boolean, conditional, string, array, type), how many operands each takes,
    // and whether what they resolve to is a number, a string, a boolean, an array or a
    // document.
    let docdb = Docdb::new();
    let case = "the operators of one projection";
    let mut session = session(&docdb, case, "operator-cluster").await;
    store(
        &mut session,
        case,
        "parts",
        vec![doc! {
            "_id": "widget",
            "price": 10_i32,
            "quantity": 3_i32,
            "name": "left wheel",
            "tags": ["round", "black", "small"],
            "spec": { "size": 2_i32, "colour": "black" },
        }],
    )
    .await;

    // Source for every operator named here: the aggregation expression operators of the
    // engine's own query language, as `$group`/`$project` take them.
    let rows: Vec<(&str, Document, Bson)> = vec![
        ("$add", doc! { "$add": ["$price", "$quantity", 1_i32] }, Bson::Int32(14)),
        ("$subtract", doc! { "$subtract": ["$price", "$quantity"] }, Bson::Int32(7)),
        ("$multiply", doc! { "$multiply": ["$price", "$quantity"] }, Bson::Int32(30)),
        ("$divide", doc! { "$divide": ["$price", 4_i32] }, Bson::Double(2.5)),
        ("$mod", doc! { "$mod": ["$price", "$quantity"] }, Bson::Int32(1)),
        ("$abs", doc! { "$abs": { "$subtract": ["$quantity", "$price"] } }, Bson::Int32(7)),
        ("$ceil", doc! { "$ceil": { "$divide": ["$price", 4_i32] } }, Bson::Int32(3)),
        ("$floor", doc! { "$floor": { "$divide": ["$price", 4_i32] } }, Bson::Int32(2)),
        ("$pow", doc! { "$pow": ["$quantity", 2_i32] }, Bson::Int32(9)),
        ("$round", doc! { "$round": [{ "$divide": ["$price", 3_i32] }, 2_i32] }, Bson::Double(3.33)),
        ("$eq", doc! { "$eq": ["$price", 10_i32] }, Bson::Boolean(true)),
        ("$ne", doc! { "$ne": ["$price", 10_i32] }, Bson::Boolean(false)),
        ("$gt", doc! { "$gt": ["$price", "$quantity"] }, Bson::Boolean(true)),
        ("$lte", doc! { "$lte": ["$price", "$quantity"] }, Bson::Boolean(false)),
        ("$cmp", doc! { "$cmp": ["$quantity", "$price"] }, Bson::Int32(-1)),
        ("$and", doc! { "$and": [{ "$gt": ["$price", 1_i32] }, true] }, Bson::Boolean(true)),
        ("$or", doc! { "$or": [false, { "$lt": ["$price", 1_i32] }] }, Bson::Boolean(false)),
        ("$not", doc! { "$not": [{ "$gt": ["$price", 1_i32] }] }, Bson::Boolean(false)),
        (
            "$cond as an object",
            doc! { "$cond": { "if": { "$gt": ["$quantity", 2_i32] }, "then": "many", "else": "few" } },
            Bson::String("many".to_string()),
        ),
        ("$ifNull over a missing path", doc! { "$ifNull": ["$discount", 0_i32] }, Bson::Int32(0)),
        ("$ifNull over a held path", doc! { "$ifNull": ["$price", 0_i32] }, Bson::Int32(10)),
        (
            "$switch",
            doc! {
                "$switch": {
                    "branches": [
                        { "case": { "$gt": ["$price", 100_i32] }, "then": "dear" },
                        { "case": { "$gt": ["$price", 5_i32] }, "then": "fair" },
                    ],
                    "default": "cheap",
                },
            },
            Bson::String("fair".to_string()),
        ),
        (
            "$concat",
            doc! { "$concat": ["$_id", "-", "$spec.colour"] },
            Bson::String("widget-black".to_string()),
        ),
        ("$toUpper", doc! { "$toUpper": "$_id" }, Bson::String("WIDGET".to_string())),
        ("$toLower", doc! { "$toLower": "$spec.colour" }, Bson::String("black".to_string())),
        ("$strLenCP", doc! { "$strLenCP": "$name" }, Bson::Int32(10)),
        (
            "$split",
            doc! { "$split": ["$name", " "] },
            Bson::Array(vec![
                Bson::String("left".to_string()),
                Bson::String("wheel".to_string()),
            ]),
        ),
        ("$size", doc! { "$size": "$tags" }, Bson::Int32(3)),
        ("$isArray", doc! { "$isArray": "$tags" }, Bson::Boolean(true)),
        ("$arrayElemAt", doc! { "$arrayElemAt": ["$tags", 1_i32] }, Bson::String("black".to_string())),
        (
            "$arrayElemAt counting back",
            doc! { "$arrayElemAt": ["$tags", -1_i32] },
            Bson::String("small".to_string()),
        ),
        (
            "$reverseArray",
            doc! { "$reverseArray": ["$tags"] },
            Bson::Array(vec![
                Bson::String("small".to_string()),
                Bson::String("black".to_string()),
                Bson::String("round".to_string()),
            ]),
        ),
        ("$in", doc! { "$in": ["black", "$tags"] }, Bson::Boolean(true)),
        ("$type", doc! { "$type": "$price" }, Bson::String("int".to_string())),
        ("$sum over an array", doc! { "$sum": [1_i32, 2_i32, "$quantity"] }, Bson::Int32(6)),
        ("$max over an array", doc! { "$max": ["$price", "$quantity"] }, Bson::Int32(10)),
        // A document with no `$`-prefixed field is a document of expressions, which is how a
        // stage builds a nested value.
        (
            "a document of expressions",
            doc! { "sum": { "$add": ["$price", "$quantity"] }, "label": "$_id" },
            Bson::Document(doc! { "sum": Bson::Int32(13), "label": "widget" }),
        ),
        // And a literal is the value it was written as, `$`-looking fields and all.
        (
            "$literal",
            doc! { "$literal": { "$add": 1_i32 } },
            Bson::Document(doc! { "$add": Bson::Int32(1) }),
        ),
    ];
    for (row, expression, expected) in &rows {
        let projected = pipeline(
            &mut session,
            case,
            "parts",
            vec![Bson::Document(
                doc! { "$project": { "_id": 0_i32, "value": expression.clone() } },
            )],
        )
        .await;
        let got = projected
            .first()
            .unwrap_or_else(|| panic!("case {case} / {row}: the projection must answer one document, got {projected:?}"));
        assert_eq!(
            got.get("value"),
            Some(expected),
            "case {case} / {row}: expected {expected:?}, got {got:?}"
        );
    }

    // A computed field whose expression is a path the document does not hold is left OUT,
    // which is how a client tells a missing field from one holding null.
    let sparse = pipeline(
        &mut session,
        case,
        "parts",
        vec![Bson::Document(
            doc! { "$project": { "_id": 0_i32, "discount": "$discount", "price": 1_i32 } },
        )],
    )
    .await;
    let got = &sparse[0];
    assert_eq!(
        (got.contains_key("discount"), got.get("price")),
        (false, Some(&Bson::Int32(10))),
        "case {case}: a computed field over a missing path is left out, got {got:?}"
    );

    // An operator this endpoint does not compute is refused BY NAME: a client must be able to
    // tell an expression this emulator does not serve from one it served differently.
    let refused = session
        .command(
            case,
            DATABASE,
            doc! {
                "aggregate": "parts",
                "pipeline": [{ "$project": { "value": { "$dateToString": "$price" } } }],
                "cursor": {},
            },
        )
        .await;
    assert_eq!(
        (ok(&refused), code(&refused)),
        (0.0, 168),
        "case {case}: an operator this endpoint does not compute must be refused by name, got \
         {refused:?}"
    );
}

#[tokio::test]
async fn the_stages_that_reshape_a_document_resolve_their_expressions() {
    // RULE, over the stages rather than the operators: every stage that NAMES fields computes
    // each from an expression — `$addFields` adds them, `$unset` drops them, `$unwind` opens an
    // array into one document per element, `$replaceRoot` promotes the document an expression
    // resolved to.
    let docdb = Docdb::new();
    let case = "the reshaping stages";
    let mut session = session(&docdb, case, "reshape-cluster").await;
    store(
        &mut session,
        case,
        "carts",
        vec![
            doc! {
                "_id": 1_i32,
                "owner": "ada",
                "lines": [
                    { "sku": "a", "price": 3_i32, "quantity": 2_i32 },
                    { "sku": "b", "price": 5_i32, "quantity": 1_i32 },
                ],
            },
            doc! { "_id": 2_i32, "owner": "bob", "lines": [{ "sku": "c", "price": 7_i32, "quantity": 3_i32 }] },
            doc! { "_id": 3_i32, "owner": "cyd", "lines": [] },
        ],
    )
    .await;

    // `$unwind` then `$addFields` then `$group`: one document per line, each carrying the
    // value its own expression computed.
    let per_line = pipeline(
        &mut session,
        case,
        "carts",
        vec![
            Bson::Document(doc! { "$unwind": "$lines" }),
            Bson::Document(doc! {
                "$addFields": { "value": { "$multiply": ["$lines.price", "$lines.quantity"] } },
            }),
            Bson::Document(doc! {
                "$group": { "_id": "$owner", "total": { "$sum": "$value" }, "lines": { "$sum": 1_i32 } },
            }),
            Bson::Document(doc! { "$sort": { "_id": 1_i32 } }),
        ],
    )
    .await;
    let expected = vec![
        doc! { "_id": "ada", "total": 11_i32, "lines": 2_i32 },
        doc! { "_id": "bob", "total": 21_i32, "lines": 1_i32 },
    ];
    assert_eq!(
        per_line, expected,
        "case {case}: expected one group per owner with a line, got {per_line:?}"
    );

    // The cart whose array is empty is dropped by `$unwind` unless the stage asks for it to be
    // kept, which keeps it with that field missing.
    let preserved = pipeline(
        &mut session,
        case,
        "carts",
        vec![
            Bson::Document(doc! {
                "$unwind": { "path": "$lines", "preserveNullAndEmptyArrays": true },
            }),
            Bson::Document(doc! { "$match": { "owner": "cyd" } }),
            Bson::Document(doc! { "$project": { "_id": 0_i32, "owner": 1_i32, "lines": 1_i32 } }),
        ],
    )
    .await;
    assert_eq!(
        preserved,
        vec![doc! { "owner": "cyd" }],
        "case {case}: an empty array is kept as a missing field, got {preserved:?}"
    );

    // `$unset` drops what it names and leaves everything else, and `$replaceRoot` promotes the
    // document its expression resolved to.
    let promoted = pipeline(
        &mut session,
        case,
        "carts",
        vec![
            Bson::Document(doc! { "$match": { "_id": 2_i32 } }),
            Bson::Document(doc! { "$unwind": "$lines" }),
            Bson::Document(doc! { "$replaceRoot": { "newRoot": "$lines" } }),
            Bson::Document(doc! { "$unset": "quantity" }),
        ],
    )
    .await;
    assert_eq!(
        promoted,
        vec![doc! { "sku": "c", "price": 7_i32 }],
        "case {case}: expected the promoted line without the field $unset named, got {promoted:?}"
    );

    // A stage that reads the cluster's CHANGES is only ever the first of a pipeline, so one
    // written after another stage is refused rather than run over documents.
    let refused = session
        .command(
            case,
            DATABASE,
            doc! {
                "aggregate": "carts",
                "pipeline": [{ "$match": {} }, { "$changeStream": {} }],
                "cursor": {},
            },
        )
        .await;
    assert_eq!(
        (ok(&refused), code(&refused)),
        (0.0, 40602),
        "case {case}: $changeStream is only valid as the first stage, got {refused:?}"
    );
}
