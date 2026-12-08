// SPDX-License-Identifier: CC0-1.0

//! What `ListExportErrors` reports about one export, end to end over HTTP.
//!
//! RULE under test: the listing REPORTS what an export ran into — nothing while it is still
//! writing its sheet, and once it has settled, one item per destination it could not write,
//! each carrying the sentence the export recorded. An `exportID` the account holds no export
//! under addresses a resource that does not exist, so it is answered with this service's
//! `ResourceNotFoundException` (HTTP 404, the sentence naming the kind and the id,
//! `resourceId` the id the request asked for and `resourceType` that kind) rather than with an
//! empty page that would read as an export that ran cleanly; a `nextToken` this service never
//! issued is its fixed `ValidationException`; and an account this service holds no
//! initialization of is the modelled `UninitializedAccountException` ahead of either. It is
//! the mirror of `ListImportErrors`, whose rules `import_not_found_refusal.rs` and
//! `inventory_import.rs` state.
//!
//! The rows differ along what the rule generalises over: whether the export wrote its sheet or
//! could not (and why), whether it has settled yet, and — for the not-found rows — the id asked
//! for, across the modelled `ExportID` alphabet.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Imports`) is the one
//! `inventory_import.rs` defines, and the export's own seam — the destination key, the
//! `ExportStatus` value set, the start and the settle poll — is the one `inventory_export.rs`
//! defines, so the two export suites cannot drift on what a settled export is.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, OTHER_ACCOUNT};
use crate::inventory_export::{
    recorded_errors, settled, started, EXPORT_KEY, RUNNING_STATUSES,
};
use crate::inventory_import::Imports;

/// The refusals this suite asserts, by shape name, and the statuses the model states for them
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const VALIDATION: &str = "ValidationException";
const UNINITIALIZED: &str = "UninitializedAccountException";

/// The `resourceType` an export's not-found refusal names: the kind, as the API spells it.
const EXPORT_RESOURCE_TYPE: &str = "Export";

/// `exportID`s in the modelled shape (`smithy_query(query="shape",shape="ExportID")`:
/// `@length` 24..24, `@pattern ^export-[0-9a-zA-Z]{17}$`) that no export of this account is
/// recorded under — the class the rule generalises over: the alphabet's digits, its lower and
/// upper case letters, and a mixture of them.
const UNHELD_EXPORT_IDS: &[(&str, &str)] = &[
    ("all digits", "export-00000000000000000"),
    ("lower-case letters", "export-abcdefghijklmnopq"),
    ("upper-case letters", "export-ZZZZZZZZZZZZZZZZZ"),
    ("mixed case and digits", "export-A1b2C3d4E5f6G7h8I"),
];

/// `ListExportErrors` for `export_id`, asserting 200 and answering the response.
async fn list_export_errors(emulator: &Imports, case: &str, export_id: &str) -> Value {
    let (status, answer) = emulator
        .call("ListExportErrors", &json!({"exportID": export_id}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListExportErrors expected 200, got {status} with {answer:?}"
    );
    answer
}

/// The `rawError` sentences a `ListExportErrors` answer carries, in the order it reported them.
fn raw_errors(listed: &Value) -> Vec<String> {
    listed["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["errorData"]["rawError"].as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One export this suite reads the errors of: the case, the members it carries beside the
/// destination, the status it settles in, and how many errors it then reports.
struct Row {
    case: &'static str,
    extra: Value,
    settles: &'static str,
    errors: usize,
}

/// The exports this suite spans: one that writes its sheet, and two the object store will not
/// take it into — a bucket it holds none of, and a bucket another account is expected to own.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an export the object store takes",
            extra: json!({}),
            settles: "SUCCEEDED",
            errors: 0,
        },
        Row {
            case: "a bucket the object store holds none of",
            extra: json!({"s3Bucket": "no-such-inventory-bucket"}),
            settles: "FAILED",
            errors: 1,
        },
        Row {
            case: "a bucket another account is expected to own",
            extra: json!({"s3BucketOwner": OTHER_ACCOUNT}),
            settles: "FAILED",
            errors: 1,
        },
    ]
}

/// RULE: the listing reports nothing while the export is still writing its sheet, and once it
/// has settled, one item per destination it could not write — each naming the object it could
/// not write — while an export that wrote its sheet reports none at all.
#[tokio::test]
async fn the_listing_reports_what_the_export_ran_into() {
    for Row {
        case,
        extra,
        settles,
        errors,
    } in rows()
    {
        let emulator = Imports::fresh().await;
        let task = started(&emulator, case, EXPORT_KEY, extra).await;
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();

        // Read straight after starting it, the export is still running, so it has run into
        // nothing yet.
        assert!(
            RUNNING_STATUSES.contains(&task["status"].as_str().unwrap_or_default()),
            "case {case:?}: a task read straight after starting it is still running, got {:?}",
            task["status"]
        );
        let running = list_export_errors(&emulator, case, &export_id).await;
        assert_eq!(
            running["items"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: an export still writing its sheet reports no errors, got {running:?}"
        );
        assert!(
            running["nextToken"].is_null(),
            "case {case:?}: a page that holds every error issues no cursor, got {:?}",
            running["nextToken"]
        );

        let task = settled(&emulator, case, &export_id).await;
        assert_eq!(
            task["status"].as_str(),
            Some(settles),
            "case {case:?}: expected the export to settle {settles}, got {task:?}"
        );

        let listed = list_export_errors(&emulator, case, &export_id).await;
        let reported = raw_errors(&listed);
        assert_eq!(
            reported.len(),
            errors,
            "case {case:?}: expected {errors} error(s), got {listed:?}"
        );
        for sentence in &reported {
            assert!(
                sentence.contains(EXPORT_KEY),
                "case {case:?}: an error names the object it could not write, got {sentence:?}"
            );
        }
        // What the listing reports is the export's own record, so it is the same sentence this
        // service holds against the task — read through the seam `inventory_export.rs` states.
        let recorded = recorded_errors(&emulator, case, &export_id);
        assert_eq!(
            reported, recorded,
            "case {case:?}: the listing must report the export's own record, got {reported:?} \
             against {recorded:?}"
        );
    }
}

/// RULE: a well-formed `exportID` the account holds no export under is answered 404
/// `ResourceNotFoundException`, naming the kind and the id in its sentence and reporting them
/// in `resourceId` and `resourceType`; the id of an export the account DOES hold is served.
#[tokio::test]
async fn an_export_id_the_account_holds_nothing_under_is_not_found() {
    let emulator = Imports::fresh().await;
    let case = "an export the account holds";
    let task = started(&emulator, case, EXPORT_KEY, json!({})).await;
    let held = task["exportID"].as_str().unwrap_or_default().to_string();

    // The unheld ids above, plus one that differs from the held id by a single character — the
    // nearest id to a held one that still names no export.
    let mut near_miss = held.clone();
    near_miss.pop();
    near_miss.push(if held.ends_with('9') { '8' } else { '9' });
    let mut asked: Vec<(String, String)> = UNHELD_EXPORT_IDS
        .iter()
        .map(|(case, id)| ((*case).to_string(), (*id).to_string()))
        .collect();
    asked.push((
        "one character off the id the account holds".to_string(),
        near_miss,
    ));

    for (case, export_id) in asked {
        assert!(
            export_id.len() == 24
                && export_id.starts_with("export-")
                && export_id[7..].chars().all(|c| c.is_ascii_alphanumeric()),
            "case {case:?}: the id a row asks for must be in the modelled ExportID shape, got \
             {export_id:?}"
        );
        let (status, body) = emulator
            .call("ListExportErrors", &json!({"exportID": export_id}))
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (404, NOT_FOUND),
            "case {case:?}: expected 404 {NOT_FOUND}, got {status} with {body:?}"
        );
        let expected_message = format!("Export with Id: '{export_id}' was not found");
        assert_eq!(
            body["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            body["message"]
        );
        assert_eq!(
            (body["resourceId"].as_str(), body["resourceType"].as_str()),
            (Some(export_id.as_str()), Some(EXPORT_RESOURCE_TYPE)),
            "case {case:?}: the refusal must report what was missing and which one, got {body:?}"
        );
    }

    let served = list_export_errors(&emulator, case, &held).await;
    assert!(
        served["items"].as_array().is_some(),
        "case {case:?}: the id the account holds must be served its error page, got {served:?}"
    );
}

/// RULE: a `nextToken` this service never issued cannot be resumed from, and an account this
/// service holds no initialization of is told about the ACCOUNT ahead of anything about the
/// export the request named.
#[tokio::test]
async fn an_unissued_cursor_and_an_uninitialized_account_are_refused() {
    let emulator = Imports::fresh().await;
    let case = "the export the cursor rows ask about";
    let task = started(&emulator, case, EXPORT_KEY, json!({})).await;
    let export_id = task["exportID"].as_str().unwrap_or_default().to_string();

    // (case, the cursor the request carries) — strings this service never issued, and the
    // empty cursor, which is the first page.
    let cursors: &[(&str, &str, bool)] = &[
        ("a marker this service never issued", "sim2real-unissued", false),
        ("this operation's own marker past the end", "mgn-export-errors-7", false),
        ("another operation's cursor", "mgn-import-errors-0", false),
        ("the empty cursor, which is the first page", "", true),
    ];
    for (case, cursor, served) in cursors {
        let (status, answer) = emulator
            .call(
                "ListExportErrors",
                &json!({"exportID": export_id.clone(), "nextToken": cursor}),
            )
            .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the first page, got {status} with {answer:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answer)),
            (400, VALIDATION),
            "case {case:?}: expected 400 {VALIDATION}, got {status} with {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some("Validation failed"),
            "case {case:?}: expected this service's fixed sentence, got {answer:?}"
        );
    }

    // The account precondition is read ahead of the export the request named, so an id the
    // account DOES hold is still answered about the account.
    emulator.withdraw_initialization();
    for (case, asked) in [
        ("the id the account holds", export_id.as_str()),
        ("an id nothing holds", UNHELD_EXPORT_IDS[0].1),
    ] {
        let (status, answer) = emulator
            .call("ListExportErrors", &json!({"exportID": asked}))
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, UNINITIALIZED),
            "case {case:?}: expected 400 {UNINITIALIZED}, got {status} with {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some("Account not initialized"),
            "case {case:?}: expected this service's fixed sentence, got {answer:?}"
        );
    }
}
