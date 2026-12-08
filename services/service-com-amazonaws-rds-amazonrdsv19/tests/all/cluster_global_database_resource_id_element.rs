// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the global-database RESOURCE ID a `DBCluster` envelope of this front
//! door carries (`service_common::rds_front_door_catalog_elements`).
//!
//! The rule under test: a DB cluster that belongs to a global database reports, beside the
//! `GlobalClusterIdentifier` it names that global database by, the immutable
//! `GlobalClusterResourceId` that global database publishes for itself — on EVERY cluster
//! envelope this door answers with, whichever operation answers it — and a cluster that belongs
//! to no global database reports no such element at all. The id is read from the global
//! database's own record, so it is the same value `DescribeGlobalClusters` reports for it, it
//! does not move between reads, and it appears and disappears exactly as the membership does.
//!
//! The tables span what the rule generalises over: both engines a global database publishes
//! (`CreateGlobalClusterMessage$Engine`), both ways a cluster becomes a member (a create that
//! names the global database, and a later `CreateGlobalCluster` that adopts a stored cluster),
//! the identifier spelled in another case, the operations that answer with a cluster envelope
//! (create, describe, modify, delete), two clusters sharing one global database beside a
//! cluster in another, a membership a detach removes, and a cluster that joins nothing.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper this
//! test target has, as a real awsQuery form POST, so every assertion reads the XML the emulator
//! itself produced.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_snapshot_envelope_members::cluster_once_available;
use crate::db_clusters::{describe_one, the_cluster};
use crate::db_instances::{call, emulator, expect_ok, optional_text, text};

/// The element this suite is about: the member no view of this door models, which the door
/// renders on a cluster record of a member cluster.
const ELEMENT: &str = "GlobalClusterResourceId";

/// How the cluster of one row comes to belong to its global database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Joined {
    /// `CreateDBCluster` names the global database the new cluster is created into, so the
    /// create's own envelope already reports the membership.
    ByCreate,
    /// `CreateDBCluster` names none and a later `CreateGlobalCluster` adopts the cluster, so
    /// the membership starts at the adoption.
    ByAdoption,
    /// The cluster joins nothing at all.
    Never,
}

/// One row of the membership table.
struct MemberCase {
    case: &'static str,
    /// The DB cluster the row creates.
    cluster: &'static str,
    /// The global database the row creates, where it creates one.
    global: Option<&'static str>,
    engine: &'static str,
    version: &'static str,
    joined: Joined,
    /// How the row SPELLS the global database's identifier when its create names it, so the
    /// case-insensitive resolution of that name is covered too.
    spelled: fn(&str) -> String,
}

/// The identifier as the caller wrote it.
fn verbatim(identifier: &str) -> String {
    identifier.to_string()
}

/// The identifier in another case: a global database is named case-insensitively, so this names
/// the same one.
fn shouted(identifier: &str) -> String {
    identifier.to_ascii_uppercase()
}

/// The rows the rule is read over. The engines are the two
/// `CreateGlobalClusterMessage$Engine` publishes.
const MEMBER_CASES: &[MemberCase] = &[
    MemberCase {
        case: "aurora-mysql created into its global database",
        cluster: "emu-gcresid-mysql",
        global: Some("emu-gcresid-global-mysql"),
        engine: "aurora-mysql",
        version: "8.0.mysql_aurora.3.05.2",
        joined: Joined::ByCreate,
        spelled: verbatim,
    },
    MemberCase {
        case: "aurora-postgresql created into its global database, named in another case",
        cluster: "emu-gcresid-postgres",
        global: Some("emu-gcresid-global-postgres"),
        engine: "aurora-postgresql",
        version: "15.8",
        joined: Joined::ByCreate,
        spelled: shouted,
    },
    MemberCase {
        case: "aurora-postgresql adopted by a later CreateGlobalCluster",
        cluster: "emu-gcresid-adopted",
        global: Some("emu-gcresid-global-adopted"),
        engine: "aurora-postgresql",
        version: "15.8",
        joined: Joined::ByAdoption,
        spelled: verbatim,
    },
    MemberCase {
        case: "aurora-mysql that belongs to no global database",
        cluster: "emu-gcresid-standalone",
        global: None,
        engine: "aurora-mysql",
        version: "8.0.mysql_aurora.3.05.2",
        joined: Joined::Never,
        spelled: verbatim,
    },
];

/// `CreateGlobalCluster` for an EMPTY global database on one engine.
async fn create_global(
    router: &MultiServiceRouter,
    case: &str,
    global: &str,
    engine: &str,
    version: &str,
) {
    expect_ok(
        case,
        call(
            router,
            "CreateGlobalCluster",
            &[
                ("GlobalClusterIdentifier", global.to_string()),
                ("Engine", engine.to_string()),
                ("EngineVersion", version.to_string()),
            ],
        )
        .await,
    );
}

/// The `GlobalClusterResourceId` the global database `global` publishes for ITSELF, read off
/// its own record — the value every cluster record of a member must agree with.
async fn published_resource_id(router: &MultiServiceRouter, case: &str, global: &str) -> String {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeGlobalClusters",
            &[("GlobalClusterIdentifier", global)],
        )
        .await,
    );
    let reported = optional_text(&body, ELEMENT);
    let id = reported.clone().unwrap_or_else(|| {
        panic!("case {case:?}: a global database publishes a resource id of its own, got {body}")
    });
    assert!(
        !id.is_empty(),
        "case {case:?}: expected a non-empty {ELEMENT}, got {reported:?} in {body}"
    );
    id
}

/// Assert one cluster `record`, as `envelope` answered it, carries the element with `expected`.
fn assert_reports(case: &str, envelope: &str, record: &str, expected: &str) {
    let reported = optional_text(record, ELEMENT);
    assert_eq!(
        reported.as_deref(),
        Some(expected),
        "case {case:?} ({envelope}): expected {ELEMENT} {expected:?}, got {reported:?} in \
         {record}"
    );
}

/// Assert one cluster `record` carries no such element: it belongs to no global database.
fn assert_reports_nothing(case: &str, envelope: &str, record: &str) {
    let reported = optional_text(record, ELEMENT);
    assert_eq!(
        reported, None,
        "case {case:?} ({envelope}): a cluster that belongs to no global database carries no \
         {ELEMENT}, got {reported:?} in {record}"
    );
}

/// `CreateDBCluster` for one row, answered with the `<DBCluster>` the create reported.
async fn create_cluster(router: &MultiServiceRouter, row: &MemberCase) -> String {
    let mut parameters = vec![
        ("DBClusterIdentifier", row.cluster.to_string()),
        ("Engine", row.engine.to_string()),
        ("EngineVersion", row.version.to_string()),
    ];
    if let (Some(global), Joined::ByCreate) = (row.global, row.joined) {
        parameters.push(("GlobalClusterIdentifier", (row.spelled)(global)));
    }
    the_cluster(
        row.case,
        &expect_ok(row.case, call(router, "CreateDBCluster", &parameters).await),
    )
}

/// RULE: every cluster envelope of a cluster that belongs to a global database reports that
/// global database's own immutable resource id, and a cluster that belongs to none reports no
/// such element.
#[tokio::test]
async fn every_cluster_envelope_of_a_member_reports_its_global_databases_resource_id() {
    let router = emulator();

    for row in MEMBER_CASES {
        let case = row.case;
        if let (Some(global), Joined::ByCreate) = (row.global, row.joined) {
            create_global(&router, case, global, row.engine, row.version).await;
        }

        // The create's own envelope, answered while the cluster is still being created: a
        // cluster the create joined names the id at once, and one that joined nothing — or one
        // an adoption has not reached yet — names none.
        let created = create_cluster(&router, row).await;
        match row.global.filter(|_| row.joined == Joined::ByCreate) {
            Some(global) => {
                let published = published_resource_id(&router, case, global).await;
                assert_reports(case, "CreateDBCluster", &created, &published);
            }
            None => assert_reports_nothing(case, "CreateDBCluster", &created),
        }

        if let (Some(global), Joined::ByAdoption) = (row.global, row.joined) {
            expect_ok(
                case,
                call(
                    &router,
                    "CreateGlobalCluster",
                    &[
                        ("GlobalClusterIdentifier", global.to_string()),
                        ("SourceDBClusterIdentifier", row.cluster.to_string()),
                    ],
                )
                .await,
            );
        }

        let member = row.joined != Joined::Never;
        let expected = match row.global.filter(|_| member) {
            Some(global) => Some(published_resource_id(&router, case, global).await),
            None => None,
        };

        // The record a reader polls, once the cluster has settled — twice over, because the id
        // is a fact about the global database's record rather than something a read mints.
        let described = cluster_once_available(&router, case, row.cluster).await;
        for (attempt, record) in [described, describe_one(&router, case, row.cluster).await]
            .into_iter()
            .enumerate()
        {
            let envelope = format!("DescribeDBClusters read {}", attempt + 1);
            match expected.as_deref() {
                Some(published) => assert_reports(case, &envelope, &record, published),
                None => assert_reports_nothing(case, &envelope, &record),
            }
        }

        // The post-modify envelope, which is the authoritative record of the cluster after a
        // change: a client that diffs it against the read above must see the same id.
        let modified = the_cluster(
            case,
            &expect_ok(
                case,
                call(
                    &router,
                    "ModifyDBCluster",
                    &[
                        ("DBClusterIdentifier", row.cluster),
                        ("DeletionProtection", "false"),
                        ("ApplyImmediately", "true"),
                    ],
                )
                .await,
            ),
        );
        match expected.as_deref() {
            Some(published) => assert_reports(case, "ModifyDBCluster", &modified, published),
            None => assert_reports_nothing(case, "ModifyDBCluster", &modified),
        }

        // And the terminal envelope a delete answers with: the cluster that is going away was a
        // member of that global database, which is what an audit record of it has to show.
        let deleted = the_cluster(
            case,
            &expect_ok(
                case,
                call(
                    &router,
                    "DeleteDBCluster",
                    &[
                        ("DBClusterIdentifier", row.cluster),
                        ("SkipFinalSnapshot", "true"),
                    ],
                )
                .await,
            ),
        );
        match expected.as_deref() {
            Some(published) => assert_reports(case, "DeleteDBCluster", &deleted, published),
            None => assert_reports_nothing(case, "DeleteDBCluster", &deleted),
        }
    }
}

/// RULE: the id identifies the GLOBAL DATABASE — two clusters of one global database report one
/// id, a cluster of another reports that other one — and the membership a detach removes takes
/// the element with it, while the global database keeps the id it always had.
#[tokio::test]
async fn the_reported_id_follows_the_membership_and_names_the_global_database() {
    let router = emulator();
    let case = "two members of one global database, one member of another";
    let shared = "emu-gcresid-global-shared";
    let other = "emu-gcresid-global-other";

    for global in [shared, other] {
        create_global(
            &router,
            case,
            global,
            "aurora-mysql",
            "8.0.mysql_aurora.3.05.2",
        )
        .await;
    }

    // Each row's cluster, the id its global database publishes, and the ARN the create itself
    // answered — the form `RemoveFromGlobalCluster$DbClusterIdentifier` takes, read off the
    // response rather than composed here.
    let mut reported: Vec<(&str, String, String)> = Vec::new();
    for (cluster, global) in [
        ("emu-gcresid-shared-a", shared),
        ("emu-gcresid-shared-b", shared),
        ("emu-gcresid-other", other),
    ] {
        let row = MemberCase {
            case,
            cluster,
            global: Some(global),
            engine: "aurora-mysql",
            version: "8.0.mysql_aurora.3.05.2",
            joined: Joined::ByCreate,
            spelled: verbatim,
        };
        let created = create_cluster(&router, &row).await;
        let published = published_resource_id(&router, case, global).await;
        assert_reports(case, "CreateDBCluster", &created, &published);
        reported.push((cluster, published, text(&created, "DBClusterArn")));
    }

    assert_eq!(
        reported[0].1, reported[1].1,
        "case {case:?}: two members of one global database report one id, got {:?} and {:?}",
        reported[0], reported[1]
    );
    assert_ne!(
        reported[1].1, reported[2].1,
        "case {case:?}: members of two global databases report two ids, got {:?} and {:?}",
        reported[1], reported[2]
    );

    // A detach removes the membership, so the record stops reporting the id — and the global
    // database's own id is untouched by it.
    let (detached, _, detached_arn) = reported[1].clone();
    cluster_once_available(&router, case, detached).await;
    expect_ok(
        case,
        call(
            &router,
            "RemoveFromGlobalCluster",
            &[
                ("GlobalClusterIdentifier", shared.to_string()),
                ("DbClusterIdentifier", detached_arn),
            ],
        )
        .await,
    );
    assert_reports_nothing(
        case,
        "DescribeDBClusters after RemoveFromGlobalCluster",
        &describe_one(&router, case, detached).await,
    );
    let still = published_resource_id(&router, case, shared).await;
    assert_eq!(
        still, reported[0].1,
        "case {case:?}: the global database's own resource id is immutable, got {still:?} after \
         {:?}",
        reported[0].1
    );
    assert_reports(
        case,
        "DescribeDBClusters of the member that stayed",
        &describe_one(&router, case, reported[0].0).await,
        &still,
    );
}
