// SPDX-License-Identifier: CC0-1.0

//! What `AddonHealth$issues` reports over an add-on's WHOLE life, through every
//! operation that answers an `Addon`.
//!
//! The RULE under test: **an add-on reports the health issues its own recorded state
//! carries and no others — none at all while a move is in flight, the issue of the
//! state its install settled in once it has settled, and the same list from whichever
//! operation answers it — so a healthy add-on's `issues` list is EMPTY rather than
//! carrying a condition nothing observed.** `AddonHealth$issues` is "an object
//! representing the health issues for an add-on" (`smithy_query query="shape"
//! shape="AddonHealth"`), so an entry in it is a claim about that add-on; a client
//! tells a healthy add-on from a `DEGRADED` one by that list being empty.
//!
//! What this adds to the suites beside it: `addon_install_outcome.rs` pins the state
//! an install SETTLES in for each cluster an install can run against, and
//! `marketplace_addon_install.rs` pins the issue a refused install keeps through its
//! removal. This suite follows ONE add-on from the call that installs it to the call
//! that finds it gone and asserts the issue list every one of those calls answers —
//! the create (`CREATING`), the settled read, the delete (`DELETING`) and the read
//! made inside the removal — which is where an entry nothing observed shows up.
//!
//! The rows differ along what the rule generalises over: the add-on's workload (one
//! pod per node against a replicated one), whether its cluster has compute to
//! schedule a replica onto, and therefore whether the state it settles in carries an
//! issue at all. Nothing here sleeps or measures elapsed time: every settled state is
//! reached by LOOKING AGAIN until it holds ([`read_until`]).

use service_com_amazonaws_eks_awswesleyfrontend::state::ADDON_ISSUE_INSUFFICIENT_REPLICAS;
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{create_addon, describe_addon};
use crate::nodegroup_lifecycle::{create_nodegroup_in, minimal_request as nodegroup_request};
use crate::wire::{call, emulator, encode_label, error_code, read_until};

/// The Region every request of this suite is signed for — the one the shared add-on
/// helpers use.
const REGION: &str = "us-west-2";

/// The status the call that accepts an install answers with.
const CREATING: &str = "CREATING";

/// The status the call that accepts a removal answers with, and the one every read
/// made while that removal runs answers with.
const DELETING: &str = "DELETING";

/// The `AddonIssueCode`s an add-on reports, in the order it reports them.
fn health_codes(addon: &serde_json::Value) -> Vec<String> {
    addon["health"]["issues"]
        .as_array()
        .map(|issues| {
            issues
                .iter()
                .filter_map(|issue| issue["code"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The `health` member as it was answered, for a failure message that shows what the
/// add-on actually reported.
fn health(addon: &serde_json::Value) -> &serde_json::Value {
    &addon["health"]
}

async fn start_cluster(router: &MultiServiceRouter, name: &str) {
    let body = serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
    });
    let answer = call(router, REGION, "POST", "/clusters", &body.to_string()).await;
    assert_eq!(
        answer.status, 200,
        "setup CreateCluster {name:?}: got {answer:?}"
    );
}

/// Wait for one cluster to report `ACTIVE` by reading it again, which is when an
/// add-on installed on it settles against the compute it holds.
async fn wait_for_cluster_active(router: &MultiServiceRouter, name: &str) {
    let path = format!("/clusters/{}", encode_label(name));
    read_until(
        name,
        "the cluster an add-on is installed on to report ACTIVE",
        || call(router, REGION, "GET", &path, ""),
        |answer| answer.body["cluster"]["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
}

/// Give one cluster a managed node group at the default scaling size: compute a pod
/// of any namespace can be scheduled onto.
async fn add_nodes(router: &MultiServiceRouter, cluster: &str) {
    let created = create_nodegroup_in(router, REGION, cluster, &nodegroup_request("nodes")).await;
    assert_eq!(
        created.status, 200,
        "setup CreateNodegroup on {cluster:?}: got {created:?}"
    );
    let path = format!(
        "/clusters/{}/node-groups/nodes",
        encode_label(cluster)
    );
    read_until(
        cluster,
        "the node group the cluster was given to report ACTIVE",
        || call(router, REGION, "GET", &path, ""),
        |answer| answer.body["nodegroup"]["status"] == serde_json::json!("ACTIVE"),
    )
    .await;
}

/// Which compute the cluster of a row carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compute {
    /// One managed node group, which runs a pod of any namespace.
    Nodes,
    /// No node group and no Fargate profile: nothing to schedule a pod onto.
    None,
}

impl Compute {
    /// The cluster a row with this compute installs onto, so the rows sharing
    /// compute share one cluster.
    fn cluster(self) -> &'static str {
        match self {
            Compute::Nodes => "addon-health-with-compute",
            Compute::None => "addon-health-without-compute",
        }
    }
}

struct Row {
    case: &'static str,
    compute: Compute,
    addon: &'static str,
    /// The status the install settles in on that cluster.
    settled_status: &'static str,
    /// The `AddonIssueCode`s the state it settles in carries — EMPTY for an add-on
    /// whose install ran and whose pods its cluster can place.
    settled_codes: Vec<&'static str>,
}

/// RULE: every call that answers an add-on reports the issue list that add-on's own
/// state carries — empty for a healthy install, the settled state's issue for one
/// that is not healthy — from the install to the removal.
#[tokio::test]
async fn every_call_that_answers_an_addon_reports_the_issues_its_state_carries() {
    let router = emulator();

    // The rows differ along the add-on's workload and the compute its cluster holds,
    // which together decide whether the state it settles in carries an issue.
    let rows = vec![
        Row {
            case: "a replicated add-on on a cluster with a node group is healthy",
            compute: Compute::Nodes,
            addon: "coredns",
            settled_status: "ACTIVE",
            settled_codes: vec![],
        },
        Row {
            // A row the issue did not cite, to show the rule is not keyed to one
            // add-on: `metrics-server` is published by the same catalog as a
            // replicated workload.
            case: "another replicated add-on on the cluster with a node group",
            compute: Compute::Nodes,
            addon: "metrics-server",
            settled_status: "ACTIVE",
            settled_codes: vec![],
        },
        Row {
            case: "a per-node add-on on a cluster with a node group",
            compute: Compute::Nodes,
            addon: "vpc-cni",
            settled_status: "ACTIVE",
            settled_codes: vec![],
        },
        Row {
            case: "a per-node add-on has no replica to place, so no compute is no problem",
            compute: Compute::None,
            addon: "vpc-cni",
            settled_status: "ACTIVE",
            settled_codes: vec![],
        },
        Row {
            // The contrast that says the list is DERIVED rather than always empty:
            // the one state of this table that carries an issue reports it, and
            // reports it from every call below.
            case: "a replicated add-on with nowhere to schedule its replica",
            compute: Compute::None,
            addon: "coredns",
            settled_status: "DEGRADED",
            settled_codes: vec![ADDON_ISSUE_INSUFFICIENT_REPLICAS],
        },
    ];

    // Both clusters are started before either is waited for, so the suite waits out
    // one activation rather than one per cluster.
    let mut clusters: Vec<Compute> = Vec::new();
    for row in &rows {
        if !clusters.contains(&row.compute) {
            clusters.push(row.compute);
            start_cluster(&router, row.compute.cluster()).await;
        }
    }
    for compute in &clusters {
        wait_for_cluster_active(&router, compute.cluster()).await;
    }
    add_nodes(&router, Compute::Nodes.cluster()).await;

    for row in &rows {
        let cluster = row.compute.cluster();
        let expected: Vec<String> = row
            .settled_codes
            .iter()
            .map(|code| (*code).to_string())
            .collect();

        // THE INSTALL is asynchronous, and nothing has been observed of the add-on
        // in the cluster yet: the call that accepts it reports the move running and
        // NO issue at all.
        let created = create_addon(
            &router,
            cluster,
            &serde_json::json!({ "addonName": row.addon }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateAddon, got {created:?}",
            row.case
        );
        assert_eq!(
            created.addon()["status"],
            serde_json::json!(CREATING),
            "case {:?}: the call that accepted the install reports {CREATING}, got {:?}",
            row.case,
            created.addon()["status"]
        );
        assert!(
            health_codes(created.addon()).is_empty(),
            "case {:?}: an install still running reports no issue, got {:?}",
            row.case,
            health(created.addon())
        );

        // THE SETTLED STATE, reached by reading again: the status its install was
        // owed, with the issues that state carries and no others.
        let settled = read_until(
            row.case,
            "the install to settle",
            || describe_addon(&router, cluster, row.addon),
            |answer| answer.addon()["status"] != serde_json::json!(CREATING),
        )
        .await;
        assert_eq!(
            (
                settled.addon()["status"].as_str().unwrap_or_default(),
                health_codes(settled.addon()).as_slice(),
            ),
            (row.settled_status, expected.as_slice()),
            "case {:?}: expected ({:?}, {:?}) from the settled read, got ({:?}, {:?})",
            row.case,
            row.settled_status,
            row.settled_codes,
            settled.addon()["status"],
            health(settled.addon())
        );
        // EVERY read answers the same list: it is the record's, not the read's.
        let again = describe_addon(&router, cluster, row.addon).await;
        assert_eq!(
            health_codes(again.addon()),
            expected,
            "case {:?}: a second read answers the same issues, got {:?}",
            row.case,
            health(again.addon())
        );
    }

    for row in &rows {
        let cluster = row.compute.cluster();
        let expected: Vec<String> = row
            .settled_codes
            .iter()
            .map(|code| (*code).to_string())
            .collect();

        // THE REMOVAL. The call that accepts it answers the add-on it is taking off
        // the cluster — the record that left, with the issues that record carried.
        let deleted = delete_addon(&router, cluster, row.addon, None).await;
        assert_eq!(
            (
                deleted.status,
                deleted.addon()["status"].as_str().unwrap_or_default(),
                health_codes(deleted.addon()).as_slice(),
            ),
            (200, DELETING, expected.as_slice()),
            "case {:?}: expected (200, {DELETING:?}, {:?}) from DeleteAddon, got {deleted:?}",
            row.case,
            row.settled_codes
        );

        // And the removal is asynchronous, so the read a client makes straight after
        // that call still finds the add-on — in DELETING, reporting the same issues.
        let deleting = describe_addon(&router, cluster, row.addon).await;
        assert_eq!(
            (
                deleting.status,
                deleting.addon()["status"].as_str().unwrap_or_default(),
                health_codes(deleting.addon()).as_slice(),
            ),
            (200, DELETING, expected.as_slice()),
            "case {:?}: expected (200, {DELETING:?}, {:?}) from the read inside the removal, \
             got {deleting:?}",
            row.case,
            row.settled_codes
        );
    }

    // And once the clock has finished each removal the add-on is no longer an add-on
    // of its cluster — reached by reading again, never by waiting a span out.
    for row in &rows {
        let cluster = row.compute.cluster();
        let gone = read_until(
            row.case,
            "the removal to finish",
            || describe_addon(&router, cluster, row.addon),
            |answer| answer.status != 200,
        )
        .await;
        assert_eq!(
            (gone.status, error_code(&gone).as_str()),
            (404, "ResourceNotFoundException"),
            "case {:?}: a removed add-on is gone, got {gone:?}",
            row.case
        );
    }
}
