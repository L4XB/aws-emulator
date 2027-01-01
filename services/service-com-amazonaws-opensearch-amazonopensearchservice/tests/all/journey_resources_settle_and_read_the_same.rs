// SPDX-License-Identifier: CC0-1.0

//! The WHOLE chain of resources one client journey of this control plane mints, each polled to
//! the settled state the journey's next step needs, driven over the real wire path: a
//! `restJson1` request through the multi-service router into the mounted service, so what is
//! asserted is what a polling client sees.
//!
//! ONE rule, over every resource kind such a journey chains:
//!
//! > a resource this control plane answers in a non-terminal state reaches its settled state on
//! > the reads a client POLLS and nothing else — no further client-driven call advances it —
//! > and at that instant EVERY reader of the resource reports the same settled state, so a
//! > client that reconciles the read it polled against the listing beside it finds them
//! > agreeing.
//!
//! The rows are the resource kinds of the journey, not one recorded call: a DOMAIN
//! (`DescribeDomain` against the `DescribeDomains` batch), a PACKAGE (`DescribePackages`
//! against `GetPackageVersionHistory`), an APPLICATION (`GetApplication` against the
//! `ListApplications` summary), a node MAINTENANCE action (`GetDomainMaintenanceStatus`
//! against the `ListDomainMaintenances` row) and an engine version UPGRADE
//! (`GetUpgradeStatus` against `GetUpgradeHistory` and against the `EngineVersion` the domain
//! then reports). Each is read back through the operation a client polls, and each settled
//! state is then read a SECOND time through the reader beside it.
//!
//! What this adds over the suites that own each resource on its own
//! ([`super::clock_owed_readiness`] for which status each kind rests and settles in,
//! [`super::readiness_wait_converges`] for how many reads the domain wait costs,
//! [`super::domain_maintenance`] and [`super::upgrade_status`] for the walk of an action and of
//! a run): the CHAIN, with the agreement of the two readers of each settled resource asserted
//! at the instant the wait ended, and all five of a journey's kinds in one place — so a
//! settled state that only one of its readers publishes fails here.
//!
//! Nothing sleeps for a span: every wait is for the CONDITION, through the crate's shared
//! waiter ([`super::domain_lifecycle::poll_until`]), and every harness, call path and read
//! comes from the sibling suites rather than from a second copy here.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    APPLICATION_STATUS_ACTIVE, MAINTAINABLE_DATA_NODES, MAINTENANCE_STATUS_SUCCESS, NODE_TYPE_DATA,
    PACKAGE_STATUS_AVAILABLE, PACKAGE_TYPE_TXT_DICTIONARY, PROCESSING_STATUS_ACTIVE,
    UPGRADE_STATUS_SUCCEEDED, UPGRADE_STEP_UPGRADE,
};

use super::application_listing::list_applications;
use super::application_updates::{create_application, get_application};
use super::compatible_versions::{compatible, entries as version_rows, target_versions};
use super::domain_batch_describe::describe_domains;
use super::domain_lifecycle::{poll_until, publishes_an_address, string_member, Emulator};
use super::domain_maintenance::{list as list_maintenances, node_of, polled_to_terminal, start};
use super::package_associations::create_importing_package;
use super::published_package_catalog::{
    describe as describe_packages, history as package_history, reported as package_rows,
};
use super::upgrade_history::{history as upgrade_history, upgrade};
use super::upgrade_status::status as upgrade_status;

/// The domain this journey is built on: the engine version is one the service still publishes
/// an upgrade target for (the upgrade leg reads the target off `GetCompatibleVersions` rather
/// than naming one), and the cluster carries the smallest number of data nodes a node can be
/// taken out of, which is what the maintenance leg needs.
const SOURCE_VERSION: &str = "OpenSearch_2.11";

/// The name of the domain the journey mints.
const DOMAIN: &str = "journey-domain";

/// The members `GetApplication` and the `ListApplications` summary both carry, which a client
/// reconciling the two compares: every member of `ApplicationSummary`.
const SHARED_APPLICATION_MEMBERS: [&str; 7] = [
    "arn",
    "createdAt",
    "endpoint",
    "id",
    "lastUpdatedAt",
    "name",
    "status",
];

/// The members `GetDomainMaintenanceStatus` and a `ListDomainMaintenances` row both carry for
/// one action.
const SHARED_MAINTENANCE_MEMBERS: [&str; 5] =
    ["Status", "NodeId", "Action", "CreatedAt", "UpdatedAt"];

/// Both readers of one resource report a value for `member`, and the same one.
///
/// The PRESENCE is asserted before the agreement, because two readers that both leave a member
/// out agree on nothing: the absence this report is about (`Processing=None`, `status=None`)
/// would satisfy an equality of two missing values.
fn agree_on(polled: &Value, beside: &Value, member: &str, case: &str) {
    assert!(
        !polled[member].is_null(),
        "case {case}: expected the read a client polls to carry {member}, got {polled:?}"
    );
    assert_eq!(
        beside[member], polled[member],
        "case {case}: expected the reader beside it to report the same {member}, got {:?} \
         against {:?}",
        beside[member], polled[member]
    );
}

/// `DescribePackages` narrowed to one package id, the way a client polling its own import
/// narrows it.
async fn described_package(emulator: &Emulator, package_id: &str) -> Value {
    let answer = describe_packages(
        emulator,
        json!({ "Filters": [{ "Name": "PackageID", "Value": [package_id] }] }),
    )
    .await;
    package_rows(&answer, "the package the journey imported")
        .into_iter()
        .find(|details| details["PackageID"].as_str() == Some(package_id))
        .unwrap_or(Value::Null)
}

/// RULE: every resource this journey mints settles on the reads the client polls alone, and
/// both readers of each settled resource report the same state.
#[tokio::test]
async fn every_resource_a_client_journey_mints_settles_and_reads_the_same_from_both_readers() {
    let emulator = Emulator::new();

    // === the domain ===
    let created = emulator
        .create(json!({
            "DomainName": DOMAIN,
            "EngineVersion": SOURCE_VERSION,
            "ClusterConfig": {
                "InstanceType": "t3.small.search",
                "InstanceCount": MAINTAINABLE_DATA_NODES,
            },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case the domain: expected 200 from CreateDomain, got {} with {:?}",
        created.status, created.body
    );

    // The CONDITION a client waits for, looked for again through the read it polls rather
    // than waited out: created, nothing in flight, and an address to send traffic to.
    poll_until("the domain the clock owed a cluster", || async {
        let status = emulator.describe(DOMAIN).await.body["DomainStatus"].clone();
        status["Created"].as_bool() == Some(true)
            && status["Processing"].as_bool() == Some(false)
            && publishes_an_address(&status)
    })
    .await;

    let settled = emulator.describe(DOMAIN).await.body["DomainStatus"].clone();
    assert_eq!(
        settled["DomainProcessingStatus"].as_str(),
        Some(PROCESSING_STATUS_ACTIVE),
        "case the domain: expected {PROCESSING_STATUS_ACTIVE:?} once the wait ended, \
         got {settled:?}"
    );
    // The reader beside it: the batch read reports the same settled domain.
    let batch = describe_domains(&emulator, &[DOMAIN]).await;
    let listed = batch.body["DomainStatusList"][0].clone();
    for member in ["Created", "Processing", "DomainProcessingStatus", "Endpoint"] {
        agree_on(&settled, &listed, member, "the domain");
    }

    // === the package ===
    let package_id =
        create_importing_package(&emulator, "journey-dictionary", PACKAGE_TYPE_TXT_DICTIONARY)
            .await;
    poll_until("the package the clock owed its content", || async {
        described_package(&emulator, &package_id).await["PackageStatus"].as_str()
            == Some(PACKAGE_STATUS_AVAILABLE)
    })
    .await;
    let package = described_package(&emulator, &package_id).await;
    let available = string_member(&package, "AvailablePackageVersion", "the package");
    // The reader beside it: the version history's newest entry is the version the package
    // reports in place.
    let history = package_history(&emulator, &package_id, "").await;
    let newest = history.body["PackageVersionHistoryList"]
        .as_array()
        .and_then(|rows| rows.last().cloned())
        .unwrap_or(Value::Null);
    assert_eq!(
        newest["PackageVersion"].as_str(),
        Some(available.as_str()),
        "case the package: expected the history's newest version to be the one in place \
         ({available:?}), got {newest:?}"
    );

    // === the application ===
    let answered = create_application(&emulator, json!({ "name": "journey-application" })).await;
    assert_eq!(
        answered.status, 200,
        "case the application: expected 200 from CreateApplication, got {} with {:?}",
        answered.status, answered.body
    );
    let application_id = string_member(&answered.body, "id", "the application");
    poll_until("the application the client polls for", || async {
        get_application(&emulator, &application_id).await.body["status"]
            .as_str()
            .is_some_and(|status| status == APPLICATION_STATUS_ACTIVE)
    })
    .await;
    let read = get_application(&emulator, &application_id).await;
    // The reader beside it: the summary the listing carries agrees on every shared member.
    let listing = list_applications(&emulator, "").await;
    let summary = listing.body["ApplicationSummaries"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["id"].as_str() == Some(application_id.as_str()))
                .cloned()
        })
        .unwrap_or(Value::Null);
    for member in SHARED_APPLICATION_MEMBERS {
        agree_on(&read.body, &summary, member, "the application");
    }

    // === the node maintenance action ===
    let node_id = node_of(&emulator, DOMAIN, NODE_TYPE_DATA).await;
    let started = start(&emulator, DOMAIN, "RESTART_SEARCH_PROCESS", Some(&node_id)).await;
    assert_eq!(
        started.status, 200,
        "case the maintenance action: expected 200 from StartDomainMaintenance, got {} with {:?}",
        started.status, started.body
    );
    let maintenance_id = string_member(&started.body, "MaintenanceId", "the maintenance action");
    // Walked by the CLOCK: the only call between the start and the terminal status is the
    // status read itself.
    let seen = polled_to_terminal(
        &emulator,
        DOMAIN,
        &maintenance_id,
        "the maintenance action the clock owed its run",
    )
    .await;
    assert_eq!(
        seen.last().map(String::as_str),
        Some(MAINTENANCE_STATUS_SUCCESS),
        "case the maintenance action: expected it to come to rest at \
         {MAINTENANCE_STATUS_SUCCESS:?}, got the walk {seen:?}"
    );
    let action = super::domain_maintenance::status(&emulator, DOMAIN, &maintenance_id).await;
    // The reader beside it: the listing's row for that id agrees on every shared member.
    let rows = list_maintenances(&emulator, DOMAIN, "").await;
    let row = rows.body["DomainMaintenances"]
        .as_array()
        .and_then(|listed| {
            listed
                .iter()
                .find(|row| row["MaintenanceId"].as_str() == Some(maintenance_id.as_str()))
                .cloned()
        })
        .unwrap_or(Value::Null);
    for member in SHARED_MAINTENANCE_MEMBERS {
        agree_on(&action.body, &row, member, "the maintenance action");
    }

    // === the engine version upgrade ===
    // The target is read off the service's own compatibility catalog rather than named here,
    // so the leg follows the versions this service publishes for the domain it created.
    let catalog = compatible(&emulator, Some(DOMAIN)).await;
    let rows = version_rows(&catalog, "the upgrade");
    let entry = rows
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case the upgrade: expected a compatibility entry, got {rows:?}"));
    let targets = target_versions(&entry, "the upgrade");
    let target = targets.first().cloned().unwrap_or_else(|| {
        panic!("case the upgrade: expected a target for {SOURCE_VERSION}, got {targets:?}")
    });
    let asked = upgrade(&emulator, DOMAIN, &target, false).await;
    assert_eq!(
        asked.status, 200,
        "case the upgrade: expected 200 from UpgradeDomain, got {} with {:?}",
        asked.status, asked.body
    );
    // Service-managed: the only call between the start and the terminal step is the status
    // read a client polls.
    poll_until("the upgrade the clock owed its steps", || async {
        upgrade_status(&emulator, DOMAIN).await.body["StepStatus"].as_str()
            == Some(UPGRADE_STATUS_SUCCEEDED)
    })
    .await;
    let step = upgrade_status(&emulator, DOMAIN).await;
    assert_eq!(
        step.body["UpgradeStep"].as_str(),
        Some(UPGRADE_STEP_UPGRADE),
        "case the upgrade: expected the finished run on its last step, got {:?}",
        step.body
    );
    // The readers beside it: the history's newest entry is that same run, terminal and with
    // the steps it performed, and the domain now runs the version the upgrade named.
    let history = upgrade_history(&emulator, DOMAIN, "").await;
    let newest = history.body["UpgradeHistories"][0].clone();
    assert_eq!(
        newest["UpgradeStatus"].as_str(),
        Some(UPGRADE_STATUS_SUCCEEDED),
        "case the upgrade: expected the history to report the run finished, got {newest:?}"
    );
    let steps = newest["StepsList"].as_array().cloned().unwrap_or_default();
    assert!(
        !steps.is_empty(),
        "case the upgrade: expected the history to list the steps performed, got {newest:?}"
    );
    assert_eq!(
        steps.last().map(|last| last["UpgradeStep"].clone()),
        Some(step.body["UpgradeStep"].clone()),
        "case the upgrade: expected the history's last step to be the one the status reports, \
         got {steps:?}"
    );
    let described = emulator.describe(DOMAIN).await.body["DomainStatus"].clone();
    assert_eq!(
        described["EngineVersion"].as_str(),
        Some(target.as_str()),
        "case the upgrade: expected the domain on {target:?} once the run landed, got {described:?}"
    );
}
