// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the SIZE a Data Catalog identifier is held to.
//!
//! Every call goes over the wire the way an SDK client does — a `restJson1` `POST` of a JSON
//! body through the router that claims `lakeformation` — so a response can only be what the
//! handler computed from the single shared engine store.
//!
//! RULE: Lake Formation holds a Data Catalog identifier to a size limit of 255 BYTES and
//! measures it over the identifier as the SERVICE holds one — the account the catalog belongs
//! to, a separator, and the identifier the request supplied — so what a request may supply is
//! that limit less the room those take: 242 bytes beside a twelve-digit account id. A value
//! past it is invalid input: the operations that read a catalog identifier refuse the whole
//! call with the modelled `InvalidInputException` and the sentence naming the member and the
//! limit, and a BATCH of permission requests reports the entry that carried it in `Failures`
//! — answering 200, applying the entries that carry none and recording nothing for the entry
//! that does.
//!
//! The rows span what the limit is measured in and where it falls: a value filling the room,
//! one byte past it, the model's own 255-byte maximum (which the room is smaller than), and a
//! value of as many two-byte characters as the room has bytes — the class a count of
//! CHARACTERS admits.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::glue_catalog::{
    account_catalog, emulator_with_catalog, error_code, lake_formation as call,
    lake_formation_response, list_permissions,
};

/// The modelled error this service answers invalid input with.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// The size limit Lake Formation holds a catalog identifier to, and the one its refusal
/// names.
const SIZE_LIMIT_BYTES: usize = 255;

/// How many of those bytes a request-supplied identifier may take: the limit less the account
/// the catalog belongs to and the separator it is held under. Asked of the identity contract
/// rather than spelled as a number, exactly as the service computes it.
fn room_for_a_catalog_id() -> usize {
    SIZE_LIMIT_BYTES - (account_catalog().len() + 1)
}

/// The sentence a catalog identifier past the limit draws: fixed text whose variable parts
/// are the member that carried the value and the limit the model declares for it.
///
/// Spelled out here rather than read back out of the crate, like the other refusal sentences
/// the permission suites compare against.
fn over_the_size_limit(member: &str) -> String {
    format!("{member} cannot exceed the size limit of {SIZE_LIMIT_BYTES} bytes")
}

/// A value of `characters` characters, each of which takes two bytes on the wire.
fn two_byte_characters(characters: usize) -> String {
    "é".repeat(characters)
}

/// The values past the limit the rows share, with the name of the way each passes it.
fn past_the_limit() -> Vec<(&'static str, String)> {
    let room = room_for_a_catalog_id();
    vec![
        ("one byte past the room an identifier has", "c".repeat(room + 1)),
        (
            "the model's own maximum, which that room is smaller than",
            "c".repeat(SIZE_LIMIT_BYTES),
        ),
        (
            "as many two-byte characters as the room has bytes, which a count of characters \
             admits",
            two_byte_characters(room),
        ),
    ]
}

/// The `Resource` a grant on the LF-tag policy of `catalog_id` addresses.
fn on_lf_tag_policy(catalog_id: &str) -> Value {
    json!({
        "LFTagPolicy": {
            "CatalogId": catalog_id,
            "ResourceType": "DATABASE",
            "Expression": [{ "TagKey": "team", "TagValues": ["eng"] }],
        },
    })
}

/// One batch entry as a request writes it.
fn entry(id: &str, principal: &str, resource: &Value) -> Value {
    json!({
        "Id": id,
        "Principal": { "DataLakePrincipalIdentifier": principal },
        "Resource": resource,
        "Permissions": ["DESCRIBE"],
    })
}

/// The grantee the rows below name: an IAM role of this account.
fn grantee() -> String {
    format!("arn:aws:iam::{}:role/batch-engine", account_catalog())
}

/// An emulator whose Data Catalog holds the `sales` database.
async fn seeded() -> MultiServiceRouter {
    emulator_with_catalog(&[("sales", &[])]).await
}

/// One row of the table below: the case, the operation, the body it sends for a catalog
/// identifier, and the member that identifier sits at.
type CatalogIdCase = (&'static str, &'static str, fn(&str) -> Value, &'static str);

#[tokio::test]
async fn an_operation_reading_a_catalog_identifier_refuses_one_past_the_byte_limit() {
    // Rows differ along the operation and the member the catalog identifier sits at: the
    // `CatalogId` a listing, a settings read and a grant take directly, and the one inside
    // the `Resource` a grant names.
    let cases: Vec<CatalogIdCase> = vec![
        (
            "a tag listing's catalog",
            "ListLFTags",
            |id| json!({ "CatalogId": id }),
            "CatalogId",
        ),
        (
            "a permission listing's catalog",
            "ListPermissions",
            |id| json!({ "CatalogId": id }),
            "CatalogId",
        ),
        (
            "a settings read's catalog",
            "GetDataLakeSettings",
            |id| json!({ "CatalogId": id }),
            "CatalogId",
        ),
        (
            "the catalog of the resource a grant names",
            "GrantPermissions",
            |id| {
                json!({
                    "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                    "Resource": on_lf_tag_policy(id),
                    "Permissions": ["DESCRIBE"],
                })
            },
            "CatalogId",
        ),
    ];

    let router = seeded().await;
    for (case, operation, body_of, member) in &cases {
        for (how, value) in past_the_limit() {
            let (status, error_type, payload) =
                lake_formation_response(&router, operation, &body_of(&value)).await;
            assert_eq!(
                status, 400,
                "case {case:?} with {how:?}: expected 400, got {status} {payload:?}"
            );
            assert_eq!(
                error_type, INVALID_INPUT_EXCEPTION,
                "case {case:?} with {how:?}: expected the modelled shape in x-amzn-errortype, \
                 got {error_type:?} {payload:?}"
            );
            assert_eq!(
                error_code(&payload),
                INVALID_INPUT_EXCEPTION,
                "case {case:?} with {how:?}: expected the modelled shape, got {payload:?}"
            );
            assert_eq!(
                payload.get("Message").and_then(Value::as_str),
                Some(over_the_size_limit(member).as_str()),
                "case {case:?} with {how:?}: expected the service's own wording, got \
                 {payload:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_catalog_identifier_within_the_byte_limit_is_read() {
    // The other side of the bound: a value a count of BYTES admits inside the room an
    // identifier has is never refused for its size.
    let room = room_for_a_catalog_id();
    let cases: Vec<(&str, String)> = vec![
        ("the account's own catalog", account_catalog()),
        ("one byte under the room", "c".repeat(room - 1)),
        ("exactly filling the room", "c".repeat(room)),
        (
            "half the room in two-byte characters",
            two_byte_characters(room / 2),
        ),
    ];

    let router = seeded().await;
    for (case, value) in &cases {
        let (status, payload) = call(&router, "ListLFTags", &json!({ "CatalogId": value })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} {payload:?}"
        );
        assert_ne!(
            payload.get("Message").and_then(Value::as_str),
            Some(over_the_size_limit("CatalogId").as_str()),
            "case {case:?}: a value within the byte limit must not be refused for its size"
        );
    }
}

#[tokio::test]
async fn a_batch_reports_the_entry_whose_catalog_identifier_is_past_the_limit() {
    // One batch per batch operation, whose entries differ along how their catalog identifier
    // stands to the limit: one within it (applied) and one for each way of passing it
    // (reported in `Failures`, with nothing recorded for it).
    let router = seeded().await;
    let within = account_catalog();
    let past = past_the_limit();

    let mut entries = vec![entry(
        "within-the-limit",
        &grantee(),
        &on_lf_tag_policy(&within),
    )];
    let ids: Vec<String> = past
        .iter()
        .enumerate()
        .map(|(position, _)| format!("past-the-limit-{position}"))
        .collect();
    for (id, (_, value)) in ids.iter().zip(past.iter()) {
        entries.push(entry(id, &grantee(), &on_lf_tag_policy(value)));
    }

    for operation in ["BatchGrantPermissions", "BatchRevokePermissions"] {
        let (status, payload) = call(&router, operation, &json!({ "Entries": entries })).await;
        assert_eq!(
            status, 200,
            "case {operation}: a batch answers 200 and reports its rejected entries, got \
             {status} {payload:?}"
        );
        let failures = payload
            .get("Failures")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case {operation}: expected a Failures list, got {payload:?}"));
        let reported: Vec<(String, String, String)> = failures
            .iter()
            .map(|failure| {
                let text = |value: Option<&Value>| {
                    value.and_then(Value::as_str).unwrap_or_default().to_string()
                };
                (
                    text(failure.get("RequestEntry").and_then(|entry| entry.get("Id"))),
                    text(failure.get("Error").and_then(|error| error.get("ErrorCode"))),
                    text(
                        failure
                            .get("Error")
                            .and_then(|error| error.get("ErrorMessage")),
                    ),
                )
            })
            .collect();
        let expected: Vec<(String, String, String)> = ids
            .iter()
            .map(|id| {
                (
                    id.clone(),
                    INVALID_INPUT_EXCEPTION.to_string(),
                    over_the_size_limit("CatalogId"),
                )
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {operation}: expected one failure per entry past the limit, echoing its \
             own id, got {failures:?}"
        );
        // The entry that carried a catalog identifier within the limit is the only one the
        // batch acted on: the failed entries recorded nothing.
        let listed = list_permissions(
            &router,
            operation,
            &json!({ "Principal": { "DataLakePrincipalIdentifier": grantee() } }),
        )
        .await;
        let catalogs: Vec<String> = listed
            .iter()
            .filter_map(|record| {
                record
                    .get("Resource")
                    .and_then(|resource| resource.get("LFTagPolicy"))
                    .and_then(|policy| policy.get("CatalogId"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        let expected_catalogs: Vec<String> = match operation {
            // The grant applied the one entry within the limit, so that record is what a
            // listing reads back.
            "BatchGrantPermissions" => vec![within.clone()],
            // ... and the revoke took that same record away again.
            _ => Vec::new(),
        };
        assert_eq!(
            catalogs, expected_catalogs,
            "case {operation}: expected only the entry within the limit to have been acted \
             on, got {listed:?}"
        );
    }
}
