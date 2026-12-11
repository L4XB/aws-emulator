// SPDX-License-Identifier: CC0-1.0

//! What a scope's delete is refused for, and what it takes with it when it succeeds.
//!
//! THE RULE, over both halves of this suite: a destructive call on a scope consults
//! EVERY stored reference to it — whichever record holds the `scopeArn`, a monitor
//! (`CreateMonitor.scopeArn`, `@required`) or a performance monitor
//! (`CreatePerformanceMonitor.scopeArn`, optional) — and is refused while any one of
//! them is live; once it succeeds it removes exactly what is reachable only through
//! the scope, which is its ARN, its idempotency record and the workload-insights
//! queries started under its `scopeId`, and nothing a different owner still holds.
//!
//! Both creates enforce that reference the same way (each refuses a `scopeArn` this
//! store cannot resolve), so both are references to the scope; a performance monitor
//! that named NO scope holds none, and is the rule's boundary rather than its
//! subject. The query half is the same rule the two sibling deletes follow for the
//! queries of the resource they remove, and it is observable through the one quota
//! every `StartQuery*` claims a slot against: a slot held by a query nobody can
//! reach any more is a slot the delete should have given back.
//!
//! The tables span what the rule generalizes over: which KIND of record holds the
//! reference, how MANY of them there are, which lifecycle phase the clock has them
//! in, whether the reference exists at all, and — on the query side — both
//! scope-owned query families, the metric and destination values their starts carry,
//! and the whole ceiling rather than one slot of it. The reported case (one
//! performance monitor over one scope; one workload-insights query of each family)
//! is one row of each.

use serde_json::{json, Value};
use service_com_amazonaws_networkflowmonitor_networkflowmonitor as nfm_service;

use crate::harness::{
    await_condition, client_token, extra_region, is_uuid_shaped, recent_window, targets, Answer,
    Emulator, ACCOUNT_ID, REGION, SIGNING_NAME,
};

/// The whole message a delete of a still-referenced scope is refused with: wholly
/// fixed, with no part of it taken from the request, whichever kind of record holds
/// the reference.
const SCOPE_IN_USE: &str = "Scope can't be deleted as there's monitors associated with it";

/// The sentence a query-interface call whose owning scope does not exist is refused
/// with.
const SCOPE_DOES_NOT_EXIST: &str = "Specified scope does not exist.";

/// The two workload-insights query collections a SCOPE owns, from the `@http` URIs
/// of their `StartQuery*` operations
/// (`smithy_query(query="operation",operation="StartQueryWorkloadInsightsTopContributors,StartQueryWorkloadInsightsTopContributorsData")`).
const SCOPE_QUERY_COLLECTIONS: [&str; 2] = ["topContributorsQueries", "topContributorsDataQueries"];

/// Every value `WorkloadInsightsMetric` declares
/// (`smithy_query(query="shape",shape="WorkloadInsightsMetric")`), so the starts a
/// table makes are not all one metric.
const WORKLOAD_INSIGHTS_METRICS: [&str; 3] = ["TIMEOUTS", "RETRANSMISSIONS", "DATA_TRANSFERRED"];

/// Values `DestinationCategory` declares
/// (`smithy_query(query="shape",shape="DestinationCategory")`), including ones no
/// other suite here uses.
const DESTINATION_CATEGORIES: [&str; 4] = ["UNCLASSIFIED", "INTRA_AZ", "INTER_VPC", "AMAZON_S3"];

/// The member both monitor readers of this service report a lifecycle status in,
/// and the terminal value the clock owes a freshly created one.
const MONITOR_STATUS: &str = "monitorStatus";
const TERMINAL_MONITOR_STATUS: &str = "ACTIVE";

/// The status each delete of this service answers a success with, from its own
/// `@http` trait.
const MONITOR_DELETED: u16 = 200;
const PERFORMANCE_MONITOR_DELETED: u16 = 204;

/// A record that holds a scope's ARN, as this suite reads it back and deletes it.
#[derive(Clone, Debug)]
enum Dependent {
    /// A monitor, whose `scopeArn` is `@required`.
    Monitor(String),
    /// A performance monitor, whose `scopeArn` the create named.
    Performance(String),
}

impl Dependent {
    /// How this record reads back, for the assertion that a refused delete cascaded
    /// to nothing.
    async fn read(&self, emulator: &Emulator) -> Answer {
        match self {
            Dependent::Monitor(name) => emulator.get_monitor(name).await,
            Dependent::Performance(name) => emulator.get_performance_monitor(name).await,
        }
    }

    /// The ARN the record carries, which names its own resource type.
    fn arn(&self) -> String {
        let (resource_type, name) = match self {
            Dependent::Monitor(name) => ("monitor", name),
            Dependent::Performance(name) => ("performance-monitor", name),
        };
        format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:{resource_type}/{name}")
    }

    /// Remove it, so the delete of the scope loses one reference.
    async fn delete(&self, emulator: &Emulator) -> Answer {
        match self {
            Dependent::Monitor(name) => emulator.delete_monitor(name).await,
            Dependent::Performance(name) => emulator.delete_performance_monitor(name).await,
        }
    }

    /// The status its own delete answers a success with, from that operation's
    /// `@http` trait: the two deletes do not share one.
    fn delete_status(&self) -> u16 {
        match self {
            Dependent::Monitor(_) => MONITOR_DELETED,
            Dependent::Performance(_) => PERFORMANCE_MONITOR_DELETED,
        }
    }

    /// The name, for a case label.
    fn name(&self) -> &str {
        match self {
            Dependent::Monitor(name) | Dependent::Performance(name) => name,
        }
    }
}

/// One row of the reference table.
struct Row {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// `CreatePerformanceMonitor` bodies (without `scopeArn`) created UNDER the
    /// row's scope, so each is a reference to it.
    performance: Vec<Value>,
    /// `CreateMonitor` bodies (without `scopeArn`) created under it too, so a row
    /// can mix both kinds of reference.
    monitors: Vec<Value>,
    /// `CreatePerformanceMonitor` bodies created with NO `scopeArn`: they hold no
    /// reference, so they neither block the delete nor are cascaded by it.
    unscoped: Vec<Value>,
    /// Whether the row waits for the terminal status the clock owes its records
    /// before the delete, so they are `ACTIVE` rather than still `PENDING`.
    settled: bool,
}

/// `count` VPC targets of a performance monitor, each a distinct identifier.
/// `identifier` is an ARN of 20..128 characters and `type` the one target type the
/// model declares (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
fn vpc_targets(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "type": "AWS::EC2::VPC",
                    "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
                })
            })
            .collect(),
    )
}

/// A `CreatePerformanceMonitor` body (without `scopeArn`) for `name`, over `targets`
/// VPC targets.
fn performance(name: &str, targets: usize) -> Value {
    json!({ "monitorName": name, "targets": vpc_targets(targets) })
}

/// A `CreateMonitor` body (without `scopeArn`) for `name`, over one local resource.
fn monitor(name: &str, local_type: &str, local_identifier: &str) -> Value {
    json!({
        "monitorName": name,
        "localResources": [{ "type": local_type, "identifier": local_identifier }]
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one performance monitor, still PENDING",
            performance: vec![performance("perf-pending", 1)],
            monitors: Vec::new(),
            unscoped: Vec::new(),
            settled: false,
        },
        Row {
            // The reported shape: one ACTIVE performance monitor over a SUCCEEDED
            // scope.
            case: "one ACTIVE performance monitor",
            performance: vec![performance("perf-ref", 1)],
            monitors: Vec::new(),
            unscoped: Vec::new(),
            settled: true,
        },
        Row {
            case: "three performance monitors, differing in target count, tags and clientToken",
            performance: vec![
                performance("perf-many-1", 1),
                json!({
                    "monitorName": "perf_many.2-dotted",
                    "targets": vpc_targets(7),
                    "tags": { "team": "net" }
                }),
                json!({
                    "monitorName": "perf-many-3",
                    "targets": vpc_targets(2),
                    "clientToken": client_token(71)
                }),
            ],
            monitors: Vec::new(),
            unscoped: Vec::new(),
            settled: true,
        },
        Row {
            case: "both kinds of reference under one scope",
            performance: vec![performance("perf-mixed", 3)],
            monitors: vec![monitor("mon-mixed", "AWS::EC2::VPC", "vpc-0a1b2c3d")],
            unscoped: Vec::new(),
            settled: false,
        },
        Row {
            case: "a reference beside performance monitors that named no scope",
            performance: vec![performance("perf-with-scope", 1)],
            monitors: Vec::new(),
            unscoped: vec![
                performance("perf-no-scope-1", 1),
                performance("perf-no-scope-2", 4),
            ],
            settled: true,
        },
        Row {
            // The rule's boundary: a performance monitor that named no scope is no
            // reference at all, so the very first delete succeeds.
            case: "only performance monitors that named no scope",
            performance: Vec::new(),
            monitors: Vec::new(),
            unscoped: vec![performance("perf-unreferencing", 2)],
            settled: true,
        },
    ]
}

/// Assert `answer` is the modelled in-use refusal, whole: status, class and message.
fn assert_in_use(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 for a scope still referenced, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?} / body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        SCOPE_IN_USE,
        "case {case:?}: expected the fixed in-use wording, got {:?}",
        answer.sentence()
    );
}

/// The reference half of the rule, end to end: while any record holds the scope's
/// ARN every `DeleteScope` is refused and changes nothing, and the delete succeeds
/// exactly once the last such record is gone — while a performance monitor that
/// named no scope neither blocks it nor goes with it.
#[tokio::test]
async fn delete_scope_is_refused_while_any_record_holds_the_scopes_arn() {
    for row in rows() {
        // A store per row: the account holds one scope per Region, and each row is
        // about one scope's references.
        let emulator = Emulator::new();
        let created = emulator
            .create_scope(json!({ "targets": targets(&[("123456789012", "us-east-1")]) }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the scope must be created, got {} with body {}",
            row.case, created.status, created.body
        );
        let scope_id = created.text("scopeId");
        let scope_arn = created.text("scopeArn");

        // The records that hold no reference first, so every later assertion about
        // the scope's own references is made with them in the store.
        let mut unscoped: Vec<String> = Vec::new();
        for body in &row.unscoped {
            let answer = emulator.create_performance_monitor(body.clone()).await;
            assert_eq!(
                answer.status, 201,
                "case {:?}: the unscoped performance monitor {} must be created, got {} with \
                 body {}",
                row.case, body["monitorName"], answer.status, answer.body
            );
            assert!(
                answer.member("scopeArn").is_null(),
                "case {:?}: a create that named no scope must report none, got {:?}",
                row.case,
                answer.member("scopeArn")
            );
            unscoped.push(answer.text("monitorName"));
        }

        let mut dependents: Vec<Dependent> = Vec::new();
        for body in &row.performance {
            let mut body = body.clone();
            body["scopeArn"] = Value::String(scope_arn.clone());
            let answer = emulator.create_performance_monitor(body.clone()).await;
            assert_eq!(
                answer.status, 201,
                "case {:?}: the performance monitor {} must be created, got {} with body {}",
                row.case, body["monitorName"], answer.status, answer.body
            );
            dependents.push(Dependent::Performance(answer.text("monitorName")));
        }
        for body in &row.monitors {
            let mut body = body.clone();
            body["scopeArn"] = Value::String(scope_arn.clone());
            let answer = emulator.create_monitor(body.clone()).await;
            assert_eq!(
                answer.status, 200,
                "case {:?}: the monitor {} must be created, got {} with body {}",
                row.case, body["monitorName"], answer.status, answer.body
            );
            dependents.push(Dependent::Monitor(answer.text("monitorName")));
        }

        // The scope reads back in the terminal status its create instant owes it; a
        // settled row also waits for the terminal status its records are owed, while
        // an unsettled row deletes while they are still PENDING, so the table covers
        // both lifecycle phases.
        await_condition(
            || emulator.get_scope(&scope_id),
            |read| read.text("status") == "SUCCEEDED",
            row.case,
        )
        .await;
        if row.settled {
            for dependent in &dependents {
                await_condition(
                    || dependent.read(&emulator),
                    |read| read.text(MONITOR_STATUS) == TERMINAL_MONITOR_STATUS,
                    row.case,
                )
                .await;
            }
        }

        // The refusal, once per still-live reference: each round removes one
        // referencing record, and while any is left the delete is refused and
        // nothing is written.
        while !dependents.is_empty() {
            let case = format!("{} ({} reference(s) left)", row.case, dependents.len());
            assert_in_use(&case, &emulator.delete_scope(&scope_id).await);

            // Nothing was written: the scope is still there, in the status the clock
            // has it in, and still carries the ARN it was minted with.
            let read = emulator.get_scope(&scope_id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the refused delete must leave the scope readable, got {} with \
                 body {}",
                read.status, read.body
            );
            assert_eq!(
                read.text("status"),
                "SUCCEEDED",
                "case {case:?}: the refused delete must leave the scope's own status, got {:?}",
                read.text("status")
            );
            assert_eq!(
                read.text("scopeArn"),
                scope_arn,
                "case {case:?}: the scope must still carry its minted ARN, got {:?}",
                read.text("scopeArn")
            );

            // That ARN still resolves, so a fresh create naming it is accepted.
            let probe = format!("probe-{}", dependents.len());
            let mut body = performance(&probe, 1);
            body["scopeArn"] = Value::String(scope_arn.clone());
            let accepted = emulator.create_performance_monitor(body).await;
            assert_eq!(
                accepted.status, 201,
                "case {case:?}: the refused delete must leave the scope ARN resolvable, got {} \
                 with body {}",
                accepted.status, accepted.body
            );
            assert_eq!(
                emulator.delete_performance_monitor(&probe).await.status,
                PERFORMANCE_MONITOR_DELETED,
                "case {case:?}: the probe {probe:?} must delete"
            );

            // And every referencing record is still there, so none was cascaded.
            for dependent in &dependents {
                let read = dependent.read(&emulator).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: {dependent:?} must survive the refused delete, got {} with \
                     body {}",
                    read.status, read.body
                );
                assert_eq!(
                    read.text("monitorArn"),
                    dependent.arn(),
                    "case {case:?}: {dependent:?} must read back as itself, got {:?}",
                    read.text("monitorArn")
                );
            }

            let gone = dependents.remove(0);
            assert_eq!(
                gone.delete(&emulator).await.status,
                gone.delete_status(),
                "case {case:?}: {:?} must delete",
                gone.name()
            );
        }

        // The last reference is gone, so the same delete succeeds and removes the
        // scope: the next reader is answered the modelled 404.
        let deleted = emulator.delete_scope(&scope_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {:?}: with no reference left the delete must succeed, got {} with body {}",
            row.case, deleted.status, deleted.body
        );
        let read = emulator.get_scope(&scope_id).await;
        assert_eq!(
            read.status, 404,
            "case {:?}: the deleted scope must be gone, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            read.class(),
            "ResourceNotFoundException",
            "case {:?}: expected ResourceNotFoundException, got {:?} / body {}",
            row.case,
            read.class(),
            read.body
        );

        // The scope cascades to nothing: a performance monitor that named no scope
        // is untouched by the delete.
        for name in &unscoped {
            let read = emulator.get_performance_monitor(name).await;
            assert_eq!(
                read.status, 200,
                "case {:?}: the unscoped performance monitor {name:?} must survive the delete, \
                 got {} with body {}",
                row.case, read.status, read.body
            );
        }
    }
}

/// The reference is to ONE scope: a performance monitor created under one scope is
/// no reference to another, so the scope nothing names deletes while the other one's
/// references stay live.
#[tokio::test]
async fn only_the_addressed_scopes_own_references_block_its_delete() {
    let emulator = Emulator::new();

    // Two scopes in one store, each in its own Region (the account's scope quota is
    // per Region).
    let watched = emulator
        .create_scope(json!({ "targets": targets(&[("123456789012", "us-east-1")]) }))
        .await;
    let free = emulator
        .create_scope_in(
            extra_region(0),
            json!({ "targets": targets(&[("210987654321", "eu-west-1")]) }),
        )
        .await;
    for (case, answer) in [("the watched scope", &watched), ("the free scope", &free)] {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the scope must be created, got {} with body {}",
            answer.status, answer.body
        );
    }

    let watched_arn = watched.text("scopeArn");
    let mut body = performance("cross-scope-perf", 2);
    body["scopeArn"] = Value::String(watched_arn.clone());
    let created = emulator.create_performance_monitor(body).await;
    assert_eq!(
        created.status, 201,
        "the performance monitor under the watched scope must be created, got {} with body {}",
        created.status, created.body
    );

    // The scope nothing references deletes, even though the store holds a
    // performance monitor.
    let deleted = emulator.delete_scope(&free.text("scopeId")).await;
    assert_eq!(
        deleted.status, 200,
        "a scope nothing references must delete, got {} with body {}",
        deleted.status, deleted.body
    );

    // The referenced one does not, and survives the refusal.
    let watched_id = watched.text("scopeId");
    assert_in_use(
        "the scope the performance monitor references",
        &emulator.delete_scope(&watched_id).await,
    );
    let read = emulator.get_scope(&watched_id).await;
    assert_eq!(
        read.status, 200,
        "the referenced scope must survive, got {} with body {}",
        read.status, read.body
    );

    // Once the reference is gone the same delete succeeds.
    assert_eq!(
        emulator
            .delete_performance_monitor("cross-scope-perf")
            .await
            .status,
        PERFORMANCE_MONITOR_DELETED,
        "the performance monitor must delete"
    );
    let deleted = emulator.delete_scope(&watched_id).await;
    assert_eq!(
        deleted.status, 200,
        "with the reference gone the delete must succeed, got {} with body {}",
        deleted.status, deleted.body
    );
}

/// Start the `index`-th workload-insights query under `scope_id`, alternating the two
/// collections a scope owns and varying the metric and destination each start
/// carries. Answers the dispatched answer and the collection it was started in.
async fn start_scope_query(
    emulator: &Emulator,
    scope_id: &str,
    index: usize,
) -> (Answer, &'static str) {
    let collection = SCOPE_QUERY_COLLECTIONS[index % SCOPE_QUERY_COLLECTIONS.len()];
    let (start, end) = recent_window();
    let mut body = json!({
        "startTime": start,
        "endTime": end,
        "metricName": WORKLOAD_INSIGHTS_METRICS[index % WORKLOAD_INSIGHTS_METRICS.len()],
        "destinationCategory": DESTINATION_CATEGORIES[index % DESTINATION_CATEGORIES.len()],
    });
    // `limit` is a member of the topContributors family only, and the model bounds
    // it to 1..500.
    if collection == SCOPE_QUERY_COLLECTIONS[0] {
        body["limit"] = json!(index % 500 + 1);
    }
    let answer = emulator
        .call(
            "POST",
            &format!("/workloadInsights/{scope_id}/{collection}"),
            Some(body),
        )
        .await;
    (answer, collection)
}

/// Fill every query slot this store has under `scope_id`, asserting each start is
/// served, and answer the `(collection, queryId)` of each.
async fn fill_query_slots(
    emulator: &Emulator,
    scope_id: &str,
    case: &str,
) -> Vec<(&'static str, String)> {
    let mut started = Vec::new();
    for index in 0..nfm_service::state::MAX_QUERIES {
        let (answer, collection) = start_scope_query(emulator, scope_id, index).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: start {index} of {collection} must be served, got {} with body {}",
            answer.status, answer.body
        );
        let query_id = answer.text("queryId");
        assert!(
            is_uuid_shaped(&query_id),
            "case {case:?}: start {index} must answer a minted queryId, got {query_id:?}"
        );
        started.push((collection, query_id));
    }
    started
}

/// Assert `answer` is the modelled query-quota refusal, whole.
fn assert_query_quota_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 402,
        "case {case:?}: expected HTTP 402 once every query slot is held, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ServiceQuotaExceededException",
        "case {case:?}: expected ServiceQuotaExceededException, got {:?} / body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        format!(
            "Maximum limit of [{}] for resource [query] exceeded for account [{ACCOUNT_ID}].",
            nfm_service::state::MAX_QUERIES
        ),
        "case {case:?}: expected the quota wording naming the limit and the account, got {:?}",
        answer.sentence()
    );
}

/// The cleanup half of the rule: the workload-insights queries of a deleted scope go
/// with it, so every slot they held is given back — while the quota is still enforced
/// at the same ceiling for the queries that ARE live.
#[tokio::test]
async fn deleting_a_scope_gives_back_the_query_slots_its_queries_held() {
    let emulator = Emulator::new();

    let first = emulator
        .create_scope(json!({ "targets": targets(&[("123456789012", "us-east-1")]) }))
        .await;
    assert_eq!(
        first.status, 200,
        "the first scope must be created, got {} with body {}",
        first.status, first.body
    );
    let first_id = first.text("scopeId");

    // Every slot held by a query of the first scope: the starts are served up to the
    // ceiling and refused past it, so the rule below is about slots being GIVEN BACK
    // rather than about a quota nothing enforces.
    let started = fill_query_slots(&emulator, &first_id, "the first scope").await;
    let (refused, _) = start_scope_query(&emulator, &first_id, started.len()).await;
    assert_query_quota_refused("the first scope with every slot held", &refused);

    // The delete takes those queries with it.
    let deleted = emulator.delete_scope(&first_id).await;
    assert_eq!(
        deleted.status, 200,
        "a scope nothing references must delete, got {} with body {}",
        deleted.status, deleted.body
    );

    // So a fresh scope fills the whole ceiling again: every slot the deleted scope's
    // unreachable queries were holding is back.
    let second = emulator
        .create_scope(json!({ "targets": targets(&[("123456789012", "us-east-1")]) }))
        .await;
    assert_eq!(
        second.status, 200,
        "the second scope must be created, got {} with body {}",
        second.status, second.body
    );
    let second_id = second.text("scopeId");
    let again = fill_query_slots(&emulator, &second_id, "the second scope").await;
    assert_eq!(
        again.len(),
        started.len(),
        "the second scope must reach the same ceiling, got {} of {}",
        again.len(),
        started.len()
    );

    // And the ceiling is the same one: the next start is refused exactly as before.
    let (refused, _) = start_scope_query(&emulator, &second_id, again.len()).await;
    assert_query_quota_refused("the second scope with every slot held", &refused);
}

/// The cleanup is of the DELETED scope's own queries: a query of another scope, and a
/// query of a monitor, are reachable by their own owners afterwards.
#[tokio::test]
async fn a_scope_delete_leaves_every_other_owners_queries_reachable() {
    let emulator = Emulator::new();

    let kept = emulator
        .create_scope(json!({ "targets": targets(&[("123456789012", "us-east-1")]) }))
        .await;
    let doomed = emulator
        .create_scope_in(
            extra_region(0),
            json!({ "targets": targets(&[("210987654321", "eu-west-1")]) }),
        )
        .await;
    for (case, answer) in [("the kept scope", &kept), ("the doomed scope", &doomed)] {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the scope must be created, got {} with body {}",
            answer.status, answer.body
        );
    }
    let kept_id = kept.text("scopeId");
    let doomed_id = doomed.text("scopeId");

    // A monitor under the kept scope, with a query of its own family: its queries
    // hang off the monitor name, so a scope delete is no business of theirs.
    let mut body = monitor("query-owner", "AWS::EC2::VPC", "vpc-0a1b2c3d");
    body["scopeArn"] = Value::String(kept.text("scopeArn"));
    let created = emulator.create_monitor(body).await;
    assert_eq!(
        created.status, 200,
        "the monitor must be created, got {} with body {}",
        created.status, created.body
    );
    let (start, end) = recent_window();
    let monitor_query = emulator
        .call(
            "POST",
            "/monitors/query-owner/topContributorsQueries",
            Some(json!({
                "startTime": start,
                "endTime": end,
                "metricName": "ROUND_TRIP_TIME",
                "destinationCategory": "UNCLASSIFIED",
            })),
        )
        .await;
    assert_eq!(
        monitor_query.status, 200,
        "the monitor's query must start, got {} with body {}",
        monitor_query.status, monitor_query.body
    );
    let monitor_query_id = monitor_query.text("queryId");

    // One query of each scope-owned family under each scope.
    let mut kept_queries = Vec::new();
    let mut doomed_queries = Vec::new();
    for index in 0..SCOPE_QUERY_COLLECTIONS.len() {
        let (answer, collection) = start_scope_query(&emulator, &kept_id, index).await;
        assert_eq!(
            answer.status, 200,
            "the kept scope's {collection} query must start, got {} with body {}",
            answer.status, answer.body
        );
        kept_queries.push((collection, answer.text("queryId")));

        let (answer, collection) = start_scope_query(&emulator, &doomed_id, index).await;
        assert_eq!(
            answer.status, 200,
            "the doomed scope's {collection} query must start, got {} with body {}",
            answer.status, answer.body
        );
        doomed_queries.push((collection, answer.text("queryId")));
    }

    let deleted = emulator.delete_scope(&doomed_id).await;
    assert_eq!(
        deleted.status, 200,
        "the doomed scope must delete, got {} with body {}",
        deleted.status, deleted.body
    );

    // The kept scope's queries are still records of this store: each one's results
    // read resolves it and reports its page once the clock owes the query its
    // terminal status (a query the delete had dropped would be the modelled 404
    // instead, whenever it was read).
    for (collection, query_id) in &kept_queries {
        let case = format!("the kept scope's {collection} query");
        let uri = format!("/workloadInsights/{kept_id}/{collection}/{query_id}/results");
        let read = await_condition(
            || emulator.call("GET", &uri, None),
            |read| read.status != 400,
            &case,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the query must still be reachable under its own scope, got {} with \
             body {}",
            read.status, read.body
        );
    }

    // So is the monitor's query, under the monitor it was started for.
    let case = "the monitor's query";
    let uri =
        format!("/monitors/query-owner/topContributorsQueries/{monitor_query_id}/results");
    let read = await_condition(
        || emulator.call("GET", &uri, None),
        |read| read.status != 400,
        case,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the monitor's query must still be reachable, got {} with body {}",
        read.status, read.body
    );

    // The deleted scope's queries are reachable by nobody: every read of them is
    // refused at the owner the URI names, before any queryId is looked at.
    for (collection, query_id) in &doomed_queries {
        let case = format!("the deleted scope's {collection} query");
        let read = emulator
            .call(
                "GET",
                &format!("/workloadInsights/{doomed_id}/{collection}/{query_id}/results"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 400,
            "case {case:?}: a read under a scope that is gone must be refused, got {} with body {}",
            read.status, read.body
        );
        assert_eq!(
            read.sentence(),
            SCOPE_DOES_NOT_EXIST,
            "case {case:?}: expected the missing-owner sentence, got {:?}",
            read.sentence()
        );
    }
}
