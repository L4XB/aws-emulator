// SPDX-License-Identifier: CC0-1.0

//! WHICH store a query family resolves its owner in, driven over every operation of
//! the query interface that resolves one.
//!
//! THE RULE: the resource a query hangs off is resolved in the store that belongs to
//! the query's FAMILY — the monitor store for the monitor top-contributors family, the
//! scope store for the two workload-insights families, the performance-monitor store
//! for the performance-monitor family — and an identifier that store does not hold is
//! refused in that family's own wording, whatever other store of this service holds
//! the same identifier. The family decides the store and the wording together, so an
//! operation decides neither of them for itself.
//!
//! What this suite asserts, and the sibling census suites do not, is the MAPPING: each
//! row is driven with the live owner of its own store AND with the live owner of each
//! of the other two stores, so a row that resolved against the wrong store would serve
//! a call that must be refused. That it is one shared decision rather than twelve is
//! what the rows have in common; `query_owner_gate_census.rs` asserts which operations
//! make it at all, and `query_owner_resolution.rs` spans the FORM of an absent
//! identifier.
//!
//! Every identifier a row is driven with is UUID-shaped, which the `monitorName`
//! pattern (`ResourceName`: `^[a-zA-Z0-9_.-]+$`) and the minted `scopeId` form both
//! admit, so no row is decided by the FORM of what it carries before it reaches the
//! store: the only thing left to decide it is which store holds it.

use serde_json::{json, Value};

use crate::error_message_rules::no_such_query;
use crate::harness::{recent_window, targets, Answer, Emulator, ACCOUNT_ID, REGION, SIGNING_NAME};

/// The sentence a query-interface call whose owning MONITOR this store does not hold
/// is refused with: fixed text in full.
const MONITOR_DOES_NOT_EXIST: &str = "Specified monitor does not exist.";

/// The scope counterpart, for the two scope-owned families.
const SCOPE_DOES_NOT_EXIST: &str = "Specified scope does not exist.";

/// The ARN resource type a performance monitor's own absence names it by.
const PERFORMANCE_MONITOR_RESOURCE: &str = "performancemonitor";

/// A `monitorName` of UUID form for the MONITOR the rows resolve, so the same string is
/// a well-formed identifier for every family a row hands it to.
const MONITOR_NAME: &str = "11111111-1111-4111-8111-111111111111";

/// The same for the PERFORMANCE monitor.
const PERFORMANCE_MONITOR_NAME: &str = "22222222-2222-4222-8222-222222222222";

/// An identifier of that same form that no create here minted, so a row driven with it
/// is refused by every store.
const ABSENT_OWNER: &str = "33333333-3333-4333-8333-333333333333";

/// A `queryId` of the form the top-contributors planes mint that no start here minted:
/// every row resolves its owner BEFORE any query id, so a row only needs a well-formed
/// one.
const UNMINTED_QUERY_ID: &str = "00000000-0000-4000-9000-ffffffffffff";

/// The one value `PerformanceMonitorQueryType` declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorQueryType")`).
const PERFORMANCE_QUERY_TYPE: &str = "TOP_PATHS";

/// A value of `MonitorMetric`, the metric enum of the monitor family alone
/// (`smithy_query(query="shape",shape="MonitorMetric")`).
const MONITOR_METRIC: &str = "ROUND_TRIP_TIME";

/// A value of `WorkloadInsightsMetric`, the metric enum of the two scope-owned families
/// (`smithy_query(query="shape",shape="WorkloadInsightsMetric")`).
const WORKLOAD_INSIGHTS_METRIC: &str = "TIMEOUTS";

/// A value of `DestinationCategory`, which every top-contributors start carries
/// (`smithy_query(query="shape",shape="DestinationCategory")`).
const DESTINATION_CATEGORY: &str = "INTER_AZ";

/// Which of this service's stores a query family's owner lives in, and so which refusal
/// words an owner that store does not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnerStore {
    /// The monitor store, for the monitor top-contributors family.
    Monitors,
    /// The scope store, for the two workload-insights families.
    Scopes,
    /// The performance-monitor store, for the performance-monitor family.
    PerformanceMonitors,
}

impl OwnerStore {
    /// The modelled status an owner this store does not hold is refused with: the
    /// top-contributors families refuse the caller's input (400), the
    /// performance-monitor family reports the absence its model declares (404).
    fn status(self) -> u16 {
        match self {
            OwnerStore::Monitors | OwnerStore::Scopes => 400,
            OwnerStore::PerformanceMonitors => 404,
        }
    }

    /// The error class that refusal carries.
    fn class(self) -> &'static str {
        match self {
            OwnerStore::Monitors | OwnerStore::Scopes => "ValidationException",
            OwnerStore::PerformanceMonitors => "ResourceNotFoundException",
        }
    }

    /// The whole sentence it words, for the `owner` the request named.
    fn sentence(self, owner: &str) -> String {
        match self {
            OwnerStore::Monitors => MONITOR_DOES_NOT_EXIST.to_string(),
            OwnerStore::Scopes => SCOPE_DOES_NOT_EXIST.to_string(),
            OwnerStore::PerformanceMonitors => format!(
                "Monitor [arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:\
                 {PERFORMANCE_MONITOR_RESOURCE}/{owner}] does not exist"
            ),
        }
    }
}

/// Which body, if any, a row's request carries: the members its own input shape
/// declares.
#[derive(Clone, Copy, Debug)]
enum Request {
    /// A start of the monitor top-contributors family.
    StartMonitorTopContributors,
    /// A start of either workload-insights family.
    StartWorkloadInsights,
    /// A start of the performance-monitor family.
    StartPerformanceMonitor,
    /// A read or a stop: no body at all.
    NoBody,
}

/// One operation of the query interface that resolves the resource a query hangs off.
#[derive(Clone, Copy, Debug)]
struct Row {
    /// The operation's Smithy name, so a failure names the operation itself.
    name: &'static str,
    /// Its `@http` method.
    method: &'static str,
    /// Its `@http` URI, with `{owner}` for the label naming the owner and `{queryId}`
    /// for the query label.
    uri: &'static str,
    /// The store that family's owner lives in.
    store: OwnerStore,
    /// What its request carries.
    request: Request,
}

/// Every operation of the query interface that resolves an owner: the two of the
/// monitor top-contributors family, the six of the two workload-insights families and
/// the four of the performance-monitor family.
const ROWS: &[Row] = &[
    Row {
        name: "StartQueryMonitorTopContributors",
        method: "POST",
        uri: "/monitors/{owner}/topContributorsQueries",
        store: OwnerStore::Monitors,
        request: Request::StartMonitorTopContributors,
    },
    Row {
        name: "GetQueryResultsMonitorTopContributors",
        method: "GET",
        uri: "/monitors/{owner}/topContributorsQueries/{queryId}/results",
        store: OwnerStore::Monitors,
        request: Request::NoBody,
    },
    Row {
        name: "StartQueryWorkloadInsightsTopContributors",
        method: "POST",
        uri: "/workloadInsights/{owner}/topContributorsQueries",
        store: OwnerStore::Scopes,
        request: Request::StartWorkloadInsights,
    },
    Row {
        name: "GetQueryStatusWorkloadInsightsTopContributors",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}/status",
        store: OwnerStore::Scopes,
        request: Request::NoBody,
    },
    Row {
        name: "GetQueryResultsWorkloadInsightsTopContributors",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}/results",
        store: OwnerStore::Scopes,
        request: Request::NoBody,
    },
    Row {
        name: "StartQueryWorkloadInsightsTopContributorsData",
        method: "POST",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries",
        store: OwnerStore::Scopes,
        request: Request::StartWorkloadInsights,
    },
    Row {
        name: "GetQueryStatusWorkloadInsightsTopContributorsData",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}/status",
        store: OwnerStore::Scopes,
        request: Request::NoBody,
    },
    Row {
        name: "GetQueryResultsWorkloadInsightsTopContributorsData",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}/results",
        store: OwnerStore::Scopes,
        request: Request::NoBody,
    },
    Row {
        name: "StartQueryPerformanceMonitor",
        method: "POST",
        uri: "/performance-monitors/{owner}/queries",
        store: OwnerStore::PerformanceMonitors,
        request: Request::StartPerformanceMonitor,
    },
    Row {
        name: "GetQueryStatusPerformanceMonitor",
        method: "GET",
        uri: "/performance-monitors/{owner}/queries/{queryId}/status",
        store: OwnerStore::PerformanceMonitors,
        request: Request::NoBody,
    },
    Row {
        name: "GetQueryResultsPerformanceMonitor",
        method: "GET",
        uri: "/performance-monitors/{owner}/queries/{queryId}/results",
        store: OwnerStore::PerformanceMonitors,
        request: Request::NoBody,
    },
    Row {
        name: "StopQueryPerformanceMonitor",
        method: "DELETE",
        uri: "/performance-monitors/{owner}/queries/{queryId}",
        store: OwnerStore::PerformanceMonitors,
        request: Request::NoBody,
    },
];

impl Row {
    /// The body this row's request carries, as its own input shape declares it. The
    /// window is relative to the call, so it is inside the query interface's look-back
    /// whenever the suite runs.
    fn body(self) -> Option<Value> {
        let (start, end) = recent_window();
        match self.request {
            Request::NoBody => None,
            Request::StartPerformanceMonitor => Some(json!({
                "startTime": start,
                "endTime": end,
                "queryType": PERFORMANCE_QUERY_TYPE,
            })),
            Request::StartMonitorTopContributors => Some(json!({
                "startTime": start,
                "endTime": end,
                "metricName": MONITOR_METRIC,
                "destinationCategory": DESTINATION_CATEGORY,
            })),
            Request::StartWorkloadInsights => Some(json!({
                "startTime": start,
                "endTime": end,
                "metricName": WORKLOAD_INSIGHTS_METRIC,
                "destinationCategory": DESTINATION_CATEGORY,
            })),
        }
    }

    /// Dispatch this operation for `owner`.
    async fn call(self, emulator: &Emulator, owner: &str) -> Answer {
        let uri = self
            .uri
            .replace("{owner}", owner)
            .replace("{queryId}", UNMINTED_QUERY_ID);
        emulator.call(self.method, &uri, self.body()).await
    }
}

/// The refusal side: the status, the class and the whole sentence the row's own store
/// words an owner it does not hold with.
fn assert_owner_refused(case: &str, row: Row, owner: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        row.store.status(),
        "case {case:?}: expected HTTP {}, got {} with body {}",
        row.store.status(),
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.class(),
        row.store.class(),
        "case {case:?}: expected {}, got {:?} with body {}",
        row.store.class(),
        answer.class(),
        answer.body
    );
    let expected = row.store.sentence(owner);
    assert_eq!(
        answer.sentence(),
        expected,
        "case {case:?}: expected the sentence {expected:?}, got {:?}",
        answer.sentence()
    );
}

/// The serving side: an owner the row's OWN store holds gets past the gate, so whatever
/// the operation answers next, it is not that store's missing-owner refusal.
fn assert_owner_resolved(case: &str, row: Row, owner: &str, answer: &Answer) {
    let refusal = row.store.sentence(owner);
    assert_ne!(
        answer.sentence(),
        refusal,
        "case {case:?}: an owner this store holds must resolve, got {} with body {}",
        answer.status,
        answer.body
    );
    // The only answers past the gate are this operation's own: the modelled success, or
    // the absence of the `queryId` the row carries, which no start here minted.
    let past_the_gate = answer.status == 200
        || answer.status == 201
        || answer.sentence() == no_such_query(UNMINTED_QUERY_ID);
    assert!(
        past_the_gate,
        "case {case:?}: expected this operation's own answer past the owner gate, got {} with \
         body {}",
        answer.status, answer.body
    );
}

/// One emulator holding a live owner in each of the three stores, every one of them
/// named by an identifier every family admits the form of.
struct Stores {
    emulator: Emulator,
    scope_id: String,
}

impl Stores {
    async fn new() -> Self {
        let emulator = Emulator::new();
        let scope = emulator
            .create_scope(json!({ "targets": targets(&[("123456789012", REGION)]) }))
            .await;
        assert_eq!(
            scope.status, 200,
            "the parent scope must be created, got {} with body {}",
            scope.status, scope.body
        );

        let monitor = emulator
            .create_monitor(json!({
                "monitorName": MONITOR_NAME,
                "scopeArn": scope.text("scopeArn"),
                "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-0123456789abcdef0" }],
            }))
            .await;
        assert_eq!(
            monitor.status, 200,
            "the live monitor must be created, got {} with body {}",
            monitor.status, monitor.body
        );

        let performance = emulator
            .create_performance_monitor(json!({
                "monitorName": PERFORMANCE_MONITOR_NAME,
                "targets": [{
                    "type": "AWS::EC2::VPC",
                    "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-00000000000000002"),
                }],
            }))
            .await;
        assert_eq!(
            performance.status, 201,
            "the live performance monitor must be created, got {} with body {}",
            performance.status, performance.body
        );

        Self {
            emulator,
            scope_id: scope.text("scopeId"),
        }
    }

    /// The identifiers a row is driven with: the live owner of each store, and one no
    /// store holds. Each is named by the store that holds it, which is what decides
    /// whether a row resolves it.
    fn owners(&self) -> Vec<(&'static str, String, Option<OwnerStore>)> {
        vec![
            (
                "the live monitor",
                MONITOR_NAME.to_string(),
                Some(OwnerStore::Monitors),
            ),
            (
                "the live scope",
                self.scope_id.clone(),
                Some(OwnerStore::Scopes),
            ),
            (
                "the live performance monitor",
                PERFORMANCE_MONITOR_NAME.to_string(),
                Some(OwnerStore::PerformanceMonitors),
            ),
            (
                "an identifier no store holds",
                ABSENT_OWNER.to_string(),
                None,
            ),
        ]
    }
}

/// THE RULE, over every operation that resolves an owner and every store an identifier
/// may be live in: a row resolves the identifier in its OWN family's store and refuses
/// it in that family's own wording whenever another store — or no store — holds it.
#[tokio::test]
async fn every_query_family_resolves_its_owner_in_its_own_store() {
    let stores = Stores::new().await;
    let owners = stores.owners();

    for row in ROWS.iter().copied() {
        for (what, owner, held_by) in &owners {
            let case = format!("{}: {what} ({owner:?})", row.name);
            let answer = row.call(&stores.emulator, owner).await;
            if *held_by == Some(row.store) {
                assert_owner_resolved(&case, row, owner, &answer);
            } else {
                assert_owner_refused(&case, row, owner, &answer);
            }
        }
    }

    // The rows span the whole resolving side of the interface: twelve operations over
    // the three stores a query's owner may live in.
    assert_eq!(
        ROWS.len(),
        12,
        "every operation of the query interface that resolves an owner must be a row, got {}",
        ROWS.len()
    );
}
