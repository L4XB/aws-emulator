// SPDX-License-Identifier: CC0-1.0

//! WHICH words the replicator-keyed routes of Amazon MSK state a reference they resolve no
//! replicator for in, driven over the SEQUENCES that empty the registry rather than over
//! hand-written ARNs alone, and read where a client reads them: over the same
//! `MultiServiceRouter` the emulator serves from (the shared `kafka_harness`).
//!
//! RULE: a well-formed replicator reference this endpoint resolves no replicator for is HTTP
//! 404 `NotFoundException` naming `replicatorArn` — the wire name of the required
//! `@httpLabel` `ReplicatorArn` that `GET /replication/v1/replicators/{ReplicatorArn}` and
//! `DELETE /replication/v1/replicators/{ReplicatorArn}` both bind — in `invalidParameter`
//! (`NotFoundException$InvalidParameter`, "The parameter that caused the error"), whose WHOLE
//! message is the service's one fixed absence sentence stated behind the
//! `Invalid parameter <member>: ` framing the replication plane puts in front of what it
//! refuses about one of its own parameters. The wording follows the SURFACE that refused and
//! the member that carried the reference: never HOW the endpoint came to resolve nothing, and
//! never anything else the request carries or any call that came before it.
//!
//! The rows differ along what the rule generalises over: the way the registry came to hold
//! nothing under the ARN (one this endpoint never minted, and one it minted here and
//! released), whether a call that was REFUSED against that same ARN came first (a refusal
//! resolves nothing and so leaves the registry exactly as it found it), the route that
//! resolves the reference (the reader's own and the delete), and whether the delete quotes a
//! `currentVersion` beside it.
//!
//! The edge rows are the two surfaces that word the same condition differently: the CLUSTER
//! plane, handed a reference of its OWN kind that resolves to nothing, which states the
//! service's absence sentence bare and names its own member, and `UpdateReplicationInfo`, which reports no absence of its own — it changes a replication
//! under a version the caller quotes, so an ARN resolving to nothing leaves that quoted token
//! naming no version of anything and the call is refused about the version parameter instead.
//!
//! Asserting the WHOLE message against text written out here is also what pins "no part of
//! the request reaches the refusal": a message equal to the fixed one carries none of the ARN
//! under test.

use serde_json::json;

use crate::kafka_harness::{pct, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// The status and wire code the model gives the shape this condition is reported as.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_CODE: &str = "NotFoundException";

/// The sentence this service states about a resource it holds nothing for, written out here
/// rather than imported from the service, so an assertion cannot agree with a constant that is
/// wrong (the apostrophe is U+2019, the TYPOGRAPHIC one, as the service writes it).
const ABSENT_SENTENCE: &str = "The requested resource doesn\u{2019}t exist.";

/// The framing the replication plane states what it refuses about one of its own parameters
/// behind.
const PARAMETER_FAULT_FRAMING: &str = "Invalid parameter";

/// The wire name of the member every replicator operation carries its target's ARN in.
const REPLICATOR_ARN_MEMBER: &str = "replicatorArn";

/// The wire name of the member a cluster-keyed reader carries its target's ARN in.
const CLUSTER_ARN_MEMBER: &str = "clusterArn";

/// The wire name of the member a replicator call quotes the version it is changing from in.
const CURRENT_VERSION_MEMBER: &str = "currentVersion";

/// A `CurrentVersion` of the shape this service mints (`K` and thirteen upper-case
/// alphanumerics), for the rows that quote one beside the reference — which is never what an
/// unresolvable reference is answered about.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of the
/// resource within the registry.
const ISSUED_IDENTIFIER: &str = "7c6d5e4f-3a2b-4c5d-9a8b-4d8c1f7a2b3e-1";

/// The service-execution role a `CreateReplicator` request passes.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/msk-replicator";

/// The WHOLE message the replicator-keyed routes state an unresolvable reference in: the
/// service's absence sentence behind this plane's framing of the parameter at fault, which
/// `invalidParameter` names as well.
fn framed_absence() -> String {
    format!("{PARAMETER_FAULT_FRAMING} {REPLICATOR_ARN_MEMBER}: {ABSENT_SENTENCE}")
}

/// A replicator ARN of this endpoint's Region and account, in the form this service mints.
fn replicator_arn(name: &str, identifier: &str) -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:replicator/{name}/{identifier}")
}

/// The path both replicator-keyed routes bind the reference on.
fn replicator_uri(arn: &str) -> String {
    format!("/replication/v1/replicators/{}", pct(arn))
}

/// Mint a replicator spanning `source` and `target`, and hand back its ARN.
async fn create_replicator(emulator: &Emulator, name: &str, source: &str, target: &str) -> String {
    let reply = emulator
        .call(
            "POST",
            "/replication/v1/replicators",
            Some(json!({
                "replicatorName": name,
                "serviceExecutionRoleArn": ROLE_ARN,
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
        reply.status, 200,
        "case {name:?}: expected CreateReplicator to return 200, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/replicatorArn")
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: CreateReplicator reported no replicatorArn"))
        .to_string()
}

/// `PUT /replication/v1/replicators/{ReplicatorArn}/replication-info` naming both ends of the
/// replication, so the body is well formed and the reference is what the call turns on.
async fn update_replication_info(
    emulator: &Emulator,
    arn: &str,
    source: &str,
    target: &str,
) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("{}/replication-info", replicator_uri(arn)),
            Some(json!({
                "currentVersion": VERSION_TOKEN,
                "sourceKafkaClusterArn": source,
                "targetKafkaClusterArn": target,
                // Every member of the update structure, which the model marks required.
                "topicReplication": {
                    "topicsToReplicate": [".*"],
                    "topicsToExclude": [],
                    "detectAndCopyNewTopics": true,
                    "copyTopicConfigurations": true,
                    "copyAccessControlListsForTopics": false,
                },
            })),
        )
        .await
}

/// Assert `reply` reported the absence the rule calls for: the status and class the model
/// gives the shape, [`framed_absence`] as the WHOLE message with the service's bare sentence
/// intact at its end, `replicatorArn` in `invalidParameter`, and no part of `arn` anywhere in
/// the text.
fn assert_framed_absence(reply: &Reply, case: &str, arn: &str) {
    let expected = framed_absence();
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (NOT_FOUND_STATUS, NOT_FOUND_CODE, expected.as_str()),
        "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND_CODE} {expected:?}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(REPLICATOR_ARN_MEMBER),
        "case {case:?}: expected the refusal to name {REPLICATOR_ARN_MEMBER:?} at fault, got {}",
        reply.body
    );
    assert!(
        reply.error_message().ends_with(ABSENT_SENTENCE),
        "case {case:?}: expected the service's absence sentence {ABSENT_SENTENCE:?} intact behind \
         the {PARAMETER_FAULT_FRAMING:?} framing, got {:?}",
        reply.error_message()
    );
    assert!(
        !reply.error_message().contains(arn),
        "case {case:?}: the message carries no part of the request, got {:?}",
        reply.error_message()
    );
}

/// Drive every replicator-keyed route that resolves a reference on its own path against `arn`
/// and assert each states the one wording.
async fn assert_every_route_states_the_framed_sentence(emulator: &Emulator, case: &str, arn: &str) {
    let uri = replicator_uri(arn);
    let routes: [(&str, &str, String); 3] = [
        ("DescribeReplicator", "GET", uri.clone()),
        ("DeleteReplicator", "DELETE", uri.clone()),
        (
            "DeleteReplicator quoting a currentVersion",
            "DELETE",
            format!("{uri}?{CURRENT_VERSION_MEMBER}={VERSION_TOKEN}"),
        ),
    ];
    for (operation, method, uri) in &routes {
        let reply = emulator.call(method, uri, None).await;
        assert_framed_absence(&reply, &format!("{case} / {operation}"), arn);
    }
}

/// RULE: however the registry came to hold no replicator under a well-formed reference — never
/// minted, or minted here and released — and whether or not a call refused against that same
/// reference came first, every replicator-keyed route states the service's absence sentence
/// behind this surface's framing of `replicatorArn`, which it names in the attribution too.
/// The cluster plane states that same sentence bare, so the framing belongs to the replication
/// plane and not to the sentence.
#[tokio::test]
async fn a_replicator_reference_that_resolves_to_nothing_is_framed_however_it_came_to() {
    let emulator = Emulator::new();
    let source = emulator
        .create_ok(&ClusterRequest::named("absence-sequence-source"))
        .await;
    let target = emulator
        .create_ok(&ClusterRequest::named("absence-sequence-target"))
        .await;

    // The two ways this endpoint comes to resolve no replicator under a well-formed ARN.
    let never_minted = replicator_arn("never-minted", ISSUED_IDENTIFIER);
    let released = create_replicator(&emulator, "absence-sequence-released", &source, &target).await;
    let release = emulator
        .call("DELETE", &replicator_uri(&released), None)
        .await;
    assert_eq!(
        release.status,
        200,
        "case \"release the minted replicator\": expected 200, got {} {}",
        release.status,
        release.body
    );

    let rows: [(&str, &str); 2] = [
        ("a reference this endpoint never minted", never_minted.as_str()),
        ("a replicator this endpoint minted and released", released.as_str()),
    ];

    for (case, arn) in &rows {
        assert_every_route_states_the_framed_sentence(&emulator, case, arn).await;

        // The other axis: a call REFUSED against the same reference resolves nothing, so it
        // leaves the registry as it found it and the routes state the very same wording after
        // it. The refusal itself is the EDGE of the rule: this operation reports no absence of
        // its own, and names the version it could not read instead.
        let refused = update_replication_info(&emulator, arn, &source, &target).await;
        let expected = format!("{PARAMETER_FAULT_FRAMING} {CURRENT_VERSION_MEMBER}.");
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (400, "BadRequestException", expected.as_str()),
            "case {case:?}: expected the update of an unresolvable reference to be refused \
             400 BadRequestException {expected:?}, got {} {}",
            refused.status,
            refused.body
        );
        assert_every_route_states_the_framed_sentence(
            &emulator,
            &format!("{case}, after a refused UpdateReplicationInfo"),
            arn,
        )
        .await;
    }

    // The other edge: the CLUSTER plane, handed a reference of its own kind that resolves to
    // nothing, reports the absence in the service's sentence BARE, naming the member IT carries
    // — so the framing belongs to the replication plane and not to the sentence.
    let absent_cluster =
        format!("arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-minted/{ISSUED_IDENTIFIER}");
    let bare = emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}", pct(&absent_cluster)),
            None,
        )
        .await;
    assert_eq!(
        (bare.status, bare.error_code(), bare.error_message()),
        (NOT_FOUND_STATUS, NOT_FOUND_CODE, ABSENT_SENTENCE),
        "case \"the cluster plane on a reference of its own kind\": expected \
         {NOT_FOUND_STATUS} {NOT_FOUND_CODE} {ABSENT_SENTENCE:?}, got {} {}",
        bare.status,
        bare.body
    );
    assert_eq!(
        bare.at("/invalidParameter").as_str(),
        Some(CLUSTER_ARN_MEMBER),
        "case \"the cluster plane on a reference of its own kind\": expected the refusal to \
         name {CLUSTER_ARN_MEMBER:?} at fault, got {}",
        bare.body
    );
}
