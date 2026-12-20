// SPDX-License-Identifier: CC0-1.0

//! The SIZE a value an item carries for a SECONDARY-INDEX key attribute is bounded at, over a
//! table of inputs rather than one recorded write.
//!
//! The rule: the documented key-value size limits are stated for a key attribute "for a table
//! or index", so a value an item carries for an attribute some secondary index keys on is
//! bounded by the limit of the ROLE that index's key schema gives it — the documented 2048
//! bytes for a partition key and 1024 for a sort key — and a write carrying more is refused
//! HTTP 400 `ValidationException` naming the attribute, the size the value is, the limit in
//! force and the index whose key schema bounds it, with nothing written. The TABLE's own key
//! schema states its own two sentences instead, which name a key ROLE and no attribute,
//! because a table has one key schema and an item has several indexes.
//!
//! Inside `TransactWriteItems` the same violation is the failure of the ACTION that carried
//! the item — it is decided against the table's index key schema, like the TYPE rule beside it
//! (`index_key_types_and_range_refusals`) — so the transaction is CANCELLED:
//! `TransactionCanceledException`, whose message lists the per-action codes and whose
//! `CancellationReasons` carry that sentence under `ValidationError` for the offending action
//! and `None` for the rest.
//!
//! The rows differ along what the rule generalises over: the key ROLE the index gives the
//! attribute (partition and sort), the index's KIND (global and local), the attribute's TYPE
//! (`S` and `B`), how the bytes are spelled (one-byte characters, two-byte characters, binary
//! bytes), the SIZE (at the limit, one past it, further past it) and the OPERATION the write
//! arrives on (`PutItem`, `UpdateItem`, `BatchWriteItem`, `TransactWriteItems`). The limits
//! themselves are the documented key-value limits this crate states once
//! (`crate::state::MAX_PARTITION_KEY_BYTES` / `MAX_SORT_KEY_BYTES`), and the key roles come
//! from `smithy_query(query="shape", shape="com.amazonaws.dynamodb#KeySchemaElement")`
//! (`KeyType`: `HASH` - partition key, `RANGE` - sort key).

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::{
    MAX_PARTITION_KEY_BYTES, MAX_SORT_KEY_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row addresses: a composite primary key, two global secondary indexes and
/// one local one, so each bounded attribute belongs to exactly one index key schema and the
/// index a refusal names is unambiguous.
const TABLE: &str = "SizedIndexKeys";

/// The local index's sort key, bounded at [`MAX_SORT_KEY_BYTES`].
const LOCAL_SORT: &str = "label";

/// The global index's partition key, bounded at [`MAX_PARTITION_KEY_BYTES`].
const GLOBAL_PARTITION: &str = "tag";

/// The global index's own sort key, bounded at [`MAX_SORT_KEY_BYTES`] like the local one's.
const GLOBAL_SORT: &str = "edge";

/// The BINARY partition key of the second global index, bounded at the same figure its `S`
/// counterpart is: the limit is on bytes, whichever type carries them.
const GLOBAL_BINARY: &str = "blob";

/// Create [`TABLE`] and wait out the `CREATING` -> `ACTIVE` transition the clock owes it.
async fn create_indexed_table(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
                {"AttributeName": LOCAL_SORT, "AttributeType": "S"},
                {"AttributeName": GLOBAL_PARTITION, "AttributeType": "S"},
                {"AttributeName": GLOBAL_SORT, "AttributeType": "S"},
                {"AttributeName": GLOBAL_BINARY, "AttributeType": "B"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "GlobalSecondaryIndexes": [
                {
                    "IndexName": "by-tag",
                    "KeySchema": [
                        {"AttributeName": GLOBAL_PARTITION, "KeyType": "HASH"},
                        {"AttributeName": GLOBAL_SORT, "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "ALL"},
                },
                {
                    "IndexName": "by-blob",
                    "KeySchema": [{"AttributeName": GLOBAL_BINARY, "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                },
            ],
            "LocalSecondaryIndexes": [
                {
                    "IndexName": "by-label",
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": LOCAL_SORT, "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "ALL"},
                },
            ],
        }),
    )
    .await;
    describe_when_active(router, "create the indexed table", TABLE).await;
}

/// The sentence an index key value past its role's limit must carry: the attribute, the size
/// the request's value is, the limit for that role and the index whose key schema bounds it.
fn oversize(attribute: &str, size: usize, limit: i64, index: &str) -> String {
    format!(
        "One or more parameter values were invalid: Size limit exceeded for Index Key \
         {attribute} Actual Size: {size} bytes Max Size: {limit} bytes IndexName: {index}"
    )
}

/// A base64 `B` value of exactly `bytes` bytes, built from whole 3-byte groups plus a tail, so
/// a row can name a SIZE instead of a literal.
fn binary_of(bytes: usize) -> String {
    let mut encoded = "YWJj".repeat(bytes / 3);
    match bytes % 3 {
        1 => encoded.push_str("YQ=="),
        2 => encoded.push_str("YWI="),
        _ => {}
    }
    encoded
}

/// One size case: the attribute the item carries, the value it carries for it, and the
/// refusal that value must earn (`None` for a value inside its limit).
struct SizeCase {
    case: String,
    attribute: &'static str,
    value: Value,
    refusal: Option<String>,
}

/// Every row of the table, built from the documented limits rather than from literals.
fn cases() -> Vec<SizeCase> {
    let sort_limit = usize::try_from(MAX_SORT_KEY_BYTES).expect("a positive limit");
    let partition_limit = usize::try_from(MAX_PARTITION_KEY_BYTES).expect("a positive limit");
    vec![
        SizeCase {
            case: format!("a {sort_limit}-byte local index sort key is at its limit"),
            attribute: LOCAL_SORT,
            value: json!({"S": "a".repeat(sort_limit)}),
            refusal: None,
        },
        SizeCase {
            case: format!("a {}-byte local index sort key is one past it", sort_limit + 1),
            attribute: LOCAL_SORT,
            value: json!({"S": "a".repeat(sort_limit + 1)}),
            refusal: Some(oversize(
                LOCAL_SORT,
                sort_limit + 1,
                MAX_SORT_KEY_BYTES,
                "by-label",
            )),
        },
        SizeCase {
            // "é" is two UTF-8 bytes: the limit is on BYTES, so the size the sentence
            // reports is twice the characters the request wrote.
            case: format!(
                "{} two-byte characters in a local index sort key",
                sort_limit / 2 + 1
            ),
            attribute: LOCAL_SORT,
            value: json!({"S": "é".repeat(sort_limit / 2 + 1)}),
            refusal: Some(oversize(
                LOCAL_SORT,
                sort_limit + 2,
                MAX_SORT_KEY_BYTES,
                "by-label",
            )),
        },
        SizeCase {
            case: format!("a {sort_limit}-byte global index sort key is at its limit"),
            attribute: GLOBAL_SORT,
            value: json!({"S": "a".repeat(sort_limit)}),
            refusal: None,
        },
        SizeCase {
            case: format!("a {}-byte global index sort key", sort_limit + 7),
            attribute: GLOBAL_SORT,
            value: json!({"S": "a".repeat(sort_limit + 7)}),
            refusal: Some(oversize(
                GLOBAL_SORT,
                sort_limit + 7,
                MAX_SORT_KEY_BYTES,
                "by-tag",
            )),
        },
        SizeCase {
            case: format!(
                "a {partition_limit}-byte global index partition key is at its own, larger limit"
            ),
            attribute: GLOBAL_PARTITION,
            value: json!({"S": "a".repeat(partition_limit)}),
            refusal: None,
        },
        SizeCase {
            case: format!(
                "a {}-byte global index partition key is one past it",
                partition_limit + 1
            ),
            attribute: GLOBAL_PARTITION,
            value: json!({"S": "a".repeat(partition_limit + 1)}),
            refusal: Some(oversize(
                GLOBAL_PARTITION,
                partition_limit + 1,
                MAX_PARTITION_KEY_BYTES,
                "by-tag",
            )),
        },
        SizeCase {
            case: format!("a {partition_limit}-byte binary index partition key"),
            attribute: GLOBAL_BINARY,
            value: json!({"B": binary_of(partition_limit)}),
            refusal: None,
        },
        SizeCase {
            case: format!(
                "a {}-byte binary index partition key",
                partition_limit + 1
            ),
            attribute: GLOBAL_BINARY,
            value: json!({"B": binary_of(partition_limit + 1)}),
            refusal: Some(oversize(
                GLOBAL_BINARY,
                partition_limit + 1,
                MAX_PARTITION_KEY_BYTES,
                "by-blob",
            )),
        },
    ]
}

/// The item a row writes: the primary key it is addressed by plus the bounded attribute.
fn item_for(key: &str, attribute: &str, value: &Value) -> Value {
    json!({"pk": {"S": key}, "sk": {"S": "s"}, attribute: value.clone()})
}

/// The key a row's item is addressed by.
fn key_for(key: &str) -> Value {
    json!({"pk": {"S": key}, "sk": {"S": "s"}})
}

#[tokio::test]
async fn an_index_key_value_past_its_role_limit_is_refused_on_every_write_path() {
    let router = emulator();
    create_indexed_table(&router).await;

    for (row, SizeCase {
        case,
        attribute,
        value,
        refusal,
    }) in cases().into_iter().enumerate()
    {
        // One key per row, so a row that was served does not decide the next row's read.
        let key_text = format!("row-{row}");
        let item = item_for(&key_text, attribute, &value);
        let key = key_for(&key_text);

        // 1. The single-item write.
        let (status, body) = call(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": item}),
        )
        .await;
        match &refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?} (PutItem): a value inside its limit is stored, got {status} {body}"
            ),
            Some(expected) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), message(&body).as_str()),
                    (400, "ValidationException", expected.as_str()),
                    "case {case:?} (PutItem): expected {expected:?}, got {status} {body}"
                );
                let read = ok(
                    &router,
                    "GetItem",
                    json!({"TableName": TABLE, "Key": key, "ConsistentRead": true}),
                )
                .await;
                assert!(
                    read.get("Item").is_none(),
                    "case {case:?} (PutItem): a refused write stores nothing, got {read}"
                );
            }
        }

        // 2. The keyed UPDATE, which writes the same value through an expression.
        let (status, body) = call(
            &router,
            "UpdateItem",
            json!({"TableName": TABLE, "Key": key_for(&format!("{key_text}-u")),
                   "UpdateExpression": "SET #a = :v",
                   "ExpressionAttributeNames": {"#a": attribute},
                   "ExpressionAttributeValues": {":v": value.clone()}}),
        )
        .await;
        match &refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?} (UpdateItem): a value inside its limit is written, got {status} \
                 {body}"
            ),
            Some(expected) => assert_eq!(
                (status, error_code(&body).as_str(), message(&body).as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?} (UpdateItem): expected {expected:?}, got {status} {body}"
            ),
        }

        // 3. The BATCHED write, which refuses the whole batch for one bad element.
        let batched = item_for(&format!("{key_text}-b"), attribute, &value);
        let (status, body) = call(
            &router,
            "BatchWriteItem",
            json!({"RequestItems": {TABLE: [{"PutRequest": {"Item": batched}}]}}),
        )
        .await;
        match &refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?} (BatchWriteItem): a value inside its limit is stored, got {status} \
                 {body}"
            ),
            Some(expected) => assert_eq!(
                (status, error_code(&body).as_str(), message(&body).as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?} (BatchWriteItem): expected {expected:?}, got {status} {body}"
            ),
        }

        // 4. The TRANSACTION, where the same violation is the failure of the action that
        //    carried the item: the request states a sound action first, so the reason list
        //    reports `None` for it and the sentence for the one that failed.
        let sound = item_for(&format!("{key_text}-t0"), "spare", &json!({"S": "x"}));
        let offending = item_for(&format!("{key_text}-t1"), attribute, &value);
        let (status, body) = call(
            &router,
            "TransactWriteItems",
            json!({"TransactItems": [
                {"Put": {"TableName": TABLE, "Item": sound}},
                {"Put": {"TableName": TABLE, "Item": offending}},
            ]}),
        )
        .await;
        match &refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?} (TransactWriteItems): a value inside its limit commits, got \
                 {status} {body}"
            ),
            Some(expected) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), message(&body).as_str()),
                    (
                        400,
                        "TransactionCanceledException",
                        "Transaction cancelled, please refer cancellation reasons for specific \
                         reasons [None, ValidationError]"
                    ),
                    "case {case:?} (TransactWriteItems): expected the per-action cancellation, \
                     got {status} {body}"
                );
                let reasons: Vec<(String, String)> = body["CancellationReasons"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|reason| {
                        (
                            reason["Code"].as_str().unwrap_or_default().to_string(),
                            reason["Message"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect();
                assert_eq!(
                    reasons,
                    vec![
                        ("None".to_string(), String::new()),
                        ("ValidationError".to_string(), expected.clone()),
                    ],
                    "case {case:?} (TransactWriteItems): expected the offending action's reason \
                     to carry {expected:?}, got {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_tables_own_key_keeps_its_own_oversize_sentences() {
    let router = emulator();
    create_indexed_table(&router).await;
    let sort_limit = usize::try_from(MAX_SORT_KEY_BYTES).expect("a positive limit");
    let partition_limit = usize::try_from(MAX_PARTITION_KEY_BYTES).expect("a positive limit");

    // The CONTROL for the rule above: an attribute of the TABLE's own key schema is bounded
    // by the same figures and refused by the sentences that name the key ROLE, which name
    // neither an attribute nor an index.
    let rows: Vec<(String, Value, String)> = vec![
        (
            format!("a {}-byte table partition key", partition_limit + 1),
            json!({"pk": {"S": "a".repeat(partition_limit + 1)}, "sk": {"S": "s"}}),
            // DynamoDB's own sentence for a partition key past its limit, the missing space
            // before the number included.
            format!(
                "One or more parameter values were invalid: Size of hashkey has exceeded the \
                 maximum size limit of{MAX_PARTITION_KEY_BYTES} bytes"
            ),
        ),
        (
            format!("a {}-byte table sort key", sort_limit + 1),
            json!({"pk": {"S": "p"}, "sk": {"S": "a".repeat(sort_limit + 1)}}),
            format!(
                "One or more parameter values were invalid: Aggregated size of all range keys \
                 has exceeded the size limit of {MAX_SORT_KEY_BYTES} bytes"
            ),
        ),
    ];

    for (case, item, expected) in rows {
        let (status, body) = call(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": item}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected the table key's own sentence {expected:?}, got {status} \
             {body}"
        );
    }
}
