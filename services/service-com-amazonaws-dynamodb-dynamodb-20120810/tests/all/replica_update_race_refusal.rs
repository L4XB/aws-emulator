// SPDX-License-Identifier: CC0-1.0

//! How a second act on a table's REPLICATION GROUP is refused while a change to that group
//! is still in flight.
//!
//! The rule pinned here:
//!
//! > a request that acts on a replication group whose own change the clock still owes
//! > conflicts with THAT change rather than with the table at large ("You tried to update a
//! > resource that was already being updated" — the `ResourceInUseException` doc), so the
//! > loser of a race between two replica updates is refused HTTP 400
//! > `ResourceInUseException` naming the replica update that is still running and the Region
//! > it is running on, and it changes nothing. A request that acts on something ELSE while
//! > the same group change is in flight earns the table-wide busy sentence instead, so a
//! > client can tell a retryable replica-update race from a table that is merely busy.
//!
//! Rules are asserted over a SET of inputs: which action the loser asked for (a second
//! `Create` of another Region, an `Update` of the Region the winner added, a `Delete` of it,
//! and a witness `Create`), crossed against the contrast row that names no replica action at
//! all. Every request goes over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, table_when,
                      REGION};

/// The Region the winning replica update adds, which is the member whose change is in
/// flight while the loser is answered.
const WINNER_REGION: &str = "us-west-2";

/// The Region a losing `Create` asks for, so the loser's own action names a member the group
/// does not hold yet.
const LOSER_REGION: &str = "eu-west-1";

/// The sentence a request that acts on a group whose own change is still in flight is
/// refused with: the in-use prefix every such refusal of this service carries, with the
/// detail naming the replica update that is running and the Region it is running on.
fn replica_in_flight(table: &str, region: &str) -> String {
    format!(
        "Attempt to change a resource which is still in use: Table replicas are currently \
         being updated. Table: {table}, Replica: {region}"
    )
}

/// The table-wide busy sentence a change that acts on something else earns while an update
/// is in flight.
fn table_being_updated(table: &str) -> String {
    format!("Attempt to change a resource which is still in use: Table is being updated: {table}")
}

/// Create a provisioned table keyed on `Id` and wait out its `CREATING` span.
async fn active_table(router: &MultiServiceRouter, table: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": "Id", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "Id", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 5},
        }),
    )
    .await;
    describe_when_active(router, table, table).await;
}

/// The replica of `region` in one table description, or `Value::Null` when the group holds
/// none.
fn replica_in(table: &Value, region: &str) -> Value {
    table["Replicas"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|replica| replica["RegionName"] == json!(region))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Poll `DescribeTable` until every member of the group reports `ACTIVE`, and answer the
/// description it reported then.
async fn group_when_settled(router: &MultiServiceRouter, case: &str, table: &str) -> Value {
    table_when(router, case, REGION, table, |described| {
        described["TableStatus"] == json!("ACTIVE")
            && described["Replicas"]
                .as_array()
                .is_none_or(|replicas| {
                    replicas
                        .iter()
                        .all(|replica| replica["ReplicaStatus"] == json!("ACTIVE"))
                })
    })
    .await
}

#[tokio::test]
async fn the_loser_of_a_replica_update_race_is_refused_with_the_replica_update_in_flight() {
    // Rows: every action a losing racer can ask of the group — another Region added, the
    // Region the winner added updated or deleted, and a witness added — each of which is
    // work on the group whose change is already running.
    let rows: [(&str, Value); 4] = [
        (
            "a second Create, of another Region",
            json!({"ReplicaUpdates": [{"Create": {"RegionName": LOSER_REGION}}]}),
        ),
        (
            "an Update of the Region the winner added",
            json!({"ReplicaUpdates": [{"Update": {
                "RegionName": WINNER_REGION,
                "ProvisionedThroughputOverride": {"ReadCapacityUnits": 7},
            }}]}),
        ),
        (
            "a Delete of the Region the winner added",
            json!({"ReplicaUpdates": [{"Delete": {"RegionName": WINNER_REGION}}]}),
        ),
        (
            "a witness Create",
            json!({"GlobalTableWitnessUpdates": [{"Create": {"RegionName": LOSER_REGION}}]}),
        ),
    ];

    for (position, (case, loser)) in rows.into_iter().enumerate() {
        let router = emulator();
        let table = format!("Raced{position}");
        active_table(&router, &table).await;

        // The winner: the replica update that gets there first, which the clock still owes
        // its completion when the loser arrives.
        let won = ok(
            &router,
            "UpdateTable",
            json!({
                "TableName": &table,
                "ReplicaUpdates": [{"Create": {"RegionName": WINNER_REGION}}],
            }),
        )
        .await;
        assert_eq!(
            replica_in(&won["TableDescription"], WINNER_REGION)["ReplicaStatus"],
            json!("CREATING"),
            "case {case}: the winning update reports the replica it is adding, got {won}"
        );

        let mut body = loser.clone();
        body["TableName"] = json!(&table);
        let (status, answered) = call(&router, "UpdateTable", body).await;
        assert_eq!(
            (status, error_code(&answered).as_str(), message(&answered)),
            (
                400,
                "ResourceInUseException",
                replica_in_flight(&table, WINNER_REGION),
            ),
            "case {case}: the loser must be refused for the replica update that is still \
             running, got {status} with {answered}"
        );

        // The refusal changed nothing: the group is still the one the winner asked for, and
        // the Region a losing Create named holds no table.
        let settled = group_when_settled(&router, case, &table).await;
        assert_eq!(
            (
                replica_in(&settled, WINNER_REGION)["ReplicaStatus"].clone(),
                settled["Replicas"].as_array().map(Vec::len),
                settled["GlobalTableWitnesses"].clone(),
            ),
            (json!("ACTIVE"), Some(1), Value::Null),
            "case {case}: the refused loser left the group exactly as the winner made it, got \
             {settled}"
        );
        let (absent_status, absent) = crate::emulator::call_in(
            &router,
            LOSER_REGION,
            "DescribeTable",
            json!({"TableName": &table}),
        )
        .await;
        assert_eq!(
            (absent_status, error_code(&absent).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case}: no table appeared in the Region the refused action named, got \
             {absent_status} with {absent}"
        );
    }
}

#[tokio::test]
async fn a_change_that_is_not_about_the_group_earns_the_table_wide_sentence() {
    // The contrast that makes the refusal above worth telling apart: with the very same
    // replica update in flight, a request that acts on something else is refused for the
    // TABLE being updated, naming no replica at all.
    let router = emulator();
    let table = "RacedContrast";
    active_table(&router, table).await;
    ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": table,
            "ReplicaUpdates": [{"Create": {"RegionName": WINNER_REGION}}],
        }),
    )
    .await;

    for (case, body) in [
        (
            "a deletion-protection change",
            json!({"TableName": table, "DeletionProtectionEnabled": true}),
        ),
        (
            "a table-class change",
            json!({"TableName": table, "TableClass": "STANDARD_INFREQUENT_ACCESS"}),
        ),
    ] {
        let (status, answered) = call(&router, "UpdateTable", body).await;
        assert_eq!(
            (status, error_code(&answered).as_str(), message(&answered)),
            (
                400,
                "ResourceInUseException",
                table_being_updated(table),
            ),
            "case {case}: a change that is not about the group earns the table-wide sentence, \
             got {status} with {answered}"
        );
    }
}

#[tokio::test]
async fn the_same_replica_update_is_served_once_the_group_has_settled() {
    // The positive control: nothing about the losing actions is permanently barred. Once the
    // clock has made the winner's change due, the action that was refused is served and the
    // group carries what it asked for.
    let router = emulator();
    let table = "RacedThenServed";
    active_table(&router, table).await;
    ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": table,
            "ReplicaUpdates": [{"Create": {"RegionName": WINNER_REGION}}],
        }),
    )
    .await;
    group_when_settled(&router, "the winner's change", table).await;

    let served = ok(
        &router,
        "UpdateTable",
        json!({
            "TableName": table,
            "ReplicaUpdates": [{"Create": {"RegionName": LOSER_REGION}}],
        }),
    )
    .await;
    assert_eq!(
        replica_in(&served["TableDescription"], LOSER_REGION)["ReplicaStatus"],
        json!("CREATING"),
        "case after the group settled: the same action is served, got {served}"
    );
    let settled = group_when_settled(&router, "both replicas", table).await;
    let mut regions: Vec<String> = settled["Replicas"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|replica| {
            replica["RegionName"]
                .as_str()
                .unwrap_or("<no RegionName>")
                .to_string()
        })
        .collect();
    regions.sort();
    assert_eq!(
        regions,
        vec![LOSER_REGION.to_string(), WINNER_REGION.to_string()],
        "case after the group settled: the group spans both Regions, got {settled}"
    );
}
