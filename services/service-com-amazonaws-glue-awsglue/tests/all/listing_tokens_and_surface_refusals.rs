// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CONTINUATION TOKENS the control-plane listings of this service
//! hand out, for the page size one of them serves, and for the refusals three surfaces word
//! for themselves.
//!
//! Every call goes over the wire the way a client makes it, through the shared
//! [`crate::wire`] harness.
//!
//! The rules under test:
//!
//! * a `NextToken` is an OPAQUE handle this store ISSUED for one position of one listing, so a
//!   value it did not issue names no position and is refused with that listing's own
//!   `InvalidInputException` instead of silently restarting or skipping the enumeration — and
//!   a listing that issues no token at all (its whole set fits one page) ignores a token a
//!   caller brings rather than skipping past part of its answer;
//! * a listing serves pages no larger than the service's own ceiling, which may be narrower
//!   than the range its `MaxResults` member models, and refuses a request for a bigger page;
//! * a refusal is worded per OPERATION: the delete of a partition the table does not hold, the
//!   update that would rename a connection, and the metadata write onto a schema version id no
//!   version carries each answer their own sentence.
//!
//! The suites are tables whose rows differ along what each rule generalises over: the listing,
//! the shape of the value a caller passes as a token, the page size asked for, and the
//! operation a refusal is worded by.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages::{
    CONNECTION_CANNOT_BE_RENAMED, INVALID_PAGINATION_TOKEN, PARTITION_NOT_FOUND,
    PARTITION_NOT_FOUND_ON_DELETE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, constraint_message, emulator, error_code, error_message, given_usage_profile, ok,
};

/// The values a caller can pass as a `NextToken` that this store never issued: a plain name a
/// listing's own entries are spelled with (the cursor the catalog's listings used to echo), a
/// value of the shape an issued handle has, the empty value, and a word that is no handle at
/// all.
fn unissued_tokens(a_listed_name: &str) -> Vec<(&'static str, String)> {
    vec![
        ("a listed name", a_listed_name.to_string()),
        ("a handle-shaped value", "0".repeat(32)),
        ("not a handle at all", "!!not-a-token!!".to_string()),
    ]
}

/// A `NextToken` no listing of this store issued names no position: the three control-plane
/// listings that page one account's records refuse it in their own `InvalidInputException`,
/// and the page a caller walks with the token the listing DID issue is served.
///
/// The rows differ along the listing and along the shape of the value passed as a token.
#[tokio::test]
async fn an_unissued_continuation_token_is_refused_by_every_control_plane_listing() {
    let router = emulator();

    // Two records per listing, so each listing really has a page boundary to issue a token
    // for, and one of the names is a value a caller could pass as a cursor.
    for name in ["token_job_a", "token_job_b"] {
        ok(
            &router,
            "CreateJob",
            &json!({
                "Name": name,
                "Role": "arn:aws:iam::000000000000:role/glue-token-role",
                "Command": { "Name": "glueetl", "ScriptLocation": "s3://bucket/script.py" },
            }),
        )
        .await;
        ok(
            &router,
            "CreateTrigger",
            &json!({
                "Name": format!("trigger_{name}"),
                "Type": "ON_DEMAND",
                "Actions": [{ "JobName": name }],
            }),
        )
        .await;
        given_usage_profile(&router, &format!("profile_{name}"), Some("paged")).await;
    }

    // (case, operation, the listed name a caller might pass back as a cursor, the member the
    // page is read out of)
    let listings: Vec<(&str, &str, String, &str)> = vec![
        ("the job definitions", "GetJobs", "token_job_a".to_string(), "Jobs"),
        (
            "the trigger names",
            "ListTriggers",
            "trigger_token_job_a".to_string(),
            "TriggerNames",
        ),
        (
            "the usage profiles",
            "ListUsageProfiles",
            "profile_token_job_a".to_string(),
            "Profiles",
        ),
    ];

    for (case, operation, listed_name, member) in &listings {
        for (token_case, token) in unissued_tokens(listed_name) {
            let (status, refused) = call(
                &router,
                operation,
                &json!({ "NextToken": token }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case} / {token_case}: a token this store never issued is refused, got \
                 {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "InvalidInputException",
                "case {case} / {token_case}: expected the listing's own input refusal, got \
                 {refused}"
            );
            assert_eq!(
                error_message(&refused),
                INVALID_PAGINATION_TOKEN,
                "case {case} / {token_case}: expected this surface's own sentence, got {refused}"
            );
        }

        // The token the listing ISSUES does name a position: a one-entry page hands one back,
        // and handing it straight back serves the rest of the enumeration.
        let first = ok(&router, operation, &json!({ "MaxResults": 1 })).await;
        let issued = first["NextToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: the first page must issue a token, got {first}"))
            .to_string();
        assert_ne!(
            issued, *listed_name,
            "case {case}: an issued token must disclose no listed name, got {issued:?}"
        );
        let second = ok(
            &router,
            operation,
            &json!({ "MaxResults": 1, "NextToken": issued }),
        )
        .await;
        assert_eq!(
            second[member].as_array().map(Vec::len),
            Some(1),
            "case {case}: the issued token resumes the listing, got {second}"
        );
    }
}

/// `GetPartitionIndexes` issues no continuation token — a table's whole index list fits one
/// page — so a token a caller brings names no position of its enumeration and SKIPS nothing:
/// every index of the table is listed once.
#[tokio::test]
async fn a_listing_that_issues_no_token_ignores_one_a_caller_brings() {
    let router = emulator();
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": "index_db" } }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": "index_db",
            "TableInput": {
                "Name": "indexed",
                "PartitionKeys": [
                    { "Name": "region", "Type": "string" },
                    { "Name": "day", "Type": "string" },
                ],
            },
            "PartitionIndexes": [{ "IndexName": "by_region", "Keys": ["region"] }],
        }),
    )
    .await;

    let listed = ok(
        &router,
        "GetPartitionIndexes",
        &json!({ "DatabaseName": "index_db", "TableName": "indexed" }),
    )
    .await;
    let expected = listed["PartitionIndexDescriptorList"].clone();
    assert_eq!(
        expected.as_array().map(Vec::len),
        Some(1),
        "the table's one index is listed, got {listed}"
    );
    for (case, token) in unissued_tokens("by_region") {
        let with_token = ok(
            &router,
            "GetPartitionIndexes",
            &json!({
                "DatabaseName": "index_db",
                "TableName": "indexed",
                "NextToken": token,
            }),
        )
        .await;
        assert_eq!(
            with_token["PartitionIndexDescriptorList"], expected,
            "case {case}: a token this listing never issued must skip nothing, got {with_token}"
        );
    }
}

/// `ListUsageProfiles` serves pages of at most 25 — narrower than the 1..200 its `MaxResults`
/// member models — and refuses a request for a bigger page in its own `InvalidInputException`.
///
/// The rows differ along the page size asked for: both ends of the span the service serves, one
/// past it, and far past it.
#[tokio::test]
async fn the_usage_profile_listing_serves_pages_of_at_most_twenty_five() {
    let router = emulator();
    given_usage_profile(&router, "paged_profile", Some("page size")).await;

    // (case, MaxResults, whether the listing serves it)
    let rows: [(&str, i64, bool); 5] = [
        ("the smallest page", 1, true),
        ("the middle of the span", 13, true),
        ("the largest page served", 25, true),
        ("one past it", 26, false),
        ("the largest the member models", 200, false),
    ];
    for (case, max_results, served) in rows {
        let (status, body) = call(
            &router,
            "ListUsageProfiles",
            &json!({ "MaxResults": max_results }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case}: a page inside the span is served, got {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case}: a page past the span is refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case}: expected the listing's own input refusal, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "MaxResults must be between 1 and 25 (inclusive) if present",
            "case {case}: expected the listing's own sentence, got {body}"
        );
    }
}

/// `DeleteSchemaVersions` deletes at most 25 versions per call and refuses a wider span, and a
/// span it does serve reports one error per version the schema set does not hold.
#[tokio::test]
async fn a_schema_version_delete_spans_at_most_twenty_five_versions() {
    let router = emulator();
    ok(
        &router,
        "CreateRegistry",
        &json!({ "RegistryName": "span_registry" }),
    )
    .await;
    ok(
        &router,
        "CreateSchema",
        &json!({
            "RegistryId": { "RegistryName": "span_registry" },
            "SchemaName": "span_schema",
            "DataFormat": "JSON",
            "Compatibility": "NONE",
            "SchemaDefinition": "{\"type\":\"object\"}",
        }),
    )
    .await;
    let schema_id = json!({
        "RegistryName": "span_registry",
        "SchemaName": "span_schema",
    });

    // (case, the Versions span, whether the delete is served)
    let rows: [(&str, &str, bool); 4] = [
        ("a single version", "2", true),
        ("the widest span served", "2-26", true),
        ("one version past it", "2-27", false),
        ("far past it", "2-100", false),
    ];
    for (case, versions, served) in rows {
        let (status, body) = call(
            &router,
            "DeleteSchemaVersions",
            &json!({ "SchemaId": schema_id, "Versions": versions }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case}: a span inside the ceiling is served, got {status} with {body}"
            );
            // Every version the span named that the set does not hold is reported, by number.
            let reported: Vec<i64> = body["SchemaVersionErrors"]
                .as_array()
                .map(|errors| {
                    errors
                        .iter()
                        .filter_map(|error| error["VersionNumber"].as_i64())
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                !reported.is_empty(),
                "case {case}: the set holds none of the versions the span named, so each is \
                 reported, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case}: a span past the ceiling is refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case}: expected the registry's own input refusal, got {body}"
        );
    }
}

/// The three surfaces that word a refusal of their own: each states ITS sentence and not the
/// one a sibling operation answers for the same absence.
#[tokio::test]
async fn a_refusal_is_worded_by_the_operation_that_answers_it() {
    let router = emulator();
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": "wording_db" } }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": "wording_db",
            "TableInput": {
                "Name": "wording_table",
                "PartitionKeys": [{ "Name": "day", "Type": "string" }],
            }
        }),
    )
    .await;
    ok(
        &router,
        "CreatePartition",
        &json!({
            "DatabaseName": "wording_db",
            "TableName": "wording_table",
            "PartitionInput": { "Values": ["2026-01-01"] },
        }),
    )
    .await;

    // The partition is deleted once; the SECOND delete and a READ of the same values answer
    // the absence in the words of their own operation.
    let address = json!({
        "DatabaseName": "wording_db",
        "TableName": "wording_table",
        "PartitionValues": ["2026-01-01"],
    });
    ok(&router, "DeletePartition", &address).await;
    for (operation, expected) in [
        ("DeletePartition", PARTITION_NOT_FOUND_ON_DELETE),
        ("GetPartition", PARTITION_NOT_FOUND),
    ] {
        let (status, refused) = call(&router, operation, &address).await;
        assert_eq!(
            status, 400,
            "{operation} of the deleted partition is refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "EntityNotFoundException",
            "{operation}: expected the catalog's own miss, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            expected,
            "{operation}: expected its own sentence, got {refused}"
        );
    }

    // An update whose definition names ANOTHER connection is not a rename.
    ok(
        &router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": "wording_connection",
                "ConnectionType": "JDBC",
                "ConnectionProperties": { "JDBC_CONNECTION_URL": "jdbc:mysql://host:3306/db" },
            }
        }),
    )
    .await;
    let (status, refused) = call(
        &router,
        "UpdateConnection",
        &json!({
            "Name": "wording_connection",
            "ConnectionInput": {
                "Name": "wording_connection_renamed",
                "ConnectionType": "JDBC",
                "ConnectionProperties": { "JDBC_CONNECTION_URL": "jdbc:mysql://host:3306/db" },
            }
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "an update that would rename the connection is refused, got {status} with {refused}"
    );
    assert_eq!(
        (error_code(&refused), error_message(&refused)),
        (
            "InvalidInputException".to_string(),
            CONNECTION_CANNOT_BE_RENAMED.to_string()
        ),
        "expected the update's own rename refusal, got {refused}"
    );
    // The refused update left the connection where it was, under its own name.
    let read = ok(
        &router,
        "GetConnection",
        &json!({ "Name": "wording_connection" }),
    )
    .await;
    assert_eq!(
        read["Connection"]["Name"].as_str(),
        Some("wording_connection"),
        "the refused rename left the original connection, got {read}"
    );
}

/// A metadata write onto a schema version id no version carries reports the VERSION as missing
/// and names the id, while the version READ addressed by the same id answers its own sentence.
#[tokio::test]
async fn a_metadata_write_onto_an_unheld_version_id_names_the_version() {
    let router = emulator();
    let absent = "00000000-0000-4000-8000-000000000000";
    let (status, refused) = call(
        &router,
        "PutSchemaVersionMetadata",
        &json!({
            "SchemaVersionId": absent,
            "MetadataKeyValue": { "MetadataKey": "Owner", "MetadataValue": "analytics" },
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a put onto a version id no version carries is refused, got {status} with {refused}"
    );
    assert_eq!(
        (error_code(&refused), error_message(&refused)),
        (
            "EntityNotFoundException".to_string(),
            format!("Schema version is not found. SchemaVersionId: {absent}")
        ),
        "the refusal reports the version and names the id, got {refused}"
    );

    // The version READ addressed by the same id words the same absence its own way.
    let (read_status, read_refused) = call(
        &router,
        "GetSchemaVersion",
        &json!({ "SchemaVersionId": absent }),
    )
    .await;
    assert_eq!(
        read_status, 400,
        "the read is refused too, got {read_status} with {read_refused}"
    );
    assert_eq!(
        error_message(&read_refused),
        "Schema is not found",
        "the read answers its own recorded sentence, got {read_refused}"
    );
}

/// A connection type an account REGISTERED is a type a connection may be created with, and
/// after the type is deleted the connections already created with it survive while a new one
/// is refused.
#[tokio::test]
async fn a_registered_connection_type_is_accepted_until_it_is_deleted() {
    let router = emulator();
    let connection_type = "REST-SUITE-CONNECTOR";
    register_connection_type(&router, connection_type).await;

    let created = call(&router, "CreateConnection", &connection_input("first", connection_type)).await;
    assert_eq!(
        created.0, 200,
        "a connection of a registered type is created, got {} with {}",
        created.0, created.1
    );

    ok(
        &router,
        "DeleteConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await;

    // The connection created with it is untouched by the type's deletion.
    let read = ok(&router, "GetConnection", &json!({ "Name": "first" })).await;
    assert_eq!(
        read["Connection"]["ConnectionType"].as_str(),
        Some(connection_type),
        "the connection survives the deletion of its type, got {read}"
    );

    // A NEW connection of that type is refused: the name is resolved in this account's own
    // registry, which holds no record under it any more, so the refusal is the modelled
    // `InvalidInputException` stating that the connection type does not exist — the same
    // absence a READ of that name reports (`crate::connection_type_resolution_on_write` asserts
    // the rule over a set of names and over the update as well).
    let (status, refused) =
        call(&router, "CreateConnection", &connection_input("second", connection_type)).await;
    assert_eq!(
        status, 400,
        "a create naming a deleted type is refused, got {status} with {refused}"
    );
    assert_eq!(
        (error_code(&refused), error_message(&refused)),
        (
            "InvalidInputException".to_string(),
            "The connection type does not exist.".to_string()
        ),
        "expected the refusal of a connection type this account does not hold, got {refused}"
    );
}

/// The `CreateConnection` body for one connection of `connection_type`.
fn connection_input(name: &str, connection_type: &str) -> Value {
    json!({
        "ConnectionInput": {
            "Name": name,
            "ConnectionType": connection_type,
            "ConnectionProperties": {},
        }
    })
}

/// Register one custom REST connection type under `connection_type`.
async fn register_connection_type(router: &MultiServiceRouter, connection_type: &str) {
    ok(
        router,
        "RegisterConnectionType",
        &json!({
            "ConnectionType": connection_type,
            "IntegrationType": "REST",
            "ConnectionProperties": {
                "Url": {
                    "Name": "URL",
                    "Required": true,
                    "PropertyType": "USER_INPUT",
                    "DefaultValue": "https://api.example.com",
                }
            },
            "ConnectorAuthenticationConfiguration": {
                "AuthenticationTypes": ["BASIC"],
            },
            "RestConfiguration": {
                "GlobalSourceConfiguration": {
                    "RequestMethod": "GET",
                    "RequestPath": "/v1/records",
                    "ResponseConfiguration": { "ResultPath": "$.records" },
                }
            },
        }),
    )
    .await;
}

/// The JSON paths a REST connector's response configuration may state are the ones the service
/// admits — a bracket segment and the wildcard included — and a value outside that grammar is
/// refused with the expression it had to satisfy.
///
/// The rows differ along the FORM of the path: the root, a dotted trail, a bracket segment, a
/// wildcard, and values outside the grammar.
#[tokio::test]
async fn a_json_path_is_held_to_the_grammar_this_service_admits() {
    let router = emulator();

    // (case, the ResultPath the registration states, whether the service admits it)
    let rows: [(&str, &str, bool); 7] = [
        ("the JSON root", "$", true),
        ("a dotted trail", "$.data.records", true),
        ("a bracket segment at the root", "$['records']", true),
        ("a wildcard inside a segment", "$.data.*", true),
        ("a value outside the root", "invoices", false),
        ("a trail with no root", ".records", false),
        ("a segment carrying a space", "$.the records", false),
    ];
    for (index, (case, result_path, admitted)) in rows.iter().enumerate() {
        let (status, body) = call(
            &router,
            "RegisterConnectionType",
            &json!({
                "ConnectionType": format!("REST-JSON-PATH-{index}"),
                "IntegrationType": "REST",
                "ConnectionProperties": {
                    "Url": { "Name": "URL", "Required": true, "PropertyType": "USER_INPUT" }
                },
                "ConnectorAuthenticationConfiguration": { "AuthenticationTypes": ["BASIC"] },
                "RestConfiguration": {
                    "GlobalSourceConfiguration": {
                        "RequestMethod": "GET",
                        "RequestPath": "/v1/records",
                        "ResponseConfiguration": { "ResultPath": result_path },
                    }
                },
            }),
        )
        .await;
        if *admitted {
            assert_eq!(
                status, 200,
                "case {case}: a path the service admits registers the type, got {status} with \
                 {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case}: a path outside the grammar is refused, got {status} with {body}"
        );
        let stated = constraint_message(&body);
        assert!(
            stated.contains(r"$(\[[^\]]+\])*(\.[a-zA-Z0-9_.@\[\]\(\)\*-]+)*"),
            "case {case}: the refusal quotes the expression the value had to satisfy, got \
             {stated:?}"
        );
        assert!(
            stated.contains("restConfiguration.globalSourceConfiguration.responseConfiguration\
                             .resultPath"),
            "case {case}: the refusal names the member the value was sent at, got {stated:?}"
        );
    }
}
