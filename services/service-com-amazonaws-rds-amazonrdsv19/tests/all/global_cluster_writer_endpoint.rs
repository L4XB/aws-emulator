// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the writer endpoint an Aurora GLOBAL database publishes.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope
//! the router keys on. The assertions read the XML the emulator answers with, so a handler
//! that computed nothing could not pass them.
//!
//! The rule under test: a global database's writer endpoint is a DNS NAME the global database
//! MINTS from the `GlobalClusterIdentifier` the request supplied — the identifier is the
//! name's LEADING LABEL — carrying the global database's own server-assigned label behind it,
//! under the zone that resolves to the interface this emulator answers its sessions on. Never
//! a bare address, whose leading label names no resource, and never a name read off a member
//! cluster, whose leading label would name that cluster instead: a client that builds a
//! connection string out of `DescribeGlobalClusters`, or failover tooling that matches an
//! endpoint back to the resource that owns it, tells one global database's endpoint from
//! another's by that label alone.
//!
//! `GlobalCluster$Endpoint` is "the writer endpoint for the new global database cluster. This
//! endpoint always points to the writer DB instance in the current primary cluster", and the
//! shape carries no port, so the name is composed with the PRIMARY member cluster's own
//! `Port`: the last test dials that pair and runs a statement on it, which is what holds the
//! published name to a plane this emulator really answers.
//!
//! The rows below span what the rule generalises over: both engines a global database runs on,
//! both create paths (created empty and joined by its members, and created AROUND the cluster
//! it adopts as its primary), the member count (none, one, two), the Region a member sits in,
//! which member is the primary, and the address the client is talking to (an address of this
//! emulator's own, reached by loopback name, and this service's own AWS host). The name is
//! minted by the global database, so none of those moves it; a RENAME does, the identifier
//! being the record's own.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_engine_endpoint::{
    wire_login as login, Wire, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{
    call, call_addressed_to, emulator, expect_ok, optional_text, text, texts, AWS_ENDPOINT,
    REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// A second region, so a global database's members can sit in different Regions — "a single
/// database that spans multiple Amazon Web Services Regions" — and the endpoint rule is
/// exercised across one.
const OTHER_REGION: &str = "eu-west-1";

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The DNS suffix the name a global database of THIS process mints sits under: this control
/// plane's own endpoint label under the zone RFC 6761 reserves for the interface the core binds
/// on, which is the zone every address a request of this suite reaches this emulator at names
/// (a loopback address or name, and a host of AWS's own, which names no zone of this
/// emulator's).
const SERVED_SUFFIX: &str = "rds.localhost";

/// The ARN of the DB cluster `identifier` in `region`, which is how a promotion and a detach
/// name a member that lives in another Region than the call was signed for.
fn cluster_arn(region: &str, identifier: &str) -> String {
    format!("arn:aws:rds:{region}:{ACCOUNT}:cluster:{identifier}")
}

/// One row of the endpoint table.
struct EndpointCase {
    case: &'static str,
    engine: &'static str,
    /// The endpoint the client is configured with, which is the address this emulator was
    /// reached at.
    endpoint: &'static str,
    /// The `GlobalClusterIdentifier` the row creates.
    global: &'static str,
    /// The primary member cluster's identifier.
    primary: &'static str,
    /// The secondary member cluster's identifier, and the Region it is created in.
    secondary: (&'static str, &'static str),
    /// Whether the global database is created AROUND the primary
    /// (`CreateGlobalCluster$SourceDBClusterIdentifier`) rather than created empty and
    /// joined by the cluster's own `CreateDBCluster$GlobalClusterIdentifier`.
    adopts_primary: bool,
}

/// The global databases the rule is read over.
const ENDPOINT_CASES: &[EndpointCase] = &[
    EndpointCase {
        case: "aurora-mysql, created empty at this emulator's own address and joined by its \
               members",
        engine: "aurora-mysql",
        endpoint: "https://localhost:41509/",
        global: "emu-gwe-mysql",
        primary: "emu-gwe-mysql-primary",
        secondary: ("emu-gwe-mysql-secondary", OTHER_REGION),
        adopts_primary: false,
    },
    EndpointCase {
        case: "aurora-postgresql, created around the cluster it adopts, through this \
               service's own AWS host",
        engine: "aurora-postgresql",
        endpoint: AWS_ENDPOINT,
        global: "emu-gwe-pg",
        primary: "emu-gwe-pg-primary",
        secondary: ("emu-gwe-pg-secondary", REGION),
        adopts_primary: true,
    },
];

/// The name the rule says the global database `identifier` whose `GlobalClusterResourceId` is
/// `resource_id` publishes: the identifier, the global database's own server-assigned label —
/// the opaque token of that resource id — under the writer label, and the suffix the zone this
/// emulator announces its names in composes.
///
/// Composed here from the two values the envelope itself reports, so what is asserted is the
/// derivation and not a string this suite could have been handed.
fn minted_endpoint(identifier: &str, resource_id: &str) -> String {
    let token = resource_id.strip_prefix("cluster-").unwrap_or_else(|| {
        panic!("expected a minted GlobalClusterResourceId, got {resource_id:?}")
    });
    format!("{identifier}.global-{token}.global.{SERVED_SUFFIX}")
}

/// Assert the whole rule on ONE envelope that reports the global database `identifier`: the
/// endpoint it publishes is the name that global database mints from that identifier, the
/// identifier leads it, and it is a host a client resolves rather than an address or a name in
/// a zone AWS serves.
///
/// Answers the endpoint, so a caller can hold two envelopes to the same value.
fn assert_mints_its_own_name(case: &str, what: &str, envelope: &str, identifier: &str) -> String {
    let endpoint = optional_text(envelope, "Endpoint").unwrap_or_else(|| {
        panic!(
            "case {case:?}: {what}: a global database publishes a writer endpoint, got \
             {envelope}"
        )
    });
    let resource_id = text(envelope, "GlobalClusterResourceId");
    assert_eq!(
        endpoint,
        minted_endpoint(identifier, &resource_id),
        "case {case:?}: {what}: expected the name minted from {identifier:?} and {resource_id:?}, \
         got {envelope}"
    );
    assert_eq!(
        endpoint.split('.').next(),
        Some(identifier),
        "case {case:?}: {what}: expected {identifier:?} as the endpoint's leading label, got \
         {endpoint:?}"
    );
    assert!(
        !endpoint.contains(':'),
        "case {case:?}: {what}: an endpoint member carries no port, got {endpoint:?}"
    );
    assert!(
        !endpoint.ends_with("amazonaws.com"),
        "case {case:?}: {what}: a global database of this process is named in no zone AWS \
         serves, got {endpoint:?}"
    );
    endpoint
}

/// One call of a row, ADDRESSED to the endpoint that row's client is configured with and
/// signed for `region`.
async fn call_row(
    router: &MultiServiceRouter,
    row: &EndpointCase,
    region: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    expect_ok(
        row.case,
        call_addressed_to(router, row.endpoint, region, action, params).await,
    )
}

/// `CreateDBCluster` in `region`, joining the global database `global` when one is named.
async fn create_cluster(
    router: &MultiServiceRouter,
    row: &EndpointCase,
    region: &str,
    identifier: &str,
    global: Option<&str>,
) -> String {
    let mut params: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", identifier.to_string()),
        ("Engine", row.engine.to_string()),
    ];
    if let Some(global) = global {
        params.push(("GlobalClusterIdentifier", global.to_string()));
    }
    call_row(router, row, region, "CreateDBCluster", &params).await
}

/// The global database of `row`, read back through `DescribeGlobalClusters` under
/// `identifier`.
async fn described_global(
    router: &MultiServiceRouter,
    row: &EndpointCase,
    identifier: &str,
) -> String {
    call_row(
        router,
        row,
        REGION,
        "DescribeGlobalClusters",
        &[("GlobalClusterIdentifier", identifier.to_string())],
    )
    .await
}

/// `RemoveFromGlobalCluster`, detaching the member `db_cluster` names.
async fn detach(router: &MultiServiceRouter, row: &EndpointCase, db_cluster: &str) -> String {
    call_row(
        router,
        row,
        REGION,
        "RemoveFromGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("DbClusterIdentifier", db_cluster.to_string()),
        ],
    )
    .await
}

/// RULE: a global database's writer endpoint is the name it mints from the identifier the
/// request supplied — on the create, the read, the modify and the detach alike, and whatever
/// its membership is.
#[tokio::test]
async fn the_writer_endpoint_is_a_name_minted_from_the_global_cluster_identifier() {
    for row in ENDPOINT_CASES {
        let case = row.case;
        let router = emulator();
        let primary_arn = cluster_arn(REGION, row.primary);
        let (secondary, secondary_region) = row.secondary;

        let minted = if row.adopts_primary {
            // The cluster exists first and the global database adopts it as its primary. The
            // endpoint is still the global database's OWN name: the primary publishes an
            // address of its own, which is a different value.
            let created_cluster = create_cluster(&router, row, REGION, row.primary, None).await;
            let created = call_row(
                &router,
                row,
                REGION,
                "CreateGlobalCluster",
                &[
                    ("GlobalClusterIdentifier", row.global.to_string()),
                    ("SourceDBClusterIdentifier", row.primary.to_string()),
                ],
            )
            .await;
            let minted = assert_mints_its_own_name(
                case,
                "the create that adopts a primary",
                &created,
                row.global,
            );
            assert_ne!(
                minted,
                text(&created_cluster, "Endpoint"),
                "case {case:?}: the global database's endpoint is its own name and not the \
                 primary cluster's, got {created}"
            );
            minted
        } else {
            // "You can create a global database that is initially empty": it holds no member
            // cluster, and the name it publishes is minted all the same.
            let created = call_row(
                &router,
                row,
                REGION,
                "CreateGlobalCluster",
                &[
                    ("GlobalClusterIdentifier", row.global.to_string()),
                    ("Engine", row.engine.to_string()),
                ],
            )
            .await;
            let minted = assert_mints_its_own_name(
                case,
                "the create of an empty global database",
                &created,
                row.global,
            );
            let read_back = described_global(&router, row, row.global).await;
            assert_eq!(
                optional_text(&read_back, "Endpoint").as_deref(),
                Some(minted.as_str()),
                "case {case:?}: the read of an empty global database publishes that same name, \
                 got {read_back}"
            );
            create_cluster(&router, row, REGION, row.primary, Some(row.global)).await;
            minted
        };

        // A member joining does not move the name: it is the global database's own.
        let read_back = described_global(&router, row, row.global).await;
        assert_eq!(
            optional_text(&read_back, "Endpoint").as_deref(),
            Some(minted.as_str()),
            "case {case:?}: a member joining must not move the writer endpoint, got {read_back}"
        );
        assert_mints_its_own_name(case, "with one member", &read_back, row.global);
        // The MUTATION envelope agrees with the read: a caller re-reading its endpoint from
        // the modify's answer gets the same name.
        let modified = call_row(
            &router,
            row,
            REGION,
            "ModifyGlobalCluster",
            &[
                ("GlobalClusterIdentifier", row.global.to_string()),
                ("DeletionProtection", "false".to_string()),
            ],
        )
        .await;
        assert_eq!(
            optional_text(&modified, "Endpoint").as_deref(),
            Some(minted.as_str()),
            "case {case:?}: the modify envelope must publish the same name, got {modified}"
        );

        // A SECONDARY joining changes nothing either, and neither does a detach of it or of
        // the primary that leaves the global database empty again.
        let joined_secondary =
            create_cluster(&router, row, secondary_region, secondary, Some(row.global)).await;
        assert!(
            !text(&joined_secondary, "Endpoint").is_empty(),
            "case {case:?}: the secondary must publish an address of its own too, got \
             {joined_secondary}"
        );
        let with_two = described_global(&router, row, row.global).await;
        assert_eq!(
            optional_text(&with_two, "Endpoint").as_deref(),
            Some(minted.as_str()),
            "case {case:?}: a secondary joining must not move the writer endpoint, got {with_two}"
        );
        assert_mints_its_own_name(case, "with two members", &with_two, row.global);
        let detached = detach(&router, row, &cluster_arn(secondary_region, secondary)).await;
        assert_mints_its_own_name(case, "after the detach", &detached, row.global);
        let emptied = detach(&router, row, &primary_arn).await;
        assert_eq!(
            optional_text(&emptied, "Endpoint").as_deref(),
            Some(minted.as_str()),
            "case {case:?}: a global database its last member left keeps the name it minted, \
             got {emptied}"
        );

        // A RENAME is the one thing that moves it: the leading label is the identifier the
        // global database is addressed by now.
        let renamed_to = format!("{}-renamed", row.global);
        let renamed = call_row(
            &router,
            row,
            REGION,
            "ModifyGlobalCluster",
            &[
                ("GlobalClusterIdentifier", row.global.to_string()),
                ("NewGlobalClusterIdentifier", renamed_to.clone()),
            ],
        )
        .await;
        let moved = assert_mints_its_own_name(case, "the rename", &renamed, &renamed_to);
        assert_ne!(
            moved, minted,
            "case {case:?}: a rename moves the endpoint's leading label, got {renamed}"
        );
        let after_rename = described_global(&router, row, &renamed_to).await;
        assert_eq!(
            optional_text(&after_rename, "Endpoint").as_deref(),
            Some(moved.as_str()),
            "case {case:?}: the read after the rename publishes the moved name, got \
             {after_rename}"
        );
    }
}

/// RULE: the endpoint is the GLOBAL DATABASE's own name, so a promotion that makes a secondary
/// the primary leaves it where it is — what moves is the member `GlobalClusterMember$IsWriter`
/// marks, which is what the name leads to.
#[tokio::test]
async fn a_promotion_moves_the_writer_and_not_the_name_the_global_database_mints() {
    let row = &EndpointCase {
        case: "a switchover between two members",
        engine: "aurora-mysql",
        endpoint: "https://127.0.0.1:9297/",
        global: "emu-gwe-switchover",
        primary: "emu-gwe-switchover-primary",
        secondary: ("emu-gwe-switchover-secondary", REGION),
        adopts_primary: false,
    };
    let case = row.case;
    let router = emulator();
    let secondary = row.secondary.0;

    let created = call_row(
        &router,
        row,
        REGION,
        "CreateGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("Engine", row.engine.to_string()),
        ],
    )
    .await;
    let minted = assert_mints_its_own_name(case, "the create", &created, row.global);
    create_cluster(&router, row, REGION, row.primary, Some(row.global)).await;
    create_cluster(&router, row, REGION, secondary, Some(row.global)).await;

    // A secondary that is not running yet cannot take over the writes, so the promotion
    // waits for the CONDITION the service owes it: the secondary reporting `available`.
    let probe = [("DBClusterIdentifier", secondary)];
    poll_until(
        case,
        "the secondary to become available",
        || call(&router, "DescribeDBClusters", &probe),
        |_, body| text(body, "Status") == "available",
    )
    .await;

    let promoted = call_row(
        &router,
        row,
        REGION,
        "SwitchoverGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("TargetDbClusterIdentifier", cluster_arn(REGION, secondary)),
        ],
    )
    .await;
    assert_eq!(
        texts(&promoted, "DBClusterArn").first().map(String::as_str),
        Some(cluster_arn(REGION, secondary).as_str()),
        "case {case:?}: the promoted cluster must be the global database's writer, got {promoted}"
    );
    assert_eq!(
        optional_text(&promoted, "Endpoint").as_deref(),
        Some(minted.as_str()),
        "case {case:?}: the promotion must leave the global database's own name alone, got \
         {promoted}"
    );
    assert_mints_its_own_name(case, "the promotion", &promoted, row.global);
    let read_back = described_global(&router, row, row.global).await;
    assert_eq!(
        optional_text(&read_back, "Endpoint").as_deref(),
        Some(minted.as_str()),
        "case {case:?}: the read after the promotion publishes the same name, got {read_back}"
    );
}

/// RULE: the name a global database publishes is an ADDRESS a client dials — it resolves to the
/// interface this emulator answers the writer in its primary cluster on, so the pair it forms
/// with that cluster's own `Port` ("the port that the database engine is listening on", the
/// only port either shape carries) opens a session on that writer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_minted_writer_endpoint_reaches_the_writer_in_the_primary_cluster() {
    let row = &EndpointCase {
        case: "the writer of the primary cluster of a global database",
        engine: "aurora-postgresql",
        endpoint: "https://127.0.0.1:9297/",
        global: "emu-gwe-dialled",
        primary: "emu-gwe-dialled-primary",
        secondary: ("emu-gwe-dialled-secondary", REGION),
        adopts_primary: false,
    };
    let case = row.case;
    let router = emulator();

    let created = call_row(
        &router,
        row,
        REGION,
        "CreateGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("Engine", row.engine.to_string()),
        ],
    )
    .await;
    let minted = assert_mints_its_own_name(case, "the create", &created, row.global);
    // The primary carries the credentials a session on the global writer endpoint is admitted
    // against: an Aurora member's password "is managed by the DB cluster".
    call_row(
        &router,
        row,
        REGION,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", row.primary.to_string()),
            ("Engine", row.engine.to_string()),
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("DatabaseName", DATABASE.to_string()),
            ("MasterUsername", MASTER_USER.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ],
    )
    .await;
    // A cluster still coming up refuses a session exactly as the real one does, so the dial
    // waits for the CONDITION the service owes: the primary reporting `available`.
    let probe = [("DBClusterIdentifier", row.primary)];
    let (settled, _polls) = poll_until(
        case,
        "the primary to become available",
        || call(&router, "DescribeDBClusters", &probe),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    let port: u16 = text(&settled, "Port")
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: the primary publishes a port, got {settled}"));

    let mut session = login(case, Wire::Postgres, &minted, port, DATABASE).await;
    session
        .run(
            case,
            "CREATE TABLE global_writer (id integer PRIMARY KEY, note varchar(64))",
        )
        .await;
    session
        .run(
            case,
            "INSERT INTO global_writer (id, note) VALUES (1, 'wrote through the global endpoint')",
        )
        .await;
    let read = session
        .run(case, "SELECT note FROM global_writer WHERE id = 1")
        .await;
    assert_eq!(
        read.only(),
        Some("wrote through the global endpoint"),
        "case {case:?}: expected the row the session on {minted:?} wrote, got {read:?}"
    );
}
