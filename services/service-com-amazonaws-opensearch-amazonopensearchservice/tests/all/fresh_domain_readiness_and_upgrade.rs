// SPDX-License-Identifier: CC0-1.0

//! What a client that creates a domain and then WAITS for it sees — ONE sequence, the way
//! a workload runs it: create the domain, poll it to readiness, drive the index API on it,
//! then upgrade its engine and read the indexes back, with nothing but the operations a
//! client calls in between and no call of its own advancing anything.
//!
//! That ONE sequence across the operations is what this suite adds. Each rule it leans on
//! is already pinned per operation by a sibling suite — [`super::clock_owed_readiness`] and
//! [`super::domain_lifecycle`] for the settle a read publishes,
//! [`super::index_management_rules`], [`super::index_modelled_answers`] and
//! [`super::index_cluster_dependency`] for the index API's answers and its refusal classes,
//! and [`super::upgrade_status`] and [`super::upgrade_history`] for an upgrade's admission
//! and its projection — so this suite adds no second copy of their tables and no second
//! copy of their helpers: it calls them.
//!
//! The rules the sequence asserts, each over a SET of inputs rather than one recorded call:
//!
//! * a reporting read publishes the provisioning the clock already owes the domain on THAT
//!   read: a create answers the domain in its transient status (`DomainProcessingStatus`
//!   `Creating`, `Processing` true, no published address, which is the readiness signal a
//!   caller polls for), and the FIRST read taken once that span has passed reports it
//!   settled WHOLE — `Processing` false, `Active`, `Created`, with the address its data
//!   plane answers on — whichever operation takes that read, and reading it again does not
//!   move it;
//! * the index API serves a domain from the moment that read reports it active:
//!   `CreateIndex` answers `CREATED` for every well-formed schema, `GetIndex` round-trips
//!   exactly what was stored, a mappings-only `UpdateIndex` answers `UPDATED` and merges,
//!   and `DeleteIndex` frees the name;
//! * an upgrade accepted on a domain that reports itself quiet is SERVICE-managed: the run
//!   reaches `UPGRADE` with a terminal `StepStatus` on the service's own clock — polling
//!   `GetUpgradeStatus` ALONE gets there — the newest `GetUpgradeHistory` entry reaches the
//!   same terminal status with at least one step, the domain then reports the requested
//!   `EngineVersion`, and an index created before the upgrade reads back unchanged after it.
//!
//! The rows span the engine release the domain runs, the line it is upgraded across and the
//! shape of the schema, so nothing asserted here can be a fixed value.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    INDEX_MANAGEMENT_ENGINE_VERSION, PROCESSING_STATUS_ACTIVE, UPGRADE_STEP_UPGRADE,
};

use super::domain_batch_describe::describe_domains;
use super::domain_lifecycle::{poll_until, string_member, Emulator};
use super::index_deletion::deleted_index;
use super::index_registry::{created_index, get as get_index};
use super::index_schema_updates::{read_schema, updated_index};
use super::upgrade_history::{entries, history, upgrade};
use super::upgrade_status::status as upgrade_status;

/// `DomainProcessingStatusType`'s value for a domain whose cluster is still being stood up.
const PROCESSING_STATUS_CREATING: &str = "Creating";

/// The terminal values of `UpgradeStatus`
/// (`smithy_query(query="shape",shape="UpgradeStatus")`), which are what a polling client
/// stops on.
const TERMINAL_STEP_STATUS: [&str; 2] = ["SUCCEEDED", "SUCCEEDED_WITH_ISSUES"];

/// Assert that `status` is a WHOLE report of a domain still being provisioned: it is in its
/// transient lifecycle status and publishes no address, which is the readiness signal a
/// client polls for.
fn assert_provisioning_whole(case: &str, status: &Value) {
    assert_eq!(
        status["Processing"].as_bool(),
        Some(true),
        "case {case}: expected Processing=true while the configuration is being applied, \
         got {status}"
    );
    assert_eq!(
        status["DomainProcessingStatus"].as_str(),
        Some(PROCESSING_STATUS_CREATING),
        "case {case}: expected DomainProcessingStatus={PROCESSING_STATUS_CREATING:?} while \
         the cluster is being stood up, got {status}"
    );
    assert!(
        status["Endpoint"].is_null(),
        "case {case}: expected no published address before the cluster is up, got {status}"
    );
}

/// Assert that `status` is a WHOLE report of a settled domain: the configuration is live,
/// the domain says so under its own lifecycle member, and it publishes the address its data
/// plane answers on — every part of the settle on the one read, with nothing half-applied.
fn assert_settled_whole(case: &str, status: &Value) {
    assert_eq!(
        status["Processing"].as_bool(),
        Some(false),
        "case {case}: expected a settled read to report Processing=false, got {status}"
    );
    assert_eq!(
        status["DomainProcessingStatus"].as_str(),
        Some(PROCESSING_STATUS_ACTIVE),
        "case {case}: expected DomainProcessingStatus={PROCESSING_STATUS_ACTIVE:?} on the \
         read that reports the configuration live, got {status}"
    );
    assert_eq!(
        status["Created"].as_bool(),
        Some(true),
        "case {case}: expected Created=true on a settled read, got {status}"
    );
    assert!(
        status["Endpoint"]
            .as_str()
            .is_some_and(|host| !host.is_empty()),
        "case {case}: expected the address the domain publishes for its data plane on the \
         read that reports the configuration live, got {status}"
    );
    assert_eq!(
        status["UpgradeProcessing"].as_bool(),
        Some(false),
        "case {case}: expected UpgradeProcessing=false on a settled read, got {status}"
    );
}

/// `CreateDomain` for `domain` on `engine_version`, and the `DomainStatus` it answered.
///
/// The body is the smallest one every release here is created with — a cluster of one node
/// and a volume — so the release is the only thing that differs between rows.
async fn created_domain(emulator: &Emulator, domain: &str, engine_version: &str) -> Value {
    let created = emulator
        .create(json!({
            "DomainName": domain,
            "EngineVersion": engine_version,
            "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({domain:?} on {engine_version:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );
    created.body["DomainStatus"].clone()
}

/// The `DomainStatus` the PLURAL read reports for `domain` — the settle observed by an
/// operation other than the one asserted afterwards.
async fn listed_status(emulator: &Emulator, case: &str, domain: &str) -> Value {
    let read = describe_domains(emulator, &[domain]).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected DescribeDomains to answer 200, got {} with {:?}",
        read.status, read.body
    );
    read.body["DomainStatusList"][0].clone()
}

/// The `DomainStatus` the SINGLE read reports for `domain`.
async fn read_status(emulator: &Emulator, case: &str, domain: &str) -> Value {
    let read = emulator.describe(domain).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected DescribeDomain to answer 200, got {} with {:?}",
        read.status, read.body
    );
    read.body["DomainStatus"].clone()
}

/// Wait for the read that first reports `domain`'s configuration live — the condition a
/// client polls for, never a stretch of time — and assert that read is a whole settle.
async fn settled(emulator: &Emulator, case: &str, domain: &str) {
    poll_until(case, || async {
        read_status(emulator, case, domain).await["Processing"].as_bool() == Some(false)
    })
    .await;
    assert_settled_whole(case, &read_status(emulator, case, domain).await);
}

/// One engine release a domain here is created on, from this service's own published
/// catalogue, so the readiness rule is asserted across releases rather than on one.
const READINESS_ROWS: [(&str, &str, &str); 3] = [
    (
        "a domain on an OpenSearch 2.x release",
        "readiness-one",
        "OpenSearch_2.11",
    ),
    (
        "a domain on an OpenSearch 1.x release",
        "readiness-two",
        "OpenSearch_1.3",
    ),
    (
        "a domain on a legacy Elasticsearch release",
        "readiness-three",
        "Elasticsearch_7.10",
    ),
];

#[tokio::test]
async fn a_created_domain_publishes_its_settled_state_on_the_read_that_finds_it_due() {
    let emulator = Emulator::new();
    for (case, domain, engine_version) in READINESS_ROWS {
        // The create itself answers the domain in its transient status: a client acting
        // straight after the call sees provisioning in flight rather than a cluster that is
        // already up.
        let created = created_domain(&emulator, domain, engine_version).await;
        assert_provisioning_whole(case, &created);

        // The settle is observed by the PLURAL read, which materialises what the clock
        // owed; the case waits for the CONDITION it reports, not for the span itself.
        poll_until(case, || async {
            listed_status(&emulator, case, domain).await["Processing"].as_bool() == Some(false)
        })
        .await;
        assert_settled_whole(case, &listed_status(&emulator, case, domain).await);

        // ... and the very next SINGLE read of that domain reports it settled too: no read
        // has to be taken twice for the state to appear, and reading it again does not move
        // it.
        let read = read_status(&emulator, case, domain).await;
        assert_settled_whole(case, &read);
        let again = read_status(&emulator, case, domain).await;
        assert_settled_whole(case, &again);
        assert_eq!(
            again["Endpoint"], read["Endpoint"],
            "case {case}: expected the published address to stand across reads, got {:?} then \
             {:?}",
            read["Endpoint"], again["Endpoint"]
        );
    }
}

/// One index a client creates as soon as the domain reports itself active: the schema it
/// sends, the mappings-only change it then merges, and the schema the index must carry
/// afterwards.
struct IndexRow {
    case: &'static str,
    index: &'static str,
    schema: Value,
    update: Value,
    merged: Value,
}

/// The rows differ in the shape of the schema — settings and mappings together, and
/// mappings alone over an analyzer the engine ships — and in the index name's own form, so
/// neither the answer nor the stored schema can be a fixed value.
fn index_rows() -> Vec<IndexRow> {
    vec![
        IndexRow {
            case: "a custom analyzer defined in the settings and named by a field",
            index: "catalog",
            schema: json!({
                "settings": { "index": { "analysis": { "analyzer": {
                    "s2r_custom_analyzer": { "type": "custom", "tokenizer": "standard" }
                } } } },
                "mappings": { "properties": {
                    "title": { "type": "text", "analyzer": "s2r_custom_analyzer" }
                } },
            }),
            update: json!({
                "mappings": { "properties": {
                    "body": { "type": "text", "analyzer": "s2r_custom_analyzer" }
                } },
            }),
            merged: json!({
                "settings": { "index": { "analysis": { "analyzer": {
                    "s2r_custom_analyzer": { "type": "custom", "tokenizer": "standard" }
                } } } },
                "mappings": { "properties": {
                    "title": { "type": "text", "analyzer": "s2r_custom_analyzer" },
                    "body": { "type": "text", "analyzer": "s2r_custom_analyzer" },
                } },
            }),
        },
        IndexRow {
            case: "mappings alone, over an analyzer the engine ships",
            index: "orders.2026",
            schema: json!({
                "mappings": { "properties": {
                    "customer": { "type": "keyword" },
                    "note": { "type": "text", "analyzer": "english" },
                } },
            }),
            update: json!({
                "mappings": { "properties": { "total": { "type": "double" } } },
            }),
            merged: json!({
                "mappings": { "properties": {
                    "customer": { "type": "keyword" },
                    "note": { "type": "text", "analyzer": "english" },
                    "total": { "type": "double" },
                } },
            }),
        },
    ]
}

#[tokio::test]
async fn the_index_api_serves_the_domain_from_the_read_that_reports_it_active() {
    let emulator = Emulator::new();
    let case = "the index sequence";
    let domain = "sequence-indexes";
    created_domain(&emulator, domain, INDEX_MANAGEMENT_ENGINE_VERSION).await;
    settled(&emulator, case, domain).await;

    for row in index_rows() {
        let case = row.case;
        created_index(&emulator, domain, row.index, &row.schema, case).await;
        assert_eq!(
            read_schema(&emulator, domain, row.index, case).await,
            row.schema,
            "case {case}: expected the schema the create carried to round-trip"
        );
        updated_index(&emulator, domain, row.index, &row.update, case).await;
        assert_eq!(
            read_schema(&emulator, domain, row.index, case).await,
            row.merged,
            "case {case}: expected the update merged into the stored schema"
        );
    }

    // Each index is then released, and the name it held names no index of the domain any
    // more: the sequence leaves the domain as it found it.
    for row in index_rows() {
        deleted_index(&emulator, domain, row.index, row.case).await;
        let gone = get_index(&emulator, domain, row.index).await;
        assert_ne!(
            gone.status, 200,
            "case {}: expected the released name to name no index, got {:?}",
            row.case, gone.body
        );
    }
}

/// One upgrade: the release the domain is created on, the release it is upgraded onto, and
/// whether the domain carries an index across the upgrade — only a release whose engine
/// serves the index API can be given one.
struct UpgradeRow {
    case: &'static str,
    domain: &'static str,
    from: &'static str,
    onto: &'static str,
    carries_an_index: bool,
}

/// The rows differ along what the rule generalises over: a hop within the OpenSearch line
/// with an index on the domain, and a crossing from the Elasticsearch line into it.
fn upgrade_rows() -> Vec<UpgradeRow> {
    vec![
        UpgradeRow {
            case: "a hop within the OpenSearch line, with an index on the domain",
            domain: "sequence-upgrade-one",
            from: INDEX_MANAGEMENT_ENGINE_VERSION,
            onto: "OpenSearch_2.19",
            carries_an_index: true,
        },
        UpgradeRow {
            case: "a crossing from the Elasticsearch line into OpenSearch",
            domain: "sequence-upgrade-two",
            from: "Elasticsearch_7.10",
            onto: "OpenSearch_1.3",
            carries_an_index: false,
        },
    ]
}

/// The index a row that carries one across its upgrade creates, and the schema it carries.
const CARRIED_INDEX: &str = "carried";

fn carried_schema() -> Value {
    json!({
        "mappings": { "properties": {
            "sku": { "type": "keyword" },
            "description": { "type": "text", "analyzer": "english" },
        } },
    })
}

#[tokio::test]
async fn a_service_managed_upgrade_converges_and_the_domains_indexes_survive_it() {
    let emulator = Emulator::new();
    for row in upgrade_rows() {
        let case = row.case;
        created_domain(&emulator, row.domain, row.from).await;
        settled(&emulator, case, row.domain).await;
        if row.carries_an_index {
            created_index(
                &emulator,
                row.domain,
                CARRIED_INDEX,
                &carried_schema(),
                case,
            )
            .await;
        }

        // The upgrade is accepted on the read that first reported the domain quiet.
        let asked = upgrade(&emulator, row.domain, row.onto, false).await;
        assert_eq!(
            asked.status, 200,
            "case {case}: expected UpgradeDomain to be accepted, got {} with {:?}",
            asked.status, asked.body
        );

        // Polling the STATUS alone gets to the terminal step: nothing else drives the run.
        poll_until(case, || async {
            let read = upgrade_status(&emulator, row.domain).await;
            read.body["UpgradeStep"].as_str() == Some(UPGRADE_STEP_UPGRADE)
                && read.body["StepStatus"]
                    .as_str()
                    .is_some_and(|status| TERMINAL_STEP_STATUS.contains(&status))
        })
        .await;
        let reached = upgrade_status(&emulator, row.domain).await;
        let step = string_member(&reached.body, "UpgradeStep", case);
        let step_status = string_member(&reached.body, "StepStatus", case);
        assert_eq!(
            step, UPGRADE_STEP_UPGRADE,
            "case {case}: expected the run to reach the last step, got {:?}",
            reached.body
        );
        assert!(
            TERMINAL_STEP_STATUS.contains(&step_status.as_str()),
            "case {case}: expected a terminal StepStatus, got {:?}",
            reached.body
        );
        assert!(
            !string_member(&reached.body, "UpgradeName", case).is_empty(),
            "case {case}: expected the status to name the run, got {:?}",
            reached.body
        );

        // The history reports the same terminal status for that run, with the steps it took.
        let logged = history(&emulator, row.domain, "").await;
        let newest = entries(&logged, case).first().cloned().unwrap_or_else(|| {
            panic!(
                "case {case}: expected a history entry, got {:?}",
                logged.body
            )
        });
        let logged_status = string_member(&newest, "UpgradeStatus", case);
        assert!(
            TERMINAL_STEP_STATUS.contains(&logged_status.as_str()),
            "case {case}: expected the newest history entry terminal, got {newest:?}"
        );
        assert!(
            newest["StepsList"]
                .as_array()
                .is_some_and(|steps| !steps.is_empty()),
            "case {case}: expected the history entry to carry the steps the run took, got \
             {newest:?}"
        );

        // The domain then reports the release it was upgraded onto rather than the one it
        // was created on, and nothing it carried was lost with the upgrade.
        poll_until(case, || async {
            read_status(&emulator, case, row.domain).await["EngineVersion"].as_str()
                == Some(row.onto)
        })
        .await;
        let read = read_status(&emulator, case, row.domain).await;
        assert_eq!(
            read["EngineVersion"].as_str(),
            Some(row.onto),
            "case {case}: expected the upgraded release to be reported, got {read}"
        );
        if row.carries_an_index {
            assert_eq!(
                read_schema(&emulator, row.domain, CARRIED_INDEX, case).await,
                carried_schema(),
                "case {case}: expected the index created before the upgrade to read back \
                 unchanged"
            );
        }
    }
}
