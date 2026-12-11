// SPDX-License-Identifier: CC0-1.0

//! `FailoverShard`: moving one shard's primary role to a replica.
//!
//! The rules under test, each over a SET of layouts rather than one recorded request:
//!
//! * a failover needs a REPLICA to move the role to, so a shard laid out with none is the
//!   modelled `InvalidParameterCombinationException` naming that shard, and the layout is
//!   left exactly as it was;
//! * a shard that has one serves the call: the node a client reaches the shard's primary at
//!   is another node afterwards, which every later read of the cluster reports;
//! * the resources the call names are resolved from state — a cluster the store does not hold
//!   is the not-found fault, a shard the cluster does not hold is the shard fault, and a
//!   cluster that is not yet serving is the state fault;
//! * a cluster this operation cannot resolve is REPORTED BACK by the name the request
//!   carried, which is the wording this operation states the condition in and not the one
//!   the cluster update states.
//!
//! The harness is the parent suite's ([`super`]): one `MultiServiceRouter` with this service
//! mounted on one shared engine, driven over `awsJson1_1` exactly as a client drives it.

use serde_json::{json, Value};
use service_com_amazonaws_memorydb_amazonmemorydb::state::MAX_RESOURCE_NAME_LEN;

use super::{call, error_code, error_message, ok, poll_cluster_status, router};

/// Create a cluster with `replicas` replicas per shard, wait until the clock has made it
/// `available` — which is the state a failover is served in — and answer the describe that
/// reports its shard layout.
async fn available_cluster(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    shards: i64,
    replicas: i64,
    case: &str,
) -> Value {
    ok(
        router,
        "CreateCluster",
        &json!({
            "ClusterName": name,
            "NodeType": "db.t4g.small",
            "ACLName": "open-access",
            "NumShards": shards,
            "NumReplicasPerShard": replicas,
        }),
        case,
    )
    .await;
    with_shards(router, name, case).await
}

/// The cluster `name` as a describe that asks for its SHARD DETAILS reports it, once the
/// clock has made it `available`.
async fn with_shards(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    case: &str,
) -> Value {
    poll_cluster_status(router, name, "available", case).await;
    ok(
        router,
        "DescribeClusters",
        &json!({ "ClusterName": name, "ShowShardDetails": true }),
        case,
    )
    .await
}

/// The node names of the shard `shard` of the cluster body `described`, in the order the
/// cluster reports them — the first being the node that carries the shard's primary role.
fn nodes_of(described: &Value, shard: &str, case: &str) -> Vec<String> {
    let shards = described["Shards"]
        .as_array()
        .or_else(|| described["Clusters"][0]["Shards"].as_array())
        .unwrap_or_else(|| panic!("case {case:?}: expected shards in {described}"));
    shards
        .iter()
        .find(|held| held["Name"] == json!(shard))
        .map(|held| {
            held["Nodes"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected nodes in {held}"))
                .iter()
                .map(|node| node["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected the shard {shard:?} in {described}"))
}

/// RULE: a shard laid out with no replica has nothing to move its primary role to, so the
/// call is the modelled parameter-combination refusal naming that shard, and the cluster's
/// layout is untouched.
#[tokio::test]
async fn a_shard_without_a_replica_cannot_be_failed_over() {
    let router = router();
    let case = "a shard with no replica";
    let created = available_cluster(&router, "no-replica", 2, 0, case).await;
    let before = nodes_of(&created, "0001", case);

    for shard in ["0001", "0002"] {
        let (status, body) = call(
            &router,
            "FailoverShard",
            &json!({ "ClusterName": "no-replica", "ShardName": shard }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidParameterCombinationException"),
            "case {case:?}: shard {shard} must be refused the failover, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body, case),
            format!("Shard {shard} needs a replica in order to invoke failover-shard API"),
            "case {case:?}: expected the service's own sentence naming the shard, got {body}"
        );
    }
    let after = with_shards(&router, "no-replica", case).await;
    assert_eq!(
        nodes_of(&after, "0001", case),
        before,
        "case {case:?}: a refused failover must leave the shard's layout as it was"
    );
}

/// RULE: a shard that HAS a replica serves the failover — the role moves, so the node the
/// cluster reports first for that shard afterwards is one of the replicas, and no other shard
/// of the cluster is touched.
#[tokio::test]
async fn a_shard_with_a_replica_moves_its_primary_role() {
    let router = router();
    let case = "a shard with replicas";
    let created = available_cluster(&router, "with-replicas", 2, 2, case).await;
    let before = nodes_of(&created, "0001", case);
    let other_before = nodes_of(&created, "0002", case);
    assert_eq!(
        before.len(),
        3,
        "case {case:?}: the shard under test must have its primary and two replicas, got \
         {before:?}"
    );

    let answered = ok(
        &router,
        "FailoverShard",
        &json!({ "ClusterName": "with-replicas", "ShardName": "0001" }),
        case,
    )
    .await;
    let reported = nodes_of(&answered["Cluster"], "0001", case);
    assert_ne!(
        reported.first(),
        before.first(),
        "case {case:?}: the node carrying the shard's primary role must have moved, got \
         {reported:?} after {before:?}"
    );
    assert_eq!(
        reported.first(),
        before.get(1),
        "case {case:?}: the role must move to the shard's next node, got {reported:?} after \
         {before:?}"
    );
    // Every node the shard had is still there: a failover moves a role, it removes nothing.
    let mut sorted_before = before.clone();
    sorted_before.sort();
    let mut sorted_after = reported.clone();
    sorted_after.sort();
    assert_eq!(
        sorted_after, sorted_before,
        "case {case:?}: a failover must keep every node of the shard"
    );

    // The change is PERSISTED: a later describe reports the same layout the call answered,
    // and the shard the call did not name is untouched.
    let described = with_shards(&router, "with-replicas", case).await;
    assert_eq!(
        nodes_of(&described, "0001", case),
        reported,
        "case {case:?}: a describe must report the layout the failover left"
    );
    assert_eq!(
        nodes_of(&described, "0002", case),
        other_before,
        "case {case:?}: a failover must touch no other shard"
    );

    // A second failover moves the role on again, so the call is not a one-off.
    let answered = ok(
        &router,
        "FailoverShard",
        &json!({ "ClusterName": "with-replicas", "ShardName": "0001" }),
        case,
    )
    .await;
    assert_eq!(
        nodes_of(&answered["Cluster"], "0001", case).first(),
        before.get(2),
        "case {case:?}: a second failover must move the role on again"
    );
}

/// RULE: a failover that cannot resolve the cluster it was asked about REPORTS THAT CLUSTER
/// BACK — the fixed text states that the named cluster does not exist and its one variable
/// part is the `ClusterName` the request carried, spelled as the request spelled it — while the
/// cluster UPDATE keeps its own sentence for the same condition, so the two wordings stay
/// distinct.
#[tokio::test]
async fn an_absent_cluster_is_reported_back_by_name() {
    let router = router();
    let case = "an absent cluster is named";
    // One cluster in state, so the refusals below are the lookup and not a blanket answer.
    available_cluster(&router, "present-cluster", 1, 1, case).await;

    // The rows differ in the shape of a name that resolves to nothing: a plain one, one
    // written in mixed case (the stores fold a name to resolve it, the sentence quotes the
    // request), a one-character one, a hyphenated one and one at the length bound
    // (`MAX_RESOURCE_NAME_LEN`, the service's own identifier bound).
    let at_bound: String = std::iter::once('a')
        .chain(std::iter::repeat_n('b', MAX_RESOURCE_NAME_LEN - 1))
        .collect();
    let absent = [
        "never-created".to_string(),
        "Never-Created".to_string(),
        "c".to_string(),
        "a-b-c-9".to_string(),
        at_bound,
    ];
    for name in &absent {
        let row = format!("{case}: {name:?}");
        let (status, body) = call(
            &router,
            "FailoverShard",
            &json!({ "ClusterName": name, "ShardName": "0001" }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ClusterNotFoundFault"),
            "case {row:?}: a cluster that is not in state must be the not-found fault, got \
             {status} with {body}"
        );
        assert_eq!(
            error_message(&body, &row),
            format!("Cluster {name} does not exist."),
            "case {row:?}: expected this operation's own sentence naming the requested \
             cluster, got {body}"
        );

        // The cluster update is recorded wording the SAME condition without naming any
        // cluster, so the failover's sentence is not shared with it.
        let (status, updated) = call(
            &router,
            "UpdateCluster",
            &json!({ "ClusterName": name, "Description": "moved" }),
        )
        .await;
        assert_eq!(
            (status, error_code(&updated).as_str()),
            (400, "ClusterNotFoundFault"),
            "case {row:?}: the update must refuse the same absent cluster, got {status} with \
             {updated}"
        );
        assert_eq!(
            error_message(&updated, &row),
            "Cluster not found.",
            "case {row:?}: the update keeps its own sentence, got {updated}"
        );
    }

    // The same call against the cluster that IS in state is served.
    let served = ok(
        &router,
        "FailoverShard",
        &json!({ "ClusterName": "present-cluster", "ShardName": "0001" }),
        case,
    )
    .await;
    assert_eq!(
        served["Cluster"]["Name"],
        json!("present-cluster"),
        "case {case:?}: a cluster in state must be failed over, got {served}"
    );
}

/// RULE: the resources the call names are resolved from state — and a cluster that is not yet
/// serving has no settled layout to move a role in.
#[tokio::test]
async fn failover_resolves_its_cluster_and_shard_from_state() {
    let router = router();
    let case = "resolution and state";
    ok(
        &router,
        "CreateCluster",
        &json!({
            "ClusterName": "creating-still",
            "NodeType": "db.t4g.small",
            "ACLName": "open-access",
            "NumReplicasPerShard": 1,
        }),
        case,
    )
    .await;

    // A cluster still `creating` is refused the call, whatever shard it names.
    let (status, body) = call(
        &router,
        "FailoverShard",
        &json!({ "ClusterName": "creating-still", "ShardName": "0001" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidClusterStateFault"),
        "case {case:?}: a cluster that is not serving must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body, case),
        "Cluster must be in available state in order to failover a shard.",
        "case {case:?}: expected the service's own sentence, got {body}"
    );

    // A cluster the store does not hold at all.
    let (status, body) = call(
        &router,
        "FailoverShard",
        &json!({ "ClusterName": "never-created", "ShardName": "0001" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ClusterNotFoundFault"),
        "case {case:?}: a cluster that is not in state must be the not-found fault, got \
         {status} with {body}"
    );

    // A shard the cluster does not hold, once the cluster itself is serving.
    poll_cluster_status(&router, "creating-still", "available", case).await;
    for shard in ["0009", "not-a-shard"] {
        let (status, body) = call(
            &router,
            "FailoverShard",
            &json!({ "ClusterName": "creating-still", "ShardName": shard }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ShardNotFoundFault"),
            "case {case:?}: the shard {shard:?} is not in the layout, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body, case),
            format!("Shard not found: {shard}"),
            "case {case:?}: expected the service's own sentence naming the shard, got {body}"
        );
    }
    // The shard the cluster DOES hold is served, whatever letter case the request names the
    // cluster in: both names resolve the way the stores are keyed.
    let answered = ok(
        &router,
        "FailoverShard",
        &json!({ "ClusterName": "Creating-Still", "ShardName": "0001" }),
        case,
    )
    .await;
    assert_eq!(
        answered["Cluster"]["Name"],
        json!("creating-still"),
        "case {case:?}: the call must answer the cluster it failed over, got {answered}"
    );
}
