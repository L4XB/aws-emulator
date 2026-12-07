// SPDX-License-Identifier: CC0-1.0

//! WHAT Amazon MSK answers a target reference this endpoint resolves no resource for,
//! driven end to end over the same `MultiServiceRouter` the emulator serves from (the
//! shared `kafka_harness`).
//!
//! RULE 1 — a call on a resource of the CALLER'S OWN account rests on that caller's own
//! identity-based documents, which are in force whether or not the resource exists, so
//! nothing about the decision waits on its existence and an operation that models the
//! not-found refusal reports a well-formed reference this endpoint holds no resource
//! under as the absence it is: HTTP 404 `NotFoundException`, the service's one fixed
//! sentence, and the input member that carried the reference in `invalidParameter`.
//! Which PART of the resource the call acts on does not change that — the surface
//! clients reach a cluster's brokers over is configured by such a call like any other.
//! The authorization refusal is for a target nothing this endpoint holds can grant: an
//! ARN of ANOTHER account, which only a document attached to that account's own resource
//! could allow.
//!
//! RULE 2 — the REPLICATOR surface states every refusal about a parameter it could not
//! act on behind the `Invalid parameter <member>: ` framing, and a `ReplicatorArn` that
//! resolves to no replicator is one of those refusals: that framing, then the same fixed
//! sentence, with the member named in `invalidParameter` as well. The families that state
//! their refusals without a framing of their own answer the sentence bare.
//!
//! The rows differ along what each rule generalises over: for rule 1, the OPERATION that
//! resolves the cluster (both readers, every update including the connectivity one, the
//! delete, the two listings and the bootstrap reader) crossed with the way this endpoint
//! comes to hold no cluster under the ARN (a name never created, another identifier
//! ordinal, a cluster created and then deleted, and a live cluster's own ARN seen from
//! another Region's endpoint); for rule 2, the replicator operation that resolves the
//! ARN, the identifier and account the ARN spells, the Region whose endpoint is asked,
//! whether this endpoint ever HELD the replicator, and the OTHER refusal that surface
//! states about a parameter it could not act on.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::kafka_harness::{pct, poll_until_active, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// The whole message Amazon MSK answers a reference it resolves no resource for with
/// (the apostrophe is U+2019, as the service writes it). Written out here rather than
/// imported from the service, so an assertion cannot agree with a constant that is
/// wrong.
const RESOURCE_NOT_FOUND: &str = "The requested resource doesn\u{2019}t exist.";

/// The whole message the replicator surface answers a `CurrentVersion` the replicator
/// has moved past with: that surface's framing of the parameter at fault, then the fixed
/// sentence MSK words this condition in for a replicator. Written out for the same
/// reason, and asserted here because it is the OTHER refusal rule 2 generalises over.
const REPLICATOR_VERSION_NOT_CURRENT: &str = "Invalid parameter currentVersion: The version of \
                                              the connector isn\u{2019}t current. Check the \
                                              current version and try again.";

/// The wire names of the members the refusals below report at fault.
const CLUSTER_ARN_MEMBER: &str = "clusterArn";
const REPLICATOR_ARN_MEMBER: &str = "replicatorArn";
const VPC_CONNECTION_ARN_MEMBER: &str = "vpcConnectionArn";

/// An account this emulator does not serve, so nothing it holds carries a policy over a
/// resource an ARN of that account names.
const OTHER_ACCOUNT: &str = "999999999999";

/// Another Region, for the rows served by an endpoint that holds no such resource.
const OTHER_REGION: &str = "eu-central-1";

/// A `CurrentVersion` of the shape this service mints (`K` and thirteen more characters
/// of its token alphabet), so a request quoting one is answered about the resource it
/// names rather than about the member's own form.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of the
/// resource within the registry.
const ISSUED_IDENTIFIER: &str = "11111111-2222-4333-8444-555555555555-1";

/// The service-execution role a `CreateReplicator` request passes.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/msk-replicator";

/// An Amazon MSK ARN of `region` and `account` naming `resource`.
fn kafka_arn(region: &str, account: &str, resource: &str) -> String {
    format!("arn:aws:kafka:{region}:{account}:{resource}")
}

/// The message the framing of rule 2 states `sentence` about `member` with.
fn parameter_fault(member: &str, sentence: &str) -> String {
    format!("Invalid parameter {member}: {sentence}")
}

/// Assert `reply` reported an absence: `expected` as the WHOLE message, `member` named in
/// `invalidParameter`, and no part of `reference` in the text.
fn assert_reported_absent(reply: &Reply, case: &str, member: &str, reference: &str, expected: &str) {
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
    assert!(
        !reply.error_message().contains(reference),
        "case {case:?}: the message carries no part of the request, got {:?}",
        reply.error_message()
    );
}

/// One cluster-scoped call rule 1 is driven over: the operation, the method, the URI it
/// is bound to for a target ARN, and the body it carries — every other member of which is
/// legal, so the row exercises the target rather than the request.
struct ClusterCall {
    operation: &'static str,
    method: &'static str,
    uri: fn(&str) -> String,
    body: Option<Value>,
}

/// Every operation of this service that resolves ONE cluster by the ARN its request
/// carries and models the not-found refusal for it
/// (`smithy_query(query="operation",operation="<op>")` on this crate's
/// `smithy-model/com-amazonaws-kafka-kafka.json`).
fn cluster_calls() -> Vec<ClusterCall> {
    vec![
        ClusterCall {
            operation: "DescribeCluster",
            method: "GET",
            uri: |arn| format!("/v1/clusters/{}", pct(arn)),
            body: None,
        },
        ClusterCall {
            operation: "DescribeClusterV2",
            method: "GET",
            uri: |arn| format!("/api/v2/clusters/{}", pct(arn)),
            body: None,
        },
        ClusterCall {
            operation: "GetBootstrapBrokers",
            method: "GET",
            uri: |arn| format!("/v1/clusters/{}/bootstrap-brokers", pct(arn)),
            body: None,
        },
        ClusterCall {
            operation: "ListNodes",
            method: "GET",
            uri: |arn| format!("/v1/clusters/{}/nodes", pct(arn)),
            body: None,
        },
        ClusterCall {
            operation: "ListScramSecrets",
            method: "GET",
            uri: |arn| format!("/v1/clusters/{}/scram-secrets", pct(arn)),
            body: None,
        },
        ClusterCall {
            operation: "UpdateConnectivity",
            method: "PUT",
            uri: |arn| format!("/v1/clusters/{}/connectivity", pct(arn)),
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
            })),
        },
        ClusterCall {
            operation: "UpdateStorage",
            method: "PUT",
            uri: |arn| format!("/v1/clusters/{}/storage", pct(arn)),
            body: Some(json!({ "currentVersion": VERSION_TOKEN, "volumeSizeGB": 1100 })),
        },
        ClusterCall {
            operation: "UpdateMonitoring",
            method: "PUT",
            uri: |arn| format!("/v1/clusters/{}/monitoring", pct(arn)),
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "enhancedMonitoring": "PER_BROKER",
            })),
        },
        ClusterCall {
            operation: "UpdateBrokerCount",
            method: "PUT",
            uri: |arn| format!("/v1/clusters/{}/nodes/count", pct(arn)),
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "targetNumberOfBrokerNodes": 6,
            })),
        },
        ClusterCall {
            operation: "UpdateSecurity",
            method: "PATCH",
            uri: |arn| format!("/v1/clusters/{}/security", pct(arn)),
            // One of the two members this update can change, so the row is answered
            // about its target rather than about a request that asks for no change.
            body: Some(json!({
                "currentVersion": VERSION_TOKEN,
                "clientAuthentication": { "sasl": { "iam": { "enabled": true } } },
            })),
        },
        ClusterCall {
            operation: "DeleteCluster",
            method: "DELETE",
            uri: |arn| format!("/v1/clusters/{}", pct(arn)),
            body: None,
        },
    ]
}

/// RULE 1: one answer for an absent cluster of the caller's own account, whichever
/// operation resolves it and however this endpoint came to hold none — with the
/// authorization refusal kept for the same ARN in another account, and the cluster this
/// endpoint DOES hold served.
#[tokio::test]
async fn an_absent_cluster_of_this_account_is_reported_absent_by_every_operation() {
    let emulator = Emulator::new();
    // A cluster this endpoint really holds: one row addresses it from another Region's
    // endpoint, and the controls at the end are served for it.
    let live = emulator
        .create_ok(&ClusterRequest::named("absent-target-live"))
        .await;
    let live_version = poll_until_active(&emulator, &live, "the created cluster").await;

    // A cluster created and then DELETED: this endpoint holds no cluster under its ARN
    // any more, which the rule covers exactly as a name never created.
    let deleted = emulator
        .create_ok(&ClusterRequest::named("absent-target-deleted"))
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

    // Every way this endpoint holds no cluster under a well-formed cluster ARN of the
    // caller's own account, as `(case, ARN, the endpoint's Region)`.
    let targets: Vec<(&str, String, &str)> = vec![
        (
            "never-created",
            kafka_arn(
                REGION,
                ACCOUNT,
                &format!("cluster/absent-target-never/{ISSUED_IDENTIFIER}"),
            ),
            REGION,
        ),
        (
            "another-identifier-ordinal",
            kafka_arn(
                REGION,
                ACCOUNT,
                "cluster/absent-target-never/11111111-2222-4333-8444-555555555555-9",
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
                .call_in(region, call.method, &(call.uri)(target), call.body.clone())
                .await;
            assert_reported_absent(
                &reply,
                &case,
                CLUSTER_ARN_MEMBER,
                target,
                RESOURCE_NOT_FOUND,
            );
        }

        // The rule's other side, on the ACCOUNT: the same ARN in an account this
        // emulator does not serve is allowed by nothing it holds, and only a document
        // attached to that account's own cluster could allow it, so it reaches no grant.
        let foreign = target.replace(ACCOUNT, OTHER_ACCOUNT);
        let reply = emulator
            .call_in(
                region,
                "PUT",
                &format!("/v1/clusters/{}/connectivity", pct(&foreign)),
                Some(json!({
                    "currentVersion": VERSION_TOKEN,
                    "connectivityInfo": { "publicAccess": { "type": "DISABLED" } },
                })),
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (403, "AccessDeniedException"),
            "case {target_case:?}/another-account: expected the authorization refusal, got {} {}",
            reply.status,
            reply.body
        );
        assert!(
            reply
                .error_message()
                .ends_with("because no resource-based policy allows the kafka:UpdateConnectivity \
                           action"),
            "case {target_case:?}/another-account: expected the sentence for a decision no \
             resource-based policy allowed, got {:?}",
            reply.error_message()
        );
    }

    // CONTROL (the boundary above the rule): the same call against the cluster this
    // endpoint DOES hold is accepted and applied, read back through the cluster's own
    // reader once the clock has made the change due — so the rows above are answers
    // about the target rather than about a service refusing everything.
    let accepted = emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/connectivity", pct(&live)),
            Some(json!({
                "currentVersion": live_version,
                "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
            })),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "case \"a cluster this endpoint holds\": expected the update to be accepted, got {} {}",
        accepted.status, accepted.body
    );
    poll_until_active(&emulator, &live, "the accepted update").await;
    let described = emulator.describe(&live).await;
    assert_eq!(
        described.at("/clusterInfo/brokerNodeGroupInfo/connectivityInfo/publicAccess/type"),
        &json!("SERVICE_PROVIDED_EIPS"),
        "case \"a cluster this endpoint holds\": expected the applied connectivity to read \
         back, got {}",
        described.body
    );
}

/// How long [`poll_until_running`] waits for a replicator to report `RUNNING`: far longer
/// than the span the service owes that transition, so the deadline says nothing about how
/// fast the host runs.
const REPLICATOR_RUNNING_DEADLINE: Duration = Duration::from_secs(60);

/// The cadence it reads again at while the replicator has not settled — a probing
/// interval, not a bound on the transition.
const REPLICATOR_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// `DescribeReplicator` on `arn`.
async fn describe_replicator(emulator: &Emulator, arn: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/replication/v1/replicators/{}", pct(arn)),
            None,
        )
        .await
}

/// Poll `DescribeReplicator` until the replicator reports `RUNNING`, and hand back the
/// version it settled at: the CONDITION is waited for rather than a span, the transition
/// being one the clock owes the replicator.
async fn poll_until_running(emulator: &Emulator, arn: &str, case: &str) -> String {
    let deadline = Instant::now() + REPLICATOR_RUNNING_DEADLINE;
    loop {
        let described = describe_replicator(emulator, arn).await;
        if described.at("/replicatorState").as_str() == Some("RUNNING") {
            return described
                .at("/currentVersion")
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: a RUNNING replicator reported no currentVersion")
                })
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the replicator never reported RUNNING, last read {}",
            described.body
        );
        std::thread::sleep(REPLICATOR_POLL_INTERVAL);
    }
}

/// A `CreateReplicator` request replicating from `source` to `target`.
fn create_replicator_body(name: &str, source: &str, target: &str) -> Value {
    json!({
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
    })
}

/// The three operations that resolve a replicator by the ARN on their own path, as
/// `(operation, method, path suffix, body)` — the update naming both ends of the
/// replication and quoting a version of the minted shape, so it passes its own body
/// rules and is answered about the replicator its path names.
fn replicator_calls(
    region: &str,
    account: &str,
) -> Vec<(&'static str, &'static str, &'static str, Option<Value>)> {
    vec![
        ("DescribeReplicator", "GET", "", None),
        ("DeleteReplicator", "DELETE", "", None),
        (
            "UpdateReplicationInfo",
            "PUT",
            "/replication-info",
            Some(json!({
                "currentVersion": VERSION_TOKEN,
                "sourceKafkaClusterArn": kafka_arn(
                    region,
                    account,
                    &format!("cluster/framing-source/{ISSUED_IDENTIFIER}"),
                ),
                "targetKafkaClusterArn": kafka_arn(
                    region,
                    account,
                    &format!("cluster/framing-target/{ISSUED_IDENTIFIER}"),
                ),
            })),
        ),
    ]
}

/// RULE 2: the replicator surface states a `ReplicatorArn` that resolves to nothing
/// behind its framing of the parameter at fault — on every path that resolves one,
/// whatever the ARN spells and whether or not this endpoint ever held the replicator —
/// and so it states the other refusal it makes about a parameter it could not act on,
/// while the other families answer the same condition bare.
#[tokio::test]
async fn the_replicator_surface_frames_the_parameter_it_could_not_act_on() {
    let emulator = Emulator::new();
    let framed = parameter_fault(REPLICATOR_ARN_MEMBER, RESOURCE_NOT_FOUND);

    // Every way a well-formed replicator ARN can name no replicator of the endpoint
    // asked, as `(case, ARN, the endpoint's Region, the account the ARN names)`.
    let references: Vec<(String, String, &str, &str)> = vec![
        (
            "the identifier form the service mints".to_string(),
            kafka_arn(
                REGION,
                ACCOUNT,
                &format!("replicator/never-minted/{ISSUED_IDENTIFIER}"),
            ),
            REGION,
            ACCOUNT,
        ),
        (
            "an identifier that is a bare word".to_string(),
            kafka_arn(REGION, ACCOUNT, "replicator/never-minted/ghost"),
            REGION,
            ACCOUNT,
        ),
        (
            "another account's replicator".to_string(),
            kafka_arn(
                REGION,
                OTHER_ACCOUNT,
                &format!("replicator/never-minted/{ISSUED_IDENTIFIER}"),
            ),
            REGION,
            OTHER_ACCOUNT,
        ),
        (
            "another Region's endpoint".to_string(),
            kafka_arn(
                OTHER_REGION,
                ACCOUNT,
                &format!("replicator/never-minted/{ISSUED_IDENTIFIER}"),
            ),
            OTHER_REGION,
            ACCOUNT,
        ),
    ];

    for (reference_case, reference, region, account) in &references {
        for (operation, method, suffix, body) in replicator_calls(region, account) {
            let reply = emulator
                .call_in(
                    region,
                    method,
                    &format!("/replication/v1/replicators/{}{suffix}", pct(reference)),
                    body,
                )
                .await;
            assert_reported_absent(
                &reply,
                &format!("{reference_case}/{operation}"),
                REPLICATOR_ARN_MEMBER,
                reference,
                &framed,
            );
        }
    }

    // A replicator this endpoint really MINTED: its own paths answer it, and once it is
    // released they answer it in exactly the framed words above.
    let source = emulator
        .create_ok(&ClusterRequest::named("framing-source"))
        .await;
    let target = emulator
        .create_ok(&ClusterRequest::named("framing-target"))
        .await;
    poll_until_active(&emulator, &source, "the source cluster").await;
    poll_until_active(&emulator, &target, "the target cluster").await;
    let created = emulator
        .call(
            "POST",
            "/replication/v1/replicators",
            Some(create_replicator_body("framing-held", &source, &target)),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case \"create the replicator\": expected 200, got {} {}",
        created.status, created.body
    );
    let held = created
        .at("/replicatorArn")
        .as_str()
        .expect("CreateReplicator reported no replicatorArn")
        .to_string();
    let version = poll_until_running(&emulator, &held, "the created replicator").await;

    // The OTHER refusal that surface states about a parameter it could not act on: a
    // version the replicator has moved past, stated behind the same framing on the
    // member that carried it — which is why a reference it could not resolve is stated
    // that way too.
    let stale = emulator
        .call(
            "PUT",
            &format!("/replication/v1/replicators/{}/replication-info", pct(&held)),
            Some(json!({
                "currentVersion": VERSION_TOKEN,
                "sourceKafkaClusterArn": source,
                "targetKafkaClusterArn": target,
            })),
        )
        .await;
    assert_eq!(
        (stale.status, stale.error_code(), stale.error_message()),
        (400, "BadRequestException", REPLICATOR_VERSION_NOT_CURRENT),
        "case \"a version the replicator has moved past\": expected \
         {REPLICATOR_VERSION_NOT_CURRENT:?}, got {} {}",
        stale.status,
        stale.body
    );
    assert_ne!(
        version, VERSION_TOKEN,
        "case \"a version the replicator has moved past\": the row must quote a version the \
         replicator is not at, got {version:?}"
    );

    // Released: every path that resolves the ARN now states the framed refusal, the
    // repeated delete included — which is how a caller tearing one down sees it.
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
    for (operation, method, suffix, body) in replicator_calls(REGION, ACCOUNT) {
        let reply = emulator
            .call(
                method,
                &format!("/replication/v1/replicators/{}{suffix}", pct(&held)),
                body,
            )
            .await;
        assert_reported_absent(
            &reply,
            &format!("a replicator this endpoint released/{operation}"),
            REPLICATOR_ARN_MEMBER,
            &held,
            &framed,
        );
    }

    // The other end of the generalisation: the families that state their refusals with no
    // framing of their own answer the same condition in the bare sentence, so the framing
    // above is the replicator surface's and the sentence is the condition's.
    let cluster = kafka_arn(
        REGION,
        ACCOUNT,
        &format!("cluster/never-minted/{ISSUED_IDENTIFIER}"),
    );
    let connection = kafka_arn(
        REGION,
        ACCOUNT,
        &format!("vpc-connection/{ACCOUNT}/never-minted/11111111-2222-4333-8444-555555555555"),
    );
    let rows: Vec<(&str, &str, String, &str, &str)> = vec![
        (
            "DescribeCluster on a cluster",
            "GET",
            format!("/v1/clusters/{}", pct(&cluster)),
            CLUSTER_ARN_MEMBER,
            cluster.as_str(),
        ),
        (
            "DeleteTopic on a cluster",
            "DELETE",
            format!("/v1/clusters/{}/topics/never-minted", pct(&cluster)),
            CLUSTER_ARN_MEMBER,
            cluster.as_str(),
        ),
        (
            "DeleteVpcConnection on a VPC connection",
            "DELETE",
            format!("/v1/vpc-connection/{}", pct(&connection)),
            VPC_CONNECTION_ARN_MEMBER,
            connection.as_str(),
        ),
    ];
    for (case, method, uri, member, reference) in rows {
        let reply = emulator.call(method, &uri, None).await;
        assert_reported_absent(&reply, case, member, reference, RESOURCE_NOT_FOUND);
    }
}
