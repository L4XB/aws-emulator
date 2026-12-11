// SPDX-License-Identifier: CC0-1.0

//! The provisioning a DB instance is owed is this service's own clock work: WHICH DB subnet
//! group the instance is placed in does not condition it.
//!
//! The rule under test: an accepted `CreateDBInstance` is answered in the transient
//! `creating` status and reaches its terminal status a bounded span later, materialised by
//! any REPORTING call — so a client that creates a DB instance and then polls
//! `DescribeDBInstances`, which is what the documented waiter and every provisioning script
//! do, reaches `available` in bounded time making no mutating call of its own. The network
//! the instance is placed in is a SETTING of the instance, not an input to that transition:
//! the account-owned `default` group (named or left out) and a group `CreateDBSubnetGroup`
//! created (named as stored or in another case) all settle the same way, and the settled
//! record then reports the group it was placed in, what it runs, its monitoring settings and
//! the `DbiResourceId` it was minted with.
//!
//! The table spans what the rule generalises over: where the group comes from (the account's
//! own group, a group the caller created), how the create NAMES it (left out, named, named in
//! another case), whether the create also names a VPC security group, the engine the instance
//! runs, and whether Performance Insights is turned on — the last two rows being the shape a
//! Performance Insights client provisions its source instance with, which is ONE row among
//! them.
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, and the wait is a
//! poll loop over a reporting call under that harness's generous deadline
//! ([`crate::lifecycle_poll_loops::poll_until`]): nothing here sleeps for a fixed time or
//! asserts on how long the host took.
//!
//! Sources: `smithy_query(query="doc", shape="DBInstance", member="DBInstanceStatus")` ("The
//! current state of this database"), and
//! `smithy_query(query="doc", shape="CreateDBInstanceMessage", member="DBSubnetGroupName")`
//! ("A DB subnet group to associate with this DB instance").

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::DEFAULT_DB_SUBNET_GROUP;

use crate::db_instances::{
    call, emulator, expect_ok, optional_text, subtrees, text, the_instance,
};
use crate::lifecycle_poll_loops::{poll_until, read_instance};

/// The transient status an accepted create is answered in, and the terminal status the clock
/// then owes the instance.
const CREATING: &str = "creating";
const AVAILABLE: &str = "available";

/// The class, the allocation and the storage type every row is ordered in.
const CLASS: &str = "db.t3.medium";
const STORAGE_GIB: &str = "20";
const STORAGE_TYPE: &str = "gp2";

/// The Performance Insights retention period the rows that turn it on ask for.
const RETENTION: &str = "7";

/// The master user every instance below is created with, and its password: test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-42";

/// A VPC security group identifier of the published form, for the rows whose create names
/// one.
const SECURITY_GROUP: &str = "sg-0123456789abcdef0";

/// The subnets a group this suite creates is built over.
const SUBNETS: [(&str, &str); 2] = [
    ("SubnetIds.SubnetIdentifier.1", "subnet-0123456789abcdef0"),
    ("SubnetIds.SubnetIdentifier.2", "subnet-0fedcba987654321f"),
];

/// One row: where the instance is placed, how its create names that group, and the rest of
/// the create's shape.
struct PlacementRow {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The group `CreateDBSubnetGroup` creates for this row first, or `None` for a row
    /// placed in the group the account already owns.
    create_group: Option<&'static str>,
    /// The `DBSubnetGroupName` the create carries, or `None` where it names none at all.
    named_group: Option<&'static str>,
    /// The group the instance must report it is placed in, in the folded spelling the
    /// service stores ("This value is stored as a lowercase string").
    placed_in: &'static str,
    /// The `VpcSecurityGroupIds` member, where the create carries one.
    security_group: Option<&'static str>,
    /// Whether the create turns Performance Insights on.
    performance_insights: bool,
}

/// The rows span the placements the rule holds over.
const PLACEMENT_ROWS: &[PlacementRow] = &[
    PlacementRow {
        case: "no DBSubnetGroupName at all: the group the account owns",
        identifier: "emu-place-unnamed",
        engine: "mysql",
        create_group: None,
        named_group: None,
        placed_in: DEFAULT_DB_SUBNET_GROUP,
        security_group: None,
        performance_insights: false,
    },
    PlacementRow {
        case: "the account-owned group, named explicitly",
        identifier: "emu-place-account-group",
        engine: "postgres",
        create_group: None,
        named_group: Some(DEFAULT_DB_SUBNET_GROUP),
        placed_in: DEFAULT_DB_SUBNET_GROUP,
        security_group: None,
        performance_insights: false,
    },
    PlacementRow {
        case: "a group the caller created",
        identifier: "emu-place-caller-group",
        engine: "mysql",
        create_group: Some("emu-place-subnets-a"),
        named_group: Some("emu-place-subnets-a"),
        placed_in: "emu-place-subnets-a",
        security_group: None,
        performance_insights: false,
    },
    PlacementRow {
        case: "a group the caller created, named in another case",
        identifier: "emu-place-caller-group-folded",
        engine: "mariadb",
        create_group: Some("emu-place-subnets-b"),
        named_group: Some("EMU-Place-Subnets-B"),
        placed_in: "emu-place-subnets-b",
        security_group: None,
        performance_insights: false,
    },
    PlacementRow {
        case: "a group the caller created, with a VPC security group and Performance \
               Insights on",
        identifier: "emu-place-monitored-source",
        engine: "mysql",
        create_group: Some("emu-place-subnets-c"),
        named_group: Some("emu-place-subnets-c"),
        placed_in: "emu-place-subnets-c",
        security_group: Some(SECURITY_GROUP),
        performance_insights: true,
    },
    PlacementRow {
        case: "the account-owned group, with a VPC security group and Performance Insights on",
        identifier: "emu-place-monitored-account",
        engine: "postgres",
        create_group: None,
        named_group: None,
        placed_in: DEFAULT_DB_SUBNET_GROUP,
        security_group: Some(SECURITY_GROUP),
        performance_insights: true,
    },
];

/// `CreateDBSubnetGroup` for one row's own group.
async fn create_subnet_group(router: &MultiServiceRouter, name: &str) -> (u16, String) {
    let mut params: Vec<(&str, String)> = vec![
        ("DBSubnetGroupName", name.to_string()),
        (
            "DBSubnetGroupDescription",
            "the caller's own group for a provisioning placement row".to_string(),
        ),
    ];
    params.extend(
        SUBNETS
            .iter()
            .map(|(member, value)| (*member, (*value).to_string())),
    );
    call(router, "CreateDBSubnetGroup", &params).await
}

/// `CreateDBInstance` for one row.
async fn create_instance(router: &MultiServiceRouter, row: &PlacementRow) -> (u16, String) {
    let mut params: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
        ("DBInstanceClass", CLASS.to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ("AllocatedStorage", STORAGE_GIB.to_string()),
        ("StorageType", STORAGE_TYPE.to_string()),
        ("BackupRetentionPeriod", "0".to_string()),
        ("MultiAZ", "false".to_string()),
        ("PubliclyAccessible", "false".to_string()),
    ];
    if let Some(group) = row.named_group {
        params.push(("DBSubnetGroupName", group.to_string()));
    }
    if let Some(group_id) = row.security_group {
        params.push((
            "VpcSecurityGroupIds.VpcSecurityGroupId.1",
            group_id.to_string(),
        ));
    }
    if row.performance_insights {
        params.push(("EnablePerformanceInsights", "true".to_string()));
        params.push((
            "PerformanceInsightsRetentionPeriod",
            RETENTION.to_string(),
        ));
    }
    call(router, "CreateDBInstance", &params).await
}

/// The DB subnet group a reported `<DBInstance>` says it is placed in.
fn placed_in(case: &str, instance: &str) -> String {
    let reported = subtrees(instance, "DBSubnetGroup");
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: exactly one DBSubnetGroup must be reported for the instance, got \
         {instance}"
    );
    text(&reported[0], "DBSubnetGroupName")
}

/// The `DBInstanceStatus` a `DescribeDBInstances` body reports for its one instance, or
/// `None` when it carries none.
fn reported_status(body: &str) -> Option<String> {
    subtrees(body, "DBInstance")
        .first()
        .and_then(|block| optional_text(block, "DBInstanceStatus"))
}

#[tokio::test]
async fn an_accepted_create_settles_whatever_db_subnet_group_it_is_placed_in() {
    let router = emulator();

    for row in PLACEMENT_ROWS {
        if let Some(group) = row.create_group {
            expect_ok(row.case, create_subnet_group(&router, group).await);
        }

        // The create is answered in the TRANSIENT status, with the placement it asked for
        // and the resource id it was minted with.
        let created = expect_ok(row.case, create_instance(&router, row).await);
        let accepted = the_instance(row.case, &created);
        let answered = text(&accepted, "DBInstanceStatus");
        assert_eq!(
            answered, CREATING,
            "case {:?}: expected the create to be answered in {CREATING:?}, got {answered:?} \
             in {created}",
            row.case
        );
        let minted = text(&accepted, "DbiResourceId");
        assert!(
            !minted.is_empty(),
            "case {:?}: expected the create to mint a DbiResourceId, got {created}",
            row.case
        );
        let group = placed_in(row.case, &accepted);
        assert_eq!(
            group, row.placed_in,
            "case {:?}: expected the accepted instance to be placed in {:?}, got {group:?} in \
             {created}",
            row.case, row.placed_in
        );

        // The wait a client performs before it uses the instance: REPORTS only, so only a
        // transition this service's clock owes can end it.
        let (body, _polls) = poll_until(
            row.case,
            &format!("{} reaching {AVAILABLE}", row.identifier),
            || read_instance(&router, row.identifier),
            |status, body| status == 200 && reported_status(body).as_deref() == Some(AVAILABLE),
        )
        .await;
        let settled = the_instance(row.case, &body);

        // The settled record keeps everything its create decided.
        assert_eq!(
            text(&settled, "DbiResourceId"),
            minted,
            "case {:?}: expected the settled instance to keep the DbiResourceId {minted:?} it \
             was minted with, got {settled}",
            row.case
        );
        let group = placed_in(row.case, &settled);
        assert_eq!(
            group, row.placed_in,
            "case {:?}: expected the settled instance to report the group {:?} it was placed \
             in, got {group:?} in {settled}",
            row.case, row.placed_in
        );
        let engine = text(&settled, "Engine");
        assert_eq!(
            engine, row.engine,
            "case {:?}: expected the settled instance to run {:?}, got {engine:?} in {settled}",
            row.case, row.engine
        );
        let monitored = optional_text(&settled, "PerformanceInsightsEnabled");
        assert_eq!(
            monitored.as_deref() == Some("true"),
            row.performance_insights,
            "case {:?}: expected PerformanceInsightsEnabled {:?} on the settled instance, got \
             {monitored:?} in {settled}",
            row.case,
            row.performance_insights
        );
        if row.performance_insights {
            let retention = text(&settled, "PerformanceInsightsRetentionPeriod");
            assert_eq!(
                retention, RETENTION,
                "case {:?}: expected the retention period {RETENTION:?} the create asked for, \
                 got {retention:?} in {settled}",
                row.case
            );
        }

        // And a further report moves nothing that was not already due.
        let again = expect_ok(
            row.case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", row.identifier)],
            )
            .await,
        );
        let reported = reported_status(&again);
        assert_eq!(
            reported.as_deref(),
            Some(AVAILABLE),
            "case {:?}: a settled instance must stay {AVAILABLE:?}, got {reported:?} in {again}",
            row.case
        );
    }
}
