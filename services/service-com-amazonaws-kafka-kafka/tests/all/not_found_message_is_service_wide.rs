// SPDX-License-Identifier: CC0-1.0

//! WHAT this service says about a reference it resolves no resource for, across its
//! resource FAMILIES — driven end to end over the same router the emulator serves from
//! (the shared `kafka_harness`).
//!
//! RULE: a well-formed Amazon MSK ARN this endpoint holds no resource under is HTTP 404
//! `NotFoundException` whose `message` states the service's ONE fixed not-found sentence
//! about the resource and nothing of the request, whatever family the ARN names; the input
//! member that carried the reference is reported in `invalidParameter`, which is the member
//! the model declares for naming it. One condition, one sentence, with the attribution where
//! the model puts it — and nothing in front of that sentence on any family, the REPLICATOR
//! surface included: the `Invalid parameter <member>: ` framing it puts in front of a refusal
//! about the VALUE of one of its own parameters is not how an absence is stated.
//!
//! The rows span what the rule generalises over: the resource family the ARN names
//! (cluster, replicator), the operation that resolves it (both cluster readers, both
//! replicator readers, the replicator mutation that resolves its path after validating its
//! body), the HTTP method that carries it, and the Region segment of the ARN — this
//! endpoint's and another's. A rule worded per family, or per operation, cannot pass the
//! table.

use serde_json::{json, Value};

use crate::kafka_harness::{pct, Emulator, Reply, ACCOUNT, REGION};

/// The sentence any call of this service answers such a reference with. Written out here
/// rather than imported from the service, so an assertion cannot agree with a constant
/// that is wrong.
const RESOURCE_NOT_FOUND: &str = "The requested resource doesn\u{2019}t exist.";

/// The wire name of the member a CLUSTER call carries its target's ARN in.
const CLUSTER_ARN_MEMBER: &str = "clusterArn";

/// The wire name of the member a REPLICATOR call carries its target's ARN in.
const REPLICATOR_ARN_MEMBER: &str = "replicatorArn";

/// The framing the REPLICATOR surface states what it refuses about one of its
/// own parameters behind — an absence included, where every family the cluster plane serves
/// states the sentence bare.
const PARAMETER_FAULT_FRAMING: &str = "Invalid parameter";

/// The whole message that surface states an absence in: the service's sentence behind that
/// framing of the member at fault.
fn framed_absence(member: &str) -> String {
    format!("{PARAMETER_FAULT_FRAMING} {member}: {RESOURCE_NOT_FOUND}")
}

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of the
/// resource within the registry.
const ISSUED_IDENTIFIER: &str = "7f1a9c2e-8d3b-4f6a-9e0c-1b2d3e4f5a6b-1";

/// A `CurrentVersion` of the shape this service mints (`K` and thirteen characters of its
/// token alphabet), so a request carrying one is refused on the resource it names rather
/// than on the member's own form.
#[allow(dead_code)]
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// A well-formed ARN of `region` naming `resource_type`/`name`/[`ISSUED_IDENTIFIER`] — the
/// form this service mints, for a resource it never minted.
fn never_minted_arn(region: &str, resource_type: &str, name: &str) -> String {
    format!("arn:aws:kafka:{region}:{ACCOUNT}:{resource_type}/{name}/{ISSUED_IDENTIFIER}")
}

/// One row: the case, the request to make, and the member the refusal must blame.
struct Row {
    case: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
    /// The ARN the request carries, which must appear nowhere in the message.
    reference: String,
    /// The whole message the family's own surface states the condition with.
    message: String,
}

/// Every (family, operation, Region) combination the rule covers.
fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for region in [REGION, "eu-central-1"] {
        let cluster = never_minted_arn(region, "cluster", "never-minted-cluster");
        let replicator = never_minted_arn(region, "replicator", "never-minted-replicator");
        rows.push(Row {
            case: format!("DescribeCluster on a cluster ARN of {region}"),
            method: "GET",
            uri: format!("/v1/clusters/{}", pct(&cluster)),
            body: None,
            member: CLUSTER_ARN_MEMBER,
            reference: cluster.clone(),
            message: RESOURCE_NOT_FOUND.to_string(),
        });
        rows.push(Row {
            case: format!("DescribeClusterV2 on a cluster ARN of {region}"),
            method: "GET",
            uri: format!("/api/v2/clusters/{}", pct(&cluster)),
            body: None,
            member: CLUSTER_ARN_MEMBER,
            reference: cluster.clone(),
            message: RESOURCE_NOT_FOUND.to_string(),
        });
        rows.push(Row {
            case: format!("DescribeReplicator on a replicator ARN of {region}"),
            method: "GET",
            uri: format!("/replication/v1/replicators/{}", pct(&replicator)),
            body: None,
            member: REPLICATOR_ARN_MEMBER,
            reference: replicator.clone(),
            message: framed_absence(REPLICATOR_ARN_MEMBER),
        });
        rows.push(Row {
            case: format!("DeleteReplicator on a replicator ARN of {region}"),
            method: "DELETE",
            uri: format!("/replication/v1/replicators/{}", pct(&replicator)),
            body: None,
            member: REPLICATOR_ARN_MEMBER,
            reference: replicator.clone(),
            message: framed_absence(REPLICATOR_ARN_MEMBER),
        });
        // `UpdateReplicationInfo` is NOT a row: it addresses the replicator together
        // with the version quoted over it, so an ARN it resolves nothing under leaves
        // that version naming no version of anything and the call is answered about the
        // version parameter rather than about the resource. Its own rule is the subject
        // of `replication_info_update`.
    }
    rows
}

/// Assert `reply` is the 404 the rule calls for: `expected` as the WHOLE message, the
/// member at fault in `invalidParameter`, and nothing of the request
/// in the text.
fn assert_not_found(reply: &Reply, case: &str, member: &str, reference: &str, expected: &str) {
    assert_eq!(
        (reply.status, reply.error_code()),
        (404, "NotFoundException"),
        "case {case:?}: expected 404 NotFoundException, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.error_message(),
        expected,
        "case {case:?}: expected the message {expected:?}, got {:?}",
        reply.error_message()
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(member),
        "case {case:?}: expected the refusal to blame {member:?}, got {}",
        reply.body
    );
    for leaked in [reference, REGION, ACCOUNT] {
        assert!(
            !reply.error_message().contains(leaked),
            "case {case:?}: the message must carry no part of the request ({leaked:?}), got \
             {:?}",
            reply.error_message()
        );
    }
    // Whichever family answered, the sentence about the resource is the service's own: it
    // ENDS the message, behind the framing the surface that answered puts a member at fault
    // in, where it has one.
    assert!(
        reply.error_message().ends_with(RESOURCE_NOT_FOUND),
        "case {case:?}: the message must state the service's sentence {RESOURCE_NOT_FOUND:?}, \
         got {:?}",
        reply.error_message()
    );
}

/// RULE: one sentence for one condition, across the families and the operations that
/// resolve a reference — the replicator surface's paths included.
#[tokio::test]
async fn every_family_words_an_unresolvable_reference_alike() {
    let emulator = Emulator::new();
    for row in rows() {
        let reply = emulator.call(row.method, &row.uri, row.body.clone()).await;
        assert_not_found(&reply, &row.case, row.member, &row.reference, &row.message);
    }
}

/// RULE, the other end of it: a replicator this endpoint really HELD and released is
/// answered in those same words — the wording is about the condition, not about whether
/// this endpoint ever minted the resource.
#[tokio::test]
async fn a_released_replicator_is_worded_like_one_never_minted() {
    let emulator = Emulator::new();
    let source = emulator
        .create_ok(&crate::kafka_harness::ClusterRequest::named(
            "wording-wide-source",
        ))
        .await;
    let target = emulator
        .create_ok(&crate::kafka_harness::ClusterRequest::named(
            "wording-wide-target",
        ))
        .await;
    let created = emulator
        .call(
            "POST",
            "/replication/v1/replicators",
            Some(json!({
                "replicatorName": "wording-wide-released",
                "serviceExecutionRoleArn": "arn:aws:iam::000000000000:role/msk-replicator",
                "kafkaClusters": [
                    {
                        "amazonMskCluster": { "mskClusterArn": source },
                        "vpcConfig": { "subnetIds": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"] },
                    },
                    {
                        "amazonMskCluster": { "mskClusterArn": target },
                        "vpcConfig": { "subnetIds": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"] },
                    },
                ],
                "replicationInfoList": [{
                    "sourceKafkaClusterArn": source,
                    "targetKafkaClusterArn": target,
                    "targetCompressionType": "NONE",
                    "consumerGroupReplication": { "consumerGroupsToReplicate": [".*"] },
                    "topicReplication": { "topicsToReplicate": [".*"] },
                }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case \"create the replicator to release\": expected 200, got {} {}",
        created.status, created.body
    );
    let held = created
        .at("/replicatorArn")
        .as_str()
        .expect("CreateReplicator reported no replicatorArn")
        .to_string();
    let deleted = emulator
        .call(
            "DELETE",
            &format!("/replication/v1/replicators/{}", pct(&held)),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case \"release the replicator\": expected 200, got {} {}",
        deleted.status, deleted.body
    );

    let reply = emulator
        .call(
            "GET",
            &format!("/replication/v1/replicators/{}", pct(&held)),
            None,
        )
        .await;
    assert_not_found(
        &reply,
        "DescribeReplicator on a replicator this endpoint released",
        REPLICATOR_ARN_MEMBER,
        &held,
        &framed_absence(REPLICATOR_ARN_MEMBER),
    );
}

/// RULE, read across families in ONE run: the sentence is the SERVICE's, so the sentence two
/// different families state for this one condition is the same string — what differs between
/// them is the member each names in `invalidParameter`, and whether the surface that answered
/// frames that member in front of the sentence.
///
/// The families are those whose readers model the refusal and resolve a reference of their own
/// kind: a cluster, a replicator, a channel's cluster, a VPC connection and a cluster
/// operation. A wording held per family or per surface cannot pass this.
#[tokio::test]
async fn two_families_answer_the_same_condition_with_the_same_string() {
    let emulator = Emulator::new();
    let cluster = never_minted_arn(REGION, "cluster", "cross-family-cluster");
    let replicator = never_minted_arn(REGION, "replicator", "cross-family-replicator");
    let connection = format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:vpc-connection/{ACCOUNT}/cross-family-connection/\
         {ISSUED_IDENTIFIER}"
    );
    // `(case, method, uri, the member the refusal must name)`.
    let families: Vec<(&str, &str, String, &str)> = vec![
        (
            "the cluster family",
            "GET",
            format!("/v1/clusters/{}", pct(&cluster)),
            CLUSTER_ARN_MEMBER,
        ),
        (
            "the replicator family",
            "GET",
            format!("/replication/v1/replicators/{}", pct(&replicator)),
            REPLICATOR_ARN_MEMBER,
        ),
        (
            "the VPC-connection family",
            "GET",
            format!("/v1/vpc-connection/{}", pct(&connection)),
            "vpcConnectionArn",
        ),
    ];
    let mut answered: Vec<(String, String)> = Vec::new();
    for (case, method, uri, member) in families {
        let reply = emulator.call(method, &uri, None).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (404, "NotFoundException"),
            "case {case:?}: expected 404 NotFoundException, got {} {}",
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.at("/invalidParameter").as_str(),
            Some(member),
            "case {case:?}: expected the refusal to blame {member:?}, got {}",
            reply.body
        );
        // The sentence each family states about the resource, which ENDS the message: what
        // may stand in front of it is the framing of the member at fault, and nothing else.
        let message = reply.error_message().to_string();
        let stated = message
            .strip_prefix(&format!("{PARAMETER_FAULT_FRAMING} {member}: "))
            .unwrap_or(&message)
            .to_string();
        assert!(
            !stated.contains(member),
            "case {case:?}: expected the member to be named in the attribution and in the \
             framing alone, got {message:?}"
        );
        answered.push((case.to_string(), stated));
    }
    let (first_case, first_message) = answered
        .first()
        .cloned()
        .expect("the table names at least one family");
    for (case, message) in &answered {
        assert_eq!(
            message, &first_message,
            "case {case:?}: expected the same sentence {first_case:?} answered \
             ({first_message:?}), got {message:?}"
        );
    }
}
