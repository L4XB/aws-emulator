// SPDX-License-Identifier: CC0-1.0

//! WHICH words a DELETE of Amazon MSK answers a reference it resolves no resource for, read
//! where a client reads them: over the same `MultiServiceRouter` the emulator serves from
//! (the shared `kafka_harness`).
//!
//! RULE: a reference a DELETE resolves no resource for is reported as the ABSENCE it is, and
//! this service states an absence in ONE sentence and nothing else. So
//! `DELETE /replication/v1/replicators/{ReplicatorArn}` answers a well-formed
//! replicator ARN this endpoint holds no replicator under with HTTP 404 `NotFoundException`
//! whose message states that sentence behind the `Invalid parameter <member>: ` framing the
//! replicator surface puts in front of every refusal it makes about one of its own
//! parameters, with `replicatorArn` — the wire name of the required
//! `@httpLabel` `ReplicatorArn` — named in `invalidParameter`
//! (`NotFoundException$InvalidParameter`, "The
//! parameter that caused the error") as well. The DELETEs of the cluster-keyed
//! families state that same sentence bare and name their own member, and the configuration
//! family
//! states its own sentence as a `BadRequestException`. The wording follows the CONDITION and
//! the surface that answered:
//! never the reason the reference resolves to nothing, and never anything else the request
//! carries.
//!
//! The rows differ along what the rule generalises over: HOW the endpoint comes to hold no
//! replicator under the ARN (one it never minted, and one it minted here and released — the
//! repeated delete a teardown makes), what the ARN's partition, Region, account, name and
//! identifier segments spell, which Region's endpoint answers, and whether the delete also
//! quotes a `currentVersion` beside the reference. The edge rows differ along the resource
//! FAMILY whose own delete resolves the reference.
//!
//! Asserting the WHOLE message against text written out here is also what pins "no part of
//! the request reaches the refusal": a message equal to the fixed one carries none of the ARN
//! under test.

use serde_json::json;

use crate::kafka_harness::{pct, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// The sentence Amazon MSK states about a resource it holds nothing for, written out here
/// rather than imported from the service, so an assertion cannot agree with a constant that
/// is wrong (the apostrophe is U+2019, the TYPOGRAPHIC one, as the service writes it).
const ABSENT_SENTENCE: &str = "The requested resource doesn\u{2019}t exist.";

/// The sentence the CONFIGURATION family states about a reference of its own Region that
/// resolves to nothing — a different class of refusal, written out for the same reason.
const CONFIGURATION_ABSENT_SENTENCE: &str = "Configuration ARN does not exist.";

/// The framing the replicator surface states what it refuses about the VALUE of one of its
/// own parameters behind, which an ABSENCE carries on no family of this service.
const PARAMETER_FAULT_FRAMING: &str = "Invalid parameter";

/// The wire name of the member every replicator operation carries its target's ARN in.
const REPLICATOR_ARN_MEMBER: &str = "replicatorArn";

/// The wire name of the member a cluster-keyed operation carries its target's ARN in.
const CLUSTER_ARN_MEMBER: &str = "clusterArn";

/// The wire name of the member `DeleteVpcConnection` carries its target's ARN in.
const VPC_CONNECTION_ARN_MEMBER: &str = "vpcConnectionArn";

/// The wire name of the member the configuration operations bind their `Arn` label as.
const CONFIGURATION_ARN_MEMBER: &str = "arn";

/// The wire name of the member a replicator call quotes the version it is changing from in.
const CURRENT_VERSION_MEMBER: &str = "currentVersion";

/// A `CurrentVersion` of the shape this service mints, for the rows whose delete quotes one
/// beside the reference — which is never what an unresolvable reference is answered about.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of the
/// resource within the registry.
const ISSUED_IDENTIFIER: &str = "4d8c1f7a-2b3e-4c5d-9a8b-7c6d5e4f3a2b-1";

/// An account this emulator serves nothing of, for the rows naming another account.
const OTHER_ACCOUNT: &str = "999999999999";

/// Another Region AWS publishes, for the row answered by an endpoint of its own.
const OTHER_REGION: &str = "eu-central-1";

/// The service-execution role a `CreateReplicator` request passes.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/msk-replicator";

/// An Amazon MSK ARN naming `resource`, in the form this service mints.
fn kafka_arn(partition: &str, region: &str, account: &str, resource: &str) -> String {
    format!("arn:{partition}:kafka:{region}:{account}:{resource}")
}

/// A replicator ARN of `partition`, `region` and `account` naming `name` and `identifier`.
fn replicator_arn(
    partition: &str,
    region: &str,
    account: &str,
    name: &str,
    identifier: &str,
) -> String {
    kafka_arn(
        partition,
        region,
        account,
        &format!("replicator/{name}/{identifier}"),
    )
}

/// The WHOLE message the replicator surface answers a reference it resolves no replicator for
/// with: the service's absence sentence behind that surface's framing of the parameter at
/// fault, spelled out here rather than imported. The member at fault is named in
/// `invalidParameter` as well.
fn framed_absence() -> String {
    format!("{PARAMETER_FAULT_FRAMING} {REPLICATOR_ARN_MEMBER}: {ABSENT_SENTENCE}")
}

/// `DELETE /replication/v1/replicators/{ReplicatorArn}` at `region`'s endpoint, quoting a
/// `currentVersion` beside the reference when `quotes_version`.
async fn delete_replicator(
    emulator: &Emulator,
    region: &str,
    arn: &str,
    quotes_version: bool,
) -> Reply {
    let uri = format!("/replication/v1/replicators/{}", pct(arn));
    let uri = if quotes_version {
        format!("{uri}?{CURRENT_VERSION_MEMBER}={VERSION_TOKEN}")
    } else {
        uri
    };
    emulator.call_in(region, "DELETE", &uri, None).await
}

/// Assert `reply` is the refusal the rule calls for: `status` and `code`, `expected` as the
/// WHOLE message, `member` in `invalidParameter`, and no part of `reference` or of the Region
/// and account the request named anywhere in the text.
fn assert_refused(
    reply: &Reply,
    case: &str,
    status: u16,
    code: &str,
    member: &str,
    reference: &str,
    expected: &str,
) {
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (status, code, expected),
        "case {case:?}: expected {status} {code} {expected:?}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(member),
        "case {case:?}: expected the refusal to name {member:?} at fault, got {}",
        reply.body
    );
    for leaked in [reference, REGION, ACCOUNT, OTHER_ACCOUNT] {
        assert!(
            !reply.error_message().contains(leaked),
            "case {case:?}: the message must carry no part of the request ({leaked:?}), got {:?}",
            reply.error_message()
        );
    }
}

/// Assert the delete of `arn` at `region`'s endpoint is the absence sentence whole, whether or
/// not it
/// also quotes a version — the one assertion every row of this suite's replicator rule makes.
async fn assert_delete_frames_the_member(emulator: &Emulator, case: &str, region: &str, arn: &str) {
    for quotes_version in [false, true] {
        let case = format!(
            "{case} / DeleteReplicator at {region}{}",
            if quotes_version {
                " quoting a currentVersion"
            } else {
                ""
            }
        );
        let reply = delete_replicator(emulator, region, arn, quotes_version).await;
        assert_refused(
            &reply,
            &case,
            404,
            "NotFoundException",
            REPLICATOR_ARN_MEMBER,
            arn,
            &framed_absence(),
        );
        assert!(
            reply.error_message().ends_with(ABSENT_SENTENCE),
            "case {case:?}: expected the service's one sentence {ABSENT_SENTENCE:?} intact behind \
             the {PARAMETER_FAULT_FRAMING:?} framing, got {:?}",
            reply.error_message()
        );
    }
}

/// RULE, on a reference this endpoint never minted: whatever a well-formed replicator ARN
/// spells and whichever Region's endpoint answers it, the delete states the service's absence
/// sentence behind its framing of `replicatorArn`, which the attribution names too
/// — and quoting a
/// `currentVersion` beside the reference changes
/// nothing, since the reference is resolved before any version is looked at.
#[tokio::test]
async fn a_delete_of_a_replicator_reference_that_resolves_to_nothing_states_the_sentence() {
    let emulator = Emulator::new();

    // The rows differ along the ARN's own segments and the endpoint that answers, as
    // `(case, ARN, the serving Region)`.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a name and an identifier of the forms the service issues",
            replicator_arn("aws", REGION, ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
            REGION,
        ),
        (
            "a name of digits alone",
            replicator_arn("aws", REGION, ACCOUNT, "20261219", ISSUED_IDENTIFIER),
            REGION,
        ),
        (
            "a single-character name and a bare-word identifier",
            replicator_arn("aws", REGION, ACCOUNT, "a", "ghost"),
            REGION,
        ),
        (
            "an ordinal that counts further",
            replicator_arn(
                "aws",
                REGION,
                ACCOUNT,
                "never-minted-at-all",
                "4d8c1f7a-2b3e-4c5d-9a8b-7c6d5e4f3a2b-128",
            ),
            REGION,
        ),
        (
            "another account's replicator",
            replicator_arn("aws", REGION, OTHER_ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
            REGION,
        ),
        (
            "a China-partition ARN",
            replicator_arn(
                "aws-cn",
                "cn-north-1",
                ACCOUNT,
                "never-minted",
                ISSUED_IDENTIFIER,
            ),
            REGION,
        ),
        (
            "a GovCloud-partition ARN",
            replicator_arn(
                "aws-us-gov",
                "us-gov-west-1",
                ACCOUNT,
                "never-minted",
                ISSUED_IDENTIFIER,
            ),
            REGION,
        ),
        (
            "another Region's endpoint",
            replicator_arn("aws", OTHER_REGION, ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
            OTHER_REGION,
        ),
    ];

    for (case, arn, region) in &rows {
        assert_delete_frames_the_member(&emulator, case, region, arn).await;
    }
}

/// RULE, the other end of its generalisation: a replicator this endpoint really MINTED and
/// then released is refused in exactly those words too — the repeated delete a teardown
/// makes, which is how a caller that deletes if it exists sees the condition. The wording
/// follows the surface, not the reason the record is gone.
#[tokio::test]
async fn a_released_replicator_is_deleted_again_in_the_same_words() {
    let emulator = Emulator::new();
    let source = emulator
        .create_ok(&ClusterRequest::named("delete-wording-source"))
        .await;
    let target = emulator
        .create_ok(&ClusterRequest::named("delete-wording-target"))
        .await;
    let created = emulator
        .call(
            "POST",
            "/replication/v1/replicators",
            Some(json!({
                "replicatorName": "delete-wording-released",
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
        created.status, 200,
        "case \"create the replicator to release\": expected 200, got {} {}",
        created.status, created.body
    );
    let held = created
        .at("/replicatorArn")
        .as_str()
        .expect("case \"create the replicator to release\": CreateReplicator reported no \
                 replicatorArn")
        .to_string();

    let released = delete_replicator(&emulator, REGION, &held, false).await;
    assert_eq!(
        released.status, 200,
        "case \"release the replicator\": expected 200, got {} {}",
        released.status, released.body
    );

    assert_delete_frames_the_member(
        &emulator,
        "a replicator this endpoint minted and released",
        REGION,
        &held,
    )
    .await;
}

/// RULE, across the families: the DELETE of every OTHER family resolves its own reference and
/// reports the absence in its own words — the service's one sentence on the cluster-keyed
/// families, the configuration family's own sentence as a `BadRequestException` — and none of
/// them states the parameter-fault framing either.
#[tokio::test]
async fn the_other_families_deletes_keep_their_own_wording() {
    let emulator = Emulator::new();
    let cluster = kafka_arn(
        "aws",
        REGION,
        ACCOUNT,
        &format!("cluster/never-minted/{ISSUED_IDENTIFIER}"),
    );
    let channel = kafka_arn(
        "aws",
        REGION,
        ACCOUNT,
        &format!("channel/never-minted/{ISSUED_IDENTIFIER}"),
    );
    let connection = kafka_arn(
        "aws",
        REGION,
        ACCOUNT,
        &format!("vpc-connection/{ACCOUNT}/never-minted/4d8c1f7a-2b3e-4c5d-9a8b-7c6d5e4f3a2b"),
    );
    let configuration = kafka_arn(
        "aws",
        REGION,
        ACCOUNT,
        "configuration/never-minted/4d8c1f7a-2b3e-4c5d-9a8b-7c6d5e4f3a2b-1",
    );

    // The rows differ along the family the reference names, as
    // `(case, URI, the member at fault, the reference, status, code, the whole message)`.
    let rows: Vec<(&str, String, &str, &str, u16, &str, &str)> = vec![
        (
            "DeleteCluster",
            format!("/v1/clusters/{}", pct(&cluster)),
            CLUSTER_ARN_MEMBER,
            cluster.as_str(),
            404,
            "NotFoundException",
            ABSENT_SENTENCE,
        ),
        (
            "DeleteTopic",
            format!("/v1/clusters/{}/topics/never-minted", pct(&cluster)),
            CLUSTER_ARN_MEMBER,
            cluster.as_str(),
            404,
            "NotFoundException",
            ABSENT_SENTENCE,
        ),
        (
            "DeleteChannel",
            format!(
                "/v1/clusters/{}/channels/{}",
                pct(&cluster),
                pct(&channel)
            ),
            CLUSTER_ARN_MEMBER,
            cluster.as_str(),
            404,
            "NotFoundException",
            ABSENT_SENTENCE,
        ),
        (
            "DeleteVpcConnection",
            format!("/v1/vpc-connection/{}", pct(&connection)),
            VPC_CONNECTION_ARN_MEMBER,
            connection.as_str(),
            404,
            "NotFoundException",
            ABSENT_SENTENCE,
        ),
        (
            "DeleteConfiguration",
            format!("/v1/configurations/{}", pct(&configuration)),
            CONFIGURATION_ARN_MEMBER,
            configuration.as_str(),
            400,
            "BadRequestException",
            CONFIGURATION_ABSENT_SENTENCE,
        ),
    ];

    for (case, uri, member, reference, status, code, message) in &rows {
        let reply = emulator.call("DELETE", uri, None).await;
        assert_refused(&reply, case, *status, code, member, reference, message);
        assert!(
            !reply.error_message().starts_with(PARAMETER_FAULT_FRAMING),
            "case {case:?}: an absence carries no {PARAMETER_FAULT_FRAMING:?} framing, got {:?}",
            reply.error_message()
        );
    }
}
