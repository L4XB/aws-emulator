// SPDX-License-Identifier: CC0-1.0

//! The STATUS a cluster carries while MemoryDB is working on it, and the gate every call
//! that acts on a cluster passes through.
//!
//! The rules under test, each over a SET of inputs rather than one recorded request:
//!
//! * taking a snapshot is work the service runs ON the source cluster, so the cluster
//!   leaves `available` for as long as the snapshot is being taken and the clock carries it
//!   back when that snapshot reaches its terminal status — for any cluster shape;
//! * a call that acts on a cluster is served only while that cluster is `available`: a
//!   cluster that is still being created, or that is being copied into a snapshot, is
//!   refused the modelled `InvalidClusterStateFault` whatever members the request carries,
//!   nothing of the cluster moves, and the SAME request is served once the clock has
//!   carried the cluster back;
//! * a `SnapshotName` the store already holds is refused the modelled
//!   `SnapshotAlreadyExistsFault` in fixed text that names no snapshot at all, for every
//!   shape and spelling the colliding name takes.
//!
//! The harness is the parent suite's ([`super`]): one `MultiServiceRouter` with this
//! service mounted on one shared engine, driven over `awsJson1_1` exactly as a client
//! drives it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{call, error_code, error_message, ok, poll_cluster_status, router};

/// The node type every cluster in this suite is created with, and the one a scaling row
/// moves a cluster to — both from the node types the service publishes.
const NODE_TYPE: &str = "db.t4g.small";
const OTHER_NODE_TYPE: &str = "db.t4g.medium";

/// The ACL a cluster created here is governed by: the built-in one MemoryDB provides in
/// every account, which a cluster served in the clear or with encryption may both carry.
const OPEN_ACCESS: &str = "open-access";

/// The HTTP status every modelled fault of this service answers with — both wire protocols
/// its model declares are RPC protocols, so a fault about the request's content is 400.
const FAULT_STATUS: u16 = 400;

/// The sentence each operation that acts on a cluster refuses a cluster that is not
/// `available` with: fixed text, which carries neither the cluster's name nor the status it
/// holds now, because each states the status IT admits the cluster for.
const NOT_AVAILABLE_TO_MODIFY: &str = "Cluster must be in available state to modify.";
const NOT_AVAILABLE_TO_SNAPSHOT: &str =
    "Cluster must be in available state in order to create a snapshot.";
const NOT_AVAILABLE_TO_FAILOVER: &str =
    "Cluster must be in available state in order to failover a shard.";

/// What the service answers a `SnapshotName` the store already holds: fixed text end to
/// end, which interpolates nothing of the request.
const SNAPSHOT_ALREADY_EXISTS: &str = "Snapshot with specified name already exists.";

/// The longest name a MemoryDB snapshot may be given, mirrored from
/// `crate::state::MAX_RESOURCE_NAME_LEN`, so the colliding-name rows reach the bound the
/// service publishes.
const MAX_NAME_LEN: usize = 40;

/// Create a cluster of this suite's shape — governed by the built-in ACL and laid out with
/// one replica per shard, so a failover has a node to move a primary role to — and answer
/// the `Cluster` the create reported.
async fn cluster(
    router: &MultiServiceRouter,
    name: &str,
    extra: &Value,
    case: &str,
) -> Value {
    let mut request = json!({
        "ClusterName": name,
        "NodeType": NODE_TYPE,
        "ACLName": OPEN_ACCESS,
        "NumReplicasPerShard": 1,
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            request[member.as_str()] = value.clone();
        }
    }
    ok(router, "CreateCluster", &request, case).await["Cluster"].clone()
}

/// Take a snapshot named `name` of the cluster `cluster`.
async fn snapshot(router: &MultiServiceRouter, cluster: &str, name: &str, case: &str) -> Value {
    ok(
        router,
        "CreateSnapshot",
        &json!({ "ClusterName": cluster, "SnapshotName": name }),
        case,
    )
    .await
}

/// The status the cluster `name` reports right now, as a client polling it reads it.
async fn cluster_status(router: &MultiServiceRouter, name: &str, case: &str) -> Value {
    ok(
        router,
        "DescribeClusters",
        &json!({ "ClusterName": name }),
        case,
    )
    .await["Clusters"][0]
        .clone()
}

/// RULE: taking a snapshot is work the service runs ON the source cluster — the cluster
/// leaves `available` for the span the snapshot takes, reporting the status MemoryDB holds
/// a cluster being copied in, and the clock carries it back exactly when that snapshot
/// reaches its terminal status, with no caller doing anything but looking.
#[tokio::test]
async fn a_cluster_being_copied_leaves_available_until_its_snapshot_settles() {
    let router = router();
    // The rows differ in the SHAPE of the cluster the snapshot is taken of: its shard
    // count, its replica count and the port it serves on.
    let rows: &[(&str, Value, i64)] = &[
        ("a single-shard cluster", json!({}), 1),
        ("a multi-shard cluster", json!({ "NumShards": 3 }), 3),
        (
            "a replicated cluster on another port",
            json!({ "NumShards": 2, "NumReplicasPerShard": 2, "Port": 7001 }),
            2,
        ),
    ];
    for (index, (case, extra, want_shards)) in rows.iter().enumerate() {
        let name = format!("copied-{index}");
        let taken = format!("snapshot-of-{name}");
        let created = cluster(&router, &name, extra, case).await;
        poll_cluster_status(&router, &name, "available", case).await;

        snapshot(&router, &name, &taken, case).await;

        // The cluster a snapshot is being taken of is no longer idle: a client polling it
        // learns from its status that a backup is in flight.
        let described = cluster_status(&router, &name, case).await;
        assert_eq!(
            described["Status"],
            json!("snapshotting"),
            "case {case:?}: a cluster being copied into a snapshot must report it, got \
             {described}"
        );
        // And nothing else about the cluster moved: the status is the only member the
        // snapshot touches.
        assert_eq!(
            described["NumberOfShards"],
            json!(want_shards),
            "case {case:?}: taking a snapshot must not re-lay the cluster, got {described}"
        );
        for member in ["Name", "NodeType", "ACLName", "ARN", "ClusterEndpoint"] {
            assert_eq!(
                described[member], created[member],
                "case {case:?}: {member} must be the one the create reported, got \
                 {described} against {created}"
            );
        }

        // The clock carries BOTH back together: by the time the cluster is idle again the
        // snapshot it was held for has reached its terminal status.
        poll_cluster_status(&router, &name, "available", case).await;
        let settled = ok(
            &router,
            "DescribeSnapshots",
            &json!({ "SnapshotName": &taken }),
            case,
        )
        .await;
        assert_eq!(
            settled["Snapshots"][0]["Status"],
            json!("available"),
            "case {case:?}: the cluster is idle again only once the snapshot it was taken \
             for has settled, got {settled}"
        );
    }
}

/// One call that acts on a cluster: the operation, the members it carries beside
/// `ClusterName` (built from the cluster's own name, so a row that mints a resource names a
/// fresh one every time), and the sentence that operation refuses a cluster which is not
/// `available` with.
struct Acting {
    case: &'static str,
    operation: &'static str,
    members: fn(&str) -> Value,
    message: &'static str,
}

/// Every call this service serves that acts on a cluster, spanning the members an update
/// can carry (a free-text value, a window, the node type, the layout, the ACL it points at)
/// and the two other operations that work on a cluster.
const ACTING: &[Acting] = &[
    Acting {
        case: "an update of the description",
        operation: "UpdateCluster",
        members: |_| json!({ "Description": "moved" }),
        message: NOT_AVAILABLE_TO_MODIFY,
    },
    Acting {
        case: "an update of the snapshot window",
        operation: "UpdateCluster",
        members: |_| json!({ "SnapshotWindow": "05:00-06:00" }),
        message: NOT_AVAILABLE_TO_MODIFY,
    },
    Acting {
        case: "an update that scales the node type",
        operation: "UpdateCluster",
        members: |_| json!({ "NodeType": OTHER_NODE_TYPE }),
        message: NOT_AVAILABLE_TO_MODIFY,
    },
    Acting {
        case: "an update that reshapes the cluster",
        operation: "UpdateCluster",
        members: |_| json!({ "ShardConfiguration": { "ShardCount": 2 } }),
        message: NOT_AVAILABLE_TO_MODIFY,
    },
    Acting {
        case: "an update that repoints the ACL",
        operation: "UpdateCluster",
        members: |_| json!({ "ACLName": OPEN_ACCESS }),
        message: NOT_AVAILABLE_TO_MODIFY,
    },
    Acting {
        case: "a snapshot of it",
        operation: "CreateSnapshot",
        members: |cluster| json!({ "SnapshotName": format!("asked-of-{cluster}") }),
        message: NOT_AVAILABLE_TO_SNAPSHOT,
    },
    Acting {
        case: "a failover of its first shard",
        operation: "FailoverShard",
        members: |_| json!({ "ShardName": "0001" }),
        message: NOT_AVAILABLE_TO_FAILOVER,
    },
];

/// RULE: a call that acts on a cluster is served only while that cluster is `available` —
/// every transient status is refused the modelled `InvalidClusterStateFault` in the
/// sentence the operation words it with, nothing of the cluster moves, and the very same
/// request is served once the clock has carried the cluster back.
#[tokio::test]
async fn a_call_that_acts_on_a_cluster_is_served_only_while_it_is_available() {
    let router = router();
    // The two transient statuses a cluster of this store carries: the one a create leaves
    // it in, and the one a snapshot of it holds it in.
    let holds: [(&str, bool); 2] = [
        ("a cluster that is still being created", false),
        ("a cluster being copied into a snapshot", true),
    ];
    for (index, row) in ACTING.iter().enumerate() {
        for (hold, snapshotting) in holds {
            let name = format!("gated-{index}-{}", u8::from(snapshotting));
            let case = format!("{}, {hold}", row.case);
            let created = cluster(&router, &name, &json!({}), &case).await;
            if snapshotting {
                poll_cluster_status(&router, &name, "available", &case).await;
                snapshot(&router, &name, &format!("holding-{name}"), &case).await;
            }

            let mut request = (row.members)(&name);
            request["ClusterName"] = json!(&name);
            let (status, body) = call(&router, row.operation, &request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (FAULT_STATUS, "InvalidClusterStateFault"),
                "case {case:?}: a cluster that is not available must be refused, got \
                 {status} with {body}"
            );
            assert_eq!(
                error_message(&body, &case),
                row.message,
                "case {case:?}: the refusal states the status this call admits, got {body}"
            );

            // The refused call moved nothing: every member it would have written is the one
            // the create reported.
            let described = cluster_status(&router, &name, &case).await;
            for member in [
                "Description",
                "SnapshotWindow",
                "NodeType",
                "NumberOfShards",
                "ACLName",
            ] {
                assert_eq!(
                    described[member], created[member],
                    "case {case:?}: a refused call must leave {member} alone, got \
                     {described} against {created}"
                );
            }

            // The SAME request, once the clock has carried the cluster back: the gate is
            // the cluster's status and not the request's members.
            poll_cluster_status(&router, &name, "available", &case).await;
            let (status, body) = call(&router, row.operation, &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the same request must be served once the cluster is \
                 serving, got {status} with {body}"
            );
        }
    }
}

/// RULE: a `SnapshotName` the store already holds is refused the modelled
/// `SnapshotAlreadyExistsFault`, worded in the service's fixed sentence — which names no
/// snapshot, so every colliding name is refused in the very same words, whichever cluster
/// the second call asks a snapshot of and whatever letter case it spells the name in.
#[tokio::test]
async fn a_snapshot_name_already_taken_is_refused_in_fixed_wording() {
    let router = router();
    let case = "a snapshot name already taken";
    for name in ["owner", "other"] {
        cluster(&router, name, &json!({}), case).await;
        poll_cluster_status(&router, name, "available", case).await;
    }

    // The names differ in SHAPE: a plain one, one carrying digits and hyphens, the
    // shortest a name rule admits, and one AT the published length bound.
    let at_bound: String = std::iter::once('s')
        .chain(std::iter::repeat_n('n', MAX_NAME_LEN - 1))
        .collect();
    let taken = [
        "taken".to_string(),
        "snap-2-of-prod".to_string(),
        "s".to_string(),
        at_bound,
    ];
    for name in &taken {
        snapshot(&router, "owner", name, case).await;
        // The cluster is held out of `available` while each snapshot is taken, so the next
        // one waits for the clock exactly as a client does.
        poll_cluster_status(&router, "owner", "available", case).await;
    }

    // Every second call for one of those names is refused the same way: the rows span the
    // spelling of the name (the store keys these names case-insensitively) and the cluster
    // the snapshot is asked of.
    let mut sentences: Vec<String> = Vec::new();
    for name in &taken {
        for spelling in [name.clone(), name.to_uppercase()] {
            for source in ["owner", "other"] {
                let case = format!("{case}: {spelling:?} of {source:?}");
                let (status, body) = call(
                    &router,
                    "CreateSnapshot",
                    &json!({ "ClusterName": source, "SnapshotName": &spelling }),
                )
                .await;
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (FAULT_STATUS, "SnapshotAlreadyExistsFault"),
                    "case {case:?}: a name already taken must be refused, got {status} \
                     with {body}"
                );
                let sentence = error_message(&body, &case);
                assert_eq!(
                    sentence, SNAPSHOT_ALREADY_EXISTS,
                    "case {case:?}: the refusal must be the service's fixed sentence, got \
                     {body}"
                );
                sentences.push(sentence);
            }
        }
    }
    // The sentence has NO variable part: every row above, whatever name it carried, was
    // refused in the identical words.
    sentences.sort();
    sentences.dedup();
    assert_eq!(
        sentences.len(),
        1,
        "case {case:?}: the refusal must interpolate nothing of the request, got \
         {sentences:?}"
    );

    // And a refused call persisted nothing: the store holds exactly the snapshots the
    // accepted calls took.
    let listed = ok(
        &router,
        "DescribeSnapshots",
        &json!({ "MaxResults": 50 }),
        case,
    )
    .await;
    let mut names: Vec<String> = listed["Snapshots"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected Snapshots in {listed}"))
        .iter()
        .map(|snapshot| snapshot["Name"].as_str().unwrap_or_default().to_string())
        .collect();
    names.sort();
    let mut expected: Vec<String> = taken.to_vec();
    expected.sort();
    assert_eq!(
        names, expected,
        "case {case:?}: a refused call takes no snapshot, got {listed}"
    );
}
