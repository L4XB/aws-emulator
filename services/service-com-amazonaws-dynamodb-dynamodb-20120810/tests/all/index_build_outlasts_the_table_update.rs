// SPDX-License-Identifier: CC0-1.0

//! That an index ADDED to a table that already exists keeps BUILDING after the table's own
//! update has settled, and keeps the table's single online-index slot for that whole build.
//!
//! The rule pinned here:
//!
//! > an `UpdateTable` that adds an index leaves the table `UPDATING` for its own span and the
//! > index `CREATING` for longer: the index's resources are allocated while that update
//! > settles and the index is built after it — "After the index begins backfilling, you can
//! > use `UpdateTable` to perform other operations" (the `UpdateTable` doc) names exactly
//! > that phase, which exists only because the table is `ACTIVE` again while the index it was
//! > given is still being built. So a client that waits for the TABLE and only then asks for
//! > its next index change — the order every waiter runs in — is past the limit on how many
//! > of a table's indexes may be created or deleted at once and is answered 400
//! > `LimitExceededException` with that limit's own fixed sentence, leaving the table's index
//! > set exactly as it was. How many items the table already held when the index was added
//! > decides only whether that phase reports `Backfilling` true, never when the build ends,
//! > and the kind of index decides nothing at all. The one change such a table still serves
//! > is the DELETE of the very index being built, which cancels that build.
//!
//! What this adds to the suites beside it:
//! `tests/all/vector_index_lifecycle_refusals.rs` pins the refusal class for a table with
//! items, `tests/all/secondary_index_settles_with_its_table.rs` the phases an index passes
//! through, and `tests/all/vector_index_backfill.rs` the `Backfilling` member; here the
//! subject is that the BUILD — and so the limit — outlasts the table's own update whatever
//! the table held and whichever kind of index was added.
//!
//! Rules are asserted over a SET of inputs: the kind of index added (vector, global
//! secondary) crossed with how many items the table already held, and, per row, every index
//! change the building table must refuse (a second index of either kind, and the delete of a
//! settled sibling). Every wait is a bounded poll for the condition it waits on, so nothing
//! here depends on how fast the host runs, and every request goes over the wire through the
//! same `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// AWS's fixed sentence for the limit on how many of a table's indexes may be created or
/// deleted at once. It states the limit and nothing of the table, the index or the request.
const ONLINE_INDEX_LIMIT_MESSAGE: &str =
    "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously \
     per table";

/// The settled vector index every table below is created with, so each row has a sibling of
/// that kind to try to delete.
const SIBLING_VECTOR: &str = "sib-vec";

/// The settled global secondary index every table below is created with, for the same reason.
const SIBLING_GLOBAL: &str = "sib-gsi";

/// The kinds of index whose build this rule is about. The rule is about an index being
/// BUILT and not about the kind of index it is, so every row is driven for both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Vector,
    Global,
}

impl Kind {
    /// The `TableDescription` member descriptions of this kind arrive in.
    fn member(self) -> &'static str {
        match self {
            Self::Vector => "VectorIndexes",
            Self::Global => "GlobalSecondaryIndexes",
        }
    }

    /// The name the index this row adds is created under.
    fn added(self) -> &'static str {
        match self {
            Self::Vector => "building-vec",
            Self::Global => "building-gsi",
        }
    }
}

/// One vector-index declaration over the `emb` attribute. Every vector index over one
/// attribute shares that attribute's dimension count, so they all state four.
fn vector_declaration(name: &str, distance: &str) -> Value {
    json!({
        "IndexName": name,
        "VectorAttribute": {"AttributeName": "emb"},
        "Dimensions": 4,
        "DistanceFunction": distance,
        "Projection": {"ProjectionType": "ALL"},
    })
}

/// One global-secondary-index declaration keyed on `attribute`.
fn global_declaration(name: &str, attribute: &str) -> Value {
    json!({
        "IndexName": name,
        "KeySchema": [{"AttributeName": attribute, "KeyType": "HASH"}],
        "Projection": {"ProjectionType": "ALL"},
    })
}

/// The `UpdateTable` body that ADDS one index of `kind` under `name`, keyed on `attribute`
/// where the kind needs an attribute declared for it.
fn add_index(table: &str, kind: Kind, name: &str, attribute: &str) -> Value {
    match kind {
        Kind::Vector => json!({
            "TableName": table,
            "VectorIndexUpdates": [{"Create": vector_declaration(name, "EUCLIDEAN")}],
        }),
        Kind::Global => json!({
            "TableName": table,
            "AttributeDefinitions": [{"AttributeName": attribute, "AttributeType": "S"}],
            "GlobalSecondaryIndexUpdates": [{"Create": global_declaration(name, attribute)}],
        }),
    }
}

/// The `UpdateTable` body that DELETES the index `name` of `kind`.
fn delete_index(table: &str, kind: Kind, name: &str) -> Value {
    match kind {
        Kind::Vector => json!({
            "TableName": table,
            "VectorIndexUpdates": [{"Delete": {"IndexName": name}}],
        }),
        Kind::Global => json!({
            "TableName": table,
            "GlobalSecondaryIndexUpdates": [{"Delete": {"IndexName": name}}],
        }),
    }
}

/// Create one on-demand table carrying a settled index of each kind, wait for it to be
/// `ACTIVE`, and write `items` items for an index added later to read.
async fn table_with_settled_siblings(router: &MultiServiceRouter, name: &str, items: usize) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sib", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [global_declaration(SIBLING_GLOBAL, "sib")],
            "VectorIndexes": [vector_declaration(SIBLING_VECTOR, "COSINE")],
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
    for item in 0..items {
        ok(
            router,
            "PutItem",
            json!({
                "TableName": name,
                "Item": {
                    "pk": {"S": format!("k{item}")},
                    "sib": {"S": "shared"},
                    "emb": {"L": [{"N": "1"}, {"N": "0"}, {"N": "0"}, {"N": "0"}]},
                },
            }),
        )
        .await;
    }
}

/// The `(IndexStatus, Backfilling)` pair a table description reports for one index of
/// `kind`, or `None` when it carries no index by that name — an absent `Backfilling` reading
/// as no backfill, which is how a client that gates on the member reads it.
fn reported(description: &Value, kind: Kind, name: &str) -> Option<(String, bool)> {
    description[kind.member()]
        .as_array()?
        .iter()
        .find(|index| index["IndexName"] == json!(name))
        .map(|index| {
            (
                index["IndexStatus"]
                    .as_str()
                    .unwrap_or("<no IndexStatus>")
                    .to_string(),
                index["Backfilling"].as_bool().unwrap_or(false),
            )
        })
}

#[tokio::test]
async fn an_index_added_to_a_table_still_builds_when_the_table_reports_itself_settled() {
    // Rows differ along what the rule generalises over: which KIND of index was added, and
    // how many items the table already held for it to read — which is what decides the
    // `Backfilling` the building index reports and nothing about when its build ends.
    let rows: [(&str, Kind, usize); 4] = [
        ("a vector index added over pre-existing items", Kind::Vector, 3),
        ("a vector index added to a table holding none", Kind::Vector, 0),
        (
            "a global secondary index added over pre-existing items",
            Kind::Global,
            3,
        ),
        (
            "a global secondary index added to a table holding none",
            Kind::Global,
            0,
        ),
    ];

    for (position, (case, kind, items)) in rows.into_iter().enumerate() {
        let router = emulator();
        let table = format!("IndexBuildOutlasts{position}");
        table_with_settled_siblings(&router, &table, items).await;

        // The call that adds the index reports the table UPDATING with that index CREATING.
        let accepted = ok(
            &router,
            "UpdateTable",
            add_index(&table, kind, kind.added(), "built"),
        )
        .await;
        assert_eq!(
            (
                accepted["TableDescription"]["TableStatus"].clone(),
                reported(&accepted["TableDescription"], kind, kind.added()),
            ),
            (
                json!("UPDATING"),
                Some(("CREATING".to_string(), items > 0))
            ),
            "case {case:?}: adding an index is work that outlives the call, got {accepted}"
        );

        // The waiter a client runs for the TABLE ends while that index is STILL being built:
        // the build outlasts the table's own update whatever the table held.
        let settled = describe_when_active(&router, case, &table).await;
        assert_eq!(
            reported(&settled, kind, kind.added()),
            Some(("CREATING".to_string(), items > 0)),
            "case {case:?}: the settled table must still be building the index it was given, \
             got {settled}"
        );

        // So every index change asked of it from there is past the per-table limit on
        // simultaneous index builds. The sub-rows are the changes: a second index of either
        // kind, and the delete of a settled sibling of either kind.
        let refused: [(&str, Value); 4] = [
            (
                "a second vector index",
                add_index(&table, Kind::Vector, "second-vec", "second"),
            ),
            (
                "a second global secondary index",
                add_index(&table, Kind::Global, "second-gsi", "second"),
            ),
            (
                "the delete of the settled vector index",
                delete_index(&table, Kind::Vector, SIBLING_VECTOR),
            ),
            (
                "the delete of the settled secondary index",
                delete_index(&table, Kind::Global, SIBLING_GLOBAL),
            ),
        ];
        for (change, request) in refused {
            let (status, body) = call(&router, "UpdateTable", request).await;
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (
                    400,
                    "LimitExceededException".to_string(),
                    ONLINE_INDEX_LIMIT_MESSAGE.to_string()
                ),
                "case {case:?}, change {change:?}: expected the per-table index limit and its \
                 own sentence, got {status} with {body}"
            );
        }

        // ...and the refusals wrote nothing: the table carries the two settled siblings and
        // the one index it is building, and neither refused create left an index behind.
        let described = ok(&router, "DescribeTable", json!({"TableName": &table})).await["Table"]
            .clone();
        assert_eq!(
            (
                reported(&described, Kind::Vector, SIBLING_VECTOR),
                reported(&described, Kind::Global, SIBLING_GLOBAL),
                reported(&described, kind, kind.added()),
                reported(&described, Kind::Vector, "second-vec"),
                reported(&described, Kind::Global, "second-gsi"),
            ),
            (
                Some(("ACTIVE".to_string(), false)),
                Some(("ACTIVE".to_string(), false)),
                Some(("CREATING".to_string(), items > 0)),
                None,
                None,
            ),
            "case {case:?}: the refused changes must leave the index set exactly as it was, \
             got {described}"
        );

        // The one change such a table still serves: the delete of the very index being
        // built, which cancels that build rather than asking for a second one.
        let cancelled = ok(
            &router,
            "UpdateTable",
            delete_index(&table, kind, kind.added()),
        )
        .await;
        assert_eq!(
            reported(&cancelled["TableDescription"], kind, kind.added()),
            Some(("DELETING".to_string(), items > 0)),
            "case {case:?}: the delete of the index being built must be served and report it \
             on its way out, got {cancelled}"
        );
    }
}
