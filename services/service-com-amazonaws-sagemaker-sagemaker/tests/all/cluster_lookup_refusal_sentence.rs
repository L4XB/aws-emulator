// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the SENTENCE every HyperPod cluster lookup states when the
//! identifier a request addresses the cluster by resolves to no cluster of the account.
//!
//! RULE: a refusal of a HyperPod cluster this account does not hold carries the sentence the
//! lookup that answered words it in, under the modelled not-found code (`ResourceNotFound`,
//! HTTP 400, the only error these operations model: smithy_query query="operation"
//! operation="DescribeCluster,AttachClusterNodeVolume"). WHICH lookup answered is decided by
//! the FORM the identifier arrived in and by WHAT the operation's subject is: an ARN handed to
//! an operation addressed to the cluster resource is resolved by the cluster lookup that states
//! its own class in front of the condition — `ClusterNotExistsException: Specified cluster not
//! found`, echoing the ARN nowhere; the node-inventory LISTING, whose subject is the nodes and
//! which resolves the identifier only to reach them, states the condition alone; and a NAME is
//! resolved in the control plane's own directory, which answers
//! `Cluster with name <identifier> not found`, the identifier as the request sent it and no
//! class at all. Neither sentence varies with what else the account holds, which is the
//! `cluster_directory_refusal_class` suite's table.
//!
//! Why it matters on the wire: SageMaker reuses the one code `ResourceNotFound` for every
//! missing subject, so a client tells "no such cluster" from "no such node" by the MESSAGE. A
//! sentence framed differently from the one the service states matches neither an equality nor
//! a prefix test, so such a client falls through to generic error handling, and the wrong text
//! reaches user-facing error output.
//!
//! The rows span what the rule generalises over: the operation resolving the identifier (every
//! implemented one whose subject is the cluster, plus the node-volume attachment, which is
//! handed an ARN and nothing else), the identifier's FORM, and — within the ARN form — the
//! partition, the Region, the account and the shape of the 12-character cluster id, none of
//! which the sentence may vary with.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! on the harness the `inference_deployment_lifecycle` suite stands up, and the held cluster
//! comes from the node suites' own fixture, which polls for the CONDITION the clock owes
//! rather than waiting a span out.

use serde_json::{json, Value};

use crate::hyperpod_cluster_node_replacement::in_service_cluster;
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The region every call below signs for.
const REGION: &str = "us-east-1";

/// The name of the cluster the account DOES hold throughout, so every refusal below is about
/// the identifier it carried and not about an empty store.
const HELD: &str = "hyperpod-held";

/// The whole sentence a cluster lookup handed an ARN states: the lookup's own class, a colon
/// and a space, then the condition. Spelled out here rather than read off the crate under
/// test, so the rows assert the wording AWS uses.
pub(crate) const ARN_CLUSTER_NOT_FOUND: &str =
    "ClusterNotExistsException: Specified cluster not found";

/// The condition alone, which is the whole message where the cluster is merely a request
/// PARAMETER of an operation that models no not-found of its own, and the sentence the
/// node-inventory listing states for the ARN form
/// ([`NODE_INVENTORY_LISTING`], [`arn_cluster_sentence`]).
pub(crate) const CLUSTER_NOT_FOUND: &str = "Specified cluster not found";

/// The operation whose subject is a cluster's NODE INVENTORY rather than the cluster resource:
/// it resolves the identifier only to reach the nodes it reports.
pub(crate) const NODE_INVENTORY_LISTING: &str = "ListClusterNodes";

/// The sentence `operation` states for an ARN this account holds no cluster for: the condition
/// alone from the node-inventory listing, and the ARN lookup's own class in front of it from
/// every operation addressed to the cluster resource itself.
pub(crate) fn arn_cluster_sentence(operation: &str) -> &'static str {
    match operation == NODE_INVENTORY_LISTING {
        true => CLUSTER_NOT_FOUND,
        false => ARN_CLUSTER_NOT_FOUND,
    }
}

/// The sentence the NODE lookup states, which the cluster sentence has to stay distinct from.
pub(crate) const CLUSTER_NODE_NOT_FOUND: &str = "Specified cluster node not found";

/// A well-formed `VolumeId` (pattern `^vol-[a-f0-9]{8}(?:[a-f0-9]{9})?$`).
const VOLUME: &str = "vol-0123456789abcdef0";

/// Every implemented operation that resolves a HyperPod cluster IDENTIFIER, with the body each
/// takes for `identifier`: the four whose subject is the cluster itself, the four node-batch
/// operations (each carrying the smallest well-formed work item it models, so the cluster is
/// the only thing the request can miss on) and the node-volume attachment, whose required
/// `ClusterArn` admits the ARN form alone.
///
/// A body is built only when the identifier's form fits the member: `AttachClusterNodeVolume`
/// takes a `ClusterArn` (pattern `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/`
/// `[a-z0-9]{12}$`, smithy_query query="operation" operation="AttachClusterNodeVolume"), so a
/// name is not a request it can carry.
pub(crate) fn cluster_operations(identifier: &str) -> Vec<(&'static str, Value)> {
    let mut operations: Vec<(&'static str, Value)> = vec![
        ("DescribeCluster", json!({ "ClusterName": identifier })),
        ("DeleteCluster", json!({ "ClusterName": identifier })),
        ("ListClusterNodes", json!({ "ClusterName": identifier })),
        (
            "BatchAddClusterNodes",
            json!({
                "ClusterName": identifier,
                "NodesToAdd": [{ "InstanceGroupName": "workers", "IncrementTargetCountBy": 1 }],
            }),
        ),
        (
            "BatchDeleteClusterNodes",
            json!({ "ClusterName": identifier, "NodeIds": ["i-0abcdef1"] }),
        ),
        (
            "BatchRebootClusterNodes",
            json!({ "ClusterName": identifier, "NodeIds": ["i-0abcdef1"] }),
        ),
        (
            "BatchReplaceClusterNodes",
            json!({ "ClusterName": identifier, "NodeIds": ["i-0abcdef1"] }),
        ),
    ];
    if identifier.starts_with("arn:") {
        operations.push((
            "AttachClusterNodeVolume",
            json!({
                "ClusterArn": identifier,
                "NodeId": "i-00000000",
                "VolumeId": VOLUME,
            }),
        ));
    }
    operations
}

/// Assert `operation` refused `body` with the modelled not-found carrying exactly `expected`,
/// and that the sentence never repeats the error CODE, which travels in the response's
/// error-code field.
pub(crate) async fn assert_refused(emulator: &Emulator, case: &str, operation: &str, body: &Value, expected: &str) {
    let (status, refused) = emulator.call(operation, body).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFound"),
        "case {case}/{operation}: expected 400 ResourceNotFound, got {status} with {refused}"
    );
    let reported = message(&refused);
    assert_eq!(
        reported, expected,
        "case {case}/{operation}: expected {expected:?}, got {reported:?}"
    );
    assert!(
        !reported.contains("ResourceNotFound"),
        "case {case}/{operation}: the sentence repeats no error code, got {reported:?}"
    );
    assert!(
        !reported.ends_with('.'),
        "case {case}/{operation}: the sentence carries no trailing period, got {reported:?}"
    );
}

/// THE RULE for the ARN form: whatever partition, Region, account or cluster id a well-formed
/// `ClusterArn` carries, and whichever operation resolves it, a cluster this account does not
/// hold is the modelled not-found carrying the ARN lookup's own sentence.
#[tokio::test]
async fn an_arn_naming_no_cluster_is_refused_the_arn_lookups_sentence() {
    let emulator = Emulator::new();
    let (held_arn, _nodes) = in_service_cluster(&emulator, HELD, &[("workers", "ml.m5.large", 1)]).await;

    // Rows differ along every part of the ARN the pattern leaves free — the partition
    // (`arn:aws[a-z\-]*`), the Region (`[a-z0-9\-]*`), the account (`[0-9]{12}`) and the
    // 12-character cluster id (`[a-z0-9]{12}`) — none of which the sentence may vary with.
    let rows: Vec<(&str, String)> = vec![
        (
            "an id nothing holds",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/0a1b2c3d4e5f"),
        ),
        (
            "an all-digit id",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/000000000000"),
        ),
        (
            "an all-letter id",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/abcdefabcdef"),
        ),
        (
            "an ARN of another Region",
            format!("arn:aws:sagemaker:eu-west-1:{ACCOUNT}:cluster/abcdef012345"),
        ),
        (
            "an ARN of another account",
            format!("arn:aws:sagemaker:{REGION}:210987654321:cluster/9f8e7d6c5b4a"),
        ),
        (
            "an ARN of another partition",
            format!("arn:aws-us-gov:sagemaker:us-gov-west-1:{ACCOUNT}:cluster/beefbeefbeef"),
        ),
    ];

    for (case, identifier) in rows {
        for (operation, body) in cluster_operations(&identifier) {
            assert_refused(
                &emulator,
                case,
                operation,
                &body,
                arn_cluster_sentence(operation),
            )
            .await;
        }
    }

    // The cluster the account DOES hold is still served by either form of its identifier, so
    // the refusals above are the identifier failing to resolve and not the lookup refusing
    // everything — and nothing above deleted it.
    for identifier in [HELD.to_string(), held_arn.clone()] {
        let described = emulator
            .ok("DescribeCluster", &json!({ "ClusterName": identifier }))
            .await;
        assert_eq!(
            str_field(&described, "ClusterArn"),
            held_arn,
            "case the held cluster by {identifier:?}: it must be served, got {described}"
        );
    }
}

/// THE RULE for the NAME form: the same lookups answer the identifier the request carried,
/// unquoted and with no closing period — and with no class name in front of that sentence
/// either.
#[tokio::test]
async fn a_name_naming_no_cluster_is_refused_naming_the_requested_identifier() {
    let emulator = Emulator::new();
    let (_held_arn, _nodes) = in_service_cluster(&emulator, HELD, &[("workers", "ml.m5.large", 1)]).await;

    // Rows differ along the name's shape: `ClusterName` is `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`
    // (smithy_query query="operation" operation="DescribeCluster"), so the shortest name, the
    // longest one, a digit-leading one, a mixed-case one and a near miss of the held cluster.
    let longest = format!("c{}", "a".repeat(62));
    let rows: Vec<(&str, String)> = vec![
        ("the shortest name", "c".to_string()),
        ("the longest name", longest),
        ("a digit-leading name", "9thcluster".to_string()),
        ("a mixed-case name", "Absent-Cluster-9".to_string()),
        ("a near miss of the held cluster", format!("{HELD}s")),
    ];

    for (case, identifier) in rows {
        let expected = format!("Cluster with name {identifier} not found");
        for (operation, body) in cluster_operations(&identifier) {
            assert_refused(&emulator, case, operation, &body, &expected).await;
        }
    }
}

/// THE RULE's point: the cluster sentence and the node sentence are DIFFERENT, so one request
/// of the node-volume attachment tells a caller which half of its reference was unresolvable.
#[tokio::test]
async fn the_cluster_and_the_node_halves_are_told_apart_by_their_sentences() {
    let emulator = Emulator::new();
    let (held_arn, nodes) = in_service_cluster(&emulator, HELD, &[("workers", "ml.m5.large", 1)]).await;
    let node = nodes.first().expect("the fixture's cluster holds one node").clone();
    let absent_arn = format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:cluster/0a1b2c3d4e5f");

    // Rows differ along WHICH half of the reference is unresolvable and, for the node half,
    // along the length of the unknown instance id — `ClusterNodeId` is
    // `^i-[a-f0-9]{8}(?:[a-f0-9]{9})?$`, so both forms it admits are exercised.
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the cluster half",
            json!({ "ClusterArn": &absent_arn, "NodeId": &node.instance_id, "VolumeId": VOLUME }),
            ARN_CLUSTER_NOT_FOUND,
        ),
        (
            "the node half, a short instance id",
            json!({ "ClusterArn": &held_arn, "NodeId": "i-00000000", "VolumeId": VOLUME }),
            CLUSTER_NODE_NOT_FOUND,
        ),
        (
            "the node half, a long instance id",
            json!({ "ClusterArn": &held_arn, "NodeId": "i-0000000000000000f", "VolumeId": VOLUME }),
            CLUSTER_NODE_NOT_FOUND,
        ),
    ];

    for (case, body, expected) in rows {
        assert_refused(&emulator, case, "AttachClusterNodeVolume", &body, expected).await;
    }

    assert_ne!(
        ARN_CLUSTER_NOT_FOUND, CLUSTER_NODE_NOT_FOUND,
        "case the two halves: a caller that cannot tell the sentences apart learns nothing"
    );

    // The node the cluster DOES own is still read back, so the refusals above are the
    // reference failing to resolve rather than the operation refusing everything.
    let described = emulator
        .ok(
            "DescribeClusterNode",
            &json!({ "ClusterName": HELD, "NodeId": &node.instance_id }),
        )
        .await;
    assert_eq!(
        str_field(&described["NodeDetails"], "InstanceId"),
        node.instance_id,
        "case the held node: the reader answers the node the cluster owns, got {described}"
    );
}
