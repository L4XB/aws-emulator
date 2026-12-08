// SPDX-License-Identifier: CC0-1.0

//! What the account-gated surface answers the account this emulator SERVES on a store nothing
//! has called, end to end over HTTP.
//!
//! THE RULE UNDER TEST: this service holds an onboarding of the one account this emulator
//! serves — the account whose credentials it presents — from the moment its store exists, so
//! every operation whose model declares `UninitializedAccountException` answers that account by
//! the operation's OWN contract with no `InitializeService` call ahead of it: a create mints its
//! record, a listing answers its items list, and an operation that ADDRESSES a resource by its
//! typed id answers an id the account holds no such resource under with this service's
//! `ResourceNotFoundException` (HTTP 404, the sentence naming the kind and the id, `resourceId`
//! the id the request asked for and `resourceType` that kind) rather than with the account
//! refusal. The gate's refusal is for an account this service holds no onboarding of — the
//! linked-account path an `accountID` member addresses, which this emulator presents no
//! credentials for — and that is the last suite below; the whole refusal half of the gate is
//! `account_gate_needs_onboarding.rs`.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (a
//! create, a listing, an update, two deletes, two import reads, across waves, applications,
//! connectors, launch configuration templates, source servers, imports and exports), WHICH
//! answer the operation owes it (a 201, a 200 items list, a 404 for an id nothing holds), the
//! FORM of the request (members present or absent, filters, a page size, tags) and — for the
//! not-found rows — the id asked for, across the modelled `ImportID` alphabet.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what the account holds is read
//! back through this service's own listings. The harness (`Mgn`, `error_code`, the account
//! constants) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};
use crate::import_not_found_refusal::{
    seed_one_import, unheld_ids, HELD_IMPORT_ID, IMPORT_RESOURCE_TYPE, UNHELD_IMPORT_IDS,
};

/// The refusal the account this emulator serves must never be answered with, and the one fixed
/// sentence this service words it with
/// (`smithy_query(query="operation",operation="ListImportErrors")`:
/// `UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The refusal an id the account holds no resource under is answered with, and the status the
/// model states for it (`smithy_query(query="shape",shape="ResourceNotFoundException")`:
/// `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// An `applicationID` of the modelled shape (`^app-[0-9a-zA-Z]{17}$`) that nothing holds.
const UNHELD_APPLICATION: &str = "app-00000000000000000";

/// A `launchConfigurationTemplateID` of the modelled shape (`^lct-[0-9a-zA-Z]{17}$`) that
/// nothing holds.
const UNHELD_TEMPLATE: &str = "lct-00000000000000000";

/// One gated call: the case, the operation, the request, the status the account this emulator
/// serves must be answered with, the error shape among those answers that is a refusal, and
/// whether the operation's model carries an `accountID` member at all
/// (`smithy_query(query="operation",…)`) — only such an operation can be asked about an
/// account other than the one the request is signed for.
struct GatedCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    status: u16,
    code: Option<&'static str>,
    addresses_an_account: bool,
}

/// The gated calls this suite spans: one per kind of answer a gated operation owes, each well
/// formed, so what decides the answer is the operation's own contract and nothing else.
///
/// `account` names the account the request addresses, for the operations whose model carries an
/// `accountID` member; a request that names none acts on the account it was signed for.
fn gated_calls(account: Option<&str>) -> Vec<GatedCall> {
    let scoped = |mut body: Value, takes_account: bool| -> Value {
        if let (Some(account), true) = (account, takes_account) {
            body["accountID"] = json!(account);
        }
        body
    };
    vec![
        GatedCall {
            case: "ListImportErrors, an importID nothing holds",
            operation: "ListImportErrors",
            body: json!({"importID": UNHELD_IMPORT_IDS[0].1}),
            status: NOT_FOUND_STATUS,
            code: Some(NOT_FOUND),
            addresses_an_account: false,
        },
        GatedCall {
            case: "ListImports, no filters",
            operation: "ListImports",
            body: json!({}),
            status: 200,
            code: None,
            addresses_an_account: false,
        },
        GatedCall {
            case: "ListExports, a page size",
            operation: "ListExports",
            body: json!({"maxResults": 10}),
            status: 200,
            code: None,
            addresses_an_account: false,
        },
        GatedCall {
            case: "CreateWave, a fresh name",
            operation: "CreateWave",
            body: scoped(json!({"name": "cutover-wave"}), true),
            status: 201,
            code: None,
            addresses_an_account: true,
        },
        GatedCall {
            case: "CreateApplication, a name, a description and tags",
            operation: "CreateApplication",
            body: scoped(
                json!({"name": "billing", "description": "demo", "tags": {"env": "dev"}}),
                true,
            ),
            status: 201,
            code: None,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListApplications, no members",
            operation: "ListApplications",
            body: scoped(json!({}), true),
            status: 200,
            code: None,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListWaves, filtered to the unarchived waves",
            operation: "ListWaves",
            body: scoped(json!({"filters": {"isArchived": false}}), true),
            status: 200,
            code: None,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DescribeSourceServers, no filters",
            operation: "DescribeSourceServers",
            body: scoped(json!({}), true),
            status: 200,
            code: None,
            addresses_an_account: true,
        },
        GatedCall {
            // `CreateConnector` models no `accountID`. The `ssmInstanceID` satisfies the
            // member's own pattern (`(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and names
            // no instance, so the request clears the boundary and reaches the handler.
            case: "CreateConnector, a well-formed ssmInstanceID",
            operation: "CreateConnector",
            body: json!({"name": "migration-connector", "ssmInstanceID": "mi-00000000000000000"}),
            status: 201,
            code: None,
            addresses_an_account: false,
        },
        GatedCall {
            case: "ListConnectors, no filters",
            operation: "ListConnectors",
            body: json!({}),
            status: 200,
            code: None,
            addresses_an_account: false,
        },
        GatedCall {
            case: "UpdateApplication, an id nothing holds",
            operation: "UpdateApplication",
            body: scoped(
                json!({"applicationID": UNHELD_APPLICATION, "name": "renamed"}),
                true,
            ),
            status: NOT_FOUND_STATUS,
            code: Some(NOT_FOUND),
            addresses_an_account: true,
        },
        GatedCall {
            case: "DeleteApplication, an id nothing holds",
            operation: "DeleteApplication",
            body: scoped(json!({"applicationID": UNHELD_APPLICATION}), true),
            status: NOT_FOUND_STATUS,
            code: Some(NOT_FOUND),
            addresses_an_account: true,
        },
        GatedCall {
            case: "DeleteLaunchConfigurationTemplate, an id nothing holds",
            operation: "DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": UNHELD_TEMPLATE}),
            status: NOT_FOUND_STATUS,
            code: Some(NOT_FOUND),
            addresses_an_account: false,
        },
    ]
}

/// RULE: on a store nothing has called, every gated entry point answers the account this
/// emulator serves by the operation's own contract — never the account refusal — whether the
/// request leaves the account to the signature or names it explicitly.
#[tokio::test]
async fn every_gated_entry_point_serves_the_account_this_emulator_serves() {
    // The account the request names explicitly, and the account it leaves to the signature:
    // both are the account this emulator serves, so both are served.
    for account in [None, Some(EMULATOR_ACCOUNT)] {
        for call in gated_calls(account) {
            // A fresh emulator per row, with no `InitializeService` call on it: the rule is
            // about the FIRST gated call of a store nothing has called.
            let mgn = Mgn::new();
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(call.operation, &call.body)
                .await;
            assert_eq!(
                status, call.status,
                "case {:?} (accountID {account:?}): expected {}, got {status} with {answer:?}",
                call.case, call.status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} (accountID {account:?}): the account this emulator serves must never \
                 be told to onboard itself, got {answer:?}",
                call.case
            );
            match call.code {
                Some(code) => assert_eq!(
                    (error_code(&answer), error_type.as_deref()),
                    (code, Some(code)),
                    "case {:?} (accountID {account:?}): expected the refusal {code:?} in both the \
                     body and the header, got {answer:?} with {error_type:?}",
                    call.case
                ),
                None => assert_eq!(
                    error_type, None,
                    "case {:?} (accountID {account:?}): a served call carries no error-type \
                     header, got {error_type:?}",
                    call.case
                ),
            }
        }
    }
}

/// RULE: `ListImportErrors` on a store nothing has called resolves its `importID` against the
/// account's own imports — an id it holds none under is the not-found refusal naming the kind
/// and the id, and the id of an import it DOES hold is served its (empty) error page.
///
/// The id class and the seeding are the sibling `import_not_found_refusal.rs`'s, which reads the
/// same lookup on an ONBOARDED account: what this row adds is the precondition, a store on which
/// `InitializeService` was never called.
#[tokio::test]
async fn list_import_errors_resolves_the_import_id_without_any_onboarding_call() {
    let mgn = Mgn::new();
    seed_one_import(&mgn);

    // The import the account holds is one this service's own listing reports, so the served row
    // below names an existing resource rather than something only this suite believes in — and
    // that listing is itself a gated read answered on a store nothing has called.
    let (status, listed) = mgn.call("ListImports", &json!({})).await;
    let held: Vec<&str> = listed["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|import| import["importID"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (status, held.as_slice()),
        (200, [HELD_IMPORT_ID].as_slice()),
        "ListImports must report the one import the account holds, got {status} with {listed:?}"
    );

    for (case, import_id) in unheld_ids() {
        let (status, error_type, body) = mgn
            .call_reporting_error_type("ListImportErrors", &json!({"importID": import_id}))
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with {body:?}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some(NOT_FOUND),
            "case {case:?}: expected x-amzn-errortype {NOT_FOUND}, got {error_type:?}"
        );
        let expected_message = format!("Import with Id: '{import_id}' was not found");
        assert_eq!(
            body["message"].as_str(),
            Some(expected_message.as_str()),
            "case {case:?}: expected the sentence {expected_message:?}, got {:?}",
            body["message"]
        );
        assert_eq!(
            (body["resourceId"].as_str(), body["resourceType"].as_str()),
            (Some(import_id.as_str()), Some(IMPORT_RESOURCE_TYPE)),
            "case {case:?}: the refusal must report what was missing and which one, got {body:?}"
        );
    }

    let (status, served) = mgn
        .call("ListImportErrors", &json!({"importID": HELD_IMPORT_ID}))
        .await;
    assert_eq!(
        (status, served["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "case \"the id the account holds\": expected 200 with no errors, got {status} with \
         {served:?}"
    );
}

/// RULE: the gate still refuses an account this service holds no onboarding of — an account an
/// `accountID` member names, which this emulator presents no credentials for and no call signed
/// for its own account can onboard — with the modelled exception and its fixed sentence, so what
/// the rows above assert is the served account's record and not an opened gate.
#[tokio::test]
async fn an_account_this_emulator_presents_no_credentials_for_is_refused() {
    let mgn = Mgn::new();
    for call in gated_calls(Some(OTHER_ACCOUNT)) {
        if !call.addresses_an_account {
            continue;
        }
        let (status, error_type, answer) = mgn
            .call_reporting_error_type(call.operation, &call.body)
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: an account this emulator presents no credentials for must be refused, \
             got {status} with {answer:?}",
            call.case
        );
        assert_eq!(
            error_type.as_deref(),
            Some(UNINITIALIZED),
            "case {:?}: the header must name the bare shape {UNINITIALIZED:?}, got {error_type:?}",
            call.case
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            call.case,
            answer["message"]
        );
    }
}
