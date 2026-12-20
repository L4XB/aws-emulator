// SPDX-License-Identifier: CC0-1.0

//! WHICH Data Catalog a `CatalogId` addresses, as the catalog's own security configuration
//! answers it: `GetDataCatalogEncryptionSettings` and `PutDataCatalogEncryptionSettings`.
//!
//! RULE: every account's Data Catalog carries a security configuration at all times, so this
//! read reports it for every `CatalogId` the request names that addresses the Data Catalog of
//! the account the endpoint serves — the account's own number, a bare catalog path, or a path
//! behind that account's number, of ANY width — and the cross-account authorization refusal is
//! reserved for an id naming ANOTHER account's Data Catalog, which is reachable only through
//! that catalog's own resource-based policy. Nothing inside the catalog is resolved by either
//! call, so an id that names no created catalog is still answered: the read reports the record
//! held for it, each setting it holds none of at that setting's own default. The WRITE
//! configures the record the read of the same id reports.
//!
//! The member admits the id: `GetDataCatalogEncryptionSettings$CatalogId` targets
//! `CatalogIdString`, `@length` min 1 / max 255
//! (`smithy_query(query="operation", operation="GetDataCatalogEncryptionSettings")`), and the
//! operation's modelled errors are `InternalServiceException`, `InvalidInputException` and
//! `OperationTimeoutException`.
//!
//! The rows differ along what the rule generalises over: the FORM of the id (the account's own
//! number, a bare name, a nested path, a digit run that is no account number, an id behind this
//! account's number) and its LENGTH (one character, the modelled maximum, and past it), beside
//! the ids of another account the rule still refuses.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness.

use serde_json::{json, Value};

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The `@length` maximum of `CatalogIdString`, as the model declares it.
const CATALOG_ID_MAX_CHARS: usize = 255;

/// The settings a Data Catalog nothing has configured reports: both of them at their own
/// defaults, beside the catalog-search encryption state every read carries.
fn default_settings() -> Value {
    json!({
        "EncryptionAtRest": { "CatalogEncryptionMode": "DISABLED" },
        "ConnectionPasswordEncryption": { "ReturnConnectionPasswordEncrypted": false },
        "EncryptedCatalogSearchStatus": "NOT_ENABLED"
    })
}

/// A catalog name of `length` characters, written in the characters a catalog id carries.
fn name_of(length: usize) -> String {
    let mut name = String::from("c");
    while name.chars().count() < length {
        name.push('x');
    }
    name
}

/// The ids that address the Data Catalog of the account this endpoint serves: the case name
/// and the id.
fn ids_of_this_account() -> Vec<(String, String)> {
    vec![
        (
            "the account's own number".to_string(),
            ACCOUNT_ID.to_string(),
        ),
        (
            "a bare catalog name".to_string(),
            "sim-probe-glue-catalog".to_string(),
        ),
        (
            "a nested catalog path".to_string(),
            "s3tablescatalog/analytics_bucket".to_string(),
        ),
        (
            "a digit run that is no account number".to_string(),
            "1234".to_string(),
        ),
        (
            "a catalog path behind this account's number".to_string(),
            format!("{ACCOUNT_ID}:analytics"),
        ),
        ("a one-character id".to_string(), name_of(1)),
        (
            "an id at the modelled length maximum".to_string(),
            name_of(CATALOG_ID_MAX_CHARS),
        ),
    ]
}

/// Every `CatalogId` of this account's Data Catalog is READ, with each setting reported at its
/// default while nothing has configured it.
#[tokio::test]
async fn every_catalog_id_of_this_account_is_read() {
    let router = emulator();
    for (case, catalog_id) in ids_of_this_account() {
        assert!(
            (1..=CATALOG_ID_MAX_CHARS).contains(&catalog_id.chars().count()),
            "case {case}: the row itself must sit inside the modelled length, got {} characters",
            catalog_id.chars().count()
        );

        let answer = ok(
            &router,
            "GetDataCatalogEncryptionSettings",
            &json!({ "CatalogId": catalog_id }),
        )
        .await;
        assert_eq!(
            answer["DataCatalogEncryptionSettings"],
            default_settings(),
            "case {case} ({catalog_id:?}): expected {}, got {answer}",
            default_settings()
        );

        // Reporting, not mutating: a second read answers the same thing.
        let again = ok(
            &router,
            "GetDataCatalogEncryptionSettings",
            &json!({ "CatalogId": catalog_id }),
        )
        .await;
        assert_eq!(
            again, answer,
            "case {case} ({catalog_id:?}): a read must not change what a later read sees; got \
             {answer} then {again}"
        );
    }
}

/// The record each of those ids addresses is the one a write under that same id configured, and
/// configuring one leaves the account's own Data Catalog alone.
#[tokio::test]
async fn a_write_under_such_an_id_is_the_record_the_read_reports() {
    for (case, catalog_id) in ids_of_this_account() {
        let router = emulator();
        let settings = json!({
            "EncryptionAtRest": {
                "CatalogEncryptionMode": "SSE-KMS",
                "SseAwsKmsKeyId": "alias/aws/glue"
            }
        });
        let written = ok(
            &router,
            "PutDataCatalogEncryptionSettings",
            &json!({ "CatalogId": catalog_id, "DataCatalogEncryptionSettings": settings }),
        )
        .await;
        assert_eq!(
            written,
            json!({}),
            "case {case} ({catalog_id:?}): the write reports no members, got {written}"
        );

        let reported = ok(
            &router,
            "GetDataCatalogEncryptionSettings",
            &json!({ "CatalogId": catalog_id }),
        )
        .await;
        assert_eq!(
            reported["DataCatalogEncryptionSettings"]["EncryptionAtRest"],
            settings["EncryptionAtRest"],
            "case {case} ({catalog_id:?}): expected the written setting back, got {reported}"
        );

        // The catalog the id addressed is the only one configured: a catalog the write did
        // not name still reports the defaults — except where the id WAS the account's own.
        if catalog_id != ACCOUNT_ID {
            let other = ok(
                &router,
                "GetDataCatalogEncryptionSettings",
                &json!({ "CatalogId": ACCOUNT_ID }),
            )
            .await;
            assert_eq!(
                other["DataCatalogEncryptionSettings"],
                default_settings(),
                "case {case} ({catalog_id:?}): a write must configure only the catalog it \
                 named, got {other}"
            );
        }
    }
}

/// The read holds the id to no size of its own: an id PAST the member's modelled length is
/// reported for just as an id inside it is, because nothing inside the catalog is resolved to
/// answer the read.
///
/// RECORDED: the service answers such a read rather than refusing it, which is what the reads
/// that resolve an entity inside a catalog do instead (they state the catalog's own size
/// sentence).
#[tokio::test]
async fn an_id_past_the_modelled_length_is_still_read() {
    let router = emulator();
    // The rows differ along how far past the bound the id sits: one character past it, and far
    // past it.
    for length in [CATALOG_ID_MAX_CHARS + 1, CATALOG_ID_MAX_CHARS * 2] {
        let catalog_id = name_of(length);
        let answer = ok(
            &router,
            "GetDataCatalogEncryptionSettings",
            &json!({ "CatalogId": catalog_id }),
        )
        .await;
        assert_eq!(
            answer["DataCatalogEncryptionSettings"],
            default_settings(),
            "case an id of {length} characters: expected {}, got {answer}",
            default_settings()
        );
    }
}

/// An id naming ANOTHER account's Data Catalog is still refused as unauthorized, by both
/// operations, and nothing of this account's own catalog is touched.
#[tokio::test]
async fn an_id_of_another_account_is_refused_by_both_operations() {
    // The rows differ along the form such an id takes: another account's number alone, and a
    // catalog path behind it.
    let foreign_ids = ["210987654321", "210987654321:analytics"];

    for foreign in foreign_ids {
        let router = emulator();
        let requests: Vec<(&str, Value)> = vec![
            (
                "GetDataCatalogEncryptionSettings",
                json!({ "CatalogId": foreign }),
            ),
            (
                "PutDataCatalogEncryptionSettings",
                json!({
                    "CatalogId": foreign,
                    "DataCatalogEncryptionSettings": {
                        "EncryptionAtRest": { "CatalogEncryptionMode": "SSE-KMS" }
                    }
                }),
            ),
        ];

        for (operation, request) in &requests {
            let (status, body) = call(&router, operation, request).await;
            assert_eq!(
                status, 400,
                "case {foreign:?} / {operation}: expected 400, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with("AccessDeniedException"),
                "case {foreign:?} / {operation}: expected AccessDeniedException, got {} in \
                 {body}",
                error_code(&body)
            );
            let message = error_message(&body);
            assert!(
                message.contains(foreign) && message.contains(&format!("glue:{operation}")),
                "case {foreign:?} / {operation}: the refusal names the action and the catalog \
                 it refused, got {message:?}"
            );
        }

        let reported = ok(
            &router,
            "GetDataCatalogEncryptionSettings",
            &json!({ "CatalogId": ACCOUNT_ID }),
        )
        .await;
        assert_eq!(
            reported["DataCatalogEncryptionSettings"],
            default_settings(),
            "case {foreign:?}: a refused call must leave this account's catalog alone, got \
             {reported}"
        );
    }
}
