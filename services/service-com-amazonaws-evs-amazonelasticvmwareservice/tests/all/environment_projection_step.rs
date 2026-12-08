// SPDX-License-Identifier: CC0-1.0

//! The closing step every operation that answers with the environment it just changed
//! ends on, driven through each of the four operations that take it, over awsJson1_0.
//!
//! The rule under test: an operation whose response carries the environment a change was
//! made to re-resolves that environment from this service's store and projects it, so the
//! record it describes is the SAME record a read taken straight afterwards describes and
//! the projection is the one its response shape has —
//! `EnvironmentSummary`, the eight members
//! `smithy_query(query="shape",shape="EnvironmentSummary")` declares and the shape
//! `ListEnvironments` pages over, for a change to a record the environment HOLDS, and the
//! whole `Environment` `GetEnvironment` reports for the deletion of the environment
//! itself. The response therefore never reports a record of its own: whatever the
//! operation, the environment it answers with is the stored one.
//!
//! What the rule generalises over, and so what the table below spans: WHICH operation
//! answers with the environment (adding a host, removing a host, removing a connector,
//! deleting the environment), the DIRECTION of the change (a child record added, a child
//! record removed, the environment itself ended), WHICH projection the response carries
//! (the summary or the whole environment), and how many changes the environment has
//! already been through when the call under test is made (none, one, several).
//!
//! Every test drives the service the way a client does, through the same
//! `MultiServiceRouter` the production router mounts, and compares what each call answered
//! with against what a read of the same environment reports.

use serde_json::{json, Value};

use crate::environment_lifecycle::{call, create_settled, emulator, error_type, settle, Emulator};

/// The connector type a connector is created with
/// (`smithy_query(query="shape",shape="ConnectorType")` declares it).
const VCENTER: &str = "VCENTER";

/// The credential secret every connector here is created with — one the harness has
/// registered in the account's own Secrets Manager store.
const SECRET_IDENTIFIER: &str = "evs/vcf-appliance-credentials";

/// The instance type every host here runs on, and the key pair it is launched with.
const INSTANCE_TYPE: &str = "i4i.metal";
const KEY_NAME: &str = "evs-key";

/// The members an `EnvironmentSummary` carries, from
/// `smithy_query(query="shape",shape="EnvironmentSummary")`: a response that projects the
/// stored environment into this shape reports every one of them.
const SUMMARY_MEMBERS: [&str; 8] = [
    "environmentId",
    "environmentName",
    "vcfVersion",
    "environmentStatus",
    "environmentState",
    "createdAt",
    "modifiedAt",
    "environmentArn",
];

/// What a row changes about the environment before the call under test is made.
#[derive(Debug, Clone, Copy)]
enum Change {
    /// `CreateEnvironmentHost`: add the named ESX host.
    AddHost(&'static str),
    /// `DeleteEnvironmentHost`: remove the named ESX host.
    RemoveHost(&'static str),
    /// `CreateEnvironmentConnector`: add a connector reaching the named appliance.
    AddConnector(&'static str),
    /// `DeleteEnvironmentConnector`: remove the connector the last `AddConnector` minted.
    RemoveConnector,
    /// `DeleteEnvironment`: end the environment itself.
    DeleteEnvironment,
}

/// Which projection of the stored environment a call's response carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Projection {
    /// `environmentSummary`, the `EnvironmentSummary` shape `ListEnvironments` pages over.
    Summary,
    /// `environment`, the whole `Environment` shape `GetEnvironment` reports.
    Whole,
}

/// The connector id a row's connector-addressed change was minted with.
struct Subject {
    environment: String,
    connector: Option<String>,
}

/// Drive one change against `subject` and answer the call's status and body, recording the
/// connector id it minted so a later change of the same row can address it.
async fn apply(
    router: &Emulator,
    case: &str,
    subject: &mut Subject,
    change: Change,
) -> (u16, Value) {
    let environment = subject.environment.clone();
    match change {
        Change::AddHost(host_name) => {
            call(
                router,
                "CreateEnvironmentHost",
                &json!({
                    "environmentId": environment,
                    "host": {
                        "hostName": host_name,
                        "keyName": KEY_NAME,
                        "instanceType": INSTANCE_TYPE,
                    },
                }),
            )
            .await
        }
        Change::RemoveHost(host_name) => {
            call(
                router,
                "DeleteEnvironmentHost",
                &json!({ "environmentId": environment, "hostName": host_name }),
            )
            .await
        }
        Change::AddConnector(appliance_fqdn) => {
            let (status, body) = call(
                router,
                "CreateEnvironmentConnector",
                &json!({
                    "environmentId": environment,
                    "type": VCENTER,
                    "applianceFqdn": appliance_fqdn,
                    "secretIdentifier": SECRET_IDENTIFIER,
                }),
            )
            .await;
            if let Some(connector_id) = body["connector"]["connectorId"].as_str() {
                subject.connector = Some(connector_id.to_string());
            }
            (status, body)
        }
        Change::RemoveConnector => {
            let connector = subject
                .connector
                .clone()
                .unwrap_or_else(|| panic!("case {case:?}: no connector has been created yet"));
            call(
                router,
                "DeleteEnvironmentConnector",
                &json!({ "environmentId": environment, "connectorId": connector }),
            )
            .await
        }
        Change::DeleteEnvironment => {
            call(
                router,
                "DeleteEnvironment",
                &json!({ "environmentId": environment }),
            )
            .await
        }
    }
}

/// One row: the changes the environment goes through first, the call under test, and the
/// projection that call's response carries.
struct Row {
    case: &'static str,
    setup: &'static [Change],
    under_test: Change,
    projection: Projection,
}

fn rows() -> Vec<Row> {
    vec![
        // A child record is ADDED: `CreateEnvironmentHost`.
        Row {
            case: "the first host added",
            setup: &[],
            under_test: Change::AddHost("esx-first"),
            projection: Projection::Summary,
        },
        Row {
            case: "another host added beside two",
            setup: &[Change::AddHost("esx-one"), Change::AddHost("esx-two")],
            under_test: Change::AddHost("esx-three"),
            projection: Projection::Summary,
        },
        // A child record is REMOVED: `DeleteEnvironmentHost`.
        Row {
            case: "the only host removed",
            setup: &[Change::AddHost("esx-only")],
            under_test: Change::RemoveHost("esx-only"),
            projection: Projection::Summary,
        },
        Row {
            case: "a host removal repeated, so the call changes nothing",
            setup: &[
                Change::AddHost("esx-repeat"),
                Change::RemoveHost("esx-repeat"),
            ],
            under_test: Change::RemoveHost("esx-repeat"),
            projection: Projection::Summary,
        },
        // A child record is REMOVED: `DeleteEnvironmentConnector`.
        Row {
            case: "the only connector removed",
            setup: &[Change::AddConnector("vcenter.evs.example.com")],
            under_test: Change::RemoveConnector,
            projection: Projection::Summary,
        },
        Row {
            case: "a connector removed from an environment that also holds hosts",
            setup: &[
                Change::AddHost("esx-held"),
                Change::AddConnector("vcenter.evs.example.com"),
            ],
            under_test: Change::RemoveConnector,
            projection: Projection::Summary,
        },
        // The environment ITSELF is ended: `DeleteEnvironment`, the same step projected
        // into the whole `Environment`.
        Row {
            case: "an environment with nothing in it deleted",
            setup: &[],
            under_test: Change::DeleteEnvironment,
            projection: Projection::Whole,
        },
        Row {
            // "an environment is only enabled for deletion once its hosts are deleted",
            // so the host this row added is removed again before the deletion.
            case: "an environment that has been through child changes deleted",
            setup: &[
                Change::AddHost("esx-held"),
                Change::AddConnector("vcenter.evs.example.com"),
                Change::RemoveConnector,
                Change::RemoveHost("esx-held"),
            ],
            under_test: Change::DeleteEnvironment,
            projection: Projection::Whole,
        },
    ]
}

/// The `EnvironmentSummary` `ListEnvironments` reports for one environment right now —
/// the same projection of the same stored record a child-mutating call answers with.
async fn listed_summary(router: &Emulator, case: &str, environment_id: &str) -> Value {
    let (status, body) = call(router, "ListEnvironments", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironments expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environmentSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListEnvironments reports a page, got {body}"))
        .iter()
        .find(|summary| summary["environmentId"] == json!(environment_id))
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: ListEnvironments reports {environment_id}, got {body}")
        })
}

/// The whole `Environment` `GetEnvironment` reports for one environment right now.
async fn described_environment(router: &Emulator, case: &str, environment_id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetEnvironment",
        &json!({ "environmentId": environment_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetEnvironment expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environment"].clone()
}

#[tokio::test]
async fn every_operation_that_answers_with_an_environment_reports_the_stored_record() {
    for row in rows() {
        let case = row.case;
        // Every row gets its own emulator, so the listing below reports exactly the one
        // environment under test, and a settled environment, so its resources can be
        // addressed.
        let router = emulator();
        let environment = create_settled(&router, Some(&format!("proj-{}", case.len()))).await;
        let mut subject = Subject {
            environment,
            connector: None,
        };
        for change in row.setup {
            let (status, body) = apply(&router, case, &mut subject, *change).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the setup step {change:?} expected 200, got {status} ({}) {body}",
                error_type(&body)
            );
        }
        // Past every transition the setup started, so nothing the clock owes can change
        // the record between the call under test and the read it is compared against.
        settle(&router);

        let (status, body) = apply(&router, case, &mut subject, row.under_test).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the call under test expected 200, got {status} ({}) {body}",
            error_type(&body)
        );

        match row.projection {
            Projection::Summary => {
                let answered = body["environmentSummary"].clone();
                for member in SUMMARY_MEMBERS {
                    assert!(
                        !answered[member].is_null(),
                        "case {case:?}: the answered environmentSummary reports {member}, \
                         got {answered}"
                    );
                }
                let listed = listed_summary(&router, case, &subject.environment).await;
                assert_eq!(
                    answered, listed,
                    "case {case:?}: the environmentSummary the call answered with must be \
                     the stored environment's own summary ({listed}), got {answered}"
                );
            }
            Projection::Whole => {
                let answered = body["environment"].clone();
                assert_eq!(
                    answered["environmentId"],
                    json!(subject.environment),
                    "case {case:?}: the environment the call answered with must be the one \
                     the request named ({}), got {answered}",
                    subject.environment
                );
                let described = described_environment(&router, case, &subject.environment).await;
                assert_eq!(
                    answered, described,
                    "case {case:?}: the environment the call answered with must be the \
                     stored record ({described}), got {answered}"
                );
            }
        }
    }
}

#[tokio::test]
async fn successive_changes_each_answer_with_the_environment_as_it_then_stands() {
    // The same rule read over a SEQUENCE of changes to one environment: every call that
    // answers with the environment reports it as it stands at that point, so each answered
    // summary is the stored record's own summary at that moment and the final deletion
    // reports the record the next read reports.
    let router = emulator();
    let environment = create_settled(&router, Some("proj-sequence")).await;
    let mut subject = Subject {
        environment,
        connector: None,
    };
    let sequence = [
        Change::AddHost("esx-a"),
        Change::AddHost("esx-b"),
        Change::AddConnector("vcenter.evs.example.com"),
        Change::RemoveHost("esx-a"),
        Change::RemoveConnector,
        // The last host goes too: "an environment is only enabled for deletion once its
        // hosts are deleted", and the deletion below closes the sequence.
        Change::RemoveHost("esx-b"),
    ];

    for change in sequence {
        let case = format!("{change:?} in sequence");
        let (status, body) = apply(&router, &case, &mut subject, change).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} ({}) {body}",
            error_type(&body)
        );
        let answered = body["environmentSummary"].clone();
        // `CreateEnvironmentConnector` answers with the connector alone, so only the three
        // operations that end on the shared step are compared.
        if !answered.is_null() {
            let listed = listed_summary(&router, &case, &subject.environment).await;
            assert_eq!(
                answered, listed,
                "case {case:?}: the environmentSummary the call answered with must be the \
                 stored environment's own summary ({listed}), got {answered}"
            );
        }
        settle(&router);
    }

    let case = "the deletion closing the sequence";
    let (status, body) = apply(&router, case, &mut subject, Change::DeleteEnvironment).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    let answered = body["environment"].clone();
    let described = described_environment(&router, case, &subject.environment).await;
    assert_eq!(
        answered, described,
        "case {case:?}: the environment the deletion answered with must be the stored \
         record ({described}), got {answered}"
    );
}
