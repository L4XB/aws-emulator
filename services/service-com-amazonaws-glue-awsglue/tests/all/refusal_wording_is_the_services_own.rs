// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WORDING of the refusals the crawl, log, schema-version,
//! connection-test, resource-policy, connection-batch and data quality RUN surfaces answer
//! with.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE under test: a refusal's status, error class and message are the service's own — the
//! message is AWS's fixed text for that error class verbatim, and its only variable parts are
//! the names, ids, types and limits the REQUEST or the STATE supplies. So a refusal whose
//! recorded sentence carries no value echoes nothing back (the start's crawl-state conflict, the
//! log surface's miss, the resource-policy ARN verdict), and one whose sentence does carry a
//! value carries exactly the part the service words — the crawler a stop found no crawl on, the
//! parameter a number was expected at, the connection type a test was asked for, the connection
//! name a batch entry asked to delete, the account and the id a data quality run was addressed
//! by — and nothing else of the request.
//!
//! The rows below are tables spanning what the rule generalises over: the resource name a
//! request addresses (length, case and the characters a name shape admits), the value's class
//! for a member that spells a number, the connection type for a kind the test does not serve,
//! the shape of an ARN another estate owns, how many entries a batch carries and which of them
//! the catalog holds, and the spelling of an id nothing was minted under. Each divergence the
//! issue cited is ONE row of its table.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::LEGACY_CONNECTION_TYPES;
use smithy_server_runtime::MultiServiceRouter;

use crate::error_classification::carries_nothing_of;
use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The IAM role a crawler and a data quality run are created with.
const ROLE: &str = "arn:aws:iam::000000000000:role/glue-service-role";

/// The names the tables address a resource by: the two published length bounds of
/// `NameString` (`len 1..255`, `smithy_query shape=NameString`), a name differing only in
/// case from another, and names carrying the characters that pattern admits — so a sentence
/// built from a request's name would read differently in every row.
fn addressed_names(prefix: &str) -> Vec<(String, String)> {
    vec![
        ("one character".to_string(), "c".to_string()),
        (
            "a plain name".to_string(),
            format!("{prefix}-plain-name"),
        ),
        (
            "mixed case".to_string(),
            format!("{prefix}-Mixed-Case"),
        ),
        (
            "a name carrying a space".to_string(),
            format!("{prefix} with a space"),
        ),
        (
            "the longest name the shape admits".to_string(),
            format!("{prefix}{}", "n".repeat(255 - prefix.len())),
        ),
    ]
}

/// Create a crawler under `name` with no crawl of its own under way.
async fn given_idle_crawler(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": "wording_db" } }),
    )
    .await;
    ok(
        router,
        "CreateCrawler",
        &json!({
            "Name": name,
            "Role": ROLE,
            "DatabaseName": "wording_db",
            "Targets": { "S3Targets": [{ "Path": "s3://wording-bucket/data/" }] },
        }),
    )
    .await;
}

/// The status, error class and message of one refused call.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> (String, String) {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected 400 from {operation}, got {status} with {answer}"
    );
    (error_code(&answer), error_message(&answer))
}

// ---------------------------------------------------------------------------
// The sentences that carry nothing of the request
// ---------------------------------------------------------------------------

/// `StopCrawler` for a crawler with no crawl under way states the RUN STATE it found, in
/// fixed text carrying no part of the request: every row of the table, whatever `Name` it is
/// addressed with, reads the same sentence back.
#[tokio::test]
async fn the_stop_of_an_idle_crawler_states_the_run_state_it_found() {
    for (case, name) in addressed_names("stop-wording") {
        let router = emulator();
        given_idle_crawler(&router, &name).await;

        let (code, message) = refusal(
            &router,
            &case,
            "StopCrawler",
            &json!({ "Name": &name }),
        )
        .await;
        assert!(
            code.ends_with("CrawlerNotRunningException"),
            "case {case}: expected CrawlerNotRunningException, got {code}"
        );
        let expected = "Crawler is not running.";
        assert_eq!(
            message, expected,
            "case {case}: expected {expected:?}, got {message:?}"
        );
    }
}

/// `GetSystemLogsForJobRun` for a pair this endpoint resolves no run from states that the run
/// id resolved nothing, in fixed text carrying neither half of the pair — and the sentence is
/// the LOG surface's own, not the one the run READ answers for the same absence.
#[tokio::test]
async fn the_log_surface_states_its_own_miss_for_an_unresolved_run() {
    let router = emulator();
    ok(
        &router,
        "CreateJob",
        &json!({
            "Name": "wording-job",
            "Role": ROLE,
            "Command": { "Name": "glueetl", "ScriptLocation": "s3://wording-bucket/script.py" },
        }),
    )
    .await;

    let rows: Vec<(&str, Value)> = vec![
        (
            "a job nothing created",
            json!({ "JobName": "no-such-job", "RunId": "jr_0123456789abcdef" }),
        ),
        (
            "a run id nothing minted",
            json!({ "JobName": "wording-job", "RunId": "jr_0123456789abcdef" }),
        ),
        (
            "a run id in another form",
            json!({ "JobName": "wording-job", "RunId": "11111111-2222-3333-4444" }),
        ),
        (
            "a run id of one character",
            json!({ "JobName": "wording-job", "RunId": "r" }),
        ),
    ];

    for (case, body) in rows {
        let (code, message) = refusal(&router, case, "GetSystemLogsForJobRun", &body).await;
        assert!(
            code.ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {code}"
        );
        assert_eq!(
            message, "Job run id not found",
            "case {case}: expected AWS's fixed sentence, got {message:?}"
        );
        let run_id = body["RunId"].as_str().unwrap_or_default();
        assert!(
            carries_nothing_of(&message, run_id),
            "case {case}: the sentence carries no part of the request, got {message:?}"
        );
    }

    // The RUN read words the same absence its own way, so neither sentence is the other's.
    let (_, read_message) = refusal(
        &router,
        "the run read",
        "GetJobRun",
        &json!({ "JobName": "wording-job", "RunId": "jr_0123456789abcdef" }),
    )
    .await;
    assert_ne!(
        read_message, "Job run id not found",
        "the log surface and the run read word the absence differently, got {read_message:?} for \
         both"
    );
}

/// A `ResourceArn` this endpoint can hold no policy for states that the ARN is not a valid
/// resource ARN, in fixed text that echoes neither the member nor the value — whichever way the
/// ARN fails and whichever of the three resource-policy operations was called.
#[tokio::test]
async fn the_resource_policy_surface_states_one_sentence_for_an_arn_it_cannot_hold() {
    let router = emulator();

    // Glue ARNs of estates this endpoint does not serve: another account, another Region, and
    // each of those spelled as a catalog — plus the longest value the member admits.
    let arns = [
        (
            "another account's database",
            "arn:aws:glue:us-east-1:210987654321:database/sales".to_string(),
        ),
        (
            "another Region's database",
            "arn:aws:glue:eu-west-1:000000000000:database/sales".to_string(),
        ),
        (
            "another account's catalog",
            "arn:aws:glue:us-east-1:210987654321:catalog".to_string(),
        ),
        (
            "another account's table",
            "arn:aws:glue:eu-central-1:210987654321:table/sales/orders".to_string(),
        ),
        (
            "a long Glue ARN of another account",
            format!(
                "arn:aws:glue:us-east-1:210987654321:database/{}",
                "d".repeat(64)
            ),
        ),
    ];

    for (case, arn) in arns {
        for operation in ["GetResourcePolicy", "DeleteResourcePolicy"] {
            let case = format!("{case} / {operation}");
            let (code, message) =
                refusal(&router, &case, operation, &json!({ "ResourceArn": &arn })).await;
            assert!(
                code.contains("InvalidInputException"),
                "case {case}: expected InvalidInputException, got {code}"
            );
            assert_eq!(
                message, "Invalid resource arn provided.",
                "case {case}: expected AWS's fixed sentence, got {message:?}"
            );
            assert!(
                !message.contains(&arn),
                "case {case}: the sentence echoes nothing of the request, got {message:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The sentences that carry exactly what the service words
// ---------------------------------------------------------------------------

/// A `Versions` value this operation can read no span of versions out of is refused in the
/// sentence the service words that fault with, naming the parameter it was sent at — the fixed
/// text plus that member's name, and nothing of the value. A value outside the character set
/// the member admits and one made of the digits that form admits naming a number past the
/// highest a schema version is numbered with are two different faults and carry two different
/// sentences.
#[tokio::test]
async fn a_versions_value_that_spells_no_number_is_the_invalid_number_refusal() {
    let router = emulator();
    ok(&router, "CreateRegistry", &json!({ "RegistryName": "wording-registry" })).await;
    ok(
        &router,
        "CreateSchema",
        &json!({
            "RegistryId": { "RegistryName": "wording-registry" },
            "SchemaName": "wording-schema",
            "DataFormat": "JSON",
            "SchemaDefinition": "{\"type\":\"object\"}",
        }),
    )
    .await;

    // One row per class of value outside the form the member admits: "a single version
    // number, 5 a range, 5-8" (`DeleteSchemaVersionsRequest$Versions`), with the sentence the
    // service refuses that class in. The `@range` the modelled version number declares
    // (`VersionLongNumber`, 1..100000) is what a digit run the form admits is held to.
    let rows: Vec<(&str, String, &str)> = vec![
        ("no digits at all", "latest".to_string(), CHARACTERS_NOT_VALID),
        ("digits with trailing text", "3abc".to_string(), CHARACTERS_NOT_VALID),
        ("a decimal", "3.5".to_string(), CHARACTERS_NOT_VALID),
        ("a negative number", "-3".to_string(), CHARACTERS_NOT_VALID),
        ("a comma-separated list", "3,4".to_string(), CHARACTERS_NOT_VALID),
        ("a half-written range", "3-".to_string(), CHARACTERS_NOT_VALID),
        ("one past the highest version number", "100001".to_string(), INVALID_NUMBER),
        ("a run of digits no counter can hold", "9".repeat(30), INVALID_NUMBER),
    ];

    for (case, versions, expected) in rows {
        let (code, message) = refusal(
            &router,
            case,
            "DeleteSchemaVersions",
            &json!({
                "SchemaId": {
                    "RegistryName": "wording-registry",
                    "SchemaName": "wording-schema",
                },
                "Versions": &versions,
            }),
        )
        .await;
        assert!(
            code.contains("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {code}"
        );
        assert_eq!(
            message, expected,
            "case {case}: expected AWS's sentence naming the parameter, got {message:?}"
        );
        assert!(
            !message.contains(&versions),
            "case {case}: the sentence withholds the value sent, got {message:?}"
        );
    }
}

/// The sentence a `Versions` value outside the character set the member admits is refused with.
const CHARACTERS_NOT_VALID: &str =
    "The parameter value contains one or more characters that are not valid. Parameter Name: \
     Versions";

/// The sentence a `Versions` value made of the digits that form admits naming a number past the
/// highest a schema version is numbered with is refused with.
const INVALID_NUMBER: &str = "Invalid Number. Parameter Name: Versions";

/// A `TestConnection` whose INLINE definition states a kind the operation does not serve names
/// that kind: the service's fixed text with the request's own `ConnectionType` appended, and
/// nothing else of the request.
#[tokio::test]
async fn a_test_of_an_unsupported_kind_names_the_kind_it_was_asked_for() {
    let router = emulator();

    for connection_type in LEGACY_CONNECTION_TYPES {
        let (code, message) = refusal(
            &router,
            connection_type,
            "TestConnection",
            &json!({
                "TestConnectionInput": {
                    "ConnectionType": connection_type,
                    "ConnectionProperties": { "JDBC_CONNECTION_URL": "jdbc:mysql://db:3306/w" },
                },
            }),
        )
        .await;
        assert!(
            code.contains("InvalidInputException"),
            "case {connection_type}: expected InvalidInputException, got {code}"
        );
        assert_eq!(
            message,
            format!("TestConnection is not supported for the ConnectionType: {connection_type}"),
            "case {connection_type}: expected AWS's sentence naming the kind asked for, got \
             {message:?}"
        );
    }
}

/// `BatchDeleteConnection` words each entry's miss as the DELETE's fixed text followed by the
/// connection name that entry asked for — no account, no catalog — and reports it per entry
/// inside a 200.
///
/// The rows differ along how many names the request carries and which of them the catalog
/// holds, so a sentence built from anything but the entry's own name would fail them.
#[tokio::test]
async fn each_batch_delete_entry_names_the_connection_it_missed() {
    let router = emulator();
    ok(
        &router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": "held-connection",
                "ConnectionType": "JDBC",
                "ConnectionProperties": { "JDBC_CONNECTION_URL": "jdbc:mysql://db:3306/w" },
            },
        }),
    )
    .await;

    let absent: Vec<String> = (1..=3)
        .map(|index| format!("absent-connection-{index:02}"))
        .collect();
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("one absent name", vec![absent[0].clone()]),
        (
            "an absent name beside a held one",
            vec![absent[1].clone(), "held-connection".to_string()],
        ),
        ("three absent names", absent.clone()),
        (
            "an absent name of one character",
            vec!["z".to_string()],
        ),
    ];

    for (case, names) in rows {
        let body = ok(
            &router,
            "BatchDeleteConnection",
            &json!({ "ConnectionNameList": &names }),
        )
        .await;
        for name in names.iter().filter(|name| *name != "held-connection") {
            let reported = body["Errors"][name]["ErrorMessage"].as_str();
            assert_eq!(
                reported,
                Some(format!("Connection not found {name}").as_str()),
                "case {case}: the entry for {name:?} must carry the batch's own sentence, got \
                 {body}"
            );
        }
    }
}

/// A `CatalogId` the catalog will not read at all is a verdict on the REQUEST, stated ahead of
/// the authorization decision: the catalog's own size sentence, naming the limit it enforces,
/// rather than the denial an id of another account's catalog earns.
///
/// The limit is measured over the QUALIFIED id the catalog resolves and stores — the account,
/// the separator, then the path the request named — so the rows sit on both sides of it: a path
/// that just fits under the published 255 bytes is read as an ordinary address, and one past it
/// is refused.
#[tokio::test]
async fn a_catalog_id_past_the_published_size_is_the_catalogs_own_refusal() {
    let router = emulator();
    // The published limit, and what the catalog adds to a bare path to qualify it: the served
    // account's own id and the separator between it and the path
    // (`crate::state::CATALOG_ID_SIZE_LIMIT_BYTES`, 255).
    const SIZE_LIMIT: usize = 255;
    let qualification = ACCOUNT_ID.len() + 1;

    let (code, message) = refusal(
        &router,
        "a catalog path one byte past the published size",
        "BatchDeleteConnection",
        &json!({
            "CatalogId": "7".repeat(SIZE_LIMIT - qualification + 1),
            "ConnectionNameList": ["absent-connection"],
        }),
    )
    .await;
    assert!(
        code.contains("InvalidInputException"),
        "case past the size: expected InvalidInputException, got {code}"
    );
    assert_eq!(
        message,
        format!("CatalogId cannot exceed the size limit of {SIZE_LIMIT} bytes"),
        "case past the size: expected the catalog's own size sentence, got {message:?}"
    );

    // One byte the other way the id is read as an address, so what it earns is the decision
    // about WHOSE catalog it names rather than this refusal.
    let (code, message) = refusal(
        &router,
        "a catalog path at the published size",
        "BatchDeleteConnection",
        &json!({
            "CatalogId": "7".repeat(SIZE_LIMIT - qualification),
            "ConnectionNameList": ["absent-connection"],
        }),
    )
    .await;
    assert!(
        !code.contains("InvalidInputException"),
        "case at the size: an id the catalog reads is no invalid input, got {code}"
    );
    assert_ne!(
        message,
        format!("CatalogId cannot exceed the size limit of {SIZE_LIMIT} bytes"),
        "case at the size: the size sentence answers only an id past the limit"
    );
}

/// A data quality run addressed by an id nothing was minted under is the modelled entity miss,
/// naming the account whose namespace was searched and the id the request sent — for every id
/// carrying the spelling every minted one carries, whatever its token. An id WITHOUT that
/// spelling names no run that could ever exist and is refused as a malformed request instead,
/// which `tests/all/data_quality_run_id_grammar.rs` covers.
#[tokio::test]
async fn a_data_quality_run_miss_names_the_account_and_the_requested_id() {
    let router = emulator();

    let rows: Vec<(&str, String)> = vec![
        ("the minted spelling", format!("dqrun-{}", "f".repeat(32))),
        (
            "a token of no recognisable form",
            "dqrun-not-a-run-id".to_string(),
        ),
        ("a token of capitals", "dqrun-0123456789ABCDEF".to_string()),
        (
            "a token carrying the prefix again",
            "dqrun-dqrun-0123".to_string(),
        ),
        ("one character of token", "dqrun-r".to_string()),
    ];

    for operation in [
        "GetDataQualityRuleRecommendationRun",
        "CancelDataQualityRuleRecommendationRun",
        "GetDataQualityRulesetEvaluationRun",
        "CancelDataQualityRulesetEvaluationRun",
    ] {
        for (case, run_id) in &rows {
            let case = format!("{operation} / {case}");
            let (code, message) =
                refusal(&router, &case, operation, &json!({ "RunId": run_id })).await;
            assert!(
                code.ends_with("EntityNotFoundException"),
                "case {case}: expected EntityNotFoundException, got {code}"
            );
            assert_eq!(
                message,
                format!("Cannot find Data Quality Run in account {ACCOUNT_ID} with id {run_id}"),
                "case {case}: expected AWS's sentence naming the account and the id, got \
                 {message:?}"
            );
        }
    }
}
