// SPDX-License-Identifier: CC0-1.0

//! WHAT Amazon MSK answers a request addressed to a resource this endpoint holds
//! no record of, read where a client reads it: over the same `MultiServiceRouter`
//! the emulator serves from (the shared `kafka_harness`).
//!
//! Two rules, each asserted over a table rather than over one recorded request:
//!
//! 1. An absence is ONE answer across this service: HTTP 404 `NotFoundException`
//!    whose `message` is the service's single fixed sentence about the resource,
//!    whole, with the input member that carried the reference reported in
//!    `invalidParameter` — the member the model declares for that attribution
//!    (`NotFoundException` has exactly `invalidParameter`, "The parameter that
//!    caused the error", and `message`, "The description of the error":
//!    `smithy_query(query="shape", shape="NotFoundException")`) — and nowhere
//!    else, so no member name and no part of the request reaches the text,
//!    whichever resource family the reference named.
//! 2. The resource a request is ADDRESSED to is resolved against state before any
//!    member of its body is judged, so a request addressed to a resource this
//!    endpoint holds no record of is refused as that absence whatever defect its
//!    body carries — and the identical body against a resource the endpoint DOES
//!    hold is answered about that member instead.
//!
//! The rows differ along what each rule generalises over: for rule 1, the resource
//! FAMILY the reference names and the operation that resolves it (a cluster
//! reader, a cluster-operation reader, a VPC-connection reader, and the replicator
//! reader and delete), crossed with the member each carries its reference in; for
//! rule 2, the batch operation addressed (`BatchAssociateScramSecret` and
//! `BatchDisassociateScramSecret`), what makes the body member unusable, and
//! whether the addressed cluster resolves.
//!
//! Every expected string is written out here rather than imported from the
//! service, so an assertion cannot agree with a constant that is wrong (the
//! apostrophe is U+2019, the TYPOGRAPHIC one, as the service writes it).

use serde_json::json;

use crate::kafka_harness::{pct, poll_until_active, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// The whole message this service states about a resource it holds nothing for.
const ABSENT_SENTENCE: &str = "The requested resource doesn\u{2019}t exist.";

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of
/// the resource within the registry.
const ISSUED_IDENTIFIER: &str = "3f2a1b0c-9d8e-4f7a-8b6c-5d4e3f2a1b0c-1";

/// An MSK ARN of this account and Region naming `resource`, in the form this
/// service mints — for a resource it never minted.
fn never_minted(resource: &str) -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:{resource}/never-minted/{ISSUED_IDENTIFIER}")
}

/// A Secrets Manager secret ARN of the form `SecretArnList` carries.
fn secret_arn(name: &str) -> String {
    format!("arn:aws:secretsmanager:{REGION}:{ACCOUNT}:secret:AmazonMSK_{name}")
}

/// Assert `reply` is the absence rule 1 calls for: the status and class the model
/// gives the shape, the one sentence as the message — behind the `Invalid parameter
/// <member>: ` framing where the surface that answered has one — `member` in
/// `invalidParameter`, and no part of the request in the text.
fn assert_absent(reply: &Reply, case: &str, member: &str, reference: &str, framed: bool) {
    let expected = if framed {
        format!("Invalid parameter {member}: {ABSENT_SENTENCE}")
    } else {
        ABSENT_SENTENCE.to_string()
    };
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (404, "NotFoundException", expected.as_str()),
        "case {case:?}: expected 404 NotFoundException {expected:?}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(member),
        "case {case:?}: expected the member at fault in the attribution, got {}",
        reply.body
    );
    for leaked in [reference, REGION, ACCOUNT] {
        assert!(
            !reply.error_message().contains(leaked),
            "case {case:?}: the sentence is fixed, so {leaked:?} must not reach it, got {:?}",
            reply.error_message()
        );
    }
}

/// RULE 1: every family of this service reports a reference it resolves nothing
/// for in that one sentence, naming its own member in the attribution — and, on the
/// REPLICATION plane, in the message's own framing as well.
#[tokio::test]
async fn every_family_states_the_absence_sentence() {
    let emulator = Emulator::new();

    let cluster = never_minted("cluster");
    // A cluster-operation ARN carries the cluster's own identity and then the
    // operation's id: `cluster-operation/<name>/<cluster id>/<operation id>`, of
    // this endpoint's own account and Region, so the reference stands for work this
    // registry could have recorded and did not.
    let operation = format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster-operation/never-minted/\
         {ISSUED_IDENTIFIER}/3f2a1b0c-9d8e-4f7a-8b6c-5d4e3f2a1b0c"
    );
    let replicator = never_minted("replicator");
    let connection = format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:vpc-connection/{ACCOUNT}/never-minted/\
         3f2a1b0c-9d8e-4f7a-8b6c-5d4e3f2a1b0c"
    );

    // `(case, method, URI, the member at fault, the reference, whether the surface frames
    // the member in the message)` — one row per
    // family, including the two the issue that drove this rule did not cite (the
    // cluster-operation reader and the replicator DELETE).
    let rows: Vec<(&str, &str, String, &str, &str, bool)> = vec![
        (
            "DescribeCluster",
            "GET",
            format!("/v1/clusters/{}", pct(&cluster)),
            "clusterArn",
            cluster.as_str(),
            false,
        ),
        (
            "DescribeClusterOperation",
            "GET",
            format!("/v1/operations/{}", pct(&operation)),
            "clusterOperationArn",
            operation.as_str(),
            false,
        ),
        (
            "DescribeVpcConnection",
            "GET",
            format!("/v1/vpc-connection/{}", pct(&connection)),
            "vpcConnectionArn",
            connection.as_str(),
            false,
        ),
        (
            "DescribeReplicator",
            "GET",
            format!("/replication/v1/replicators/{}", pct(&replicator)),
            "replicatorArn",
            replicator.as_str(),
            true,
        ),
        (
            "DeleteReplicator",
            "DELETE",
            format!("/replication/v1/replicators/{}", pct(&replicator)),
            "replicatorArn",
            replicator.as_str(),
            true,
        ),
    ];

    for (case, method, uri, member, reference, framed) in &rows {
        let reply = emulator.call(method, uri, None).await;
        assert_absent(&reply, case, member, reference, *framed);
    }
}

/// RULE 2: the cluster a batch is ADDRESSED to is resolved before its body is
/// read, so a cluster this endpoint holds no record of answers whatever the body
/// carries — and the same body against a cluster the endpoint holds is answered by
/// the operation's own contract for that member.
#[tokio::test]
async fn the_addressed_cluster_answers_before_the_body_is_read() {
    let emulator = Emulator::new();
    let live = emulator
        .create_ok(&ClusterRequest {
            sasl_scram: Some(true),
            ..ClusterRequest::named("absence-order-live")
        })
        .await;
    poll_until_active(&emulator, &live, "absence-order-live").await;
    let absent = never_minted("cluster");

    // What makes the body member unusable: an entry that is no ARN at all, an ARN
    // of another service, and a Secrets Manager ARN naming no secret — crossed with
    // a usable entry beside it, so the position in the list is part of the table.
    let unusable = [
        ("free text", vec!["not-a-secrets-manager-arn".to_string()]),
        (
            "another service's ARN",
            vec!["arn:aws:s3:::a-bucket/a-key".to_string()],
        ),
        (
            "a secret ARN naming no secret",
            vec![format!(
                "arn:aws:secretsmanager:{REGION}:{ACCOUNT}:secret:"
            )],
        ),
        (
            "a usable entry before an unusable one",
            vec![
                secret_arn("absence-order-1a2b3c"),
                "arn:aws:s3:::a-bucket/a-key".to_string(),
            ],
        ),
    ];

    for (entry_case, batch) in &unusable {
        // The ASSOCIATION refuses such a batch once its cluster resolves, and the
        // DISASSOCIATION reports every entry that names no association of the
        // cluster per item — but neither reads the list at all until the cluster
        // the request addresses has resolved.
        for (operation, method, resolved_status) in [
            ("BatchAssociateScramSecret", "POST", 400u16),
            ("BatchDisassociateScramSecret", "PATCH", 200u16),
        ] {
            let case = format!("{operation} with {entry_case} against an absent cluster");
            let reply = emulator
                .call(
                    method,
                    &format!("/v1/clusters/{}/scram-secrets", pct(&absent)),
                    Some(json!({ "secretArnList": batch })),
                )
                .await;
            assert_absent(&reply, &case, "clusterArn", &absent, false);

            // The control, which is what makes the row above the ORDER rather than
            // a blanket 404: the identical body against the cluster this endpoint
            // DOES hold reaches that operation's own contract for the member.
            let case = format!("{operation} with {entry_case} against a live cluster");
            let reply = emulator
                .call(
                    method,
                    &format!("/v1/clusters/{}/scram-secrets", pct(&live)),
                    Some(json!({ "secretArnList": batch })),
                )
                .await;
            assert_eq!(
                reply.status, resolved_status,
                "case {case:?}: expected {resolved_status} once the cluster resolves, got {} {}",
                reply.status, reply.body
            );
            if resolved_status == 400 {
                assert_eq!(
                    reply.at("/invalidParameter").as_str(),
                    Some("secretArnList"),
                    "case {case:?}: expected the refusal to name secretArnList, got {}",
                    reply.body
                );
            }
        }
    }

    // And a batch that is wrong in nothing is served on that same cluster, so every
    // refusal above is about what its row carried.
    let accepted = emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/scram-secrets", pct(&live)),
            Some(json!({ "secretArnList": [secret_arn("absence-order-1a2b3c")] })),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "case \"a batch wrong in nothing\": expected it to be served, got {} {}",
        accepted.status, accepted.body
    );
}
