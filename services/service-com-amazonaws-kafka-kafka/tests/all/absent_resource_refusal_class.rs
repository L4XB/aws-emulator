// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal Amazon MSK answers a reference this endpoint resolves no resource
//! for, driven end to end over the same `MultiServiceRouter` the emulator serves
//! from (the shared `kafka_harness`).
//!
//! Two rules, one question — what a caller is told about a resource that is not
//! there — asserted over tables rather than over one request:
//!
//! 1. A call on a cluster of the caller's OWN account is answered out of the
//!    registry, so a cluster ARN this endpoint resolves nothing under is reported as
//!    the absence it is — whichever part of the cluster the call acts on, the surface
//!    clients CONNECT TO it over included: its configuration (`UpdateConnectivity`)
//!    and the management of a client connection made over its multi-VPC private half
//!    (`RejectClientVpcConnection`) answer an absent target exactly as the cluster's
//!    own reader and every other mutation of it do, a document attached to a cluster
//!    being able to widen a grant only on a cluster that exists.
//! 2. That report is ONE answer for every resource family of this service whose
//!    reader models it: HTTP 404 `NotFoundException` whose message states the
//!    service's single fixed sentence, with the input
//!    member that carried the
//!    reference named in `invalidParameter`, the member the model declares for that
//!    attribution ("The parameter that caused the error"), and no part of the
//!    request's own value in the text. The cluster-keyed families state that
//!    sentence bare; the REPLICATOR family states it behind the framing it puts in
//!    front of every refusal it makes about a parameter of its own, naming its
//!    member there as well. (The
//!    CONFIGURATION family is the one this does not cover: its readers answer that
//!    surface's own recorded parameter refusal, which `configuration_*` suites
//!    pin.)
//!
//! The rows differ along what each rule generalises over: for rule 1, the operation
//! and the surface it acts on, crossed with the way this endpoint comes to hold no
//! cluster under the submitted ARN; for rule 2, the resource FAMILY (cluster,
//! cluster operation, channel, VPC connection, replicator), the operation that
//! resolves the reference, the HTTP method that carries it, and — on the replicator
//! family, whose wording this suite was written for — the identifier form, the
//! Region and the ACCOUNT the ARN names.

use serde_json::{json, Value};

use crate::kafka_harness::{
    pct, poll_until_active, poll_until_deleted, ClusterRequest, Emulator, Reply, REGION,
};

/// The status and wire code the service reports a resource it does not hold with,
/// written out here rather than read from the service so a drift in its own
/// constants fails this suite.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The whole message it carries (the apostrophe is U+2019, as the service writes
/// it), likewise written out.
const RESOURCE_NOT_FOUND: &str = "The requested resource doesn\u{2019}t exist.";

/// The whole message the REPLICATOR surface states that condition with: the
/// service's SAME fixed sentence behind the `Invalid parameter <member>: ` framing
/// that surface puts in front of every parameter fault it reports, so the member at
/// fault is named in the text as well as in `invalidParameter`.
const REPLICATOR_NOT_FOUND: &str =
    "Invalid parameter replicatorArn: The requested resource doesn\u{2019}t exist.";

/// The account this emulator serves, and one it does not — the rows naming the
/// second reference a resource this endpoint could hold nothing of either way.
const OWN_ACCOUNT: &str = "000000000000";
const OTHER_ACCOUNT: &str = "999999999999";

/// A Region whose endpoint is not the one the rows are served by.
const OTHER_REGION: &str = "eu-central-1";

/// A `CurrentVersion` of the shape this service mints, so a request carrying one is
/// answered about the resource it names rather than about the member's own form.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of
/// the resource within the registry.
const ISSUED_IDENTIFIER: &str = "11111111-2222-4333-8444-555555555555-1";

/// A well-formed ARN of this service naming `resource_type`/`name`/`identifier` in
/// `region` and `account` — the form this service mints, for a resource it never
/// minted.
fn kafka_arn(region: &str, account: &str, resource_type: &str, name: &str, identifier: &str) -> String {
    format!("arn:aws:kafka:{region}:{account}:{resource_type}/{name}/{identifier}")
}

/// Assert `reply` reported an absence: `expected` as the WHOLE
/// message, `member` named in `invalidParameter`, and nothing of `reference` in the text.
fn assert_reported_absent(reply: &Reply, case: &str, member: &str, reference: &str, expected: &str) {
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (NOT_FOUND_STATUS, NOT_FOUND_CODE, expected),
        "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND_CODE} {expected:?}, \
         got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(member),
        "case {case:?}: expected the refusal to name {member:?} at fault, got {}",
        reply.body
    );
    assert!(
        !reply.error_message().contains(reference),
        "case {case:?}: the message must carry no part of the request, got {:?}",
        reply.error_message()
    );
}

/// One cluster-scoped call: the operation, how the model binds it under the cluster
/// path label, and the body it carries.
struct ClusterCall {
    operation: &'static str,
    method: &'static str,
    suffix: &'static str,
    body: Option<Value>,
}

/// The calls rule 1 is driven over: the configuration of the surface clients connect
/// to a cluster over and the management of a connection made over that surface's
/// multi-VPC half, beside the mutations and reads of every other part of a cluster.
fn cluster_calls() -> Vec<ClusterCall> {
    vec![
        ClusterCall {
            operation: "UpdateConnectivity",
            method: "PUT",
            suffix: "/connectivity",
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "connectivityInfo": { "publicAccess": { "type": "DISABLED" } },
            })),
        },
        ClusterCall {
            operation: "RejectClientVpcConnection",
            method: "PUT",
            suffix: "/client-vpc-connection",
            body: Some(json!({
                "vpcConnectionArn": kafka_arn(
                    REGION,
                    OWN_ACCOUNT,
                    "vpc-connection",
                    "aaaaaaaaaaaa",
                    "ghost/vpc-0a1b2c3d",
                ),
            })),
        },
        ClusterCall {
            operation: "DescribeCluster",
            method: "GET",
            suffix: "",
            body: None,
        },
        ClusterCall {
            operation: "UpdateStorage",
            method: "PUT",
            suffix: "/storage",
            body: Some(json!({ "currentVersion": VERSION_TOKEN, "volumeSizeGB": 200 })),
        },
        ClusterCall {
            operation: "UpdateBrokerType",
            method: "PUT",
            suffix: "/nodes/type",
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "targetInstanceType": "kafka.m5.xlarge",
            })),
        },
        ClusterCall {
            operation: "ListClusterOperations",
            method: "GET",
            suffix: "/operations",
            body: None,
        },
    ]
}

/// RULE 1: for one and the same absent target, the reported absence is the answer
/// every cluster-scoped call gives — the cluster's connectivity surface among them.
#[tokio::test]
async fn the_refusal_for_an_absent_cluster_is_the_absence_on_every_surface() {
    let emulator = Emulator::new();
    // A cluster this endpoint really holds, so the rows are answers about the
    // target they name rather than about a service refusing everything, and so the
    // "another region" row addresses a cluster that does exist somewhere.
    let live = emulator
        .create_ok(&ClusterRequest::named("refusal-class-live"))
        .await;
    poll_until_active(&emulator, &live, "the created cluster").await;

    // A cluster created and then DELETED: this endpoint holds no cluster under its
    // ARN any more, which the rules cover exactly as a name never created.
    let deleted = emulator
        .create_ok(&ClusterRequest::named("refusal-class-deleted"))
        .await;
    let deleted_version = poll_until_active(&emulator, &deleted, "the cluster to delete").await;
    let removed = emulator
        .call(
            "DELETE",
            &format!(
                "/v1/clusters/{}?currentVersion={}",
                pct(&deleted),
                deleted_version
            ),
            None,
        )
        .await;
    assert_eq!(
        removed.status, 200,
        "case \"deleted\": expected DeleteCluster to be accepted, got {} {}",
        removed.status, removed.body
    );
    // The delete is asynchronous: the cluster stays resolvable in `DELETING` until
    // the clock owes its removal, so the absence the rows below are about is
    // waited for rather than assumed.
    poll_until_deleted(&emulator, &deleted, "deleted").await;

    // Every way this endpoint comes to hold no cluster under a well-formed cluster
    // ARN, as `(case, ARN, the endpoint's region)`.
    let targets: Vec<(&str, String, &str)> = vec![
        (
            "never-created",
            kafka_arn(
                REGION,
                OWN_ACCOUNT,
                "cluster",
                "refusal-class-never",
                ISSUED_IDENTIFIER,
            ),
            REGION,
        ),
        (
            "another-identifier",
            kafka_arn(
                REGION,
                OWN_ACCOUNT,
                "cluster",
                "refusal-class-never",
                "99999999-8888-4777-8666-555555555555-7",
            ),
            REGION,
        ),
        ("deleted", deleted.clone(), REGION),
        ("another-region", live.clone(), OTHER_REGION),
    ];

    for (target_case, target, region) in &targets {
        for call in cluster_calls() {
            let case = format!("{target_case}/{}", call.operation);
            let reply = emulator
                .call_in(
                    region,
                    call.method,
                    &format!("/v1/clusters/{}{}", pct(target), call.suffix),
                    call.body.clone(),
                )
                .await;
            assert_reported_absent(&reply, &case, "clusterArn", target, RESOURCE_NOT_FOUND);
        }
    }
}

/// One reference rule 2 is driven over: the family, the request that resolves it,
/// and the member its refusal must name.
struct Reference {
    case: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
    reference: String,
    /// The whole message the family's own surface states the condition with.
    message: String,
}

/// Every family, operation and ARN shape rule 2 covers.
fn references() -> Vec<Reference> {
    let mut rows: Vec<Reference> = Vec::new();

    // The REPLICATOR family, whose wording this suite was written for, across the
    // identifier form, the Region and the account the ARN names — none of which is
    // read: a reference this endpoint resolves no replicator for is one answer.
    let identifiers = [
        ("the identifier form the service mints", ISSUED_IDENTIFIER),
        (
            "a UUID with no ordinal",
            "0a1b2c3d-4e5f-4a7b-8c9d-0e1f2a3b4c5d",
        ),
        ("an identifier that is a bare word", "ghost"),
    ];
    for region in [REGION, OTHER_REGION] {
        for account in [OWN_ACCOUNT, OTHER_ACCOUNT] {
            for (identifier_case, identifier) in identifiers {
                let arn = kafka_arn(region, account, "replicator", "never-minted", identifier);
                rows.push(Reference {
                    case: format!("DescribeReplicator, {identifier_case}, {region}/{account}"),
                    method: "GET",
                    uri: format!("/replication/v1/replicators/{}", pct(&arn)),
                    body: None,
                    member: "replicatorArn",
                    reference: arn.clone(),
                    message: REPLICATOR_NOT_FOUND.to_string(),
                });
                rows.push(Reference {
                    case: format!("DeleteReplicator, {identifier_case}, {region}/{account}"),
                    method: "DELETE",
                    uri: format!("/replication/v1/replicators/{}", pct(&arn)),
                    body: None,
                    member: "replicatorArn",
                    reference: arn.clone(),
                    message: REPLICATOR_NOT_FOUND.to_string(),
                });
                // `UpdateReplicationInfo` is NOT a row of rule 2: it addresses the
                // replicator together with the version quoted over it, so an ARN it
                // resolves nothing under leaves that version naming no version of
                // anything and the call is answered about the version parameter
                // instead. `replication_info_update` owns that rule.
            }
        }
    }

    // The other families, each answered by an operation that resolves its own kind
    // of reference, so rule 2 is the service's rather than one surface's.
    let cluster = kafka_arn(REGION, OWN_ACCOUNT, "cluster", "never-minted", ISSUED_IDENTIFIER);
    rows.push(Reference {
        case: "DescribeClusterV2 on a cluster".to_string(),
        method: "GET",
        uri: format!("/api/v2/clusters/{}", pct(&cluster)),
        body: None,
        member: "clusterArn",
        reference: cluster.clone(),
        message: RESOURCE_NOT_FOUND.to_string(),
    });
    rows.push(Reference {
        case: "DescribeChannel on a cluster".to_string(),
        method: "GET",
        uri: format!(
            "/v1/clusters/{}/channels/{}",
            pct(&cluster),
            pct(&kafka_arn(
                REGION,
                OWN_ACCOUNT,
                "channel",
                "never-minted",
                ISSUED_IDENTIFIER
            ))
        ),
        body: None,
        member: "clusterArn",
        reference: cluster.clone(),
        message: RESOURCE_NOT_FOUND.to_string(),
    });
    let operation_arn = format!(
        "arn:aws:kafka:{REGION}:{OWN_ACCOUNT}:cluster-operation/never-minted/\
         {ISSUED_IDENTIFIER}/99999999-8888-4777-8666-555555555555"
    );
    rows.push(Reference {
        case: "DescribeClusterOperationV2 on a cluster operation".to_string(),
        method: "GET",
        uri: format!("/api/v2/operations/{}", pct(&operation_arn)),
        body: None,
        member: "clusterOperationArn",
        reference: operation_arn,
        message: RESOURCE_NOT_FOUND.to_string(),
    });
    let connection = format!(
        "arn:aws:kafka:{REGION}:{OWN_ACCOUNT}:vpc-connection/{OWN_ACCOUNT}/never-minted/\
         11111111-2222-4333-8444-555555555555"
    );
    rows.push(Reference {
        case: "DescribeVpcConnection on a VPC connection".to_string(),
        method: "GET",
        uri: format!("/v1/vpc-connection/{}", pct(&connection)),
        body: None,
        member: "vpcConnectionArn",
        reference: connection,
        message: RESOURCE_NOT_FOUND.to_string(),
    });

    rows
}

/// RULE 2: one sentence, one attribution member, for every family and every
/// operation that resolves a reference to nothing — the replicator surface's paths
/// included.
#[tokio::test]
async fn every_family_reports_an_unresolvable_reference_in_the_one_fixed_sentence() {
    let emulator = Emulator::new();
    let rows = references();
    assert!(
        rows.len() > 10,
        "the table must span the families and the forms, got {} rows",
        rows.len()
    );
    for row in rows {
        let reply = emulator.call(row.method, &row.uri, row.body.clone()).await;
        assert_reported_absent(&reply, &row.case, row.member, &row.reference, &row.message);
    }
}
