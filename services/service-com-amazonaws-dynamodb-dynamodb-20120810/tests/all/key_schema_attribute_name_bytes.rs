// SPDX-License-Identifier: CC0-1.0

//! The length an attribute name a KEY SCHEMA declares is held to, over a table of inputs
//! rather than one recorded declaration.
//!
//! The rule: a key attribute's name is bounded TWICE. The model bounds the characters the
//! member may carry (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#KeySchemaAttributeName")` gives `@length` 1..255), and the
//! storage layer bounds the UTF-8 BYTES at the same figure — so a name inside the modelled
//! bound whose characters are more than one byte each is still refused, HTTP 400
//! `ValidationException` stating the ceiling and the unit it is counted in, and nothing is
//! created or changed.
//!
//! The rows differ along what the rule generalises over: the bytes per character (one-byte
//! ASCII, two-byte Latin-1 characters, a three-byte character), the size in bytes (at the
//! bound and past it), the KEY SCHEMA the name is declared in (the table's own primary key, a
//! global secondary index's and a local secondary index's), the ROLE the element claims
//! (`HASH` and `RANGE`) and the operation that declares it (`CreateTable` and the
//! `UpdateTable` that adds an index to a table that already exists).

use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_KEY_SCHEMA_ATTRIBUTE_NAME_BYTES;
use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, table_when, REGION,
};

/// The sentence a key attribute name past the byte bound earns: fixed text that states the
/// ceiling and the unit, with nothing of the name, the schema or the index it was declared
/// for.
fn too_large() -> String {
    format!(
        "Attribute name size has exceeded the maximum size (in utf-8 bytes) of \
         {MAX_KEY_SCHEMA_ATTRIBUTE_NAME_BYTES}"
    )
}

/// A name of exactly `bytes` UTF-8 bytes, spelled from characters of `width` bytes each plus
/// an ASCII tail where the width does not divide the total.
///
/// "é" is two UTF-8 bytes and "€" is three, so a row can name a BYTE SIZE and the character
/// width that reaches it instead of writing a literal out.
fn name_of(bytes: usize, width: usize) -> String {
    let character = match width {
        1 => "n",
        2 => "é",
        _ => "€",
    };
    let mut name = character.repeat(bytes / width);
    name.push_str(&"n".repeat(bytes % width));
    assert_eq!(
        name.len(),
        bytes,
        "the generated name must be {bytes} UTF-8 bytes, got {}",
        name.len()
    );
    name
}

/// WHICH of the two bounds on a key attribute's name turns a declaration down, where one
/// does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The storage layer's bound on the UTF-8 BYTES, which this service states itself
    /// ([`too_large`]): a name inside the modelled character bound whose characters are more
    /// than one byte each.
    ByteBound,
    /// The model's own bound on the CHARACTERS the member may carry, which the validating walk
    /// over the request reports as the constraint clause of the member that carried it.
    CharacterBound,
}

/// One name case: the name a key schema declares and the bound, if any, that refuses it.
struct NameCase {
    case: String,
    name: String,
    refusal: Option<Refusal>,
}

/// Every row, built from the bound rather than from literals: at the bound and past it, in
/// one-, two- and three-byte characters. A name past the bound in ONE-byte characters is past
/// the modelled character bound too, and that is the bound that answers it.
fn cases() -> Vec<NameCase> {
    let bound = MAX_KEY_SCHEMA_ATTRIBUTE_NAME_BYTES;
    let rows = [
        ("one-byte characters at the bound", bound, 1, None),
        (
            "one-byte characters one byte past it",
            bound + 1,
            1,
            Some(Refusal::CharacterBound),
        ),
        ("two-byte characters at the bound", bound - 1, 2, None),
        (
            "two-byte characters one byte past it",
            bound + 1,
            2,
            Some(Refusal::ByteBound),
        ),
        ("three-byte characters at the bound", bound, 3, None),
        (
            "three-byte characters past it",
            bound + 2,
            3,
            Some(Refusal::ByteBound),
        ),
    ];
    rows.into_iter()
        .map(|(case, bytes, width, refusal)| NameCase {
            case: format!("{case} ({bytes} bytes)"),
            name: name_of(bytes, width),
            refusal,
        })
        .collect()
}

/// The clause the MODEL's own character bound is reported by, under whichever member path
/// carried the name.
const CHARACTER_BOUND_CLAUSE: &str =
    "failed to satisfy constraint: Member must have length less than or equal to 255";

/// Hold one refused declaration to the bound that answered it.
fn assert_refused_by(case: &str, where_declared: &str, refusal: Refusal, body: &Value) {
    match refusal {
        Refusal::ByteBound => assert_eq!(
            message(body),
            too_large(),
            "case {case:?} in {where_declared}: expected the byte bound's own sentence, got {body}"
        ),
        Refusal::CharacterBound => assert!(
            message(body).contains(CHARACTER_BOUND_CLAUSE),
            "case {case:?} in {where_declared}: expected the modelled character bound's clause, \
             got {body}"
        ),
    }
}

/// A `CreateTable` body declaring `name` in the key schema `schema` names.
fn create_request(table: &str, schema: &str, name: &str) -> Value {
    let definitions = json!([
        {"AttributeName": "pk", "AttributeType": "S"},
        {"AttributeName": "sk", "AttributeType": "S"},
        {"AttributeName": name, "AttributeType": "S"},
    ]);
    let mut body = json!({
        "TableName": table,
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": "sk", "KeyType": "RANGE"},
        ],
        "AttributeDefinitions": definitions,
        "BillingMode": "PAY_PER_REQUEST",
    });
    match schema {
        "the table's own primary key" => {
            body["KeySchema"] = json!([
                {"AttributeName": name, "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ]);
            body["AttributeDefinitions"] = json!([
                {"AttributeName": name, "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
            ]);
        }
        "a global secondary index's key" => {
            body["GlobalSecondaryIndexes"] = json!([{
                "IndexName": "by-long",
                "KeySchema": [{"AttributeName": name, "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }]);
        }
        _ => {
            body["LocalSecondaryIndexes"] = json!([{
                "IndexName": "local-long",
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": name, "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }]);
        }
    }
    body
}

#[tokio::test]
async fn a_key_attribute_name_past_the_byte_bound_is_refused_wherever_it_is_declared() {
    let router = emulator();
    let schemas = [
        "the table's own primary key",
        "a global secondary index's key",
        "a local secondary index's key",
    ];

    for (at, NameCase {
        case,
        name,
        refusal,
    }) in cases().into_iter().enumerate()
    {
        for (schema_at, schema) in schemas.iter().enumerate() {
            // One table per row, so a row that was served does not collide with the next.
            let table = format!("Names{at}x{schema_at}");
            let (status, body) = call(
                &router,
                "CreateTable",
                create_request(&table, schema, &name),
            )
            .await;
            if let Some(refusal) = refusal {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ValidationException"),
                    "case {case:?} in {schema}: expected the declaration to be refused, got \
                     {status} with {body}"
                );
                assert_refused_by(&case, schema, refusal, &body);
                let (missing, answered) =
                    call(&router, "DescribeTable", json!({"TableName": table})).await;
                assert_eq!(
                    (missing, error_code(&answered).as_str()),
                    (400, "ResourceNotFoundException"),
                    "case {case:?} in {schema}: a refused declaration creates no table, got \
                     {missing} with {answered}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?} in {schema}: a name inside the bound is admitted, got \
                     {status} with {body}"
                );
                assert_eq!(
                    body["TableDescription"]["TableStatus"],
                    json!("CREATING"),
                    "case {case:?} in {schema}: an admitted declaration creates the table, got \
                     {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_index_added_later_is_held_to_the_same_byte_bound() {
    let router = emulator();
    const TABLE: &str = "NamesOnUpdate";
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "create the table the index is added to", TABLE).await;

    // The same rule on the surface that adds an index to a table that already exists.
    let rows: Vec<(String, String, Option<Refusal>)> = cases()
        .into_iter()
        .map(|case| (case.case, case.name, case.refusal))
        .collect();

    for (at, (case, name, refusal)) in rows.into_iter().enumerate() {
        let index = format!("added-{at}");
        let (status, body) = call(
            &router,
            "UpdateTable",
            json!({
                "TableName": TABLE,
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": name, "AttributeType": "S"},
                ],
                "GlobalSecondaryIndexUpdates": [{"Create": {
                    "IndexName": index,
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": name, "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "ALL"},
                }}],
            }),
        )
        .await;
        if let Some(refusal) = refusal {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?} on UpdateTable: expected the declaration to be refused, got \
                 {status} with {body}"
            );
            assert_refused_by(&case, "an index added later", refusal, &body);
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} on UpdateTable: a name inside the bound is admitted, got {status} \
                 with {body}"
            );
            // The index this row added is built asynchronously, and a second change is
            // refused while one is in flight, so the next row waits for the CONDITION: the
            // table settled with every index of it `ACTIVE`.
            table_when(&router, &case, REGION, TABLE, |table| {
                table["TableStatus"] == json!("ACTIVE")
                    && table["GlobalSecondaryIndexes"]
                        .as_array()
                        .is_none_or(|indexes| {
                            indexes
                                .iter()
                                .all(|held| held["IndexStatus"] == json!("ACTIVE"))
                        })
            })
            .await;
        }
        // Either way the table carries exactly the indexes the admitted declarations asked
        // for: a refused one built nothing.
        let described = ok(&router, "DescribeTable", json!({"TableName": TABLE})).await;
        let carries = described["Table"]["GlobalSecondaryIndexes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .any(|held| held["IndexName"] == json!(index));
        assert_eq!(
            carries,
            refusal.is_none(),
            "case {case:?} on UpdateTable: the index {index} must exist only where the \
             declaration was admitted, got {described}"
        );
    }
}
