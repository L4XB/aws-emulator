// SPDX-License-Identifier: CC0-1.0

//! The transition a call that MINTS a cluster snapshot starts, driven over the wire.
//!
//! The rule this suite asserts: **whichever call starts a snapshot's status transition,
//! the transient status that call reports and how long the change it starts stays in
//! flight are written together** — a minting call answers with the transient status
//! (`CREATING` for a snapshot taken of a cluster, `COPYING` for one copied from another
//! snapshot) and the clock owes the snapshot `ACTIVE` from the moment that call answers,
//! so the FIRST later read of it, however soon it looks, reports `ACTIVE` and keeps
//! reporting it; a delete reports `DELETING` and leaves no record behind, so nothing
//! settles it again.
//!
//! The rows span what the rule generalises over: which operation mints the snapshot
//! (`CreateClusterSnapshot`, `CopyClusterSnapshot`), what it mints the snapshot from (a
//! cluster, a snapshot of a cluster, a copy of such a snapshot), and which read observes
//! the settled status (`GetClusterSnapshot`, `ListClusterSnapshots`).
//!
//! Each suite in this crate carries its own request harness (see
//! `all/cluster_lifecycle.rs`): the helpers below are the local copy rather than a second
//! implementation of anything the service owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;
use std::time::Duration;

/// The region every suite here signs with.
const REGION: &str = "us-east-2";

/// The `Status` values a snapshot's lifecycle names.
///
/// Source: `smithy_query(query="shape", shape="Status")` lists `CREATING`, `COPYING`,
/// `ACTIVE` and `DELETING` among the modelled values.
const CREATING: &str = "CREATING";
const COPYING: &str = "COPYING";
const ACTIVE: &str = "ACTIVE";
const DELETING: &str = "DELETING";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Percent-encode one `@httpLabel` value, the way an AWS SDK does: a label is a single
/// path segment and an ARN carries both `:` and `/`, so neither may survive raw.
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

/// The string member `member` of `value`, or a panic naming the case.
fn member(case: &str, value: &Value, name: &str) -> String {
    value[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no string {name} in {value}"))
        .to_string()
}

/// `POST /cluster` — one cluster, returned once it reports the settled available status,
/// as its ARN.
async fn active_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let body = json!({
        "clusterName": name,
        "authType": "PLAIN_TEXT",
        "adminUserName": "admin",
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 1,
    });
    let (status, response) = call(router, "POST", "/cluster", Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCluster must answer 200, got {status} with {response}"
    );
    let cluster_arn = member(case, &response["cluster"], "clusterArn");
    // The wait is for the CONDITION, with a deliberately generous deadline (a minute of
    // 50 ms looks), so a loaded host cannot exhaust it.
    for _ in 0..1200 {
        let path = format!("/cluster/{}", label(&cluster_arn));
        let (status, response) = call(router, "GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCluster must answer 200, got {status} with {response}"
        );
        if response["cluster"]["status"].as_str() == Some(ACTIVE) {
            return cluster_arn;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("case {case:?}: the cluster never reported {ACTIVE}");
}

/// `GET /cluster-snapshot/{snapshotArn}` — the snapshot the read answered with.
async fn get_snapshot(router: &MultiServiceRouter, case: &str, snapshot_arn: &str) -> Value {
    let path = format!("/cluster-snapshot/{}", label(snapshot_arn));
    let (status, response) = call(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetClusterSnapshot must answer 200, got {status} with {response}"
    );
    response["snapshot"].clone()
}

/// The status `ListClusterSnapshots` reports for `snapshot_arn`.
async fn listed_status(router: &MultiServiceRouter, case: &str, snapshot_arn: &str) -> String {
    let (status, response) = call(router, "GET", "/cluster-snapshots", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListClusterSnapshots must answer 200, got {status} with {response}"
    );
    let listed = response["snapshots"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no snapshot list in {response}"))
        .iter()
        .find(|entry| entry["snapshotArn"].as_str() == Some(snapshot_arn))
        .unwrap_or_else(|| panic!("case {case:?}: {snapshot_arn} is not listed: {response}"))
        .clone();
    member(case, &listed, "status")
}

/// Which operation mints the snapshot under test, and from what.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mint {
    /// `CreateClusterSnapshot`, of a cluster.
    OfCluster,
    /// `CopyClusterSnapshot`, of a snapshot taken of a cluster.
    CopyOfSnapshot,
    /// `CopyClusterSnapshot`, of a copy — so the source itself was minted by a copy.
    CopyOfCopy,
}

/// Every way this service mints a snapshot. Source: the snapshot-minting writes this
/// service binds (`smithy_query(query="digest")` lists `CreateClusterSnapshot` and
/// `CopyClusterSnapshot`; no other operation produces a `ClusterSnapshot`).
const MINTS: &[Mint] = &[Mint::OfCluster, Mint::CopyOfSnapshot, Mint::CopyOfCopy];

impl Mint {
    /// The transient status the minting call reports.
    fn transient(self) -> &'static str {
        match self {
            Mint::OfCluster => CREATING,
            Mint::CopyOfSnapshot | Mint::CopyOfCopy => COPYING,
        }
    }
}

/// `POST /cluster-snapshot` — a snapshot of `cluster_arn`, as the create projected it.
async fn create_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
    name: &str,
) -> Value {
    let body = json!({"clusterArn": cluster_arn, "snapshotName": name});
    let (status, response) = call(router, "POST", "/cluster-snapshot", Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateClusterSnapshot must answer 200, got {status} with {response}"
    );
    response["snapshot"].clone()
}

/// `POST /cluster-snapshot/{snapshotArn}/copy` — the copy, as the copy projected it.
async fn copy_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    source_arn: &str,
    name: &str,
) -> Value {
    let path = format!("/cluster-snapshot/{}/copy", label(source_arn));
    let body = json!({"targetSnapshotName": name});
    let (status, response) = call(router, "POST", &path, Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CopyClusterSnapshot must answer 200, got {status} with {response}"
    );
    response["snapshot"].clone()
}

/// Mint one snapshot the way `mint` names, and answer the snapshot the minting call
/// projected.
async fn mint(router: &MultiServiceRouter, case: &str, mint: Mint, tag: &str) -> Value {
    let cluster_arn = active_cluster(router, case, &format!("mintcluster{tag}")).await;
    let first = create_snapshot(router, case, &cluster_arn, &format!("snap-{tag}")).await;
    match mint {
        Mint::OfCluster => first,
        Mint::CopyOfSnapshot => {
            let source_arn = member(case, &first, "snapshotArn");
            copy_snapshot(router, case, &source_arn, &format!("copy-{tag}")).await
        }
        Mint::CopyOfCopy => {
            let source_arn = member(case, &first, "snapshotArn");
            let copy = copy_snapshot(router, case, &source_arn, &format!("copy-{tag}")).await;
            let copy_arn = member(case, &copy, "snapshotArn");
            copy_snapshot(router, case, &copy_arn, &format!("recopy-{tag}")).await
        }
    }
}

#[tokio::test]
async fn a_minting_call_reports_the_transient_status_and_the_first_read_reports_the_settled_one() {
    // Both ends of the transition a mint starts, for every way a snapshot is minted: the
    // minting response carries the transient status, and the clock owes ACTIVE from the
    // moment it answers, so the first read of the snapshot — reading it one way or the
    // other — reports ACTIVE without being made to look again.
    let router = emulator();
    for (index, kind) in MINTS.iter().enumerate() {
        let case = format!("{kind:?} read back through GetClusterSnapshot");
        let minted = mint(&router, &case, *kind, &format!("get{index}")).await;
        assert_eq!(
            minted["status"].as_str(),
            Some(kind.transient()),
            "case {case:?}: expected the minting call to report {}, got {minted}",
            kind.transient()
        );
        let snapshot_arn = member(&case, &minted, "snapshotArn");
        let read = get_snapshot(&router, &case, &snapshot_arn).await;
        assert_eq!(
            read["status"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the first read to report {ACTIVE}, got {read}"
        );

        let case = format!("{kind:?} read back through ListClusterSnapshots");
        let minted = mint(&router, &case, *kind, &format!("list{index}")).await;
        assert_eq!(
            minted["status"].as_str(),
            Some(kind.transient()),
            "case {case:?}: expected the minting call to report {}, got {minted}",
            kind.transient()
        );
        let snapshot_arn = member(&case, &minted, "snapshotArn");
        let listed = listed_status(&router, &case, &snapshot_arn).await;
        assert_eq!(
            listed, ACTIVE,
            "case {case:?}: expected the first listing to report {ACTIVE}, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn the_settled_status_a_read_materialised_is_what_every_later_read_reports() {
    // Nothing moves a snapshot's status back: the status the first read materialised is
    // what repeated reads, of either kind, keep reporting.
    let router = emulator();
    for (index, kind) in MINTS.iter().enumerate() {
        let case = format!("{kind:?} read repeatedly");
        let minted = mint(&router, &case, *kind, &format!("stable{index}")).await;
        let snapshot_arn = member(&case, &minted, "snapshotArn");
        for look in 0..3 {
            let read = get_snapshot(&router, &case, &snapshot_arn).await;
            assert_eq!(
                read["status"].as_str(),
                Some(ACTIVE),
                "case {case:?}: expected look {look} to report {ACTIVE}, got {read}"
            );
            let listed = listed_status(&router, &case, &snapshot_arn).await;
            assert_eq!(
                listed, ACTIVE,
                "case {case:?}: expected listing {look} to report {ACTIVE}, got {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_delete_reports_the_going_away_status_and_leaves_no_snapshot_behind() {
    // The other transition a snapshot takes: the delete's own response is the last word
    // on the snapshot, whichever call minted it, and no read settles it to ACTIVE again
    // because the record is gone.
    let router = emulator();
    for (index, kind) in MINTS.iter().enumerate() {
        let case = format!("{kind:?} then deleted");
        let minted = mint(&router, &case, *kind, &format!("del{index}")).await;
        let snapshot_arn = member(&case, &minted, "snapshotArn");
        let path = format!("/cluster-snapshot/{}", label(&snapshot_arn));
        let (status, response) = call(&router, "DELETE", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteClusterSnapshot must answer 200, got {status} with {response}"
        );
        assert_eq!(
            response["snapshot"]["status"].as_str(),
            Some(DELETING),
            "case {case:?}: expected the delete to report {DELETING}, got {response}"
        );
        let (status, response) = call(&router, "GET", &path, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the deleted snapshot to be gone, got {status} with \
             {response}"
        );
    }
}
