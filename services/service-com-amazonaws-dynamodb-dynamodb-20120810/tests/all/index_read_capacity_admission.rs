// SPDX-License-Identifier: CC0-1.0

//! The read capacity a GLOBAL SECONDARY INDEX is provisioned for bounds the reads served FROM
//! that index.
//!
//! RULE: a global secondary index carries provisioned throughput of its own — a request states
//! it in that index's `ProvisionedThroughput`, separately from the table's
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#GlobalSecondaryIndex")`) — and
//! "provisioned throughput is the maximum amount of capacity that an application can consume
//! from a table or index" per second, so a read served from an index is admitted against THAT
//! index's capacity and refused `ProvisionedThroughputExceededException` past it, with the
//! sentence that names the INDEX dimension (raising the table's provisioning relieves nothing)
//! and a `ThrottlingReason` whose reason names the index resource and whose `resource` is the
//! index's own ARN — "the Amazon Resource Name (ARN) of the DynamoDB table or index that
//! experienced the throttling event" (`ThrottlingReason$resource`).
//!
//! The rows differ along what the rule generalises over: the read surface the request arrives
//! on (`Query`, `Scan` and the PartiQL `SELECT`, each pointed at the index) and the index's
//! own provisioning (one at the smallest capacity an index can carry, one provisioned amply).
//! The controls are what the rule separates: the TABLE's own capacity is untouched by an
//! index that has run out, and an amply provisioned index of the same table serves the same
//! reads.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row reads, provisioned far above what any row spends so the TABLE's own
/// ceiling is never what answers a row.
const TABLE: &str = "IndexCapacity";

/// The index under test, at the smallest capacity an index can carry: the whole credit it can
/// hold is spent in a handful of reads.
const NARROW_INDEX: &str = "by-tag";

/// The index beside it, provisioned amply: the control for every row.
const WIDE_INDEX: &str = "by-holder";

/// The read capacity the narrow index is provisioned for.
const NARROW_READ_UNITS: i64 = 1;

/// The read capacity the table and the wide index carry, which no row here can exhaust.
const AMPLE_READ_UNITS: i64 = 4000;

/// The bytes the item carries: "one read request unit represents one strongly consistent read
/// request ... for an item up to 4 KB in size", so one read of this item costs about a hundred
/// units and the narrow index cannot cover two of them however long it has been idle.
const ITEM_BYTES: usize = 399 * 1024;

/// How many reads a loop drives before it gives up on ever being throttled: far past the burst
/// a 1-RCU index can hold, so an index that throttles nothing is reported as such rather than
/// looping.
const MOST_READS: usize = 24;

/// The sentence a read past an INDEX's provisioned capacity earns.
const INDEX_EXCEEDED: &str =
    "The level of configured provisioned throughput for one or more global secondary indexes \
     of the table was exceeded. Consider increasing your provisioning level for the \
     under-provisioned global secondary indexes with the UpdateTable API";

/// The ARN of one index of [`TABLE`], as `GlobalSecondaryIndexDescription$IndexArn` carries it.
fn index_arn(index: &str) -> String {
    format!("arn:aws:dynamodb:us-east-1:000000000000:table/{TABLE}/index/{index}")
}

/// Create [`TABLE`] with both indexes and write the one item every row reads.
async fn seeded(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "tag", "AttributeType": "S"},
                {"AttributeName": "holder", "AttributeType": "S"},
            ],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {
                "ReadCapacityUnits": AMPLE_READ_UNITS,
                "WriteCapacityUnits": AMPLE_READ_UNITS,
            },
            "GlobalSecondaryIndexes": [
                {
                    "IndexName": NARROW_INDEX,
                    "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                    "ProvisionedThroughput": {
                        "ReadCapacityUnits": NARROW_READ_UNITS,
                        "WriteCapacityUnits": AMPLE_READ_UNITS,
                    },
                },
                {
                    "IndexName": WIDE_INDEX,
                    "KeySchema": [{"AttributeName": "holder", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                    "ProvisionedThroughput": {
                        "ReadCapacityUnits": AMPLE_READ_UNITS,
                        "WriteCapacityUnits": AMPLE_READ_UNITS,
                    },
                },
            ],
        }),
    )
    .await;
    describe_when_active(router, "create the indexed table", TABLE).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "k"}, "tag": {"S": "t"}, "holder": {"S": "o"},
                        "blob": {"S": "x".repeat(ITEM_BYTES)}}}),
    )
    .await;
}

/// The read `operation` drives against `index`, as a request body.
fn read_of(operation: &str, index: &str) -> Value {
    let attribute = if index == NARROW_INDEX { "tag" } else { "holder" };
    let value = if index == NARROW_INDEX { "t" } else { "o" };
    match operation {
        "Query" => json!({
            "TableName": TABLE,
            "IndexName": index,
            "KeyConditionExpression": format!("{attribute} = :v"),
            "ExpressionAttributeValues": {":v": {"S": value}},
        }),
        "Scan" => json!({"TableName": TABLE, "IndexName": index}),
        "ExecuteStatement" => json!({
            "Statement": format!(
                "SELECT * FROM \"{TABLE}\".\"{index}\" WHERE {attribute} = '{value}'"
            ),
        }),
        other => panic!("no request shape for {other}"),
    }
}

/// Drive `operation` against `index` until it is refused, or until [`MOST_READS`] reads have
/// been served. Answers the refusal body, or `None` when every read was served.
async fn read_until_throttled(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    index: &str,
) -> Option<Value> {
    for attempt in 0..MOST_READS {
        let (status, body) = call(router, operation, read_of(operation, index)).await;
        if status == 200 {
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: read {attempt} was refused with an unexpected status, got {status} \
             {body}"
        );
        return Some(body);
    }
    None
}

#[tokio::test]
async fn a_read_past_an_index_provisioned_capacity_names_the_index() {
    let router = emulator();
    seeded(&router).await;

    for operation in ["Query", "Scan", "ExecuteStatement"] {
        let case = format!("{operation} against a {NARROW_READ_UNITS}-RCU index");
        let refused = read_until_throttled(&router, &case, operation, NARROW_INDEX)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a ProvisionedThroughputExceededException within \
                     {MOST_READS} reads of a {ITEM_BYTES}-byte item, every read was served"
                )
            });
        assert_eq!(
            (
                error_code(&refused).as_str(),
                message(&refused).as_str()
            ),
            ("ProvisionedThroughputExceededException", INDEX_EXCEEDED),
            "case {case:?}: expected the sentence that names the index dimension, got {refused}"
        );
        assert_eq!(
            (
                refused["ThrottlingReasons"][0]["reason"].clone(),
                refused["ThrottlingReasons"][0]["resource"].clone()
            ),
            (
                json!("IndexReadProvisionedThroughputExceeded"),
                json!(index_arn(NARROW_INDEX))
            ),
            "case {case:?}: expected the index ceiling's own reason over the index's ARN, got \
             {refused}"
        );

        // CONTROL 1: the TABLE's own capacity is untouched by the index that ran out, so the
        // same read of the table is served.
        let (status, body) = call(
            &router,
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "k"}}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a read of the table spends the table's own capacity, got {status} \
             with {body}"
        );

        // CONTROL 2: an amply provisioned index of the SAME table serves the same read.
        let served = read_until_throttled(&router, &case, operation, WIDE_INDEX).await;
        assert!(
            served.is_none(),
            "case {case:?}: an index provisioned for {AMPLE_READ_UNITS} read units covers these \
             reads, got {served:?}"
        );
    }
}
