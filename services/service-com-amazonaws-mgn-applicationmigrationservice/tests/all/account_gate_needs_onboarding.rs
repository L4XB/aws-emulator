// SPDX-License-Identifier: CC0-1.0

//! The account-initialization gate of this service, end to end over HTTP.
//!
//! THE RULE UNDER TEST: every operation whose model declares `UninitializedAccountException`
//! refuses the account the request acts on — HTTP 400, that shape, and this service's fixed
//! sentence `Account not initialized` — while this service holds no onboarding of that
//! account, and `InitializeService` is what records one. The refusal is decided ahead of the
//! operation's own resource work, so a request naming an id the account holds nothing under is
//! still answered about the ACCOUNT rather than about the resource, and a refused create mints
//! nothing. Once the record exists, the same request is answered by the operation's own
//! contract. An operation whose model declares no such error is answered normally either way —
//! `ListNetworkMigrationDefinitions` is the positive control — and an account the caller cannot
//! onboard, the linked-account path an `accountID` member addresses, stays refused, because
//! `InitializeService` records only the account the request was signed for.
//!
//! The one account this emulator SERVES is onboarded from the moment the store exists (it is
//! the account whose credentials this emulator presents, so there is no operator of it who
//! has not onboarded it), so the rows below reach the refusal through the seam every suite of
//! this target states that precondition with, `Mgn::withdraw_initialization`; what the served
//! account is answered without any onboarding call is
//! `served_account_is_onboarded_from_the_start.rs`.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (a
//! create, a list, a describe, an update, two deletes, across waves, applications, connectors,
//! replication configuration templates, launch configuration templates and source servers),
//! WHICH account the request names (none, the account the caller is signed for, an account it
//! is not), the FORM of the request (members present or absent, filters, a page size, a
//! one-character name, the modelled maximum name length, tags) and WHETHER the onboarding has
//! been recorded.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what the account holds is read
//! back through this service's own listings. The harness (`Mgn`, `error_code`, the account
//! constants) is the one `application_lifecycle.rs` defines; where the gate sits in the order a
//! request is answered in is `initialization_precedes_every_resource_answer.rs`, what the gate
//! serves once the record exists is `account_gate_serves_the_served_account.rs`, and
//! `InitializeService`'s own contract is `account_initialization.rs`.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};

/// The modelled refusal of an account this service holds no initialization of, the status the
/// model states for it (`smithy_query(query="operation",operation="CreateApplication")`:
/// `UninitializedAccountException`, `httpError` 400) and the one sentence it carries, which is
/// wholly fixed text: it names no request value, so it is the same string for every operation
/// and every account.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The un-gated positive control: `ListNetworkMigrationDefinitions` models
/// `AccessDeniedException` (403) and nothing else
/// (`smithy_query(query="operation",operation="ListNetworkMigrationDefinitions")`), so it is
/// answered whether or not the account has been onboarded — and its modelled HTTP binding is
/// a POST to this path rather than to `/<Operation>`.
const UNGATED_PATH: &str = "/network-migration/ListNetworkMigrationDefinitions";
const UNGATED_STATUS: u16 = 200;

/// The ids a listing reports under `member`, in the order it reported them.
fn listed_ids(listing: &Value, member: &str) -> Vec<String> {
    listing["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item[member].as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One account-gated call: the case, the operation, the request, the status an ONBOARDED
/// account must be answered with, and whether the operation's model carries an `accountID`
/// member at all (`smithy_query(query="operation",...)`) — only such an operation can be asked
/// about an account other than the one the request is signed for.
struct GatedCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    onboarded_status: u16,
    addresses_an_account: bool,
}

/// The gated calls this suite spans: one per operation that reads the gate in a different
/// resource family and a different shape of request, each well formed, so the only thing that
/// can refuse it is the gate.
///
/// `account` names the account the request addresses, for the operations whose model carries an
/// `accountID` member; a request that names none acts on the account it was signed for.
fn gated_calls(account: Option<&str>) -> Vec<GatedCall> {
    let scoped = |mut body: Value| -> Value {
        if let Some(account) = account {
            body["accountID"] = json!(account);
        }
        body
    };
    vec![
        GatedCall {
            case: "CreateWave, a fresh name",
            operation: "CreateWave",
            body: scoped(json!({"name": "first-wave"})),
            onboarded_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            case: "CreateApplication, a name, a description and tags",
            operation: "CreateApplication",
            body: scoped(json!({
                "name": "first-application",
                "description": "demo",
                "tags": {"env": "dev"},
            })),
            onboarded_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            // `ApplicationName` is `@length` 1..256
            // (`smithy_query(query="shape",shape="ApplicationName")`), so this row is the
            // longest name the create accepts and the row above a short one.
            case: "CreateApplication, a name at the modelled maximum length",
            operation: "CreateApplication",
            body: scoped(json!({"name": "a".repeat(256)})),
            onboarded_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListWaves, no members",
            operation: "ListWaves",
            body: scoped(json!({})),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListApplications, a page size",
            operation: "ListApplications",
            body: scoped(json!({"maxResults": 10})),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DescribeSourceServers, no filters",
            operation: "DescribeSourceServers",
            body: scoped(json!({})),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DescribeSourceServers, filtered to the unarchived servers",
            operation: "DescribeSourceServers",
            body: scoped(json!({"filters": {"isArchived": false}})),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListRemoteSourceActions, no filters",
            operation: "ListRemoteSourceActions",
            body: scoped(json!({})),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            // `ListConnectors` models no `accountID`, so it always acts on the account the
            // request was signed for.
            case: "ListConnectors, no filters",
            operation: "ListConnectors",
            body: json!({}),
            onboarded_status: 200,
            addresses_an_account: false,
        },
        GatedCall {
            // `CreateConnector` models no `accountID` either. The `ssmInstanceID` satisfies
            // the member's own pattern (`(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and
            // names no instance, so the request clears the boundary and meets the gate.
            case: "CreateConnector, a well-formed instance ssmInstanceID",
            operation: "CreateConnector",
            body: json!({"name": "migration-connector", "ssmInstanceID": "i-0123456789abcdefg"}),
            onboarded_status: 201,
            addresses_an_account: false,
        },
        GatedCall {
            case: "CreateConnector, a well-formed managed-instance ssmInstanceID and tags",
            operation: "CreateConnector",
            body: json!({
                "name": "managed-connector",
                "ssmInstanceID": "mi-00000000000000000",
                "tags": {"team": "migration"},
            }),
            onboarded_status: 201,
            addresses_an_account: false,
        },
        GatedCall {
            // The replication configuration template operations model no `accountID` either.
            case: "CreateReplicationConfigurationTemplate, every required member",
            operation: "CreateReplicationConfigurationTemplate",
            body: json!({
                "stagingAreaSubnetId": "subnet-0123456789abcdef",
                "associateDefaultSecurityGroup": true,
                "replicationServersSecurityGroupsIDs": [],
                "replicationServerInstanceType": "t3.small",
                "useDedicatedReplicationServer": false,
                "defaultLargeStagingDiskType": "GP3",
                "ebsEncryption": "DEFAULT",
                "bandwidthThrottling": 0,
                "dataPlaneRouting": "PRIVATE_IP",
                "createPublicIP": false,
                "stagingAreaTags": {},
            }),
            onboarded_status: 201,
            addresses_an_account: false,
        },
        GatedCall {
            // A well-formed id of a resource nothing holds: the gate is read ahead of the
            // per-resource lookup, so an onboarded account gets the per-resource answer and an
            // un-onboarded one is told about the account instead.
            case: "UpdateApplication, an id nothing holds",
            operation: "UpdateApplication",
            body: scoped(json!({"applicationID": "app-00000000000000000", "name": "renamed"})),
            onboarded_status: 404,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DeleteApplication, an id nothing holds",
            operation: "DeleteApplication",
            body: scoped(json!({"applicationID": "app-00000000000000000"})),
            onboarded_status: 404,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DeleteLaunchConfigurationTemplate, an id nothing holds",
            operation: "DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": "lct-00000000000000000"}),
            onboarded_status: 404,
            addresses_an_account: false,
        },
    ]
}

/// RULE: on a store nothing has onboarded, every gated entry point answers the modelled
/// refusal — the status, the shape in both the header and the body, and the fixed sentence —
/// and `InitializeService` is what turns each of them into the operation's own answer,
/// including the per-resource answer for a row whose id names nothing.
#[tokio::test]
async fn every_gated_entry_point_is_refused_until_the_account_is_onboarded() {
    // The account the request names explicitly, and the account it leaves to the signature:
    // both are the account the request is signed for, so both are gated on the same record.
    for account in [None, Some(EMULATOR_ACCOUNT)] {
        for call in gated_calls(account) {
            // A fresh emulator per row, with this service's record of the served account's
            // onboarding withdrawn: the rule is about the first gated call of a store that
            // holds no onboarding of the account the request acts on.
            let mgn = Mgn::new();
            mgn.withdraw_initialization();
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(call.operation, &call.body)
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {:?} (accountID {account:?}): a gated call on an account nothing has \
                 onboarded must be refused, got {status} with {answer:?}",
                call.case
            );
            assert_eq!(
                error_type.as_deref(),
                Some(UNINITIALIZED),
                "case {:?} (accountID {account:?}): the header must name the bare shape \
                 {UNINITIALIZED:?}, got {error_type:?}",
                call.case
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(UNINITIALIZED_MESSAGE),
                "case {:?} (accountID {account:?}): expected the fixed sentence \
                 {UNINITIALIZED_MESSAGE:?}, got {:?}",
                call.case,
                answer["message"]
            );

            // The un-gated operation models no such error, so the same store answers it: the
            // refusals above are the gate's doing rather than a store that answers nothing.
            let (status, _, ungated) = mgn.call_http("POST", UNGATED_PATH, Some(&json!({}))).await;
            assert_eq!(
                (status, ungated["items"].as_array().is_some()),
                (UNGATED_STATUS, true),
                "case {:?}: an un-gated operation must answer its own items list on the same \
                 store, got {status} with {ungated:?}",
                call.case
            );

            // And recording the onboarding is what opens the gate, which is what shows the
            // refusal above is the record's doing and nothing else's.
            mgn.initialize().await;
            let (status, answer) = mgn.call(call.operation, &call.body).await;
            assert_eq!(
                status, call.onboarded_status,
                "case {:?} (accountID {account:?}): an onboarded account must be answered {}, \
                 got {status} with {answer:?}",
                call.case, call.onboarded_status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} (accountID {account:?}): an onboarded account must never be told it \
                 is uninitialized, got {answer:?}",
                call.case
            );
        }
    }
}

/// RULE: a refused call does nothing — the gate is read before the operation's own work, so
/// nothing a refused create would have minted exists once the account IS onboarded.
#[tokio::test]
async fn a_refused_call_creates_nothing() {
    let mgn = Mgn::new();
    mgn.withdraw_initialization();
    for call in gated_calls(None) {
        let (status, answer) = mgn.call(call.operation, &call.body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: the call must be refused before anything is minted, got {status} with \
             {answer:?}",
            call.case
        );
    }

    mgn.initialize().await;
    // (the listing, the member its items are identified by) — one per resource family a
    // refused create above would have added a record to.
    let listings: Vec<(&str, &str)> = vec![
        ("ListWaves", "waveID"),
        ("ListApplications", "applicationID"),
        ("ListConnectors", "connectorID"),
        (
            "DescribeReplicationConfigurationTemplates",
            "replicationConfigurationTemplateID",
        ),
    ];
    for (operation, member) in listings {
        let (status, listed) = mgn.call(operation, &json!({})).await;
        assert_eq!(
            (status, listed_ids(&listed, member).as_slice()),
            (200, [].as_slice()),
            "case {operation:?}: a refused create must have left the account empty, got {status} \
             with {listed:?}"
        );
    }
}

/// RULE: `InitializeService` records only the account the request was signed for, so an account
/// an `accountID` member names and the caller cannot onboard — this emulator presents no
/// credentials for it — keeps answering the modelled refusal after the caller's own account has
/// been onboarded.
#[tokio::test]
async fn an_account_the_caller_cannot_onboard_stays_refused() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    for call in gated_calls(Some(OTHER_ACCOUNT)) {
        if !call.addresses_an_account {
            continue;
        }
        let (status, answer) = mgn.call(call.operation, &call.body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: an account the caller cannot onboard must be refused, got {status} with \
             {answer:?}",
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
