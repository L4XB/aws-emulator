// SPDX-License-Identifier: CC0-1.0

//! HOW Amazon MSK reports a REPLICATOR reference it resolves no replicator for, read
//! where a client reads it: over the same router the emulator serves from (the shared
//! `kafka_harness`).
//!
//! RULE: a well-formed reference this endpoint resolves no replicator for is HTTP 404
//! `NotFoundException` that names the input member which carried it in
//! `NotFoundException$InvalidParameter` ("The parameter that caused the error") and
//! states the service's fixed not-found sentence — behind the `Invalid parameter
//! <member>: ` framing the REPLICATOR surface puts in front of every parameter fault it
//! reports, where the cluster-keyed families of this service state that sentence bare. No
//! part of
//! the request's own value — the ARN, the replicator's name, the identifier, the Region
//! or the account — reaches either field.
//!
//! The rows differ along what the rule generalises over: the operation that resolves a
//! replicator on its own path and the HTTP method that carries it, the NAME and IDENTIFIER
//! segments the ARN spells, the Region and the ACCOUNT it names, whether the request also
//! quotes a `currentVersion`, and HOW this endpoint comes to hold no replicator under the
//! ARN — one it never minted, and one it minted here and released. The second test spans
//! the families: the cluster-keyed ones, read beside a replicator row in one run.
//!
//! Every expected string is written out here rather than imported from the service, so an
//! assertion cannot agree with a constant that is wrong (the apostrophe is U+2019, the
//! TYPOGRAPHIC one, as the service writes it).

use serde_json::{json, Value};

use crate::kafka_harness::{pct, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// The sentence this service states about a resource it holds nothing for.
const ABSENT_SENTENCE: &str = "The requested resource doesn\u{2019}t exist.";

/// The whole message the REPLICATOR surface states it in: that sentence behind this
/// surface's framing of the parameter at fault.
fn framed_absence(member: &str) -> String {
    format!("Invalid parameter {member}: {ABSENT_SENTENCE}")
}

/// The wire name of the member every replicator operation carries its target's ARN in
/// (`ReplicatorArn`'s lowerCamel wire name, the `@httpLabel` of
/// `GET|DELETE /replication/v1/replicators/{ReplicatorArn}`).
const REPLICATOR_ARN_MEMBER: &str = "replicatorArn";

/// The wire name of the member a cluster-scoped call carries its target's ARN in.
const CLUSTER_ARN_MEMBER: &str = "clusterArn";

/// The wire name of the member `DescribeVpcConnection` carries its target's ARN in.
const VPC_CONNECTION_ARN_MEMBER: &str = "vpcConnectionArn";

/// The wire name of the member a replicator call quotes the version it is acting over in
/// (`CurrentVersion`'s `httpQuery` on the delete).
const CURRENT_VERSION_MEMBER: &str = "currentVersion";

/// A `CurrentVersion` of the shape this service mints, for the rows that quote one beside
/// the reference.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of the
/// resource within the registry.
const ISSUED_IDENTIFIER: &str = "6c2f1b8a-7d4e-4a1c-9b3f-2e5d8c7a6b50-1";

/// An account this emulator does not serve, for the rows naming another account's
/// replicator — which this endpoint holds none of either.
const OTHER_ACCOUNT: &str = "999999999999";

/// Another Region, for the row served by an endpoint that could hold no such replicator.
const OTHER_REGION: &str = "eu-central-1";

/// The service-execution role a `CreateReplicator` request passes.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/msk-replicator";

/// An Amazon MSK ARN of `region` and `account` naming `resource`.
fn kafka_arn(region: &str, account: &str, resource: &str) -> String {
    format!("arn:aws:kafka:{region}:{account}:{resource}")
}

/// A replicator ARN of `region` and `account` naming `name` and `identifier`.
fn replicator_arn(region: &str, account: &str, name: &str, identifier: &str) -> String {
    kafka_arn(region, account, &format!("replicator/{name}/{identifier}"))
}

/// Assert `reply` is the refusal the rule calls for: the status and class, `expected` as
/// the WHOLE message, `member` in `invalidParameter`, and nothing of `reference` — the ARN,
/// the Region it names or the account it names — in the message.
fn assert_absent(reply: &Reply, case: &str, member: &str, reference: &str, expected: &str) {
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (404, "NotFoundException", expected),
        "case {case:?}: expected 404 NotFoundException {expected:?}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(member),
        "case {case:?}: expected the refusal to name {member:?} at fault, got {}",
        reply.body
    );
    for leaked in [reference, REGION, ACCOUNT, OTHER_REGION, OTHER_ACCOUNT] {
        assert!(
            !reply.error_message().contains(leaked),
            "case {case:?}: the message carries no part of the request ({leaked:?}), got {:?}",
            reply.error_message()
        );
    }
}

/// The two operations that resolve a replicator by the ARN on their own path, with the
/// version each row quotes beside it: the reader takes no version at all, and the delete
/// takes one on the `currentVersion` query parameter — which is never what a reference
/// resolving to nothing is answered about.
fn replicator_reads(arn: &str) -> Vec<(String, &'static str, String)> {
    vec![
        (
            "DescribeReplicator".to_string(),
            "GET",
            format!("/replication/v1/replicators/{}", pct(arn)),
        ),
        (
            "DeleteReplicator".to_string(),
            "DELETE",
            format!("/replication/v1/replicators/{}", pct(arn)),
        ),
        (
            "DeleteReplicator quoting a version".to_string(),
            "DELETE",
            format!(
                "/replication/v1/replicators/{}?{CURRENT_VERSION_MEMBER}={VERSION_TOKEN}",
                pct(arn)
            ),
        ),
    ]
}

/// A `CreateReplicator` body for one flow between `source` and `target`.
fn replicator_body(name: &str, source: &str, target: &str) -> Value {
    let cluster = |arn: &str| {
        json!({
            "amazonMskCluster": { "mskClusterArn": arn },
            "vpcConfig": { "subnetIds": ["subnet-0a1b2c3d", "subnet-0a1b2c3e"] },
        })
    };
    json!({
        "replicatorName": name,
        "serviceExecutionRoleArn": ROLE_ARN,
        "kafkaClusters": [cluster(source), cluster(target)],
        "replicationInfoList": [{
            "sourceKafkaClusterArn": source,
            "targetKafkaClusterArn": target,
            "targetCompressionType": "NONE",
            "consumerGroupReplication": { "consumerGroupsToReplicate": [".*"] },
            "topicReplication": { "topicsToReplicate": [".*"] },
        }],
    })
}

/// RULE: every replicator operation that resolves its target by ARN names the member at
/// fault in `invalidParameter` and states the service's sentence whole, whatever the
/// ARN spells, whichever Region and account it names, whether or not a version is quoted
/// beside it, and whether the endpoint never minted the replicator or minted and released
/// it.
#[tokio::test]
async fn a_replicator_reference_that_resolves_to_nothing_states_the_one_sentence() {
    let emulator = Emulator::new();

    // Every way a well-formed replicator ARN can name no replicator of the endpoint
    // asked, as `(case, ARN, the Region of the endpoint that answers)`.
    let mut references: Vec<(String, String, &str)> = vec![
        (
            "the identifier form the service mints".to_string(),
            replicator_arn(REGION, ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
            REGION,
        ),
        (
            "a hyphenated name segment".to_string(),
            replicator_arn(REGION, ACCOUNT, "never-minted-9", ISSUED_IDENTIFIER),
            REGION,
        ),
        (
            "a digits-only name segment".to_string(),
            replicator_arn(REGION, ACCOUNT, "20261214", ISSUED_IDENTIFIER),
            REGION,
        ),
        (
            "an identifier that is a bare word".to_string(),
            replicator_arn(REGION, ACCOUNT, "never-minted", "ghost"),
            REGION,
        ),
        (
            "a UUID with no ordinal".to_string(),
            replicator_arn(
                REGION,
                ACCOUNT,
                "never-minted",
                "6c2f1b8a-7d4e-4a1c-9b3f-2e5d8c7a6b50",
            ),
            REGION,
        ),
        (
            "another account's replicator".to_string(),
            replicator_arn(REGION, OTHER_ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
            REGION,
        ),
        (
            "another Region's endpoint".to_string(),
            replicator_arn(OTHER_REGION, ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
            OTHER_REGION,
        ),
    ];

    // And the other end of the generalisation: a replicator this endpoint really MINTED
    // and then released, whose ARN is of exactly the form the rows above take.
    let source = emulator
        .create_ok(&ClusterRequest::named("framing-source"))
        .await;
    let target = emulator
        .create_ok(&ClusterRequest::named("framing-target"))
        .await;
    let created = emulator
        .call(
            "POST",
            "/replication/v1/replicators",
            Some(replicator_body("framing-released", &source, &target)),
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
    let released = emulator
        .call(
            "DELETE",
            &format!("/replication/v1/replicators/{}", pct(&held)),
            None,
        )
        .await;
    assert_eq!(
        released.status, 200,
        "case \"release the replicator\": expected 200, got {} {}",
        released.status, released.body
    );
    references.push((
        "a replicator this endpoint held and released".to_string(),
        held,
        REGION,
    ));

    let expected = framed_absence(REPLICATOR_ARN_MEMBER);
    for (reference_case, reference, region) in &references {
        for (operation, method, uri) in replicator_reads(reference) {
            let reply = emulator.call_in(region, method, &uri, None).await;
            assert_absent(
                &reply,
                &format!("{reference_case}/{operation}"),
                REPLICATOR_ARN_MEMBER,
                reference,
                &expected,
            );
        }
    }
}

/// The BREADTH of the rule, read in ONE run: every family of this service reports the
/// same condition in the service's own absence sentence, naming its own member at
/// fault in the attribution — the sentence belongs to the condition, the member to
/// `invalidParameter`, and the replicator surface states the sentence behind its own
/// framing of that member.
#[tokio::test]
async fn every_family_states_the_same_sentence() {
    let emulator = Emulator::new();
    let cluster = kafka_arn(
        REGION,
        ACCOUNT,
        &format!("cluster/never-minted/{ISSUED_IDENTIFIER}"),
    );
    let channel = kafka_arn(
        REGION,
        ACCOUNT,
        &format!("channel/never-minted/{ISSUED_IDENTIFIER}"),
    );
    let connection = kafka_arn(
        REGION,
        ACCOUNT,
        &format!("vpc-connection/{ACCOUNT}/never-minted/6c2f1b8a-7d4e-4a1c-9b3f-2e5d8c7a6b50"),
    );
    let replicator = replicator_arn(REGION, ACCOUNT, "never-minted", ISSUED_IDENTIFIER);

    // `(case, method, URI, the member at fault, the reference, the WHOLE message)`.
    let rows: Vec<(&str, &str, String, &str, &String, String)> = vec![
        (
            "DescribeCluster on a cluster",
            "GET",
            format!("/v1/clusters/{}", pct(&cluster)),
            CLUSTER_ARN_MEMBER,
            &cluster,
            ABSENT_SENTENCE.to_string(),
        ),
        (
            "DescribeTopic on a cluster",
            "GET",
            format!("/v1/clusters/{}/topics/never-minted", pct(&cluster)),
            CLUSTER_ARN_MEMBER,
            &cluster,
            ABSENT_SENTENCE.to_string(),
        ),
        (
            "DeleteChannel on a cluster",
            "DELETE",
            format!(
                "/v1/clusters/{}/channels/{}",
                pct(&cluster),
                pct(&channel)
            ),
            CLUSTER_ARN_MEMBER,
            &cluster,
            ABSENT_SENTENCE.to_string(),
        ),
        (
            "DescribeVpcConnection on a VPC connection",
            "GET",
            format!("/v1/vpc-connection/{}", pct(&connection)),
            VPC_CONNECTION_ARN_MEMBER,
            &connection,
            ABSENT_SENTENCE.to_string(),
        ),
        (
            "DescribeReplicator on a replicator",
            "GET",
            format!("/replication/v1/replicators/{}", pct(&replicator)),
            REPLICATOR_ARN_MEMBER,
            &replicator,
            framed_absence(REPLICATOR_ARN_MEMBER),
        ),
    ];

    for (case, method, uri, member, reference, expected) in &rows {
        let reply = emulator.call(method, uri, None).await;
        assert_absent(&reply, case, member, reference, expected);
        // Whichever surface answered, what it states about the resource is the service's
        // one sentence.
        assert!(
            reply.error_message().ends_with(ABSENT_SENTENCE),
            "case {case:?}: expected the message to state {ABSENT_SENTENCE:?}, got {:?}",
            reply.error_message()
        );
    }
}
