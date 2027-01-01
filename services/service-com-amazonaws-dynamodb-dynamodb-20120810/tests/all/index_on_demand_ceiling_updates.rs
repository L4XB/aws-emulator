// SPDX-License-Identifier: CC0-1.0

//! WHAT an `UpdateTable` that moves an index's ON-DEMAND MAXIMUM leaves behind: the status the
//! table reports, and the block the index reports afterwards.
//!
//! RULE 1: "`UpdateTable` is an asynchronous operation ... while it's executing, the table
//! status changes from ACTIVE to UPDATING" — so the table reports `UPDATING` for the work that
//! OUTLIVES the call, and only for that work. The maximum request units an on-demand resource
//! serves ("sets the maximum number of read and write units for the specified on-demand
//! table", the `OnDemandThroughput` doc) is a setting with nothing behind it, which the service
//! applies with the call wherever it is named — the table's own member or one index's — so an
//! update that asks for nothing else answers with the table still `ACTIVE`, while the INDEX
//! reports the change through its own `IndexStatus`. An update that builds or releases an
//! index, or that moves capacity (the provisioned pair, or the capacity kept warm), is work
//! the clock has to finish, so that one reports `UPDATING`.
//!
//! RULE 2: each dimension of the maximum is set and cleared through its own member — "to
//! remove the maximum `OnDemandThroughput` that is currently set on your table, set the value
//! of `MaxReadRequestUnits` to -1" (`OnDemandThroughput$MaxReadRequestUnits`, which
//! `MaxWriteRequestUnits` repeats) — and the sentinel REMOVES the maximum rather than becoming
//! it: a READ reports the maximum in force for each dimension, so a dimension that was cleared
//! is absent from the block exactly as a dimension no request ever named is, and a resource
//! with a maximum in neither dimension reports no block at all — while the ANSWER of the call
//! that performed the removal states it, through the member it was asked through, which is the
//! one place a caller reads its own removal back.
//!
//! The rows span what the rules generalise over: which member an update names (the table's own
//! ceiling, an index's ceiling, an index's provisioned pair, an index's warm throughput, an
//! index create, an index delete, a setting of the table), which dimension of the maximum moves
//! and how (set, raised, cleared, both cleared), and which surface reports it (the update's own
//! answer and a later read).
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and every wait polls for the CONDITION it waits on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, index_named, ok};

/// The index every table here carries.
const INDEX: &str = "by-sort";

/// Create one ON-DEMAND table carrying one global secondary index, with `ceiling` as that
/// index's `OnDemandThroughput` when the caller names one.
async fn table_with_index(router: &MultiServiceRouter, name: &str, ceiling: Option<Value>) {
    let mut index = json!({
        "IndexName": INDEX,
        "KeySchema": [{"AttributeName": "sk", "KeyType": "HASH"}],
        "Projection": {"ProjectionType": "KEYS_ONLY"},
    });
    if let Some(ceiling) = ceiling {
        index["OnDemandThroughput"] = ceiling;
    }
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [index],
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// One row of the status table: the members an update names, and the status the TABLE reports
/// in its answer.
struct Settles {
    case: &'static str,
    /// The members the update carries beside `TableName`.
    members: fn() -> Value,
    /// The status the table reports in the update's own answer.
    status: &'static str,
}

/// The rows: what each kind of update asks for, and what the table reports for it.
fn settles() -> Vec<Settles> {
    vec![
        Settles {
            case: "an index ceiling moved",
            members: || {
                json!({"GlobalSecondaryIndexUpdates": [{"Update": {
                    "IndexName": INDEX,
                    "OnDemandThroughput": {"MaxReadRequestUnits": 300},
                }}]})
            },
            status: "ACTIVE",
        },
        Settles {
            case: "an index ceiling cleared",
            members: || {
                json!({"GlobalSecondaryIndexUpdates": [{"Update": {
                    "IndexName": INDEX,
                    "OnDemandThroughput": {"MaxReadRequestUnits": -1},
                }}]})
            },
            status: "ACTIVE",
        },
        Settles {
            case: "the table's own ceiling moved",
            members: || json!({"OnDemandThroughput": {"MaxReadRequestUnits": 99}}),
            status: "ACTIVE",
        },
        Settles {
            case: "a setting of the table with nothing behind it",
            members: || json!({"DeletionProtectionEnabled": true}),
            status: "ACTIVE",
        },
        Settles {
            case: "an index's warm throughput, which is capacity kept ready",
            members: || {
                json!({"GlobalSecondaryIndexUpdates": [{"Update": {
                    "IndexName": INDEX,
                    "WarmThroughput": {"ReadUnitsPerSecond": 12_000,
                                       "WriteUnitsPerSecond": 4_000},
                }}]})
            },
            status: "UPDATING",
        },
        Settles {
            case: "an index added to the table",
            members: || {
                json!({
                    "AttributeDefinitions": [
                        {"AttributeName": "pk", "AttributeType": "S"},
                        {"AttributeName": "sk", "AttributeType": "S"},
                        {"AttributeName": "tag", "AttributeType": "S"},
                    ],
                    "GlobalSecondaryIndexUpdates": [{"Create": {
                        "IndexName": "by-tag",
                        "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                        "Projection": {"ProjectionType": "KEYS_ONLY"},
                    }}],
                })
            },
            status: "UPDATING",
        },
        Settles {
            case: "an index removed from the table",
            members: || {
                json!({"GlobalSecondaryIndexUpdates": [{"Delete": {"IndexName": INDEX}}]})
            },
            status: "UPDATING",
        },
        Settles {
            case: "the table's capacity mode",
            members: || {
                json!({
                    "BillingMode": "PROVISIONED",
                    "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
                    "GlobalSecondaryIndexUpdates": [{"Update": {
                        "IndexName": INDEX,
                        "ProvisionedThroughput": {"ReadCapacityUnits": 5,
                                                  "WriteCapacityUnits": 5},
                    }}],
                })
            },
            status: "UPDATING",
        },
    ]
}

/// The update `members` asks for on `table`, as one request.
fn update(table: &str, members: Value) -> Value {
    let mut request = json!({"TableName": table});
    for (member, value) in members.as_object().cloned().unwrap_or_default() {
        request[member] = value;
    }
    request
}

#[tokio::test]
async fn an_update_reports_updating_only_for_work_that_outlives_the_call() {
    for (row, Settles { case, members, status }) in settles().into_iter().enumerate() {
        let router = emulator();
        let table = format!("CeilingSettles{row}");
        table_with_index(
            &router,
            &table,
            Some(json!({"MaxReadRequestUnits": 20, "MaxWriteRequestUnits": 10})),
        )
        .await;

        let answered = ok(&router, "UpdateTable", update(&table, members())).await;
        assert_eq!(
            answered["TableDescription"]["TableStatus"],
            json!(status),
            "case {case:?}: expected the table reported {status}, got {answered}"
        );
    }
}

#[tokio::test]
async fn a_cleared_dimension_is_reported_by_no_read_and_stated_by_the_call_that_cleared_it() {
    let router = emulator();
    let table = "CeilingCleared";
    table_with_index(
        &router,
        table,
        Some(json!({"MaxReadRequestUnits": 20, "MaxWriteRequestUnits": 10})),
    )
    .await;

    // Each step: the ceiling the update asks for, the block the update's own ANSWER carries,
    // and the block a later READ reports — they differ exactly where the call REMOVED a
    // maximum, which the answer states through the member it was asked through while the read
    // reports only the maxima in force.
    let steps: [(&str, Value, Value, Value); 5] = [
        (
            "one dimension raised",
            json!({"MaxReadRequestUnits": 300}),
            json!({"MaxReadRequestUnits": 300, "MaxWriteRequestUnits": 10}),
            json!({"MaxReadRequestUnits": 300, "MaxWriteRequestUnits": 10}),
        ),
        (
            "the read dimension cleared",
            json!({"MaxReadRequestUnits": -1}),
            json!({"MaxReadRequestUnits": -1, "MaxWriteRequestUnits": 10}),
            json!({"MaxWriteRequestUnits": 10}),
        ),
        (
            "the read dimension set again",
            json!({"MaxReadRequestUnits": 1}),
            json!({"MaxReadRequestUnits": 1, "MaxWriteRequestUnits": 10}),
            json!({"MaxReadRequestUnits": 1, "MaxWriteRequestUnits": 10}),
        ),
        (
            "the write dimension cleared",
            json!({"MaxWriteRequestUnits": -1}),
            json!({"MaxReadRequestUnits": 1, "MaxWriteRequestUnits": -1}),
            json!({"MaxReadRequestUnits": 1}),
        ),
        (
            "the last dimension cleared too",
            json!({"MaxReadRequestUnits": -1}),
            json!({"MaxReadRequestUnits": -1}),
            json!(null),
        ),
    ];

    for (case, requested, answered, read) in steps {
        let answer = ok(
            &router,
            "UpdateTable",
            json!({
                "TableName": table,
                "GlobalSecondaryIndexUpdates": [{"Update": {
                    "IndexName": INDEX,
                    "OnDemandThroughput": requested.clone(),
                }}],
            }),
        )
        .await;
        assert_eq!(
            index_named(&answer["TableDescription"], INDEX)["OnDemandThroughput"],
            answered,
            "case {case:?}: expected the answer to report {answered} after {requested}, got \
             {answer}"
        );

        let described = describe_when_active(&router, case, table).await;
        assert_eq!(
            index_named(&described, INDEX)["OnDemandThroughput"],
            read,
            "case {case:?}: a later read reports {read}, got {described}"
        );
    }
}
