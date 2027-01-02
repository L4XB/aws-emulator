// SPDX-License-Identifier: CC0-1.0

//! The three wire answers this suite owns, driven end to end over the same
//! `MultiServiceRouter` the emulator serves from (the shared `kafka_harness`).
//!
//! RULE 1 — the compatibility table `GetCompatibleKafkaVersions` answers with when a
//! caller names no cluster is a PUBLISHED table: the service's own sequence of
//! (source version -> target versions) rows, served row for row and in published
//! order, each row carrying its own target list. The model fixes nothing about its
//! content, so the rows are the service's and not a projection of its version
//! catalog: it publishes one row per source, none at all for another version the
//! catalog carries, and orders neither its rows
//! nor a row's targets by release. Every version it names is still one the catalog
//! publishes. The rows below are written out from the table the service publishes and
//! are cross-checked against `ListKafkaVersions`, so neither the handler nor its
//! state is asserted against itself.
//!
//! RULE 2 — a cluster-scoped call handed a well-formed cluster ARN of the caller's
//! OWN account that this endpoint holds no cluster for reports the absence as the
//! absence it is, whichever part of the cluster it acts on — the surface clients
//! CONNECT TO it over included, a document attached to a cluster being able to widen
//! a grant only on a cluster that exists. A call over an ARN of ANOTHER account names
//! a resource this endpoint can hold no policy over, so that one reaches no grant and
//! is refused HTTP 403 `AccessDeniedException` with the sentence AWS words a decision
//! no resource-based policy allowed.
//!
//! RULE 3 — a reference that resolves to NO resource is one condition across this
//! service: HTTP 404 `NotFoundException` whose message states the service's single
//! fixed sentence, with the member that carried the reference
//! reported in `invalidParameter`. The cluster-keyed families answer that sentence bare;
//! the REPLICATOR surface states it behind the `Invalid parameter <member>: ` framing it
//! states everything it refuses about one of its own parameters with — its state and
//! version refusals included, which `guarded_update_sequences.rs` and
//! `create_and_update_input_gates.rs` pin.
//!
//! The rows of each test differ along what its rule generalises over: for rule 1,
//! every row of the published table (the input space is the table itself), the
//! versions it publishes once and not at all, and a second read of the same
//! answer; for rule 2, the way this endpoint comes to hold no cluster under the ARN,
//! the body the call carries, and the part of the cluster the call acts on; for rule
//! 3, the replicator operation that resolves the reference, the HTTP method, the name
//! and identifier segments the ARN spells, the Region and the account it names, and
//! the other resource families that answer the same sentence.

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::authorization::caller_principal;

use crate::kafka_harness::{
    pct, poll_until_active, poll_until_deleted, ClusterRequest, Emulator, Reply, ACCOUNT, REGION,
};

/// The whole message this service answers a reference it resolves no resource for
/// (the apostrophe is U+2019, as the service writes it). Written out here rather than
/// imported, so an assertion cannot agree with a constant that is wrong.
const RESOURCE_NOT_FOUND: &str = "The requested resource doesn\u{2019}t exist.";

/// The whole message the REPLICATOR surface states that same condition with: the sentence
/// above behind the `Invalid parameter <member>: ` framing that surface puts in front of
/// every parameter fault it reports — `invalidParameter` naming the member at fault beside it.
const REPLICATOR_NOT_FOUND: &str =
    "Invalid parameter replicatorArn: The requested resource doesn\u{2019}t exist.";

/// The status and wire code an authorization refusal carries.
const ACCESS_DENIED_STATUS: u16 = 403;
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The identifier form Amazon MSK assigns a resource: a UUID, then the ordinal of the
/// resource within the registry.
const ISSUED_IDENTIFIER: &str = "11111111-2222-4333-8444-555555555555-1";

/// An account this emulator does not serve.
const OTHER_ACCOUNT: &str = "999999999999";

/// Another Region, for the rows served by an endpoint that holds no such resource.
const OTHER_REGION: &str = "eu-central-1";

/// The target list the service publishes under every legacy ZooKeeper-mode source it
/// still carries a path off — the same two versions on each of those rows.
const LEGACY: &[&str] = &["3.8.x", "3.9.x"];

/// The upgrade-compatibility table the service publishes to a caller that names no
/// cluster, ROW FOR ROW and in published order.
///
/// Written out from the table the service publishes (its source is
/// `GetCompatibleKafkaVersions` with no `ClusterArn`, `GET
/// /v1/compatible-kafka-versions`), so this suite pins the published sequence rather
/// than reading it back out of the code that serves it. Note what no rule over the
/// catalog produces: the rows are not ordered by release, a row's own targets are
/// not sorted either, and `3.6.0.1` — a version the catalog publishes — carries no
/// row at all.
fn published_rows() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("3.9.x", vec!["3.9.x.kraft"]),
        (
            "3.9.x.kraft",
            vec!["4.1.x.kraft", "4.2.x.kraft", "4.0.x.kraft"],
        ),
        ("3.8.x", vec!["3.9.x"]),
        (
            "3.7.x.kraft",
            vec![
                "4.1.x.kraft",
                "3.8.x.kraft",
                "3.9.x.kraft",
                "4.2.x.kraft",
                "4.0.x.kraft",
            ],
        ),
        ("2.4.1.1", LEGACY.to_vec()),
        ("3.3.2", LEGACY.to_vec()),
        ("3.5.1", LEGACY.to_vec()),
        ("3.6.0", LEGACY.to_vec()),
        ("3.1.1", LEGACY.to_vec()),
        ("3.2.0", LEGACY.to_vec()),
        ("4.2.x.kraft", vec![]),
        ("3.3.1", LEGACY.to_vec()),
        ("3.4.0", LEGACY.to_vec()),
        ("2.1.0", LEGACY.to_vec()),
        ("2.2.1", LEGACY.to_vec()),
        ("2.4.1", LEGACY.to_vec()),
        ("2.5.1", LEGACY.to_vec()),
        ("2.6.1", LEGACY.to_vec()),
        ("2.6.2", LEGACY.to_vec()),
        ("2.6.3", LEGACY.to_vec()),
        ("2.7.1", LEGACY.to_vec()),
        ("2.7.2", LEGACY.to_vec()),
        ("2.6.0", LEGACY.to_vec()),
        ("2.8.0", LEGACY.to_vec()),
        ("2.7.0", LEGACY.to_vec()),
        ("2.3.1", LEGACY.to_vec()),
        ("2.8.1", LEGACY.to_vec()),
        ("2.8.2.tiered", LEGACY.to_vec()),
        ("4.0.x.kraft", vec!["4.1.x.kraft", "4.2.x.kraft"]),
        ("4.1.x.kraft", vec!["4.2.x.kraft"]),
        (
            "3.8.x.kraft",
            vec!["4.1.x.kraft", "3.9.x.kraft", "4.2.x.kraft", "4.0.x.kraft"],
        ),
        ("3.7.x", vec!["3.8.x", "3.9.x"]),
        ("1.1.1", vec![]),
    ]
}

/// `GetCompatibleKafkaVersions` with no `ClusterArn`, as `(sourceVersion,
/// targetVersions)` rows in the order reported.
async fn published_table(emulator: &Emulator) -> Vec<(String, Vec<String>)> {
    let reply = emulator
        .call("GET", "/v1/compatible-kafka-versions", None)
        .await;
    assert_eq!(
        reply.status, 200,
        "the published table must succeed, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/compatibleKafkaVersions")
        .as_array()
        .unwrap_or_else(|| panic!("expected a compatibleKafkaVersions list, got {}", reply.body))
        .iter()
        .map(|entry| {
            let source = entry["sourceVersion"]
                .as_str()
                .unwrap_or_else(|| panic!("a row without a sourceVersion: {entry}"))
                .to_string();
            let targets = entry["targetVersions"]
                .as_array()
                .unwrap_or_else(|| panic!("a row without targetVersions: {entry}"))
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("a non-string target version: {entry}"))
                        .to_string()
                })
                .collect();
            (source, targets)
        })
        .collect()
}

/// Every version `ListKafkaVersions` publishes a row for, in published order.
async fn catalogued_versions(emulator: &Emulator) -> Vec<String> {
    let reply = emulator.call("GET", "/v1/kafka-versions", None).await;
    assert_eq!(
        reply.status, 200,
        "the version catalog must succeed, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/kafkaVersions")
        .as_array()
        .unwrap_or_else(|| panic!("expected a kafkaVersions list, got {}", reply.body))
        .iter()
        .map(|entry| {
            entry["version"]
                .as_str()
                .unwrap_or_else(|| panic!("a row without a version: {entry}"))
                .to_string()
        })
        .collect()
}

/// RULE 1: the table is served row for row, in published order, each row carrying its
/// own target list — and every version it names is one the catalog publishes.
#[tokio::test]
async fn the_published_compatibility_table_is_served_row_for_row() {
    let emulator = Emulator::new();
    let served = published_table(&emulator).await;
    let expected: Vec<(String, Vec<String>)> = published_rows()
        .into_iter()
        .map(|(source, targets)| {
            (
                source.to_string(),
                targets.into_iter().map(str::to_string).collect(),
            )
        })
        .collect();

    assert_eq!(
        served.len(),
        expected.len(),
        "case \"the whole table\": expected {} published rows, got {}",
        expected.len(),
        served.len()
    );
    for (index, (wanted, got)) in expected.iter().zip(served.iter()).enumerate() {
        assert_eq!(
            got, wanted,
            "case \"row {index}\": expected {wanted:?}, got {got:?}"
        );
    }

    // The table is the service's own publication, not this catalog read twice: it
    // publishes ONE row per source and no row at all for a version the catalog
    // publishes — a version this issue's report does not cite.
    let rows_for = |version: &str| -> Vec<&Vec<String>> {
        served
            .iter()
            .filter(|(source, _)| source == version)
            .map(|(_, targets)| targets)
            .collect()
    };
    for source in ["3.9.x.kraft", "3.9.x", "3.8.x", "4.2.x.kraft"] {
        let published = rows_for(source);
        assert_eq!(
            published.len(),
            1,
            "case source={source:?}: expected one published row, got {published:?}"
        );
    }
    let catalogued = catalogued_versions(&emulator).await;
    assert!(
        catalogued.iter().any(|version| version == "3.6.0.1"),
        "case \"a version with no row\": the catalog must publish 3.6.0.1, got {catalogued:?}"
    );
    assert!(
        rows_for("3.6.0.1").is_empty(),
        "case \"a version with no row\": the table publishes none for 3.6.0.1, got {:?}",
        rows_for("3.6.0.1")
    );

    // And every version the table names, as a source or as a target, is one the
    // catalog publishes: the two publications name one set of broker software.
    for (source, targets) in &served {
        assert!(
            catalogued.contains(source),
            "case source={source:?}: no catalog row publishes this version"
        );
        for target in targets {
            assert!(
                catalogued.contains(target),
                "case source={source:?}: target {target:?} is published by no catalog row"
            );
        }
    }

    // Publishing the table is a READ: a second call answers the same rows.
    let again = published_table(&emulator).await;
    assert_eq!(
        again, served,
        "case \"a second read\": the published table must not move, got {again:?}"
    );
}

/// `UpdateConnectivity` against `target`, as the endpoint of `region` serves it.
async fn update_connectivity_in(
    emulator: &Emulator,
    region: &str,
    target: &str,
    body: &Value,
) -> Reply {
    emulator
        .call_in(
            region,
            "PUT",
            &format!("/v1/clusters/{}/connectivity", pct(target)),
            Some(body.clone()),
        )
        .await
}

/// Assert `reply` reached no grant over `target` for `action`: the sentence AWS words
/// a decision no resource-based policy allowed, naming the ARN as submitted, with no
/// member at fault and nothing of this endpoint's state.
fn assert_reaches_no_grant(reply: &Reply, case: &str, action: &str, target: &str) {
    let expected = format!(
        "User: {} is not authorized to perform: {action} on resource: {target} because no \
         resource-based policy allows the {action} action",
        caller_principal()
    );
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED_CODE, expected.as_str()),
        "case {case:?}: expected {ACCESS_DENIED_STATUS} {ACCESS_DENIED_CODE} {expected:?}, got \
         {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter"),
        &Value::Null,
        "case {case:?}: an authorization refusal names no parameter at fault, got {}",
        reply.body
    );
}

/// Assert `reply` reported the absence of the resource `member` carried: `expected` as
/// the whole message, that member in `invalidParameter`, and no
/// part of `reference` in the text.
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
        "case {case:?}: the message must carry no part of the request, got {:?}",
        reply.error_message()
    );
}

/// RULE 2: a mutation of a cluster's client-connectivity surface reports a
/// well-formed cluster ARN of the caller's own account that this endpoint holds no
/// cluster for as the absence it is — whichever way it comes to hold none and
/// whatever the body carries — exactly as a mutation of the cluster's BROKERS and the
/// cluster's own reader do, while an ARN of another ACCOUNT reaches no grant; the
/// cluster this endpoint DOES hold has the connectivity call accepted.
#[tokio::test]
async fn a_connectivity_mutation_of_an_absent_cluster_reports_the_absence() {
    let emulator = Emulator::new();
    // A cluster this endpoint really holds: the version the rows quote is one a
    // request could otherwise be accepted at, and the control at the end is served
    // for it.
    let live = emulator
        .create_ok(&ClusterRequest::named("no-grant-live"))
        .await;
    let version = poll_until_active(&emulator, &live, "the created cluster").await;

    // A cluster created and then DELETED: this endpoint holds no cluster under its
    // ARN any more, which the rule covers exactly as a name never created.
    let deleted = emulator
        .create_ok(&ClusterRequest::named("no-grant-deleted"))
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
    // The delete is asynchronous, so the cluster is waited out of the registry
    // before the rows ask what an absent cluster answers.
    poll_until_deleted(&emulator, &deleted, "deleted").await;

    // Every way this endpoint holds no cluster under a well-formed cluster ARN, as
    // `(case, ARN, the endpoint's region)`.
    let targets: Vec<(&str, String, &str)> = vec![
        (
            "never-created",
            format!("arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-created/{ISSUED_IDENTIFIER}"),
            REGION,
        ),
        (
            "another-identifier",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-created/\
                 99999999-8888-4777-8666-555555555555-7"
            ),
            REGION,
        ),
        ("deleted", deleted.clone(), REGION),
        ("another-region", live.clone(), OTHER_REGION),
        (
            "another-account",
            format!(
                "arn:aws:kafka:{REGION}:{OTHER_ACCOUNT}:cluster/never-created/{ISSUED_IDENTIFIER}"
            ),
            REGION,
        ),
    ];

    // Each body the operation can carry, including one the cluster itself would
    // refuse: the decision is taken before any member of the body is read.
    let bodies: Vec<(&str, Value)> = vec![
        (
            "public-access",
            json!({
                "currentVersion": version,
                "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
            }),
        ),
        (
            "vpc-connectivity",
            json!({
                "currentVersion": version,
                "connectivityInfo": {
                    "vpcConnectivity": {
                        "clientAuthentication": { "sasl": { "iam": { "enabled": true } } },
                    },
                },
            }),
        ),
        (
            "zookeeper-access",
            json!({ "currentVersion": version, "zookeeperAccess": { "enabled": true } }),
        ),
        (
            "a-version-the-cluster-would-refuse",
            json!({
                "currentVersion": "not-a-version-token",
                "connectivityInfo": { "publicAccess": { "type": "DISABLED" } },
            }),
        ),
        ("nothing-to-change", json!({ "currentVersion": version })),
    ];

    for (target_case, target, region) in &targets {
        // An ARN of another ACCOUNT names a resource this endpoint can hold no policy
        // over, so every call over it reaches no grant instead of being told what the
        // registry holds; a target of the caller's OWN account is reported as the
        // absence it is, whichever part of the cluster the call acts on.
        let foreign = *target_case == "another-account";
        for (body_case, body) in &bodies {
            let reply = update_connectivity_in(&emulator, region, target, body).await;
            let case = format!("{target_case}/{body_case}");
            if foreign {
                assert_reaches_no_grant(&reply, &case, "kafka:UpdateConnectivity", target);
            } else {
                assert_reported_absent(&reply, &case, "clusterArn", target, RESOURCE_NOT_FOUND);
            }
        }

        // The other end of the generalisation: a call on the cluster's BROKERS, and
        // the cluster's own reader, report that same target of this account the same
        // way.
        for (operation, suffix, body) in [
            (
                "UpdateStorage",
                "/storage",
                Some(json!({ "currentVersion": version, "volumeSizeGB": 200 })),
            ),
            (
                "UpdateMonitoring",
                "/monitoring",
                Some(json!({ "currentVersion": version, "enhancedMonitoring": "PER_BROKER" })),
            ),
            ("DescribeCluster", "", None),
        ] {
            if foreign {
                continue;
            }
            let method = if body.is_some() { "PUT" } else { "GET" };
            let reply = emulator
                .call_in(
                    region,
                    method,
                    &format!("/v1/clusters/{}{suffix}", pct(target)),
                    body,
                )
                .await;
            assert_reported_absent(
                &reply,
                &format!("{target_case}/{operation}"),
                "clusterArn",
                target,
                RESOURCE_NOT_FOUND,
            );
        }
    }

    // CONTROL: the cluster this endpoint DOES hold has the same call accepted and
    // applied, so the rows above are answers about the target rather than about a
    // service refusing everything.
    let accepted = update_connectivity_in(
        &emulator,
        REGION,
        &live,
        &json!({
            "currentVersion": version,
            "connectivityInfo": { "publicAccess": { "type": "SERVICE_PROVIDED_EIPS" } },
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case \"a cluster this endpoint holds\": expected the update to be accepted, got {} {}",
        accepted.status, accepted.body
    );
    let settled = poll_until_active(&emulator, &live, "the accepted update").await;
    assert_ne!(
        settled, version,
        "case \"a cluster this endpoint holds\": an accepted update must move the cluster's \
         version, got {settled:?}"
    );
    let described = emulator.describe(&live).await;
    assert_eq!(
        described.at("/clusterInfo/brokerNodeGroupInfo/connectivityInfo/publicAccess/type"),
        &json!("SERVICE_PROVIDED_EIPS"),
        "case \"a cluster this endpoint holds\": expected the applied connectivity to read back, \
         got {}",
        described.body
    );
}

/// RULE 3: every replicator operation that resolves its target by ARN answers a
/// reference it resolves no replicator for in the service's fixed sentence behind this
/// surface's framing of the parameter at fault — whatever
/// the ARN spells, whichever Region and account it names — with the member that carried
/// the reference named in `invalidParameter` and nothing of its VALUE in the sentence. The
/// UPDATE is not among them: it addresses the
/// replicator together with the version quoted over it, so it answers that version instead
/// (`replication_info_update` owns that rule).
#[tokio::test]
async fn a_replicator_reference_that_resolves_to_nothing_is_the_one_fixed_sentence() {
    let emulator = Emulator::new();

    // Every way a well-formed replicator ARN can name no replicator of the endpoint
    // asked, as `(case, ARN, the endpoint's region)`.
    let references: Vec<(String, String, &str)> = {
        let arn = |region: &str, account: &str, name: &str, identifier: &str| {
            format!("arn:aws:kafka:{region}:{account}:replicator/{name}/{identifier}")
        };
        vec![
            (
                "the identifier form the service mints".to_string(),
                arn(REGION, ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
                REGION,
            ),
            (
                "a digits-only name segment".to_string(),
                arn(REGION, ACCOUNT, "20261202", ISSUED_IDENTIFIER),
                REGION,
            ),
            (
                "an identifier segment of another form".to_string(),
                arn(REGION, ACCOUNT, "never-minted", "a-bare-word"),
                REGION,
            ),
            (
                "another account's replicator".to_string(),
                arn(REGION, OTHER_ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
                REGION,
            ),
            (
                "another Region's endpoint".to_string(),
                arn(OTHER_REGION, ACCOUNT, "never-minted", ISSUED_IDENTIFIER),
                OTHER_REGION,
            ),
        ]
    };

    for (reference_case, reference, region) in &references {
        // Every operation that reports such a reference as the absence it is.
        let calls: Vec<(&str, &str, &str, Option<Value>)> = vec![
            ("DescribeReplicator", "GET", "", None),
            ("DeleteReplicator", "DELETE", "", None),
        ];
        for (operation, method, suffix, body) in calls {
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
                "replicatorArn",
                reference,
                REPLICATOR_NOT_FOUND,
            );
        }
    }

    // The other end of the generalisation: the cluster-keyed families answer the
    // same condition in the bare sentence, so the sentence is the condition's and the
    // framing is one surface's.
    let cluster = format!("arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/never-minted/{ISSUED_IDENTIFIER}");
    let connection = format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:vpc-connection/{ACCOUNT}/never-minted/\
         11111111-2222-4333-8444-555555555555"
    );
    let families: Vec<(&str, &str, String, &str, &String)> = vec![
        (
            "DescribeClusterV2 on a cluster",
            "GET",
            format!("/api/v2/clusters/{}", pct(&cluster)),
            "clusterArn",
            &cluster,
        ),
        (
            "ListNodes on a cluster",
            "GET",
            format!("/v1/clusters/{}/nodes", pct(&cluster)),
            "clusterArn",
            &cluster,
        ),
        (
            "DescribeVpcConnection on a VPC connection",
            "GET",
            format!("/v1/vpc-connection/{}", pct(&connection)),
            "vpcConnectionArn",
            &connection,
        ),
    ];
    for (case, method, uri, member, reference) in families {
        let reply = emulator.call(method, &uri, None).await;
        assert_reported_absent(&reply, case, member, reference, RESOURCE_NOT_FOUND);
    }
}
