// SPDX-License-Identifier: CC0-1.0

//! How PCS reports an INSTANT, over every projection that carries one.
//!
//! RULE: a timestamp member whose model declares `@timestampFormat("date-time")` is served
//! as an RFC 3339 date-time STRING, never as the epoch-seconds NUMBER the `awsJson`
//! protocols default to. Every timestamp member of this model is such a member — `createdAt`
//! and `modifiedAt` on the cluster, compute node group and queue shapes and on each of their
//! list summaries, all `@required`
//! (`smithy_query(query="shape",shape="Cluster,ClusterSummary,ComputeNodeGroup,ComputeNodeGroupSummary,Queue,QueueSummary")`)
//! — so the rule covers every instant any PCS response reports, on create, read, update and
//! list alike.
//!
//! WHICH members an answer reports is a separate rule, and one answer of this service reports
//! no instant at all: a cluster UPDATE reports the cluster without either of them, which is
//! its own suite (`tests/all/cluster_update_and_endpoints/update_cluster_projection.rs`). So
//! the update rows below are the two child resources, whose answers report both.
//!
//! Of the renderings RFC 3339 admits, this service reports one at MILLISECOND precision, the
//! resolution it mints an instant at ([`now_date_time`]), so the two tests below pin both
//! halves: what a reported instant looks like on the wire, and that the record behind it
//! holds exactly the instant the wire carries.
//!
//! The rows span what the rule generalises over: the three resource kinds PCS holds, the
//! four operation classes that report one (create, read, update, list), and the two
//! projections of each record (the detail shape and the list summary).

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_pcs_awsparallelcomputingservice::state::now_date_time;

use super::{call, create_cluster, create_compute_node_group, create_queue, emulator};

/// The instant members a PCS projection declares (see the module header).
const INSTANT_MEMBERS: [&str; 2] = ["createdAt", "modifiedAt"];

/// The text an instant reported at millisecond precision occupies: a date, `T`, a time,
/// three fractional-second digits and the UTC designator.
const DATE_TIME_WIDTH: usize = "1970-01-01T00:00:00.000Z".len();

/// The civil part of that text, up to the fractional group.
const CIVIL_WIDTH: usize = "1970-01-01T00:00:00".len();

/// Assert that `resource` reports both of its instants as date-time text, and answer the
/// text it reported for each, in [`INSTANT_MEMBERS`] order.
fn reported_instants(case: &str, resource: &Value) -> Vec<String> {
    INSTANT_MEMBERS
        .iter()
        .map(|member| {
            let value = &resource[*member];
            let text = value.as_str().unwrap_or_else(|| {
                panic!(
                    "case {case} ({member}): expected an RFC 3339 date-time string, got \
                     {value} in {resource}"
                )
            });
            let parsed = DateTime::from_str(text, Format::DateTime);
            assert!(
                parsed.is_ok(),
                "case {case} ({member}): expected {text:?} to read as a date-time, got \
                 {parsed:?}"
            );
            assert_eq!(
                text.len(),
                DATE_TIME_WIDTH,
                "case {case} ({member}): expected a date-time at millisecond precision, got \
                 {text:?}"
            );
            let body = text.strip_suffix('Z').unwrap_or_else(|| {
                panic!("case {case} ({member}): expected a UTC instant, got {text:?}")
            });
            let (civil, fraction) = body.split_once('.').unwrap_or_else(|| {
                panic!(
                    "case {case} ({member}): expected a fractional-seconds group, got {text:?}"
                )
            });
            assert_eq!(
                civil.len(),
                CIVIL_WIDTH,
                "case {case} ({member}): expected a full date and time, got {text:?}"
            );
            assert!(
                civil.contains('T'),
                "case {case} ({member}): expected the date and the time separated by T, got \
                 {text:?}"
            );
            assert!(
                fraction.len() == 3 && fraction.bytes().all(|digit| digit.is_ascii_digit()),
                "case {case} ({member}): expected three fractional-second digits, got {text:?}"
            );
            text.to_string()
        })
        .collect()
}

/// Every projection of `body` that reports a resource: the single resource a create, a read
/// or an update answers, or each entry of a list page.
fn projections(body: &Value, member: &str) -> Vec<Value> {
    match &body[member] {
        Value::Array(entries) => entries.clone(),
        Value::Null => Vec::new(),
        single => vec![single.clone()],
    }
}

/// Call `operation` and assert every resource it reports carries date-time instants.
async fn assert_instants_of(
    router: &smithy_server_runtime::MultiServiceRouter,
    operation: &str,
    member: &str,
    request: &Value,
) -> Value {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {operation}: expected the call to be served, got {status} with {body}"
    );
    let reported = projections(&body, member);
    assert!(
        !reported.is_empty(),
        "case {operation}: expected a reported resource in ${{{member}}}, got {body}"
    );
    for (index, resource) in reported.iter().enumerate() {
        reported_instants(&format!("{operation} $.{member}[{index}]"), resource);
    }
    body
}

/// RULE: every PCS response that reports an instant serves it as a date-time string. The rows
/// are the whole set of such responses: a create, a read, an update and a list, for each of
/// the three resource kinds — except the cluster update, whose answer reports neither instant
/// at all (see the module header).
#[tokio::test]
async fn every_reported_instant_is_an_rfc3339_date_time_string() {
    let router = emulator();

    let created = assert_instants_of(
        &router,
        "CreateCluster",
        "cluster",
        &create_cluster("instants-cluster", "SMALL"),
    )
    .await;
    let cluster = created["cluster"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let created = assert_instants_of(
        &router,
        "CreateComputeNodeGroup",
        "computeNodeGroup",
        &create_compute_node_group(&cluster, "nodes"),
    )
    .await;
    let group = created["computeNodeGroup"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let created = assert_instants_of(
        &router,
        "CreateQueue",
        "queue",
        &create_queue(&cluster, "work", &[group.as_str()]),
    )
    .await;
    let queue = created["queue"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // The readers, then the listings: both projections of each of the three records.
    assert_instants_of(
        &router,
        "GetCluster",
        "cluster",
        &json!({"clusterIdentifier": cluster}),
    )
    .await;
    assert_instants_of(
        &router,
        "GetComputeNodeGroup",
        "computeNodeGroup",
        &json!({"clusterIdentifier": cluster, "computeNodeGroupIdentifier": group}),
    )
    .await;
    assert_instants_of(
        &router,
        "GetQueue",
        "queue",
        &json!({"clusterIdentifier": cluster, "queueIdentifier": queue}),
    )
    .await;
    assert_instants_of(&router, "ListClusters", "clusters", &json!({})).await;
    assert_instants_of(
        &router,
        "ListComputeNodeGroups",
        "computeNodeGroups",
        &json!({"clusterIdentifier": cluster}),
    )
    .await;
    assert_instants_of(
        &router,
        "ListQueues",
        "queues",
        &json!({"clusterIdentifier": cluster}),
    )
    .await;

    // The updates last, each one a real change to the record it names, so the response is
    // the updated projection rather than a replay.
    assert_instants_of(
        &router,
        "UpdateComputeNodeGroup",
        "computeNodeGroup",
        &json!({
            "clusterIdentifier": cluster,
            "computeNodeGroupIdentifier": group,
            "amiId": "ami-0123456789abcdef0",
        }),
    )
    .await;
    assert_instants_of(
        &router,
        "UpdateQueue",
        "queue",
        &json!({
            "clusterIdentifier": cluster,
            "queueIdentifier": queue,
            "computeNodeGroupConfigurations": [{"computeNodeGroupId": group}],
        }),
    )
    .await;
    // The cluster update is NOT a row of the rule above: its answer reports the cluster
    // WITHOUT either instant, so there is no instant on it to serve in any form. That member
    // set is pinned over the whole class in
    // `tests/all/cluster_update_and_endpoints/update_cluster_projection.rs`; here the same
    // call is asserted to report neither member, so this suite cannot pass while the update
    // reports one in the wrong form either.
    let (status, updated) = call(
        &router,
        "UpdateCluster",
        &json!({
            "clusterIdentifier": cluster,
            "slurmConfiguration": {"scaleDownIdleTimeInSeconds": 600},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case UpdateCluster: expected the call to be served, got {status} with {updated}"
    );
    for member in INSTANT_MEMBERS {
        assert_eq!(
            updated["cluster"].get(member),
            None,
            "case UpdateCluster: expected the cluster update to report no {member}, got \
             {updated}"
        );
    }
}

/// RULE: a reported instant is the one the RECORD holds — so the same record reports the
/// same text through every projection and on every read, and an instant never precedes the
/// creation it belongs to.
#[tokio::test]
async fn one_record_reports_one_instant_through_every_projection() {
    let router = emulator();

    let (status, created) = call(
        &router,
        "CreateCluster",
        &create_cluster("stable-instants", "SMALL"),
    )
    .await;
    assert_eq!(status, 200, "case CreateCluster: got {status} with {created}");
    let cluster = created["cluster"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let at_create = reported_instants("CreateCluster", &created["cluster"]);

    // The detail projection, twice: a read reports the stored instants, and reports them
    // again unchanged.
    for round in 0..2 {
        let (status, read) = call(
            &router,
            "GetCluster",
            &json!({"clusterIdentifier": cluster}),
        )
        .await;
        assert_eq!(status, 200, "case GetCluster: got {status} with {read}");
        let at_read = reported_instants("GetCluster", &read["cluster"]);
        assert_eq!(
            at_read[0], at_create[0],
            "case GetCluster round {round}: expected the created instant {:?}, got {:?}",
            at_create[0], at_read[0]
        );
    }

    // And the SUMMARY projection of the same record: one record, one instant, whichever shape
    // reports it.
    let (status, listed) = call(&router, "ListClusters", &json!({})).await;
    assert_eq!(status, 200, "case ListClusters: got {status} with {listed}");
    let summary = projections(&listed, "clusters")
        .into_iter()
        .find(|entry| entry["id"] == json!(cluster))
        .unwrap_or_else(|| panic!("case ListClusters: expected {cluster} to be listed in {listed}"));
    let at_list = reported_instants("ListClusters", &summary);
    assert_eq!(
        at_list[0], at_create[0],
        "case ListClusters: expected the summary to report the created instant {:?}, got {:?}",
        at_create[0], at_list[0]
    );

    // An instant never precedes the creation it belongs to, in either projection.
    for (case, instants) in [("GetCluster", &at_list), ("ListClusters", &at_list)] {
        let created_at = DateTime::from_str(&instants[0], Format::DateTime)
            .ok()
            .and_then(|instant| instant.to_millis().ok());
        let modified_at = DateTime::from_str(&instants[1], Format::DateTime)
            .ok()
            .and_then(|instant| instant.to_millis().ok());
        assert!(
            created_at.is_some() && modified_at >= created_at,
            "case {case}: expected modifiedAt not to precede createdAt, got {instants:?}"
        );
    }
}

/// RULE: the instant this service mints carries no digit finer than the millisecond it
/// reports, so the record and the wire name the same instant and nothing is truncated away
/// on the way out.
///
/// The rounds are repeated because a clock reading that happens to land on a whole
/// millisecond would satisfy the assertion by accident.
#[test]
fn a_minted_instant_is_a_whole_number_of_milliseconds() {
    for round in 0..64 {
        let minted = now_date_time();
        let millis = minted
            .to_millis()
            .unwrap_or_else(|error| panic!("round {round}: {minted:?} has no millisecond reading ({error})"));
        assert_eq!(
            minted,
            DateTime::from_millis(millis),
            "round {round}: expected a whole number of milliseconds, got {minted:?}"
        );
    }
}
