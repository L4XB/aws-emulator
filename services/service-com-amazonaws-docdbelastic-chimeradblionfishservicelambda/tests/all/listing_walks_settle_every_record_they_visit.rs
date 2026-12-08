// SPDX-License-Identifier: CC0-1.0

//! A listing settles every record its walk looks at, not only the ones it reports.
//!
//! The rule these suites assert: **a reporting walk over this store completes, on every
//! record the walk visits, the status transition that record has been owed since the call
//! that started it answered — before it decides whether that record contributes an entry
//! to the page** — so neither which filter a caller happens to send nor where its page
//! happens to end decides what status its next call meets. The records the walk never
//! reaches (those past the end of the page) are untouched, so the work stays bounded by
//! the page size.
//!
//! The rows span what the rule generalises over: which listing walks
//! (`ListClusterSnapshots`, `ListClusters`), which reason a visited record contributes no
//! entry (each filter the snapshot listing takes, alone and combined, including one that
//! selects nothing at all, and the page ending), and which transient status the excluded
//! record carries when the walk looks at it (`CREATING` for a snapshot taken of a
//! cluster, `COPYING` for one copied from another snapshot).
//!
//! Each suite in this crate carries its own request harness (see
//! `all/cluster_lifecycle.rs`): the helpers below are the local copy rather than a second
//! implementation of anything the service owns.

use serde_json::{json, Value};
use service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every suite here signs with.
const REGION: &str = "us-east-2";

/// The terminal status a settled cluster or snapshot of this service reports.
///
/// Source: `smithy_query(query="shape", shape="Status")` — `ACTIVE` is the value both
/// kinds settle on once the clock-owed creation transition is due.
const SETTLED_STATUS: &str = "ACTIVE";

/// The transient status the call that TAKES a snapshot of a cluster reports.
///
/// Source: `smithy_query(query="shape", shape="Status")` lists `CREATING` among the
/// statuses, and `CreateClusterSnapshot` is the call that mints a snapshot in it.
const CREATING: &str = "CREATING";

/// The transient status the call that COPIES a snapshot reports.
///
/// Source: `smithy_query(query="shape", shape="Status")` lists `COPYING`, the status a
/// snapshot minted by `CopyClusterSnapshot` carries.
const COPYING: &str = "COPYING";

/// The inclusive bounds `ListClusterSnapshots$maxResults` is modelled with.
///
/// Source: `smithy_query(query="operation", operation="ListClusterSnapshots")` —
/// `maxResults` carries `range(min: 20, max: 100)`.
const SNAPSHOT_MAX_RESULTS_RANGE: (i32, i32) = (20, 100);

/// The smallest page `ListClusters$maxResults` can ask for.
///
/// Source: `smithy_query(query="operation", operation="ListClusters")` — `maxResults`
/// carries `range(min: 1, max: 100)`.
const CLUSTER_MIN_MAX_RESULTS: i32 = 1;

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

/// Percent-encode one `@httpLabel` or query value, the way an AWS SDK does: an ARN
/// carries both `:` and `/`, so neither may survive raw.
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

/// Create one cluster, which must succeed, and return its `clusterArn`.
async fn create_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call(
        router,
        "POST",
        "/cluster",
        Some(json!({
            "clusterName": name,
            "authType": "PLAIN_TEXT",
            "adminUserName": "admin",
            "adminUserPassword": "Secret123!",
            "shardCapacity": 2,
            "shardCount": 1,
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture cluster must be created, got {status} with {response}"
    );
    response["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no clusterArn in {response}"))
        .to_string()
}

/// Take a snapshot of `cluster_arn` under `name`, which must succeed, and return the new
/// snapshot's ARN. The response must report the transient status, so the record the
/// suites then look at really carries a transition.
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
        "case {case:?}: the fixture snapshot {name:?} must be created, got {status} with \
         {response}"
    );
    assert_eq!(
        response["snapshot"]["status"].as_str(),
        Some(CREATING),
        "case {case:?}: the minting call reports the transition in flight, got {response}"
    );
    response["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no snapshotArn in {response}"))
        .to_string()
}

/// Copy `snapshot_arn` under `name`, which must succeed, and return the copy's ARN. The
/// copy is minted in the copying status, the other transient status a snapshot can carry.
async fn copy_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    snapshot_arn: &str,
    name: &str,
) -> String {
    let path = format!("/cluster-snapshot/{}/copy", label(snapshot_arn));
    let (status, response) = call(
        router,
        "POST",
        &path,
        Some(json!({"targetSnapshotName": name})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture copy {name:?} must be created, got {status} with {response}"
    );
    assert_eq!(
        response["snapshot"]["status"].as_str(),
        Some(COPYING),
        "case {case:?}: the copying call reports the transition in flight, got {response}"
    );
    response["snapshot"]["snapshotArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no snapshotArn in {response}"))
        .to_string()
}

/// `GET /cluster-snapshots?<query>`, which must answer 200, returning the ARNs it
/// reported in the order the page carries them.
async fn list_snapshots(router: &MultiServiceRouter, case: &str, query: &str) -> Vec<String> {
    let path = if query.is_empty() {
        "/cluster-snapshots".to_string()
    } else {
        format!("/cluster-snapshots?{query}")
    };
    let (status, response) = call(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a listing answers 200, got {status} with {response}"
    );
    response["snapshots"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the response must carry `snapshots`, got {response}"))
        .iter()
        .map(|item| {
            item["snapshotArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a page entry must carry its ARN: {item}"))
                .to_string()
        })
        .collect()
}

/// The status, and whether a change is still in flight, of one stored SNAPSHOT — the
/// record every handler reads, rather than the projection one of them answered with.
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

/// The same, for one stored CLUSTER.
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

/// Every snapshot ARN the store holds, in the order the listing walks them (the key
/// order of the store's map).
fn stored_snapshot_arns(engine: &engine::InMemoryEngine) -> Vec<String> {
    let store = state::service_state(engine).expect("this service's store in the shared engine");
    let guard = store.lock();
    guard.snapshots.keys().cloned().collect()
}

/// Assert that the record `arn` names is left in the settled status with nothing in
/// flight.
fn assert_settled(engine: &engine::InMemoryEngine, case: &str, arn: &str) {
    let (status, in_flight) = stored_snapshot(engine, case, arn);
    assert_eq!(
        status, SETTLED_STATUS,
        "case {case:?}: expected the walk to leave {arn} in {SETTLED_STATUS}, got {status:?}"
    );
    assert!(
        !in_flight,
        "case {case:?}: expected the walk to leave no change in flight on {arn}, but it still \
         carries one in {status:?}"
    );
}

/// Four snapshots across two clusters, three of them still carrying the transition the
/// clock owes them when the listing under test looks: two taken of a cluster (`CREATING`)
/// and one copied from another snapshot (`COPYING`). The fourth is the copy's source,
/// which copying settled.
///
/// A copy records the cluster the SOURCE snapshot was taken from, so three of the four
/// belong to the first cluster and one to the second.
struct Fixture {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    first_cluster: String,
    second_cluster: String,
    /// Each stored snapshot, with the cluster it belongs to and whether it is still
    /// carrying a transition when the listing under test runs.
    snapshots: Vec<Snapshot>,
}

/// One snapshot the fixture minted.
struct Snapshot {
    arn: String,
    cluster_arn: String,
    /// `Some(status)` when the record still carries the transition its minting call
    /// started, `None` once another call has settled it.
    transient_status: Option<&'static str>,
}

impl Fixture {
    /// Every stored snapshot, in the order the walk visits them (`snapshotArn` order).
    fn all(&self) -> Vec<String> {
        self.selected(|_| true)
    }

    /// The stored snapshots of `cluster_arn`, in walk order.
    fn of_cluster(&self, cluster_arn: &str) -> Vec<String> {
        self.selected(|snapshot| snapshot.cluster_arn == cluster_arn)
    }

    fn selected(&self, keep: impl Fn(&Snapshot) -> bool) -> Vec<String> {
        let mut selected: Vec<String> = self
            .snapshots
            .iter()
            .filter(|snapshot| keep(snapshot))
            .map(|snapshot| snapshot.arn.clone())
            .collect();
        selected.sort();
        selected
    }

    /// The snapshots still carrying a transition, with the status each carries.
    fn transient(&self) -> Vec<(&str, &'static str)> {
        self.snapshots
            .iter()
            .filter_map(|snapshot| {
                snapshot
                    .transient_status
                    .map(|status| (snapshot.arn.as_str(), status))
            })
            .collect()
    }
}

async fn fixture(case: &str) -> Fixture {
    let (router, engine) = emulator();
    let first_cluster = create_cluster(&router, case, "settlealpha").await;
    let second_cluster = create_cluster(&router, case, "settlebravo").await;
    // The copy is made FIRST, from a snapshot of its own: copying READS the source, which
    // settles it, so a source minted for this purpose leaves the other three snapshots in
    // the transient status the suite needs them in.
    let source = create_snapshot(&router, case, &first_cluster, "settle-copy-source").await;
    let copied = copy_snapshot(&router, case, &source, "settle-copy").await;
    let taken_of_first = create_snapshot(&router, case, &first_cluster, "settle-alpha-one").await;
    let taken_of_second = create_snapshot(&router, case, &second_cluster, "settle-bravo-one").await;
    let snapshots = vec![
        Snapshot {
            arn: source,
            cluster_arn: first_cluster.clone(),
            transient_status: None,
        },
        Snapshot {
            arn: copied,
            cluster_arn: first_cluster.clone(),
            transient_status: Some(COPYING),
        },
        Snapshot {
            arn: taken_of_first,
            cluster_arn: first_cluster.clone(),
            transient_status: Some(CREATING),
        },
        Snapshot {
            arn: taken_of_second,
            cluster_arn: second_cluster.clone(),
            transient_status: Some(CREATING),
        },
    ];
    Fixture {
        router,
        engine,
        first_cluster,
        second_cluster,
        snapshots,
    }
}

/// One row of the filter table: the query the listing is asked with, and the snapshots
/// of the fixture it must report, computed from the fixture because every ARN is minted
/// per row.
type FilterRow = fn(&Fixture, &str) -> (String, Vec<String>);

#[tokio::test]
async fn the_snapshot_listing_settles_every_record_its_filters_exclude() {
    // One row per filter shape the listing takes, each paired with the snapshots it
    // selects: whichever records the filter leaves out of the page, every record the walk
    // visited is left settled, so the filter a caller sent never decides what status its
    // next call meets.
    let absent_cluster = format!(
        "arn:aws:docdb-elastic:{REGION}:000000000000:cluster/\
         00000000-0000-0000-0000-000000000000"
    );
    // `snapshotType` spellings come from `ListClusterSnapshotsInput$snapshotType`'s doc —
    // "automated" and "manual" — and every snapshot a request mints is a manual one.
    let rows: Vec<(&str, FilterRow)> = vec![
        ("no filter", |fixture, _| (String::new(), fixture.all())),
        ("clusterArn of the first cluster", |fixture, _| {
            (
                format!("clusterArn={}", label(&fixture.first_cluster)),
                fixture.of_cluster(&fixture.first_cluster),
            )
        }),
        ("clusterArn of the second cluster", |fixture, _| {
            (
                format!("clusterArn={}", label(&fixture.second_cluster)),
                fixture.of_cluster(&fixture.second_cluster),
            )
        }),
        (
            "clusterArn of a cluster this store does not hold",
            |_, absent| (format!("clusterArn={}", label(absent)), Vec::new()),
        ),
        ("snapshotType=manual", |fixture, _| {
            ("snapshotType=manual".to_string(), fixture.all())
        }),
        ("snapshotType=automated", |_, _| {
            ("snapshotType=automated".to_string(), Vec::new())
        }),
        ("both filters at once", |fixture, _| {
            (
                format!(
                    "clusterArn={}&snapshotType=MANUAL",
                    label(&fixture.second_cluster)
                ),
                fixture.of_cluster(&fixture.second_cluster),
            )
        }),
        (
            "a filter and the largest page size together",
            |fixture, _| {
                (
                    format!(
                        "clusterArn={}&maxResults={}",
                        label(&fixture.first_cluster),
                        SNAPSHOT_MAX_RESULTS_RANGE.1
                    ),
                    fixture.of_cluster(&fixture.first_cluster),
                )
            },
        ),
    ];

    for (case, row) in rows {
        // A fresh store per row: the listing under test is the FIRST call to look at
        // these records, so what it leaves behind is its own doing.
        let fixture = fixture(case).await;
        let (query, expected) = row(&fixture, &absent_cluster);
        // The records really are mid transition before the listing looks, so the settle
        // asserted afterwards is a change this one call made.
        for (arn, transient) in fixture.transient() {
            let (status, in_flight) = stored_snapshot(&fixture.engine, case, arn);
            assert_eq!(
                status, transient,
                "case {case:?}: the fixture must leave {arn} in {transient}, got {status:?}"
            );
            assert!(
                in_flight,
                "case {case:?}: the fixture must leave a transition in flight on {arn}, but it \
                 carries none in {status:?}"
            );
        }

        let reported = list_snapshots(&fixture.router, case, &query).await;
        // The filter still selects exactly what it should: the rows span an empty page,
        // one cluster's snapshots and the whole store, so the settle asserted below
        // cannot pass on a listing that quietly stopped filtering.
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the page to report {expected:?}, got {reported:?}"
        );

        for (arn, _) in fixture.transient() {
            assert_settled(&fixture.engine, case, arn);
        }
    }
}

#[tokio::test]
async fn the_snapshot_listing_settles_the_record_its_page_ends_at() {
    // The walk stops at the first record the page has no room for — the one its cursor
    // names — and that record is looked at just the same, so it is settled too. The
    // records past it were never visited, so they keep the transition their minting call
    // left on them: the work a listing does stays bounded by the page it answers.
    let case = "a page that ends before the store does";
    let (router, engine) = emulator();
    let cluster = create_cluster(&router, case, "settlepaging").await;
    let page_size = SNAPSHOT_MAX_RESULTS_RANGE.0 as usize;
    // Two snapshots more than the smallest page the model allows: one for the record the
    // page ends at, and one the walk never reaches.
    for index in 0..page_size + 2 {
        create_snapshot(&router, case, &cluster, &format!("settle-page-{index}")).await;
    }
    let walked = stored_snapshot_arns(&engine);
    assert_eq!(
        walked.len(),
        page_size + 2,
        "case {case:?}: the fixture must hold {} snapshots, got {}",
        page_size + 2,
        walked.len()
    );

    let reported = list_snapshots(
        &router,
        case,
        &format!("maxResults={}", SNAPSHOT_MAX_RESULTS_RANGE.0),
    )
    .await;
    assert_eq!(
        reported,
        walked[..page_size].to_vec(),
        "case {case:?}: the page must report the first {page_size} snapshots in ARN order, got \
         {reported:?}"
    );

    // Every record the walk visited — the page, plus the one it stopped at.
    for arn in &walked[..=page_size] {
        assert_settled(&engine, case, arn);
    }
    let beyond = &walked[page_size + 1];
    let (status, in_flight) = stored_snapshot(&engine, case, beyond);
    assert_eq!(
        status, CREATING,
        "case {case:?}: a record past the end of the page is not visited, so it must still be \
         in {CREATING}, got {status:?}"
    );
    assert!(
        in_flight,
        "case {case:?}: a record past the end of the page must keep the transition its minting \
         call left on it, but {beyond} carries none in {status:?}"
    );
}

#[tokio::test]
async fn the_cluster_listing_settles_the_record_its_page_ends_at() {
    // The same rule in the sibling walk: the cluster the page ends at is visited, so one
    // listing leaves both fixture clusters settled even though only one is reported.
    let case = "the cluster listing stopping at a full page";
    let (router, engine) = emulator();
    let mut arns = vec![
        create_cluster(&router, case, "settlepageone").await,
        create_cluster(&router, case, "settlepagetwo").await,
    ];
    arns.sort();

    let (status, response) = call(
        &router,
        "GET",
        &format!("/clusters?maxResults={CLUSTER_MIN_MAX_RESULTS}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListClusters must answer 200, got {status} with {response}"
    );
    let reported: Vec<String> = response["clusters"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the response must carry `clusters`, got {response}"))
        .iter()
        .map(|item| {
            item["clusterArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        reported,
        vec![arns[0].clone()],
        "case {case:?}: a one-record page reports the first cluster in ARN order, got \
         {reported:?}"
    );
    assert!(
        response
            .get("nextToken")
            .and_then(Value::as_str)
            .is_some(),
        "case {case:?}: a store holding more clusters than the page size issues a cursor, got \
         {response}"
    );

    for arn in &arns {
        let (status, in_flight) = stored_cluster(&engine, case, arn);
        assert_eq!(
            status, SETTLED_STATUS,
            "case {case:?}: expected the listing to leave {arn} in {SETTLED_STATUS}, got \
             {status:?}"
        );
        assert!(
            !in_flight,
            "case {case:?}: expected the listing to leave no change in flight on {arn}, but it \
             still carries one in {status:?}"
        );
    }
}
