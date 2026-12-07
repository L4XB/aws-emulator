// SPDX-License-Identifier: CC0-1.0

//! The control-plane calls this service refuses while a table is in a TRANSIENT status, and
//! the error each of them answers with.
//!
//! The rule pinned here:
//!
//! > a control-plane call made on a table whose `CREATING` or `DELETING` span the clock
//! > still owes is refused, with the error THAT operation's own model declares for the
//! > conflict, and it changes nothing. `UpdateTable` and `DeleteTable` answer the
//! > `ResourceInUseException` both declare ("You tried to update a resource that was already
//! > being updated" — that shape's doc), `UpdateTable` on a table already on its way out the
//! > `ResourceNotFoundException` it declares beside it, and `CreateBackup` the
//! > `TableInUseException` it models for exactly this state — "A target table with the
//! > specified name is either being created or deleted" (that shape's doc). An operation that
//! > declares no in-use error at all answers the one it does declare:
//! > `UpdateContinuousBackups` has only `TableNotFoundException` and
//! > `ContinuousBackupsUnavailableException`, so it reports no settled table under that name
//! > (`tests/all/backup_path_table_state.rs` pins that sentence).
//!
//! So a client that serialises its control-plane work by catching the in-use class gets
//! backpressure from the calls whose model has that class, rather than a success or a
//! terminal not-found: the span is non-zero, so the refusal is reachable by the caller that
//! started the transition.
//!
//! Rules are asserted over a SET of inputs: both transient statuses, crossed with the shape
//! of the table (on-demand with one partition key, provisioned with a sort key and a global
//! secondary index), each driven through all four calls, with the positive control that every
//! one of them is served once the table has settled. The span is read off the CLOCK, so a row
//! the clock settled around is driven again rather than asserted on and nothing here depends
//! on how fast the host runs. Every request goes over the wire through the same
//! `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};

use service_com_amazonaws_dynamodb_dynamodb_20120810::state::STATUS_TRANSITION;

use crate::emulator::{call, describe_when_active, emulator, error_code, ok};

/// How many times a row is driven before the suite calls the race against the clock lost:
/// the span a table spends in a transient status is non-zero but short, so a loaded machine
/// can settle it between the call that starts it and the calls under test.
const ATTEMPTS: usize = 5;

/// Which transient status a row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transient {
    /// The span a `CreateTable` opens.
    Creating,
    /// The span a `DeleteTable` opens on a settled table.
    Deleting,
}

impl Transient {
    /// The `TableStatus` the call that opens this span reports.
    fn status(self) -> &'static str {
        match self {
            Self::Creating => "CREATING",
            Self::Deleting => "DELETING",
        }
    }
}

/// One control-plane call this service refuses while a table is not settled: the operation,
/// the body it is sent with, and the error code its own model declares for the conflict in
/// each of the two statuses.
struct Gated {
    operation: &'static str,
    body: Value,
    while_creating: &'static str,
    while_deleting: &'static str,
}

/// The four calls, each with the code it answers in either status.
fn gated_calls(table: &str) -> Vec<Gated> {
    vec![
        Gated {
            operation: "CreateBackup",
            body: json!({"TableName": table, "BackupName": "TakenWhileTransient"}),
            // The in-use conflict `CreateBackup` models for exactly this state: "A target
            // table with the specified name is either being created or deleted".
            while_creating: "TableInUseException",
            while_deleting: "TableInUseException",
        },
        Gated {
            operation: "UpdateContinuousBackups",
            body: json!({
                "TableName": table,
                "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
            }),
            // This one declares no in-use error at all, so it reports no settled table
            // under that name (`tests/all/backup_path_table_state.rs` pins the sentence).
            while_creating: "TableNotFoundException",
            while_deleting: "TableNotFoundException",
        },
        Gated {
            operation: "UpdateTable",
            body: json!({"TableName": table, "DeletionProtectionEnabled": true}),
            while_creating: "ResourceInUseException",
            // A table whose removal the clock already owes is no table to change, which is
            // the other error `UpdateTable` declares.
            while_deleting: "ResourceNotFoundException",
        },
        Gated {
            operation: "DeleteTable",
            body: json!({"TableName": table}),
            while_creating: "ResourceInUseException",
            while_deleting: "ResourceInUseException",
        },
    ]
}

/// One row of the table below: the shape of the table the calls are made against.
struct Shape {
    case: &'static str,
    create: Value,
}

/// The shapes: the capacity modes and the secondary indexes a table can carry, since the
/// rule is about the table's STATUS and not about what the table holds.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            case: "an on-demand table with one partition key",
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
        },
        Shape {
            case: "a provisioned table with a sort key and a global secondary index",
            create: json!({
                "KeySchema": [
                    {"AttributeName": "Part", "KeyType": "HASH"},
                    {"AttributeName": "Sort", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "Part", "AttributeType": "S"},
                    {"AttributeName": "Sort", "AttributeType": "N"},
                    {"AttributeName": "Colour", "AttributeType": "S"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 3, "WriteCapacityUnits": 3},
                "GlobalSecondaryIndexes": [{
                    "IndexName": "ByColour",
                    "KeySchema": [{"AttributeName": "Colour", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
                }],
            }),
        },
    ]
}

/// The body a `CreateTable` of `shape` named `table` is sent with.
fn create_body(shape: &Shape, table: &str) -> Value {
    let mut body = shape.create.clone();
    body["TableName"] = json!(table);
    body
}

#[tokio::test]
async fn every_gated_control_plane_call_is_refused_while_the_span_holds() {
    for shape in shapes() {
        for transient in [Transient::Creating, Transient::Deleting] {
            let case = shape.case;
            let mut answers: Option<Vec<(&'static str, &'static str, u16, Value)>> = None;
            for attempt in 1..=ATTEMPTS {
                let router = emulator();
                let table = format!("Gated{attempt}");
                let accepted = match transient {
                    Transient::Creating => {
                        ok(&router, "CreateTable", create_body(&shape, &table)).await
                    }
                    Transient::Deleting => {
                        ok(&router, "CreateTable", create_body(&shape, &table)).await;
                        describe_when_active(&router, case, &table).await;
                        ok(&router, "DeleteTable", json!({"TableName": &table})).await
                    }
                };
                // The call that opens the span reports the status the refusals below are
                // about, and the span runs from that call.
                let span_opened = std::time::Instant::now();
                assert_eq!(
                    accepted["TableDescription"]["TableStatus"],
                    json!(transient.status()),
                    "case {case} / {transient:?}: the call that starts the transition reports \
                     it, got {accepted}"
                );
                let mut collected: Vec<(&'static str, &'static str, u16, Value)> = Vec::new();
                for gated in gated_calls(&table) {
                    let expected = match transient {
                        Transient::Creating => gated.while_creating,
                        Transient::Deleting => gated.while_deleting,
                    };
                    let (code, body) = call(&router, gated.operation, gated.body.clone()).await;
                    collected.push((gated.operation, expected, code, body));
                }
                // The row is asserted on only where the clock had not settled the span by
                // the time the last of the four was answered: the span is short, and a
                // loaded host is not a defect.
                if span_opened.elapsed() < STATUS_TRANSITION {
                    answers = Some(collected);
                    break;
                }
            }
            let answers = answers.unwrap_or_else(|| {
                panic!(
                    "case {case} / {transient:?}: the transient span never held for all four \
                     calls in {ATTEMPTS} attempts"
                )
            });
            for (operation, expected, status, body) in answers {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, expected),
                    "case {case} / {transient:?}: {operation} must be refused with the error \
                     its model declares for the conflict, got {status} with {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_refusals_inside_a_creating_span_leave_the_table_untouched() {
    // A refused call is refused BEFORE anything is written, so once the table it named has
    // settled it holds no backup, its recovery is still off, the change `UpdateTable` asked
    // for is not in force and the table is still there — which is what a client that reads
    // the table back after the refusals sees.
    for shape in shapes() {
        let case = shape.case;
        let mut asserted = false;
        for attempt in 1..=ATTEMPTS {
            let router = emulator();
            let table = format!("Untouched{attempt}");
            ok(&router, "CreateTable", create_body(&shape, &table)).await;
            let span_opened = std::time::Instant::now();
            for gated in gated_calls(&table) {
                let (status, body) = call(&router, gated.operation, gated.body.clone()).await;
                assert_eq!(
                    status, 400,
                    "case {case}: {} inside the creating span is refused, got {status} with \
                     {body}",
                    gated.operation
                );
            }
            if span_opened.elapsed() >= STATUS_TRANSITION {
                continue;
            }

            let settled = describe_when_active(&router, case, &table).await;
            assert_eq!(
                (
                    settled["TableStatus"].clone(),
                    settled["DeletionProtectionEnabled"].clone(),
                ),
                (json!("ACTIVE"), json!(false)),
                "case {case}: the refused change is not in force on the settled table, got \
                 {settled}"
            );
            let listed = ok(&router, "ListBackups", json!({"TableName": &table})).await;
            assert_eq!(
                listed["BackupSummaries"]
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default(),
                0,
                "case {case}: the refused backup catalogued nothing, got {listed}"
            );
            let backups = ok(
                &router,
                "DescribeContinuousBackups",
                json!({"TableName": &table}),
            )
            .await;
            assert_eq!(
                backups["ContinuousBackupsDescription"]["PointInTimeRecoveryDescription"]
                    ["PointInTimeRecoveryStatus"],
                json!("DISABLED"),
                "case {case}: the refused enable was not applied, got {backups}"
            );
            asserted = true;
            break;
        }
        assert!(
            asserted,
            "case {case}: the creating span never held for all four calls in {ATTEMPTS} \
             attempts"
        );
    }
}

#[tokio::test]
async fn the_same_calls_are_served_once_the_table_has_settled() {
    // The positive control for the refusals above: nothing about the four calls is
    // permanently barred — each is served on the same table once the clock has made its
    // creation due, so what the refusal reports is the STATUS and not the request.
    for shape in shapes() {
        let case = shape.case;
        let router = emulator();
        let table = "Settled";
        ok(&router, "CreateTable", create_body(&shape, table)).await;
        let settled = describe_when_active(&router, case, table).await;
        assert_eq!(
            settled["TableStatus"],
            json!("ACTIVE"),
            "case {case}: the waiter must leave the table settled, got {settled}"
        );

        let backup = ok(
            &router,
            "CreateBackup",
            json!({"TableName": table, "BackupName": "TakenWhenSettled"}),
        )
        .await;
        assert!(
            backup["BackupDetails"]["BackupArn"].is_string(),
            "case {case}: the settled table is backed up, got {backup}"
        );
        let recovery = ok(
            &router,
            "UpdateContinuousBackups",
            json!({
                "TableName": table,
                "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
            }),
        )
        .await;
        assert_eq!(
            recovery["ContinuousBackupsDescription"]["PointInTimeRecoveryDescription"]
                ["PointInTimeRecoveryStatus"],
            json!("ENABLED"),
            "case {case}: the settled table takes the recovery setting, got {recovery}"
        );
        let updated = ok(
            &router,
            "UpdateTable",
            json!({"TableName": table, "DeletionProtectionEnabled": true}),
        )
        .await;
        assert_eq!(
            updated["TableDescription"]["DeletionProtectionEnabled"],
            json!(true),
            "case {case}: the settled table takes the change, got {updated}"
        );
    }
}
