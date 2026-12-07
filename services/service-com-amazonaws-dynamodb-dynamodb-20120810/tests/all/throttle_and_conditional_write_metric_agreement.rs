// SPDX-License-Identifier: CC0-1.0

//! That the `AWS/DynamoDB` counting series this service publishes are derived from the SAME
//! accounting that produced the answers its callers observed.
//!
//! The rule pinned here:
//!
//! > a counting series a table publishes is booked where the answer is decided, so the `Sum`
//! > a client reads back over a window holding the whole run equals the count that client
//! > observed. A capacity ceiling that turns a write or a read down books one
//! > `WriteThrottleEvents` / `ReadThrottleEvents` EVENT per operation it turned down ("a
//! > single request can result in multiple events"), beside the one `ThrottledRequests` the
//! > whole request books under the `{TableName, Operation}` pair; the capacity the admitted
//! > operations consumed is booked into `ConsumedWriteCapacityUnits` /
//! > `ConsumedReadCapacityUnits`; and a conditional write the service refuses books one
//! > `ConditionalCheckFailedRequests`. Each family is published under the dimension set
//! > DynamoDB reports it on and under no other.
//!
//! So the three figures of one run agree with each other: a table that refused 100 of its
//! caller's writes does not read as a table under no pressure, and one whose writers keep
//! losing optimistic-concurrency races does not read as idle.
//!
//! Rules are asserted over a SET of inputs: which half of the throughput the ceiling bound
//! (write and read), the surface the run was made with (the single-item writes, which turn
//! ONE event down per refused request, `BatchWriteItem`, which can have many events of
//! one request turned down, and the transactional surfaces, whose admission is
//! all-or-nothing), and, for the conditional family, every surface that refuses a
//! write for its condition. Every request goes over the wire through the same
//! `MultiServiceRouter` the emulator's front doors use, with CloudWatch mounted beside this
//! service on the one shared engine exactly as `core/router` assembles them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, dynamodb_series_sum, emulator_with_cloudwatch, error_code, ok,
};

/// Ample capacity for the half of the throughput a run does not measure, so the only
/// ceiling a run can hit is the one it is about.
const AMPLE_UNITS: i64 = 4000;

/// How many requests a run makes: more one-unit operations than the documented burst window
/// behind a one-unit-per-second table could ever hold ("DynamoDB currently retains up to 300
/// seconds (5 minutes) of unused read and write capacity"), so part of every run is turned
/// down whatever the table had accumulated.
const RUN_LENGTH: usize = 400;

/// How many requests one `BatchWriteItem` carries at most: `BatchWriteItem$RequestItems` is
/// `@length(1..25)`.
const MAX_BATCH_REQUESTS: usize = 25;

/// How many batches the batch run makes: 16 batches of 25 one-unit writes ask for 400 units,
/// which is past the same window.
const BATCH_RUN_LENGTH: usize = 16;

/// The `{TableName}` dimension set a table-wide family is published under.
fn table_only(table: &str) -> Value {
    json!([{"Name": "TableName", "Value": table}])
}

/// The `{TableName, Operation}` pair the per-API families are published under.
fn table_and_operation(table: &str, operation: &str) -> Value {
    json!([
        {"Name": "TableName", "Value": table},
        {"Name": "Operation", "Value": operation},
    ])
}

/// Create a provisioned table whose `half` of the throughput is one unit per second and
/// whose other half is ample, and wait out its `CREATING` span.
async fn one_unit_table(router: &MultiServiceRouter, table: &str, reads: bool) {
    let (read, write) = if reads {
        (1, AMPLE_UNITS)
    } else {
        (AMPLE_UNITS, 1)
    };
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": read, "WriteCapacityUnits": write},
        }),
    )
    .await;
    describe_when_active(router, table, table).await;
}

#[tokio::test]
async fn the_write_throttle_series_counts_exactly_the_writes_the_ceiling_turned_down() {
    // Rows: the single-item write surfaces, each of which has ONE event turned down per
    // request the ceiling refused — so for them the event count and the request count
    // coincide, which is what makes the batch row below the one that tells them apart.
    for (position, operation) in ["PutItem", "UpdateItem", "DeleteItem"]
        .into_iter()
        .enumerate()
    {
        let case = format!("a run of {operation}");
        let router = emulator_with_cloudwatch();
        let table = format!("WriteThrottled{position}");
        one_unit_table(&router, &table, false).await;

        let mut admitted = 0usize;
        let mut turned_down = 0usize;
        for slot in 0..RUN_LENGTH {
            let key = format!("k{slot}");
            let body = match operation {
                "PutItem" => json!({
                    "TableName": &table,
                    "Item": {"pk": {"S": key}, "payload": {"S": "x"}},
                }),
                "UpdateItem" => json!({
                    "TableName": &table,
                    "Key": {"pk": {"S": key}},
                    "UpdateExpression": "SET payload = :p",
                    "ExpressionAttributeValues": {":p": {"S": "x"}},
                }),
                _ => json!({"TableName": &table, "Key": {"pk": {"S": key}}}),
            };
            let (status, answered) = call(&router, operation, body).await;
            if status == 200 {
                admitted += 1;
                continue;
            }
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ProvisionedThroughputExceededException"),
                "case {case}, request {slot}: a write past the provisioning is refused for \
                 the throughput, got {status} with {answered}"
            );
            turned_down += 1;
        }
        assert!(
            admitted > 0 && turned_down > 0,
            "case {case}: the run must have part of it served and part of it turned down, got \
             {admitted} served and {turned_down} turned down"
        );

        let events = dynamodb_series_sum(&router, "WriteThrottleEvents", table_only(&table)).await;
        assert_eq!(
            events,
            turned_down as f64,
            "case {case}: WriteThrottleEvents must count every write the ceiling turned down, \
             got {events} for {turned_down} refusals"
        );
        let requests = dynamodb_series_sum(
            &router,
            "ThrottledRequests",
            table_and_operation(&table, operation),
        )
        .await;
        assert_eq!(
            requests,
            turned_down as f64,
            "case {case}: ThrottledRequests must count one per request the ceiling turned \
             down, got {requests} for {turned_down} refusals"
        );
        let consumed =
            dynamodb_series_sum(&router, "ConsumedWriteCapacityUnits", table_only(&table)).await;
        assert_eq!(
            consumed,
            admitted as f64,
            "case {case}: the consumption series must carry the one unit each admitted write \
             cost, got {consumed} for {admitted} served"
        );
        // Nothing was booked on the OTHER half of the throughput: the run spent no read
        // capacity and had no read turned down.
        let read_events =
            dynamodb_series_sum(&router, "ReadThrottleEvents", table_only(&table)).await;
        assert_eq!(
            read_events, 0.0,
            "case {case}: a write run books nothing in the read series, got {read_events}"
        );
    }
}

#[tokio::test]
async fn a_batch_books_one_event_per_write_it_had_turned_down() {
    // The row that tells the two throttle families apart: "a single request can result in
    // multiple events. For example, a BatchWriteItem that writes 10 items can result in up
    // to 10 write events", while `ThrottledRequests` "is incremented by one if any event
    // within a request exceeds a provisioned throughput limit".
    let case = "a run of BatchWriteItem";
    let router = emulator_with_cloudwatch();
    let table = "BatchThrottled";
    one_unit_table(&router, table, false).await;

    let mut handed_back = 0usize;
    let mut batches_with_residue = 0usize;
    for slot in 0..BATCH_RUN_LENGTH {
        let requests: Vec<Value> = (0..MAX_BATCH_REQUESTS)
            .map(|within| {
                json!({"PutRequest": {"Item": {
                    "pk": {"S": format!("k{slot}-{within}")},
                    "payload": {"S": "x"},
                }}})
            })
            .collect();
        let answered = ok(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": {table: requests}}),
        )
        .await;
        let residue = answered["UnprocessedItems"][table]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        if residue > 0 {
            batches_with_residue += 1;
            handed_back += residue;
        }
    }
    assert!(
        handed_back > batches_with_residue,
        "case {case}: the run must hand several writes of one request back, got {handed_back} \
         writes over {batches_with_residue} requests"
    );

    let events = dynamodb_series_sum(&router, "WriteThrottleEvents", table_only(table)).await;
    assert_eq!(
        events,
        handed_back as f64,
        "case {case}: WriteThrottleEvents must count every write handed back, got {events} for \
         {handed_back} handed back"
    );
    let requests = dynamodb_series_sum(
        &router,
        "ThrottledRequests",
        table_and_operation(table, "BatchWriteItem"),
    )
    .await;
    assert_eq!(
        requests,
        batches_with_residue as f64,
        "case {case}: ThrottledRequests must count one per request that had an event turned \
         down, got {requests} for {batches_with_residue} such requests"
    );
}

#[tokio::test]
async fn the_read_throttle_series_counts_exactly_the_reads_the_ceiling_turned_down() {
    let case = "a run of GetItem";
    let router = emulator_with_cloudwatch();
    let table = "ReadThrottled";
    one_unit_table(&router, table, true).await;
    // The one item every read of the run reads, written against the ample write capacity
    // beside the read ceiling under test.
    ok(
        &router,
        "PutItem",
        json!({"TableName": table, "Item": {"pk": {"S": "read"}}}),
    )
    .await;

    let mut admitted = 0usize;
    let mut turned_down = 0usize;
    for slot in 0..RUN_LENGTH {
        let (status, answered) = call(
            &router,
            "GetItem",
            json!({
                "TableName": table,
                "Key": {"pk": {"S": "read"}},
                "ConsistentRead": true,
            }),
        )
        .await;
        if status == 200 {
            admitted += 1;
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ProvisionedThroughputExceededException"),
            "case {case}, request {slot}: a read past the provisioning is refused for the \
             throughput, got {status} with {answered}"
        );
        turned_down += 1;
    }
    assert!(
        admitted > 0 && turned_down > 0,
        "case {case}: the run must have part of it served and part of it turned down, got \
         {admitted} served and {turned_down} turned down"
    );

    let events = dynamodb_series_sum(&router, "ReadThrottleEvents", table_only(table)).await;
    assert_eq!(
        events,
        turned_down as f64,
        "case {case}: ReadThrottleEvents must count every read the ceiling turned down, got \
         {events} for {turned_down} refusals"
    );
    let consumed =
        dynamodb_series_sum(&router, "ConsumedReadCapacityUnits", table_only(table)).await;
    assert_eq!(
        consumed,
        admitted as f64,
        "case {case}: the consumption series must carry the one unit each admitted read cost, \
         got {consumed} for {admitted} served"
    );
}

#[tokio::test]
async fn a_transaction_a_ceiling_turns_down_books_its_event_too() {
    // The rule holds for the surfaces whose admission is all-or-nothing: "the entire
    // transaction is rejected" when a table cannot serve its part, and that refusal is one
    // the ceiling turned down, so it is booked exactly as a single-item write's is. Rows:
    // the two transactional surfaces, the write half and the read half.
    for (case, operation, reads) in [
        ("a run of TransactWriteItems", "TransactWriteItems", false),
        ("a run of TransactGetItems", "TransactGetItems", true),
    ] {
        let router = emulator_with_cloudwatch();
        let table = if reads {
            "TransactRead"
        } else {
            "TransactWrite"
        };
        one_unit_table(&router, table, reads).await;
        if reads {
            // The one item every read of the run reads, written against the ample write
            // capacity beside the read ceiling under test.
            ok(
                &router,
                "PutItem",
                json!({"TableName": table, "Item": {"pk": {"S": "read"}}}),
            )
            .await;
        }

        let mut turned_down = 0usize;
        for slot in 0..RUN_LENGTH {
            let body = if reads {
                json!({"TransactItems": [{"Get": {
                    "TableName": table,
                    "Key": {"pk": {"S": "read"}},
                }}]})
            } else {
                json!({"TransactItems": [{"Put": {
                    "TableName": table,
                    "Item": {"pk": {"S": format!("k{slot}")}, "payload": {"S": "x"}},
                }}]})
            };
            let (status, answered) = call(&router, operation, body).await;
            if status == 200 {
                continue;
            }
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ProvisionedThroughputExceededException"),
                "case {case}, request {slot}: a transaction past the provisioning is refused \
                 for the throughput, got {status} with {answered}"
            );
            turned_down += 1;
        }
        assert!(
            turned_down > 0,
            "case {case}: the run must have part of it turned down, got {turned_down}"
        );

        let metric = if reads {
            "ReadThrottleEvents"
        } else {
            "WriteThrottleEvents"
        };
        let events = dynamodb_series_sum(&router, metric, table_only(table)).await;
        assert_eq!(
            events,
            turned_down as f64,
            "case {case}: {metric} must count every transaction the ceiling turned down, got \
             {events} for {turned_down} refusals"
        );
    }
}

#[tokio::test]
async fn the_conditional_check_series_counts_exactly_the_refusals_the_client_observed() {
    // Rows: every surface that refuses a write because the condition it stated was not met,
    // and how many such refusals the row issues — so the Sum is a count of REFUSALS rather
    // than of requests or of surfaces.
    let router = emulator_with_cloudwatch();
    let table = "ConditionRefused";
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, table, table).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": table, "Item": {"pk": {"S": "held"}}}),
    )
    .await;

    // Each row's condition cannot hold for the item that stands at the key, so every one of
    // its attempts is refused.
    let rows: [(&str, &str, Value, usize); 3] = [
        (
            "a conditional PutItem",
            "PutItem",
            json!({
                "TableName": table,
                "Item": {"pk": {"S": "held"}},
                "ConditionExpression": "attribute_not_exists(pk)",
            }),
            5,
        ),
        (
            "a conditional UpdateItem",
            "UpdateItem",
            json!({
                "TableName": table,
                "Key": {"pk": {"S": "held"}},
                "UpdateExpression": "SET payload = :p",
                "ExpressionAttributeValues": {":p": {"S": "x"}},
                "ConditionExpression": "attribute_exists(absent)",
            }),
            4,
        ),
        (
            "a conditional DeleteItem",
            "DeleteItem",
            json!({
                "TableName": table,
                "Key": {"pk": {"S": "held"}},
                "ConditionExpression": "attribute_exists(absent)",
            }),
            3,
        ),
    ];

    let mut refusals = 0usize;
    for (case, operation, body, attempts) in rows {
        for attempt in 0..attempts {
            let (status, answered) = call(&router, operation, body.clone()).await;
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ConditionalCheckFailedException"),
                "case {case}, attempt {attempt}: the write must be refused for its condition, \
                 got {status} with {answered}"
            );
            refusals += 1;
        }
    }

    let counted = dynamodb_series_sum(
        &router,
        "ConditionalCheckFailedRequests",
        table_only(table),
    )
    .await;
    assert_eq!(
        counted, refusals as f64,
        "case the conditional series: the Sum must equal the refusals the client observed, got \
         {counted} for {refusals}"
    );
    // The family is published under the table's own dimension set and under no other, so a
    // read of the pair names a series DynamoDB does not have.
    let under_pair = dynamodb_series_sum(
        &router,
        "ConditionalCheckFailedRequests",
        table_and_operation(table, "PutItem"),
    )
    .await;
    assert_eq!(
        under_pair, 0.0,
        "case the conditional series: it is published under {{TableName}} alone, got \
         {under_pair} under the pair"
    );
}
