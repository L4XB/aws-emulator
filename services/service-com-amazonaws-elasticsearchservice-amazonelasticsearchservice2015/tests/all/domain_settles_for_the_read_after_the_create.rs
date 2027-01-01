// SPDX-License-Identifier: CC0-1.0

//! The READ a client takes after `CreateElasticsearchDomain` reports a settled
//! domain, driven as real restJson1 requests through the router.
//!
//! The rule under test, asserted over a table of creates rather than one
//! recorded call: the creation of a domain is owed to the clock from the instant
//! the create answers, so the create's own response reports the creation in
//! flight (`Created=true` with `Processing=true` and `DomainProcessingStatus`
//! `Creating`) and EVERY report taken after that call — the first one included —
//! reports the domain settled: `Created=true`, `Processing=false`,
//! `DomainProcessingStatus` `Active`, with the `Endpoint` it published and with
//! the configuration the create stored readable back, each option `Active`. That
//! is the reading the documented workflow behind a new domain waits for — create,
//! poll the describe until the domain is settled, then use it — so a client whose
//! poll takes ONE read reaches the domain it owns, which is what these tests
//! assert: every read below is a single call, never a poll loop, and nothing here
//! sleeps or measures elapsed time.
//!
//! The rows span what the rule generalises over: the options a create carries
//! (none beyond the required name, storage, a wide cluster with dedicated
//! masters, Auto-Tune), the engine release line, the size and shape of the
//! cluster asked for, and WHICH reader the client takes the reading from
//! (`DescribeElasticsearchDomain`, the batch `DescribeElasticsearchDomains` and
//! `DescribeElasticsearchDomainConfig`) — none of which decides whether a
//! creation has finished. The second test spans the Auto-Tune configuration such
//! a client reads next, over the length of `MaintenanceSchedules` at both
//! published bounds of
//! `AutoTuneOptionsInput$MaintenanceSchedules` / `AutoTuneMaintenanceScheduleList`
//! (`@length(min: 0, max: 100)`) and at each `AutoTuneDesiredState`.
//!
//! The shapes and constraints asserted are this model's own:
//!
//! ```text
//! smithy_query(query="shape",shape="AutoTuneOptionsInput,AutoTuneMaintenanceSchedule,Duration",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for.
const REGION: &str = "eu-west-1";

/// The fewest maintenance schedules `AutoTuneMaintenanceScheduleList` admits,
/// and the most — the member's own `@length(min: 0, max: 100)`.
const FEWEST_SCHEDULES: usize = 0;
const MOST_SCHEDULES: usize = 100;

/// The instant the first maintenance window of a case starts at, in epoch
/// seconds; each later window starts a day after the one before it.
const FIRST_WINDOW: i64 = 1_767_225_600;

/// A day, in seconds — the gap between two of a case's windows.
const DAY: i64 = 24 * 60 * 60;

async fn create(router: &MultiServiceRouter, body: &Value) -> Answer {
    call_in(router, REGION, "POST", "/2015-01-01/es/domain", Some(body)).await
}

async fn describe(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/es/domain/{name}"),
        None,
    )
    .await
}

async fn describe_batch(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/es/domain-info",
        Some(&json!({ "DomainNames": [name] })),
    )
    .await
}

async fn describe_config(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "GET",
        &format!("/2015-01-01/es/domain/{name}/config"),
        None,
    )
    .await
}

/// One create the rule is asserted over.
struct Case {
    label: &'static str,
    name: &'static str,
    request: Value,
}

/// Rows differ along the options the create carries, the engine release line and
/// the cluster it asks for: none of them decides whether the creation is
/// complete.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "only the required domain name",
            name: "settled-minimal",
            request: json!({ "DomainName": "settled-minimal" }),
        },
        Case {
            label: "a one-node Elasticsearch domain with EBS storage",
            name: "settled-single-node",
            request: json!({
                "DomainName": "settled-single-node",
                "ElasticsearchVersion": "7.10",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "t3.small.elasticsearch",
                    "InstanceCount": 1
                },
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10}
            }),
        },
        Case {
            label: "a wide cluster with dedicated masters and zone awareness",
            name: "settled-wide",
            request: json!({
                "DomainName": "settled-wide",
                "ElasticsearchVersion": "6.8",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "r5.large.elasticsearch",
                    "InstanceCount": 6,
                    "DedicatedMasterEnabled": true,
                    "DedicatedMasterType": "c5.large.elasticsearch",
                    "DedicatedMasterCount": 3,
                    "ZoneAwarenessEnabled": true,
                    "ZoneAwarenessConfig": {"AvailabilityZoneCount": 3}
                },
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 100},
                "NodeToNodeEncryptionOptions": {"Enabled": true}
            }),
        },
        Case {
            label: "an OpenSearch-versioned domain carrying Auto-Tune windows",
            name: "settled-opensearch",
            request: json!({
                "DomainName": "settled-opensearch",
                "ElasticsearchVersion": "OpenSearch_2.17",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "m5.large.elasticsearch",
                    "InstanceCount": 2
                },
                "AutoTuneOptions": {
                    "DesiredState": "DISABLED",
                    "MaintenanceSchedules": schedules(7)
                }
            }),
        },
    ]
}

/// `count` one-hour maintenance windows, a day apart, in the form the model
/// declares (`AutoTuneMaintenanceSchedule`: `StartAt`, `Duration{Value, Unit}`).
fn schedules(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            json!({
                "StartAt": FIRST_WINDOW + (index as i64) * DAY,
                "Duration": {"Value": 1, "Unit": "HOURS"}
            })
        })
        .collect()
}

/// Every `OptionStatus.State` a domain's configuration reports, paired with the
/// option it belongs to.
///
/// `AutoTuneOptions` is left out: its status is an `AutoTuneStatus`, whose
/// `State` is an `AutoTuneState` and not one of the `OptionState` values, and
/// the second test below asserts that one.
fn option_states(case: &str, config: &Answer) -> Vec<(String, String)> {
    let options = config
        .at(case, "/DomainConfig")
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: DomainConfig is an object, got {}", config.body));
    options
        .iter()
        .filter(|(member, _)| member.as_str() != "AutoTuneOptions")
        .filter_map(|(member, value)| {
            let state = value.pointer("/Status/State")?.as_str()?;
            Some((member.clone(), state.to_string()))
        })
        .collect()
}

/// RULE: the create reports the creation it started, and the FIRST read a client
/// takes after it — whichever reader that is — reports the domain settled.
#[tokio::test]
async fn the_read_after_a_create_reports_a_settled_domain() {
    for case in cases() {
        let label = case.label;
        let router = router();
        let created = create(&router, &case.request).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: the create must succeed, got {} {}",
            created.status, created.body
        );
        // The transient reading belongs to the call that announced it.
        assert_eq!(
            created.at(label, "/DomainStatus/Processing"),
            &json!(true),
            "case {label:?}: the create reports the creation it started, got {}",
            created.body
        );
        assert_eq!(
            created.at(label, "/DomainStatus/DomainProcessingStatus"),
            &json!("Creating"),
            "case {label:?}: the create reports that creation as Creating, got {}",
            created.body
        );

        // ONE read, the first a client can take: no poll, no wait.
        let read = describe(&router, case.name).await;
        let status = read.at(label, "/DomainStatus").clone();
        assert_eq!(
            status["Created"],
            json!(true),
            "case {label:?}: the read after the create reports the record, got {status}"
        );
        assert_eq!(
            status["Processing"],
            json!(false),
            "case {label:?}: the read after the create reports a settled domain, got {status}"
        );
        assert_eq!(
            status["DomainProcessingStatus"],
            json!("Active"),
            "case {label:?}: that domain's processing status is Active, got {status}"
        );
        assert!(
            status["Endpoint"].as_str().is_some_and(|at| !at.is_empty()),
            "case {label:?}: a settled domain publishes the endpoint a client sends to, got \
             {status}"
        );

        // The other readers of the same record answer the same settled reading,
        // and a read changes nothing: the second describe repeats the first.
        let batch = describe_batch(&router, case.name).await;
        let batched = batch.at(label, "/DomainStatusList/0").clone();
        assert_eq!(
            (&batched["Created"], &batched["Processing"], &batched["DomainProcessingStatus"]),
            (&json!(true), &json!(false), &json!("Active")),
            "case {label:?}: the batch describe reports the same settled domain, got {batched}"
        );
        let config = describe_config(&router, case.name).await;
        let states = option_states(label, &config);
        assert!(
            !states.is_empty(),
            "case {label:?}: a created domain has configuration options to report, got {}",
            config.body
        );
        for (member, state) in &states {
            assert_eq!(
                state, "Active",
                "case {label:?}: option {member} of a settled domain is Active, got {state:?}"
            );
        }
        let again = describe(&router, case.name).await;
        assert_eq!(
            again.at(label, "/DomainStatus"),
            &status,
            "case {label:?}: a read must report exactly what the read before it did, got {}",
            again.body
        );
    }
}

/// RULE: the configuration a create stored is readable on that same first
/// settled read — the Auto-Tune state the request asked for, and every window it
/// carried with the instant and the duration it was given.
///
/// The rows span the length of `MaintenanceSchedules` at both published bounds of
/// the member and between them, and each `AutoTuneDesiredState`.
#[tokio::test]
async fn the_auto_tune_configuration_a_create_stored_reads_back_on_that_read() {
    let rows: &[(&str, &str, usize)] = &[
        ("no window at all, the list's lower bound", "DISABLED", FEWEST_SCHEDULES),
        ("a single window", "DISABLED", 1),
        ("a week of windows", "ENABLED", 7),
        ("the most windows the member admits", "DISABLED", MOST_SCHEDULES),
        ("the most windows, with Auto-Tune asked for", "ENABLED", MOST_SCHEDULES),
    ];
    for (case, desired_state, count) in rows {
        let router = router();
        let name = "autotune-settled";
        let requested = schedules(*count);
        let created = create(
            &router,
            &json!({
                "DomainName": name,
                "ElasticsearchVersion": "7.10",
                "ElasticsearchClusterConfig": {
                    "InstanceType": "t3.small.elasticsearch",
                    "InstanceCount": 1
                },
                "EBSOptions": {"EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10},
                "AutoTuneOptions": {
                    "DesiredState": desired_state,
                    "MaintenanceSchedules": requested.clone()
                }
            }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: a create inside the member's bound must succeed, got {} {}",
            created.status, created.body
        );

        // The first read a client takes: settled, so the configuration behind it
        // is the one a client reads next.
        let read = describe(&router, name).await;
        assert_eq!(
            read.at(case, "/DomainStatus/Processing"),
            &json!(false),
            "case {case:?}: the read after the create reports a settled domain, got {}",
            read.body
        );
        let config = describe_config(&router, name).await;
        assert_eq!(
            config.at(case, "/DomainConfig/AutoTuneOptions/Options/DesiredState"),
            &json!(desired_state),
            "case {case:?}: the stored Auto-Tune state is the one asked for, got {}",
            config.body
        );
        // A settled option reports the state asked for, never the in-progress one.
        assert_eq!(
            config.at(case, "/DomainConfig/AutoTuneOptions/Status/State"),
            &json!(desired_state),
            "case {case:?}: a settled Auto-Tune option reports the state it reached, got {}",
            config.body
        );
        let stored = config
            .at(case, "/DomainConfig/AutoTuneOptions/Options/MaintenanceSchedules")
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the stored schedules are a list, got {}",
                    config.body
                )
            })
            .clone();
        assert_eq!(
            stored.len(),
            *count,
            "case {case:?}: every requested window is stored, got {} of them",
            stored.len()
        );
        for (index, (held, sent)) in stored.iter().zip(requested.iter()).enumerate() {
            assert_eq!(
                held.pointer("/StartAt").and_then(Value::as_f64),
                sent.pointer("/StartAt")
                    .and_then(Value::as_i64)
                    .map(|at| at as f64),
                "case {case:?}: window {index} keeps the instant it was created with, got {held}"
            );
            assert_eq!(
                held.pointer("/Duration"),
                sent.pointer("/Duration"),
                "case {case:?}: window {index} keeps the duration it was created with, got {held}"
            );
        }
    }
}
