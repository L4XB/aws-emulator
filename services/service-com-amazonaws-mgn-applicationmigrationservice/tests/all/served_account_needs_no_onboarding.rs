// SPDX-License-Identifier: CC0-1.0

//! The UN-GATED surface of this service, end to end over HTTP on a store nothing has
//! onboarded.
//!
//! THE RULE UNDER TEST: the account-initialization gate is read by exactly the operations
//! whose model declares `UninitializedAccountException`. An operation whose model does not —
//! the network-migration family, whose errors are `AccessDeniedException` (403),
//! `ResourceNotFoundException` (404), `ThrottlingException` (429) and `ValidationException`
//! (400) and no account precondition — answers its OWN contract whether or not
//! `InitializeService` has recorded an onboarding for the account the request acts on: a
//! listing answers its items list, a read of an id the account holds nothing under answers the
//! not-found refusal, and a create mints its record; none of them ever answers the account
//! refusal. That record is therefore not a prerequisite of this service as a whole but of the
//! operations whose model states it (`account_gate_needs_onboarding.rs` is that half).
//!
//! The rows differ along what the rule generalises over: WHICH un-gated operation is called (a
//! listing, a read by id, a listing scoped by a parent id, a create), the FORM of the request
//! (members present or absent, a page size), WHICH answer the operation owes it (a 200 items
//! list, a 404 for an id nothing holds, a 201 for a create) and WHETHER the account has been
//! onboarded.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what a create answers is read
//! back through this service's own reader. The harness (`Mgn`, `error_code`, the account
//! constants) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};

/// The refusal an un-gated operation must never answer, whatever the account's record.
const UNINITIALIZED: &str = "UninitializedAccountException";

/// The modelled HTTP bindings of the un-gated operations this suite calls: the
/// network-migration family binds its operations under this prefix rather than at
/// `/<Operation>` (`smithy_query(query="operation",operation="ListNetworkMigrationDefinitions")`:
/// POST `/network-migration/ListNetworkMigrationDefinitions`).
const LIST_DEFINITIONS: &str = "network-migration/ListNetworkMigrationDefinitions";
const GET_DEFINITION: &str = "network-migration/GetNetworkMigrationDefinition";
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const LIST_EXECUTIONS: &str = "network-migration/ListNetworkMigrationExecutions";

/// An id in the modelled `^nmd-[0-9a-zA-Z]{17}$` shape (`@length` 21..21) that no definition
/// of the account is recorded under, so the boundary serves it to the handler and the handler
/// answers the not-found refusal rather than a complaint about the request.
const UNHELD_DEFINITION_ID: &str = "nmd-00000000000000000";

/// One un-gated call: the case, the modelled path, the request and the status the operation
/// owes it — the same status whether or not the account has been onboarded.
struct UngatedCall {
    case: &'static str,
    path: &'static str,
    body: Value,
    status: u16,
}

/// The un-gated calls this suite spans: one per kind of answer the family owes, each well
/// formed, so what decides the answer is the operation's own contract.
fn ungated_calls() -> Vec<UngatedCall> {
    vec![
        UngatedCall {
            case: "ListNetworkMigrationDefinitions, no members",
            path: LIST_DEFINITIONS,
            body: json!({}),
            status: 200,
        },
        UngatedCall {
            case: "ListNetworkMigrationDefinitions, a page size",
            path: LIST_DEFINITIONS,
            body: json!({"maxResults": 10}),
            status: 200,
        },
        UngatedCall {
            case: "GetNetworkMigrationDefinition, an id nothing holds",
            path: GET_DEFINITION,
            body: json!({"networkMigrationDefinitionID": UNHELD_DEFINITION_ID}),
            status: 404,
        },
        UngatedCall {
            case: "ListNetworkMigrationExecutions, a definition id nothing holds",
            path: LIST_EXECUTIONS,
            body: json!({"networkMigrationDefinitionID": UNHELD_DEFINITION_ID}),
            status: 404,
        },
    ]
}

/// A `CreateNetworkMigrationDefinition` request carrying the members the model requires
/// (`name`, `targetS3Configuration`, `targetNetwork`).
fn definition_request(name: &str) -> Value {
    json!({
        "name": name,
        "targetS3Configuration": {
            "s3Bucket": "migration-artifacts",
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {"topology": "ISOLATED_VPC"},
    })
}

/// RULE: an operation whose model declares no `UninitializedAccountException` answers its own
/// contract on a store nothing has onboarded — and the SAME answer once the onboarding has been
/// recorded, so the record is no part of what decides it.
#[tokio::test]
async fn an_ungated_operation_is_served_whether_or_not_the_account_is_onboarded() {
    // (how the store stands, whether `InitializeService` has been called on it)
    for (precondition, onboarded) in [
        ("a store nothing has onboarded", false),
        ("a store whose account has been onboarded", true),
    ] {
        for call in ungated_calls() {
            let mgn = Mgn::new();
            if onboarded {
                mgn.initialize().await;
            }
            let (status, answer) = mgn.call(call.path, &call.body).await;
            assert_eq!(
                status, call.status,
                "case {:?} ({precondition}): expected {}, got {status} with {answer:?}",
                call.case, call.status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} ({precondition}): an un-gated operation must never answer the account \
                 refusal, got {answer:?}",
                call.case
            );
            if call.status == 200 {
                assert!(
                    answer["items"].as_array().is_some(),
                    "case {:?} ({precondition}): a listing must answer an items list, got \
                     {answer:?}",
                    call.case
                );
            }
        }
    }
}

/// RULE: the same holds for a create in that family — a client's FIRST call to this service may
/// be the create itself, with no onboarding ahead of it, and the record it mints is the one this
/// service's own reader reports.
#[tokio::test]
async fn an_ungated_create_runs_on_a_store_nothing_has_onboarded() {
    // The names differ along the class the create's `name` member spans: one character, a name
    // with inner spaces, and the modelled maximum length
    // (`smithy_query(query="shape",shape="NetworkMigrationDefinitionName")`: `@length` 1..256).
    for (case, name) in [
        ("a one-character name", "p".to_string()),
        ("a name with inner spaces", "the first plan".to_string()),
        ("a name at the modelled maximum length", "p".repeat(256)),
    ] {
        let mgn = Mgn::new();
        let (status, created) = mgn.call(CREATE_DEFINITION, &definition_request(&name)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the first call of a store nothing has onboarded must create the \
             definition, got {status} with {created:?}"
        );
        assert_ne!(
            error_code(&created),
            UNINITIALIZED,
            "case {case:?}: an un-gated create must never answer the account refusal, got \
             {created:?}"
        );
        let definition_id = created["networkMigrationDefinitionID"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            definition_id.len() == 21
                && definition_id.starts_with("nmd-")
                && definition_id[4..].chars().all(|c| c.is_ascii_alphanumeric()),
            "case {case:?}: the minted id must be in the modelled shape, got {definition_id:?}"
        );

        // The record is state, so it is read back through this service's own reader.
        let (status, read) = mgn
            .call(
                GET_DEFINITION,
                &json!({"networkMigrationDefinitionID": definition_id.clone()}),
            )
            .await;
        assert_eq!(
            (status, read["name"].as_str()),
            (200, Some(name.as_str())),
            "case {case:?}: the created definition must be the one the reader reports, got \
             {status} with {read:?}"
        );

        let (status, listed) = mgn.call(LIST_DEFINITIONS, &json!({})).await;
        let listed_ids: Vec<&str> = listed["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item["networkMigrationDefinitionID"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            (status, listed_ids.as_slice()),
            (200, [definition_id.as_str()].as_slice()),
            "case {case:?}: the created definition must be the one the listing reports, got \
             {status} with {listed:?}"
        );
    }
}
