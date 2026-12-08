// SPDX-License-Identifier: CC0-1.0

//! A PAGED reporting read settles every record its walk looks at — the record the
//! cursor is minted from included.
//!
//! The rule these suites assert: **an operation that only REPORTS resources completes,
//! on every record its walk LOOKS AT, the transition that record has been owed since
//! the call that started it answered — before it decides whether that record
//! contributes an entry and before it decides the page is full** — so which reporting
//! call, with which page size and which filter, a client happens to make never decides
//! what its next call meets.
//!
//! A listing looks at one record past the entries it returns: that record's key is what
//! the cursor names, so it is read and reported back to the client just as the entries
//! are, and a record a filter skips is read in full as well. The sibling suite
//! `reporting_reads_settle_the_cluster.rs` asserts the rule for a walk that never
//! crosses a page boundary; these rows are the boundary and the skipped record.
//!
//! The rows span what the rule generalises over: which listing walks
//! (`ListClusters`, `ListClusterSnapshots`), the page size — each listing's own
//! modelled `maxResults` bounds included, plus a page that exactly exhausts the store
//! and one larger than it — which transition the records are carrying, and whether a
//! record the walk looks at contributes an entry at all.
//!
//! Each suite in this crate carries its own request harness (see
//! `all/cluster_lifecycle.rs`): the helpers below are the local copy rather than a
//! second implementation of anything the service owns.

use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::Duration;

/// The region every suite here signs with.
const REGION: &str = "us-west-2";

/// The inclusive bounds `ListClusters$maxResults` is modelled with.
///
/// Source: `smithy_query(query="operation", operation="ListClusters")` — `maxResults`
/// carries `range(min: 1, max: 100)`.
const CLUSTER_MAX_RESULTS_RANGE: (i32, i32) = (1, 100);

/// The inclusive bounds `ListClusterSnapshots$maxResults` is modelled with.
///
/// Source: `smithy_query(query="operation", operation="ListClusterSnapshots")` —
/// `maxResults` carries `range(min: 20, max: 100)`.
const SNAPSHOT_MAX_RESULTS_RANGE: (i32, i32) = (20, 100);

/// The settled status a snapshot of this service reports once the transition its mint
/// started is materialised.
const SETTLED_SNAPSHOT_STATUS: &str = "ACTIVE";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service. The engine
/// is handed back too, because the suites read the stored records the handlers write.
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

/// Percent-encode one `@httpLabel` or query value, the way an AWS SDK does: a label is a
/// single path segment and an ARN carries both `:` and `/`, so neither may survive raw.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Send one request and return its status and parsed JSON body (`Value::Null` when the
/// body is empty).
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

/// How long [`wait_for_status`] polls, and how long it waits between looks.
///
/// The wait is for the CONDITION — the emulator never sleeps for a transition, it
/// materialises it on the next read — and the budget is a generous multiple of the span
/// the crate keeps private, so a loaded host cannot exhaust it.
const STATUS_POLL_BUDGET: Duration = Duration::from_secs(60);
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Poll `GetCluster` until the cluster reports `wanted`.
async fn wait_for_status(router: &MultiServiceRouter, case: &str, cluster_arn: &str, wanted: &str) {
    let deadline = std::time::Instant::now() + STATUS_POLL_BUDGET;
    loop {
        let cluster = get_cluster(router, case, cluster_arn).await;
        if cluster["status"].as_str() == Some(wanted) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the cluster {cluster_arn} never reported {wanted}, last read \
             {cluster}"
        );
        tokio::time::sleep(STATUS_POLL_INTERVAL).await;
    }
}

/// Create one cluster and return its ARN once it has settled to the available status.
async fn create_active_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let body = json!({
        "clusterName": name,
        "authType": "PLAIN_TEXT",
        "adminUserName": "admin",
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 2,
    });
    let (status, response) = call(router, "POST", "/cluster", Some(body)).await;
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

/// Snapshot `cluster_arn` under `name` and return the new snapshot's ARN, WITHOUT
/// looking at it again: a later read is what would settle it.
async fn create_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
    name: &str,
) -> String {
    let (status, response) = call(
        router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": cluster_arn, "snapshotName": name})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateClusterSnapshot must answer 200, got {status} with {response}"
    );
    response["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no snapshotArn in {response}"))
        .to_string()
}

/// The status, and whether a change is still in flight, of one cluster AS STORED — the
/// record every handler reads, rather than the projection one of them answered with.
fn stored_cluster(engine: &engine::InMemoryEngine, case: &str, cluster_arn: &str) -> (String, bool) {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let guard = store.lock();
    let record = guard
        .clusters
        .get(cluster_arn)
        .unwrap_or_else(|| panic!("case {case:?}: the cluster {cluster_arn} must be in the store"));
    (
        record.status.clone(),
        record.change_in_flight_until.is_some(),
    )
}

/// The same, for one snapshot.
fn stored_snapshot(
    engine: &engine::InMemoryEngine,
    case: &str,
    snapshot_arn: &str,
) -> (String, bool) {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let guard = store.lock();
    let record = guard.snapshots.get(snapshot_arn).unwrap_or_else(|| {
        panic!("case {case:?}: the snapshot {snapshot_arn} must be in the store")
    });
    (
        record.status.clone(),
        record.change_in_flight_until.is_some(),
    )
}

/// One transition a cluster can be carrying when a listing looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transition {
    /// `StopCluster`: `STOPPING`, owed `STOPPED`.
    Stop,
    /// `UpdateCluster`: `UPDATING`, owed `ACTIVE`.
    Update,
}

impl Transition {
    /// The transient status the call that starts this transition reports.
    fn transient(self) -> &'static str {
        match self {
            Transition::Stop => "STOPPING",
            Transition::Update => "UPDATING",
        }
    }

    /// The settled status the clock owes a cluster carrying this transition.
    fn settled(self) -> &'static str {
        match self {
            Transition::Stop => "STOPPED",
            Transition::Update => "ACTIVE",
        }
    }
}

/// Start `transition` on an available cluster, asserting the call reported the transient
/// status: from here on the cluster carries a change that only a report settles.
async fn begin(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
    transition: Transition,
) {
    let (method, path, body) = match transition {
        Transition::Stop => ("POST", format!("/cluster/{}/stop", label(cluster_arn)), None),
        Transition::Update => (
            "PUT",
            format!("/cluster/{}", label(cluster_arn)),
            Some(json!({"shardCount": 3})),
        ),
    };
    let (status, response) = call(router, method, &path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the {transition:?} of {cluster_arn} must answer 200, got {status} with \
         {response}"
    );
    assert_eq!(
        response["cluster"]["status"].as_str(),
        Some(transition.transient()),
        "case {case:?}: the acting call reports the transition in flight, got {response}"
    );
}

/// The lifecycle call that only the SETTLED status admits after `transition`, and the
/// transient status its own acceptance reports: a stopped cluster is started again, and
/// one back in its available status is stopped.
fn follow_up(transition: Transition, cluster_arn: &str) -> (&'static str, String, &'static str) {
    match transition {
        Transition::Stop => (
            "POST",
            format!("/cluster/{}/start", label(cluster_arn)),
            "STARTING",
        ),
        Transition::Update => (
            "POST",
            format!("/cluster/{}/stop", label(cluster_arn)),
            "STOPPING",
        ),
    }
}

#[tokio::test]
async fn list_clusters_settles_every_cluster_its_walk_looks_at() {
    // How many clusters each row's store holds. Four is enough for a page size below,
    // at and above the store's size.
    const CLUSTERS: usize = 4;
    // Rows: the page size the request asks for, and the transition every cluster is
    // carrying when the listing runs. The page sizes span the modelled minimum, a size
    // inside the range, a page that exactly exhausts the store (so nothing is looked at
    // past it) and the modelled maximum.
    let rows: [(i32, Transition); 5] = [
        (CLUSTER_MAX_RESULTS_RANGE.0, Transition::Stop),
        (CLUSTER_MAX_RESULTS_RANGE.0, Transition::Update),
        (2, Transition::Update),
        (CLUSTERS as i32, Transition::Stop),
        (CLUSTER_MAX_RESULTS_RANGE.1, Transition::Stop),
    ];

    for (page_size, transition) in rows {
        let case = format!("maxResults={page_size} over {CLUSTERS} clusters in a {transition:?}");
        // A fresh store per row, so the boundary record of this row is decided by this
        // row's page size alone.
        let (router, engine) = emulator();
        let mut arns = Vec::new();
        for index in 0..CLUSTERS {
            arns.push(create_active_cluster(&router, &case, &format!("paged{index}")).await);
        }
        // The listing walks the store in `clusterArn` order, which is what decides which
        // record the cursor names.
        arns.sort();
        for cluster_arn in &arns {
            begin(&router, &case, cluster_arn, transition).await;
        }

        let page_size_usize = page_size as usize;
        let path = format!("/clusters?maxResults={page_size}");
        let (status, listed) = call(&router, "GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListClusters must answer 200, got {status} with {listed}"
        );
        let reported: Vec<&str> = listed["clusters"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the response must carry `clusters`: {listed}"))
            .iter()
            .filter_map(|view| view["clusterArn"].as_str())
            .collect();
        let expected: Vec<&str> = arns
            .iter()
            .take(page_size_usize.min(CLUSTERS))
            .map(String::as_str)
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the page {expected:?}, got {reported:?}"
        );
        let crosses_boundary = page_size_usize < CLUSTERS;
        let has_cursor = listed
            .get("nextToken")
            .and_then(Value::as_str)
            .is_some_and(|token| !token.is_empty());
        assert_eq!(
            has_cursor, crosses_boundary,
            "case {case:?}: expected a nextToken present={crosses_boundary}, got {listed}"
        );

        // Every record the walk looked at: the entries it returned, plus — when the page
        // is full — the one record past them whose key the cursor is minted from. All of
        // them must be left in the status the clock owed them.
        let visited = if crosses_boundary {
            page_size_usize + 1
        } else {
            CLUSTERS
        };
        for cluster_arn in arns.iter().take(visited) {
            let (stored_status, in_flight) = stored_cluster(&engine, &case, cluster_arn);
            assert_eq!(
                stored_status,
                transition.settled(),
                "case {case:?}: expected the listing to leave {cluster_arn} stored in {}, got \
                 {stored_status:?}",
                transition.settled()
            );
            assert!(
                !in_flight,
                "case {case:?}: expected the listing to leave no change in flight on \
                 {cluster_arn}, but it still carries one in {stored_status:?}"
            );
        }

        // The same difference over the wire, on the record the cursor named: the
        // lifecycle call that follows is one only the settled status admits.
        if crosses_boundary {
            let boundary = &arns[page_size_usize];
            let (method, path, expected_status) = follow_up(transition, boundary);
            let (status, response) = call(&router, method, &path, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the call after the listing must be accepted on the cluster the \
                 cursor named, got {status} with {response}"
            );
            assert_eq!(
                response["cluster"]["status"].as_str(),
                Some(expected_status),
                "case {case:?}: the accepted call reports its own transition in flight, got \
                 {response}"
            );
        }
    }
}

#[tokio::test]
async fn list_cluster_snapshots_settles_every_snapshot_its_walk_looks_at() {
    // One more snapshot than the smallest page the model allows, so a walk really
    // crosses a page boundary.
    let total = SNAPSHOT_MAX_RESULTS_RANGE.0 as usize + 1;
    // Rows: the query the listing runs under, and how many entries its page reports.
    // They differ along whether the records the walk looks at contribute entries at all:
    // a full page leaves one record past it for the cursor, a page larger than the store
    // reports every record, and a type filter matching nothing reports none of them —
    // every record is looked at in all three.
    //
    // Source for the filter value: `smithy_query(query="shape", shape="SnapshotType")` —
    // `AUTOMATED` and `MANUAL`; every snapshot `CreateClusterSnapshot` mints is MANUAL,
    // so `AUTOMATED` selects nothing here.
    let rows: [(&str, String, usize); 3] = [
        (
            "the smallest page the model allows",
            format!("maxResults={}", SNAPSHOT_MAX_RESULTS_RANGE.0),
            SNAPSHOT_MAX_RESULTS_RANGE.0 as usize,
        ),
        (
            "the largest page the model allows",
            format!("maxResults={}", SNAPSHOT_MAX_RESULTS_RANGE.1),
            total,
        ),
        (
            "a type filter that selects nothing",
            format!(
                "maxResults={}&snapshotType=AUTOMATED",
                SNAPSHOT_MAX_RESULTS_RANGE.0
            ),
            0,
        ),
    ];

    for (case, query, expected_entries) in rows {
        // A fresh store per row, so this row's listing is the first call to look at any
        // of its snapshots.
        let (router, engine) = emulator();
        let cluster_arn = create_active_cluster(&router, case, "snappaged").await;
        let mut arns = Vec::new();
        for index in 0..total {
            arns.push(create_snapshot(&router, case, &cluster_arn, &format!("snap-{index}")).await);
        }
        // The listing walks the store in `snapshotArn` order.
        arns.sort();

        let (status, listed) = call(
            &router,
            "GET",
            &format!("/cluster-snapshots?{query}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListClusterSnapshots must answer 200, got {status} with {listed}"
        );
        let reported: Vec<&str> = listed["snapshots"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the response must carry `snapshots`: {listed}")
            })
            .iter()
            .filter_map(|view| view["snapshotArn"].as_str())
            .collect();
        let expected: Vec<&str> = arns
            .iter()
            .take(expected_entries)
            .map(String::as_str)
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the page {expected:?}, got {reported:?}"
        );

        // Whatever the page reported, every snapshot the walk looked at is left in the
        // status the clock owed it: the entries, the one the cursor was minted from, and
        // the ones the filter skipped.
        for snapshot_arn in &arns {
            let (stored_status, in_flight) = stored_snapshot(&engine, case, snapshot_arn);
            assert_eq!(
                stored_status, SETTLED_SNAPSHOT_STATUS,
                "case {case:?}: expected the listing to leave {snapshot_arn} stored in \
                 {SETTLED_SNAPSHOT_STATUS}, got {stored_status:?}"
            );
            assert!(
                !in_flight,
                "case {case:?}: expected the listing to leave no change in flight on \
                 {snapshot_arn}, but it still carries one in {stored_status:?}"
            );
        }
    }
}
