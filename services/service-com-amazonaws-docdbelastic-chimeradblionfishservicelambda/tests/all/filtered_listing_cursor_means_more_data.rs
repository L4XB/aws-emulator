// SPDX-License-Identifier: CC0-1.0

//! A cursor a FILTERED listing hands back means there is more data the SAME request
//! would be answered with.
//!
//! The rule these suites assert: **a paginated listing decides whether a record belongs
//! to the answer before it decides the page is full**, so a `nextToken` is minted only
//! from a record the request's own filters select — a response carries no cursor once
//! nothing further qualifies, and the page a cursor fetches is never empty.
//!
//! Source for the rule: `smithy_query(query="doc", shape="ListClusterSnapshotsOutput",
//! member="nextToken")` — "If there is no more data in the responce, the `nextToken`
//! will not be returned."; the same sentence is on `ListClusterSnapshotsInput$nextToken`
//! and on `ListPendingMaintenanceActionsOutput$nextToken`.
//!
//! The rows span what the rule generalises over: which filtered listing walks
//! (`ListClusterSnapshots`, `ListPendingMaintenanceActions`), which filters a request
//! combines, the page size (both modelled bounds of the snapshot listing), and how the
//! selection's size sits against the page boundary — longer than a page, exactly one
//! page, shorter than a page, and nothing at all. Every row is arranged so records the
//! filter EXCLUDES trail the selection in walk order, which is the only arrangement in
//! which the order of the two decisions is observable.
//!
//! Each suite in this crate carries its own request harness (see
//! `all/cluster_lifecycle.rs`): the helpers below are the local copy rather than a
//! second implementation of anything the service owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every suite here signs with.
const REGION: &str = "eu-central-1";

/// The inclusive bounds `ListClusterSnapshots$maxResults` is modelled with.
///
/// Source: `smithy_query(query="operation", operation="ListClusterSnapshots")` —
/// `maxResults` carries `range(min: 20, max: 100)`.
const SNAPSHOT_MAX_RESULTS_RANGE: (i32, i32) = (20, 100);

/// The smallest page `ListPendingMaintenanceActions$maxResults` can ask for.
///
/// Source: `smithy_query(query="operation", operation="ListPendingMaintenanceActions")` —
/// `maxResults` carries `range(min: 1, max: 100)`.
const PENDING_MIN_MAX_RESULTS: i32 = 1;

/// The values `snapshotType` names, as the enum spells them on the wire.
///
/// Source: `smithy_query(query="shape", shape="SnapshotType")` — `MANUAL` /
/// `AUTOMATED`; every snapshot a request mints is a MANUAL one, so `AUTOMATED` selects
/// nothing in these stores.
const SNAPSHOT_TYPE_MINTED: &str = "MANUAL";
const SNAPSHOT_TYPE_RESERVED: &str = "AUTOMATED";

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

/// Percent-encode one `@httpLabel` or query value, the way an AWS SDK does.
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

/// Create one cluster, which must succeed, and return its ARN.
async fn create_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> String {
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
        "case {case:?}: the fixture cluster {name:?} must be created, got {status} with {response}"
    );
    response["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no clusterArn in {response}"))
        .to_string()
}

/// Snapshot `cluster_arn` under `name`, which must succeed.
async fn create_snapshot(router: &MultiServiceRouter, case: &str, cluster_arn: &str, name: &str) {
    let (status, response) = call(
        router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": cluster_arn, "snapshotName": name})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture snapshot {name:?} must be created, got {status} with {response}"
    );
}

/// Delete one snapshot, which must succeed.
async fn delete_snapshot(router: &MultiServiceRouter, case: &str, snapshot_arn: &str) {
    let (status, response) = call(
        router,
        "DELETE",
        &format!("/cluster-snapshot/{}", label(snapshot_arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture snapshot {snapshot_arn} must be deleted, got {status} with \
         {response}"
    );
}

/// One page of a listing: its items' identifiers and the cursor it carried.
struct Page {
    items: Vec<String>,
    cursor: Option<String>,
}

/// `GET <path>`, which must answer 200, read as a page of `items_member` whose entries
/// are identified by `id_member`.
async fn page(
    router: &MultiServiceRouter,
    case: &str,
    path: &str,
    items_member: &str,
    id_member: &str,
) -> Page {
    let (status, response) = call(router, "GET", path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a listing answers 200, got {status} with {response}"
    );
    let items = response[items_member]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the response must carry `{items_member}`, got {response}")
        })
        .iter()
        .map(|item| {
            item[id_member]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an entry must carry `{id_member}`, got {item}")
                })
                .to_string()
        })
        .collect();
    let cursor = response
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    Page { items, cursor }
}

/// Follow every cursor of one listing and return the pages, in order.
///
/// The walk is bounded by a page count, never by the clock: a listing that keeps handing
/// back cursors is a defect, not a slow host.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    base_path: &str,
    query: &str,
    items_member: &str,
    id_member: &str,
    page_budget: usize,
) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut parts: Vec<String> = Vec::new();
        if !query.is_empty() {
            parts.push(query.to_string());
        }
        if let Some(token) = &cursor {
            parts.push(format!("nextToken={}", label(token)));
        }
        let path = if parts.is_empty() {
            base_path.to_string()
        } else {
            format!("{base_path}?{}", parts.join("&"))
        };
        let fetched = page(router, case, &path, items_member, id_member).await;
        cursor = fetched.cursor.clone();
        pages.push(fetched);
        assert!(
            pages.len() <= page_budget,
            "case {case:?}: the walk did not terminate within {page_budget} pages"
        );
        if cursor.is_none() {
            return pages;
        }
    }
}

/// Assert the rule on one walked selection: as many pages as the selection needs and no
/// more, every cursor-carrying page full, every page but an empty selection's single page
/// non-empty, and the selection reported exactly once in walk order.
fn assert_walk_matches_selection(case: &str, pages: &[Page], page_size: usize, selection: &[String]) {
    let expected_pages = selection.len().div_ceil(page_size).max(1);
    let shapes: Vec<usize> = pages.iter().map(|p| p.items.len()).collect();
    assert_eq!(
        pages.len(),
        expected_pages,
        "case {case:?}: a selection of {} over a page of {page_size} needs \
         {expected_pages} pages, walked {} with the shapes {shapes:?}",
        selection.len(),
        pages.len()
    );
    for (index, fetched) in pages.iter().enumerate() {
        let last = index + 1 == pages.len();
        assert_eq!(
            fetched.cursor.is_some(),
            !last,
            "case {case:?}: page {index} of {} must carry a cursor={}, got {:?} with the \
             shapes {shapes:?}",
            pages.len(),
            !last,
            fetched.cursor
        );
        if last {
            assert_eq!(
                fetched.items.is_empty(),
                selection.is_empty(),
                "case {case:?}: the final page is empty only for an empty selection of {}, \
                 got the shapes {shapes:?}",
                selection.len()
            );
        } else {
            assert_eq!(
                fetched.items.len(),
                page_size,
                "case {case:?}: page {index} carries a cursor, so it must be a full page of \
                 {page_size}, got {} with the shapes {shapes:?}",
                fetched.items.len()
            );
        }
    }
    let reported: Vec<String> = pages
        .iter()
        .flat_map(|fetched| fetched.items.iter().cloned())
        .collect();
    assert_eq!(
        reported, selection,
        "case {case:?}: the pages together must be exactly the selection, once each and in \
         walk order, expected {selection:?}, got {reported:?}"
    );
}

#[tokio::test]
async fn a_filtered_snapshot_walk_stops_handing_back_cursors_when_nothing_further_qualifies() {
    let case = "fixture";
    let router = emulator();
    let page_size = SNAPSHOT_MAX_RESULTS_RANGE.0 as usize;
    // Five more snapshots per cluster than the smallest page the model allows, so the
    // selection can be pruned to a size on either side of the page boundary.
    let pool = page_size + 5;
    let left = create_cluster(&router, case, "india").await;
    let right = create_cluster(&router, case, "juliett").await;
    for index in 0..pool {
        create_snapshot(&router, case, &left, &format!("india-{index}")).await;
        create_snapshot(&router, case, &right, &format!("juliett-{index}")).await;
    }

    // Snapshot ARNs carry a server-minted id, so which cluster's snapshots trail the
    // walk is not something the fixture can choose: it is READ off the store, and the
    // cluster that owns the LAST record in walk order is the one the filter below
    // excludes. That is what puts excluded records behind the whole selection.
    let (status, everything) = call(
        &router,
        "GET",
        &format!("/cluster-snapshots?maxResults={}", SNAPSHOT_MAX_RESULTS_RANGE.1),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture listing must answer 200, got {status} with {everything}"
    );
    let walked: Vec<(String, String)> = everything["snapshots"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the response must carry `snapshots`, got {everything}"))
        .iter()
        .map(|item| {
            (
                item["snapshotArn"].as_str().unwrap_or_default().to_string(),
                item["clusterArn"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    assert_eq!(
        walked.len(),
        2 * pool,
        "case {case:?}: the fixture must hold {} snapshots on one page, got {}",
        2 * pool,
        walked.len()
    );
    let excluded_cluster = walked
        .last()
        .map(|(_, cluster)| cluster.clone())
        .expect("a non-empty fixture");
    let selected_cluster = if excluded_cluster == left {
        right.clone()
    } else {
        left.clone()
    };
    let mut selection: Vec<String> = walked
        .iter()
        .filter(|(_, cluster)| *cluster == selected_cluster)
        .map(|(arn, _)| arn.clone())
        .collect();
    assert_eq!(
        selection.len(),
        pool,
        "case {case:?}: the selected cluster must own {pool} snapshots, got {}",
        selection.len()
    );
    assert!(
        selection
            .last()
            .is_some_and(|last| walked.last().is_some_and(|(arn, _)| arn > last)),
        "case {case:?}: an excluded snapshot must trail the whole selection in walk order, \
         got {walked:?}"
    );

    // One row per shape the rule generalises over: how the selection sits against the
    // page boundary, which filters narrow the walk, and the page size. The sizes are
    // non-increasing, so each row prunes the selection the previous row left — pruning
    // from the end of the walk, which keeps the excluded records behind it.
    let rows: Vec<(&str, usize, i32, Option<&str>)> = vec![
        (
            "a selection longer than the page",
            pool,
            SNAPSHOT_MAX_RESULTS_RANGE.0,
            None,
        ),
        (
            "a selection that exactly fills the page",
            page_size,
            SNAPSHOT_MAX_RESULTS_RANGE.0,
            None,
        ),
        (
            "a selection that exactly fills the page, with both filters",
            page_size,
            SNAPSHOT_MAX_RESULTS_RANGE.0,
            Some(SNAPSHOT_TYPE_MINTED),
        ),
        (
            "a selection shorter than the page",
            page_size - 5,
            SNAPSHOT_MAX_RESULTS_RANGE.0,
            None,
        ),
        (
            "a selection shorter than the largest page the model allows",
            page_size - 5,
            SNAPSHOT_MAX_RESULTS_RANGE.1,
            None,
        ),
        (
            "a type filter that selects nothing",
            page_size - 5,
            SNAPSHOT_MAX_RESULTS_RANGE.0,
            Some(SNAPSHOT_TYPE_RESERVED),
        ),
    ];

    for (case, keep, max_results, snapshot_type) in rows {
        while selection.len() > keep {
            let dropped = selection.pop().expect("a selection to prune");
            delete_snapshot(&router, case, &dropped).await;
        }
        let mut query = vec![
            format!("clusterArn={}", label(&selected_cluster)),
            format!("maxResults={max_results}"),
        ];
        if let Some(wanted) = snapshot_type {
            query.push(format!("snapshotType={wanted}"));
        }
        let expected: Vec<String> = if snapshot_type == Some(SNAPSHOT_TYPE_RESERVED) {
            Vec::new()
        } else {
            selection.clone()
        };
        let pages = walk(
            &router,
            case,
            "/cluster-snapshots",
            &query.join("&"),
            "snapshots",
            "snapshotArn",
            2 * pool + 2,
        )
        .await;
        assert_walk_matches_selection(case, &pages, max_results as usize, &expected);
    }
}

#[tokio::test]
async fn the_pending_action_walk_hands_back_no_cursor_when_no_resource_qualifies() {
    // The same rule in the other listing of this service that skips records: it reports
    // the resources that HAVE a maintenance action pending, and a store whose resources
    // have none is answered with one empty page and no cursor — however small a page the
    // request asks for, and however many resources the walk looks at.
    let case = "clusters with nothing pending, one record per page";
    let router = emulator();
    for name in ["kilo", "lima", "mike"] {
        create_cluster(&router, case, name).await;
    }

    let pages = walk(
        &router,
        case,
        "/pending-actions",
        &format!("maxResults={PENDING_MIN_MAX_RESULTS}"),
        "resourcePendingMaintenanceActions",
        "resourceArn",
        4,
    )
    .await;
    assert_walk_matches_selection(case, &pages, PENDING_MIN_MAX_RESULTS as usize, &[]);
}
