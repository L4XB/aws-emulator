// SPDX-License-Identifier: CC0-1.0

//! Every call that ACTS on a stored elastic cluster is held to the SAME status gate.
//!
//! The rule this suite asserts, one level above any single operation: **a call that acts on
//! a stored cluster and models `ConflictException` first completes the transition the clock
//! already owes that cluster, then acts only from its settled available status; from any
//! other status every one of those calls answers the identical access conflict — HTTP 409
//! `ConflictException`, the same fixed in-use sentence, the cluster in `resourceId` and its
//! class in `resourceType` — and writes nothing.** The operations the rule covers are the
//! three this service models `ConflictException` on that act on a cluster
//! (`smithy_query(query="operation", operation="UpdateCluster,CreateClusterSnapshot,\
//! ApplyPendingMaintenanceAction")`): a modification of the cluster, a snapshot taken of it,
//! and an opt-in recorded on one of its pending maintenance actions — that last one writes
//! `optInStatus` and `currentApplyDate` onto the addressed cluster's own record, so it acts
//! on the cluster exactly as its two siblings do.
//!
//! What the per-operation suites (`all/cluster_in_use_wording.rs`,
//! `all/snapshot_cluster_status_gate.rs`, `all/opt_in_cluster_status_gate.rs`) each pin for
//! one operation, this suite pins ACROSS them: the three answers are collected from one
//! cluster in one status and compared to each other, so a single operation drifting out of
//! the shared gate — being accepted where its siblings are refused, or refusing differently
//! — fails here even though each per-operation suite would still pass.
//!
//! The table differs along what the rule generalises over: the operation asked for (all
//! three, on the same cluster in the same status), the status the cluster is in when the
//! calls arrive (a stop still in flight, and a stop that has settled), the shape of the
//! cluster, which maintenance action is pending, which `optInType` is asked for, which
//! member the modification carries, and how many times each refused call is retried. The
//! two statuses are the ones that do not expire while a three-call sequence runs: a cluster
//! that is `STOPPING` is owed `STOPPED`, and both are refused, so the row's expectation
//! cannot turn into its opposite on a loaded host. Each row then ends with the gate OPEN
//! again — the same cluster restarted — where all three calls are accepted, which is what
//! shows the refusals were about the cluster's status and not about the requests.
//!
//! Nothing in this service SCHEDULES a maintenance action — the real service does that — so
//! each row writes the action it needs straight onto the cluster's own record through the
//! shared engine, exactly the store the handlers read, and then drives the operations over
//! HTTP.
//!
//! The URI encoder and the `__type` reader are the crate's shared test helpers
//! (`all/error_type_header_form.rs`), not a second copy; the request harness below is the
//! local one every suite in this crate carries (see `all/cluster_lifecycle.rs`), because it
//! signs for this suite's own region.

use crate::error_type_header_form::{error_code, label};
use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::ops::types::PendingMaintenanceActionDetails;
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

/// The region this suite signs with.
const REGION: &str = "ap-south-1";

/// The sentence this service answers when a cluster cannot take the operation asked of it
/// because it is not settled and available. Recorded behaviour: the whole message is fixed
/// text, with no part taken from the request or from the cluster's record.
const IN_USE_SENTENCE: &str = "Can't perform operation on cluster as it's in use";

/// The AWS resource type name the conflict body reports for a cluster.
///
/// Source: `smithy_query(query="shape", shape="ConflictException")` — `resourceType` is
/// "The type of the resource where there was an access conflict".
const CLUSTER_TYPE: &str = "Cluster";

/// The maintenance actions a caller may ask to have applied.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyAction` doc — "Valid actions are:
/// ENGINE_UPDATE ENGINE_UPGRADE SECURITY_UPDATE OS_UPDATE MASTER_USER_PASSWORD_UPDATE".
const MAINTENANCE_ACTIONS: &[&str] = &[
    "ENGINE_UPDATE",
    "ENGINE_UPGRADE",
    "SECURITY_UPDATE",
    "OS_UPDATE",
    "MASTER_USER_PASSWORD_UPDATE",
];

/// The opt-in the scheduled action already carries when a row's calls arrive, and the
/// effective date that opt-in fixed.
///
/// `APPLY_ON` on purpose: it is an opt-in the service can take back, so the opt-in each row
/// asks for would change something visible if it were accepted — which is what makes "the
/// refused call wrote nothing" an assertion with teeth.
const SCHEDULED_OPT_IN: &str = "APPLY_ON";
const SCHEDULED_APPLY_DATE: &str = "2027/05/03 01:00-2027/05/03 02:00";

/// How long a poll loop waits for a transition the clock owes before giving up. Generous on
/// purpose: the suite waits for the CONDITION, never for a fixed time, so a loaded host
/// cannot exhaust it.
const POLL_ATTEMPTS: usize = 1200;
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service. The engine is
/// handed back as well, because this suite writes the scheduled maintenance action onto the
/// cluster's record in that same store before driving the operations.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` when the body
/// is empty).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
        .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
        .header("authorization", authorization())
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{method} {path}: body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// A `CreateCluster` body with every required member, plus whatever `extra` carries.
fn create_body(name: &str, extra: &Value) -> Value {
    let mut body = json!({
        "clusterName": name,
        "authType": "PLAIN_TEXT",
        "adminUserName": "admin",
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 1,
    });
    for (member, value) in extra.as_object().cloned().unwrap_or_default() {
        body[member] = value;
    }
    body
}

/// `GET /cluster/{clusterArn}` — the stored cluster, asserted readable.
async fn get_cluster(router: &MultiServiceRouter, case: &str, cluster_arn: &str) -> Value {
    let path = format!("/cluster/{}", label(cluster_arn));
    let (status, response) = call(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCluster must answer 200, got {status} with {response}"
    );
    response["cluster"].clone()
}

/// Poll `GetCluster` until the cluster reports `wanted` — the status the clock owes it a
/// short span after the call that started its current transition — and return it.
async fn wait_for_status(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
    wanted: &str,
) -> Value {
    for _ in 0..POLL_ATTEMPTS {
        let cluster = get_cluster(router, case, cluster_arn).await;
        if cluster["status"].as_str() == Some(wanted) {
            return cluster;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the cluster never reported {wanted}");
}

/// Create one cluster of shape `extra` and return its `clusterArn` once it has settled to
/// the available status.
async fn create_active_cluster(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    extra: &Value,
) -> String {
    let (status, response) = call(router, "POST", "/cluster", Some(create_body(name, extra))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCluster must answer 200, got {status} with {response}"
    );
    let cluster_arn = response["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no clusterArn in {response}"))
        .to_string();
    wait_for_status(router, case, &cluster_arn, "ACTIVE").await;
    cluster_arn
}

/// The `cluster.status` an accepted call reported for the cluster it acted on.
fn reported_status(case: &str, response: &Value) -> String {
    response["cluster"]["status"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no cluster.status in {response}"))
        .to_string()
}

/// `POST /cluster/{clusterArn}/stop`, asserted accepted, and the status it reported.
async fn stop(router: &MultiServiceRouter, case: &str, cluster_arn: &str) -> String {
    let path = format!("/cluster/{}/stop", label(cluster_arn));
    let (status, response) = call(router, "POST", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StopCluster must answer 200, got {status} with {response}"
    );
    reported_status(case, &response)
}

/// `POST /cluster/{clusterArn}/start`, asserted accepted, and the status it reported.
async fn start(router: &MultiServiceRouter, case: &str, cluster_arn: &str) -> String {
    let path = format!("/cluster/{}/start", label(cluster_arn));
    let (status, response) = call(router, "POST", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartCluster must answer 200, got {status} with {response}"
    );
    reported_status(case, &response)
}

/// The action as the service published it: no date of its own, and an opt-in already
/// recorded that the service can take back.
fn scheduled(action: &str) -> PendingMaintenanceActionDetails {
    PendingMaintenanceActionDetails {
        action: action.to_string(),
        auto_applied_after_date: None,
        forced_apply_date: None,
        opt_in_status: Some(SCHEDULED_OPT_IN.to_string()),
        current_apply_date: Some(SCHEDULED_APPLY_DATE.to_string()),
        description: Some(format!("{action} is pending for this cluster")),
    }
}

/// Write the maintenance action a row needs onto the cluster's own record, replacing
/// whatever it held: the real service is what schedules one, so the store is where a pending
/// action comes from.
fn schedule(engine: &engine::InMemoryEngine, cluster_arn: &str, action: &str) {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(cluster_arn)
        .unwrap_or_else(|| panic!("the cluster {cluster_arn} must be in the store"));
    record.pending_maintenance_actions = vec![scheduled(action)];
}

/// `POST /pending-action` — one `ApplyPendingMaintenanceAction` call, whatever it answers.
async fn apply_action(
    router: &MultiServiceRouter,
    cluster_arn: &str,
    action: &str,
    opt_in_type: &str,
) -> (u16, Value) {
    let body = json!({
        "resourceArn": cluster_arn,
        "applyAction": action,
        "optInType": opt_in_type,
    });
    call(router, "POST", "/pending-action", Some(body)).await
}

/// `POST /cluster-snapshot` — one `CreateClusterSnapshot` call, whatever it answers.
async fn create_snapshot(
    router: &MultiServiceRouter,
    cluster_arn: &str,
    snapshot_name: &str,
) -> (u16, Value) {
    let body = json!({"clusterArn": cluster_arn, "snapshotName": snapshot_name});
    call(router, "POST", "/cluster-snapshot", Some(body)).await
}

/// `PUT /cluster/{clusterArn}` — one `UpdateCluster` call, whatever it answers.
async fn update_cluster(
    router: &MultiServiceRouter,
    cluster_arn: &str,
    patch: &Value,
) -> (u16, Value) {
    let path = format!("/cluster/{}", label(cluster_arn));
    call(router, "PUT", &path, Some(patch.clone())).await
}

/// The `snapshotName`s `ListClusterSnapshots` reports for one cluster.
async fn snapshot_names_of(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
) -> BTreeSet<String> {
    let path = format!("/cluster-snapshots?clusterArn={}", label(cluster_arn));
    let (status, response) = call(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListClusterSnapshots must answer 200, got {status} with {response}"
    );
    response["snapshots"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no `snapshots` in {response}"))
        .iter()
        .map(|item| item["snapshotName"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `pendingMaintenanceActionDetails` entry for `action` in one
/// `resourcePendingMaintenanceAction` view.
fn detail_of(case: &str, view: &Value, action: &str) -> Value {
    view["pendingMaintenanceActionDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the action list member must be present: {view}"))
        .iter()
        .find(|detail| detail["action"].as_str() == Some(action))
        .unwrap_or_else(|| panic!("case {case:?}: the view must carry the action {action}: {view}"))
        .clone()
}

/// `GET /pending-action/{resourceArn}` — the stored action, as the reader reports it.
async fn stored_detail(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
    action: &str,
) -> Value {
    let path = format!("/pending-action/{}", label(cluster_arn));
    let (status, response) = call(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPendingMaintenanceAction must answer 200, got {status} with {response}"
    );
    detail_of(case, &response["resourcePendingMaintenanceAction"], action)
}

/// The parts of a refusal the rule fixes, collected so two calls' answers can be compared to
/// each other rather than each to its own expectation.
#[derive(Debug, PartialEq, Eq)]
struct Refusal {
    status: u16,
    code: String,
    message: String,
    resource_id: Option<String>,
    resource_type: Option<String>,
}

/// Check one refused acting call against the rule and collect what it answered.
fn assert_in_use(case: &str, op: &str, status: u16, body: &Value, cluster_arn: &str) -> Refusal {
    assert_eq!(
        status, 409,
        "case {case:?} / {op}: a call on a cluster that is not available must answer HTTP 409, \
         got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ConflictException",
        "case {case:?} / {op}: expected a ConflictException, got {body}"
    );
    let message = body["message"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?} / {op}: the refusal must carry `message`, got {body}")
        })
        .to_string();
    assert_eq!(
        message, IN_USE_SENTENCE,
        "case {case:?} / {op}: the refusal must be the fixed sentence {IN_USE_SENTENCE:?}, got \
         {message:?}"
    );
    assert_eq!(
        body["resourceId"].as_str(),
        Some(cluster_arn),
        "case {case:?} / {op}: resourceId must name the cluster the conflict is about, got {body}"
    );
    assert_eq!(
        body["resourceType"].as_str(),
        Some(CLUSTER_TYPE),
        "case {case:?} / {op}: resourceType must be {CLUSTER_TYPE:?}, got {body}"
    );
    Refusal {
        status,
        code: error_code(body),
        message,
        resource_id: body["resourceId"].as_str().map(str::to_string),
        resource_type: body["resourceType"].as_str().map(str::to_string),
    }
}

/// Assert the pending action is reported exactly as the service scheduled it: a refused
/// opt-in records nothing at all.
fn assert_action_unchanged(case: &str, detail: &Value) {
    assert_eq!(
        detail["optInStatus"].as_str(),
        Some(SCHEDULED_OPT_IN),
        "case {case:?}: a refused opt-in must leave optInStatus as the action carried it, got \
         {detail}"
    );
    assert_eq!(
        detail["currentApplyDate"].as_str(),
        Some(SCHEDULED_APPLY_DATE),
        "case {case:?}: a refused opt-in must leave currentApplyDate as the action carried it, \
         got {detail}"
    );
}

/// How a row gets its cluster out of the settled available status.
///
/// Both leave the cluster in a status that stays refusing while the row's three calls run: a
/// stop in flight is owed the stopped status, and the stopped status is settled, so neither
/// row's expectation can expire into its opposite.
#[derive(Debug, Clone, Copy)]
enum Setup {
    /// A cluster whose stop is still in flight.
    WhileStopping,
    /// A cluster whose stop has settled: not transient, but not available either.
    WhenStopped,
}

/// One row: the cluster to build and its shape, the status it must report when the acting
/// calls arrive, and what each of the three calls asks for.
struct Row {
    case: &'static str,
    name: &'static str,
    extra: Value,
    setup: Setup,
    status: &'static str,
    action: &'static str,
    opt_in_type: &'static str,
    snapshot_name: &'static str,
    patch: Value,
}

/// The rows: the two cluster statuses that refuse for the whole of a three-call sequence,
/// each on a differently shaped cluster, with a different pending action, a different
/// `optInType`, a different snapshot name and a different modified member.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cluster whose stop is still in flight",
            name: "gateparityalpha",
            extra: json!({}),
            setup: Setup::WhileStopping,
            status: "STOPPING",
            action: MAINTENANCE_ACTIONS[0],
            opt_in_type: "IMMEDIATE",
            snapshot_name: "parity-of-stopping",
            patch: json!({"shardCapacity": 4}),
        },
        Row {
            case: "a cluster settled stopped",
            name: "gateparitybravo",
            extra: json!({"shardCount": 2, "shardInstanceCount": 2, "shardCapacity": 8}),
            setup: Setup::WhenStopped,
            status: "STOPPED",
            action: MAINTENANCE_ACTIONS[3],
            opt_in_type: "NEXT_MAINTENANCE",
            snapshot_name: "parity-of-stopped",
            patch: json!({"backupRetentionPeriod": 14}),
        },
    ]
}

/// Build the row's cluster, schedule its pending action, and leave it in the status the row
/// names — returning its ARN and the status the service last REPORTED for it.
///
/// A change to a cluster is in flight when the call that started it answers, so that answer
/// is where its transient status lives; the settled status it leads to is owed from the same
/// instant, so a call that only REPORTS the cluster afterwards is answered the settled one.
/// The row's status is therefore taken from the setup's own last answer rather than from a
/// `GetCluster` squeezed in before the acting calls.
async fn arrange(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    row: &Row,
) -> (String, String) {
    let case = row.case;
    let cluster_arn = create_active_cluster(router, case, row.name, &row.extra).await;
    schedule(engine, &cluster_arn, row.action);
    let reported = match row.setup {
        Setup::WhileStopping => stop(router, case, &cluster_arn).await,
        Setup::WhenStopped => {
            stop(router, case, &cluster_arn).await;
            let stopped = wait_for_status(router, case, &cluster_arn, "STOPPED").await;
            stopped["status"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no status in {stopped}"))
                .to_string()
        }
    };
    (cluster_arn, reported)
}

/// Drive all three acting calls once, in an order that would be observable if any of them
/// were accepted, and collect what each answered.
async fn acting_calls(
    router: &MultiServiceRouter,
    cluster_arn: &str,
    row: &Row,
) -> Vec<(&'static str, u16, Value)> {
    let (opt_in_status, opt_in_body) =
        apply_action(router, cluster_arn, row.action, row.opt_in_type).await;
    let (snapshot_status, snapshot_body) =
        create_snapshot(router, cluster_arn, row.snapshot_name).await;
    let (update_status, update_body) = update_cluster(router, cluster_arn, &row.patch).await;
    vec![
        ("ApplyPendingMaintenanceAction", opt_in_status, opt_in_body),
        ("CreateClusterSnapshot", snapshot_status, snapshot_body),
        ("UpdateCluster", update_status, update_body),
    ]
}

#[tokio::test]
async fn every_acting_call_on_an_unavailable_cluster_answers_the_same_conflict_and_writes_nothing()
{
    let (router, engine) = emulator();
    for row in rows() {
        let case = row.case;
        let (cluster_arn, reported) = arrange(&router, &engine, &row).await;
        assert_eq!(
            reported, row.status,
            "case {case:?}: the row's cluster must be reported {:?} when the acting calls \
             arrive, got {reported:?}",
            row.status
        );

        // Round one, immediately after the setup's own answer: every acting call is refused,
        // and the three refusals are compared to EACH OTHER — one gate, one answer.
        let first = acting_calls(&router, &cluster_arn, &row).await;
        let mut refusals = Vec::new();
        for (op, status, body) in &first {
            let refusal = assert_in_use(case, op, *status, body, &cluster_arn);
            refusals.push((*op, refusal));
        }
        let (first_op, reference) = &refusals[0];
        for (op, refusal) in &refusals[1..] {
            assert_eq!(
                refusal, reference,
                "case {case:?}: {op} must answer the same conflict as {first_op}, got {refusal:?} \
                 against {reference:?}"
            );
        }

        // Nothing any of them asked for was written: the action keeps the opt-in and the
        // effective date the service published on it, the cluster has no snapshot at all, and
        // the modification was not applied.
        let stored_action = stored_detail(&router, case, &cluster_arn, row.action).await;
        assert_action_unchanged(case, &stored_action);
        let names = snapshot_names_of(&router, case, &cluster_arn).await;
        assert!(
            names.is_empty(),
            "case {case:?}: a refused snapshot must persist nothing, but the cluster reports \
             {names:?}"
        );
        let stored_cluster = get_cluster(&router, case, &cluster_arn).await;
        for (member, value) in row.patch.as_object().expect("a patch object") {
            assert_ne!(
                stored_cluster.get(member),
                Some(value),
                "case {case:?}: a refused modification must not apply `{member}`, got \
                 {stored_cluster}"
            );
        }

        // Round two, with the cluster's stop now settled: the answers are a function of the
        // cluster's status and not of how many times the calls arrive, and the store is still
        // untouched.
        let second = acting_calls(&router, &cluster_arn, &row).await;
        for ((op, status, body), (_, reference)) in second.iter().zip(refusals.iter()) {
            let refusal = assert_in_use(case, op, *status, body, &cluster_arn);
            assert_eq!(
                &refusal, reference,
                "case {case:?} / {op}: a retried call must answer exactly what the first one \
                 did, got {refusal:?} against {reference:?}"
            );
        }
        let after_action = stored_detail(&router, case, &cluster_arn, row.action).await;
        assert_eq!(
            after_action, stored_action,
            "case {case:?}: the retried refusals must leave the stored action untouched, got \
             {after_action} where it was {stored_action}"
        );
        let after_cluster = get_cluster(&router, case, &cluster_arn).await;
        assert_eq!(
            after_cluster, stored_cluster,
            "case {case:?}: the retried refusals must leave the stored cluster untouched, got \
             {after_cluster} where it was {stored_cluster}"
        );
        assert!(
            snapshot_names_of(&router, case, &cluster_arn)
                .await
                .is_empty(),
            "case {case:?}: the retried snapshot must still persist nothing"
        );

        // The gate open again: restarting the very same cluster makes all three of the same
        // requests succeed, so the refusals above were about the cluster's status and not
        // about the requests. The name the refused snapshot asked for is still free, which is
        // what proves nothing was persisted under it.
        start(&router, case, &cluster_arn).await;
        wait_for_status(&router, case, &cluster_arn, "ACTIVE").await;
        let accepted = acting_calls(&router, &cluster_arn, &row).await;
        for (op, status, body) in &accepted {
            assert_eq!(
                *status, 200,
                "case {case:?} / {op}: an available cluster must take the call, got {status} \
                 with {body}"
            );
        }
        let opt_in_view = detail_of(
            case,
            &accepted[0].2["resourcePendingMaintenanceAction"],
            row.action,
        );
        assert_eq!(
            opt_in_view["optInStatus"].as_str(),
            Some(row.opt_in_type),
            "case {case:?}: the accepted opt-in must record {:?}, got {opt_in_view}",
            row.opt_in_type
        );
        assert_eq!(
            accepted[1].2["snapshot"]["snapshotName"].as_str(),
            Some(row.snapshot_name),
            "case {case:?}: the name the refused snapshot asked for must still be free, got {}",
            accepted[1].2
        );
        for (member, value) in row.patch.as_object().expect("a patch object") {
            assert_eq!(
                accepted[2].2["cluster"].get(member),
                Some(value),
                "case {case:?}: the accepted modification must apply `{member}`, got {}",
                accepted[2].2
            );
        }
    }
}
