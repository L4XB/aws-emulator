// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a published status change names: the Redshift CLUSTER the
//! statement ran on.
//!
//! The RULE asserted here: the `resources` of the status change a submission that
//! asked for an event publishes carries the ARN of the Amazon Redshift cluster the
//! statement really ran on — `arn:aws:redshift:<region>:<account>:cluster:<cluster
//! name>`. A provisioned cluster is that cluster itself; a serverless workgroup is
//! compute provisioned for a namespace, and its statements run on the cluster that
//! compute is provisioned as, whose name is built from the workgroup's own id. So
//! the workgroup's own resource ARN, which belongs to another service's namespace,
//! is never what the event names: a rule or a consumer that joins the event to the
//! warehouse by the ARN of a Redshift cluster has to match.
//!
//! The rows span what the rule generalises over: WHICH kind of warehouse ran the
//! statement (a provisioned cluster, a serverless workgroup), HOW the submission
//! addressed it (a cluster identifier, a workgroup name, a workgroup ARN — the two
//! forms `WorkgroupNameString` admits), and WHICH workgroup it was, because the
//! cluster name carries that workgroup's own id and two workgroups must therefore
//! be named by two different clusters.
//!
//! The expected cluster name is assembled from the `workgroupId` READ back from the
//! serverless control plane that minted it, so nothing here depends on the Data API
//! agreeing with itself.

use serde_json::{json, Value};

use crate::emulator::{Warehouses, ADMIN_USER};
use crate::statement_status_change_events::{
    backing_cluster_arn, cluster_arn, collect, envelope_for, given_queue, given_rule,
    statement_event_pattern, wait_for_terminal,
};

/// The warehouses the rows run on, and the database each is created with.
const CLUSTER: &str = "event-cluster-arn-cluster";
const WORKGROUP: &str = "event-cluster-arn-workgroup";
/// A second workgroup, so the cluster an event names is read as that workgroup's
/// own rather than as one constant every workgroup shares.
const OTHER_WORKGROUP: &str = "event-cluster-arn-other-workgroup";
const DATABASE: &str = "devdb";

/// A statement the engine runs to completion.
const FINISHING_SQL: &str = "SELECT 1";

/// How a row's submission addresses the warehouse it runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Address {
    /// `ClusterIdentifier`, naming a provisioned cluster.
    ClusterIdentifier,
    /// `WorkgroupName`, naming a serverless workgroup by its name.
    WorkgroupName(&'static str),
    /// `WorkgroupName`, carrying the workgroup's own ARN, which the member's
    /// pattern admits beside the name.
    WorkgroupArn(&'static str),
}

/// One row: how the submission names its warehouse, and which warehouse that is.
struct Row {
    case: &'static str,
    address: Address,
}

const ROWS: &[Row] = &[
    Row {
        case: "a statement on a provisioned cluster",
        address: Address::ClusterIdentifier,
    },
    Row {
        case: "a statement on a workgroup named by name",
        address: Address::WorkgroupName(WORKGROUP),
    },
    Row {
        case: "a statement on the same workgroup named by ARN",
        address: Address::WorkgroupArn(WORKGROUP),
    },
    Row {
        case: "a statement on another workgroup",
        address: Address::WorkgroupName(OTHER_WORKGROUP),
    },
];

/// The submit one row makes, with the warehouse addressed as the row states.
/// `arn_of` answers the ARN the serverless control plane minted for a workgroup.
fn submit_request(row: &Row, arn_of: impl Fn(&str) -> String) -> Value {
    let mut request = match row.address {
        Address::ClusterIdentifier => json!({
            "ClusterIdentifier": CLUSTER,
            "Database": DATABASE,
            "DbUser": ADMIN_USER,
        }),
        // A workgroup derives "the database user name ... from the IAM identity",
        // so a request naming one names no user.
        Address::WorkgroupName(workgroup) => json!({
            "WorkgroupName": workgroup,
            "Database": DATABASE,
        }),
        Address::WorkgroupArn(workgroup) => json!({
            "WorkgroupName": arn_of(workgroup),
            "Database": DATABASE,
        }),
    };
    request["Sql"] = json!(FINISHING_SQL);
    request["WithEvent"] = json!(true);
    request
}

/// RULE: every status change published for a statement names in `resources` the
/// ARN of the Redshift cluster that statement ran on, and nothing else.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_published_status_change_names_the_cluster_the_statement_ran_on() {
    let emulator = Warehouses::new();
    emulator
        .create_cluster_with_database(CLUSTER, Some(DATABASE))
        .await;
    let workgroup_arn = emulator
        .create_workgroup_with_database(WORKGROUP, Some(DATABASE))
        .await;
    let other_workgroup_arn = emulator
        .create_workgroup_with_database(OTHER_WORKGROUP, Some(DATABASE))
        .await;

    // What each warehouse's statements run on, assembled from what the control
    // plane that owns the warehouse publishes about it.
    let expected_cluster = cluster_arn(CLUSTER);
    let expected_workgroup_cluster = backing_cluster_arn(&emulator, WORKGROUP).await;
    let expected_other_cluster = backing_cluster_arn(&emulator, OTHER_WORKGROUP).await;
    assert_ne!(
        expected_workgroup_cluster, expected_other_cluster,
        "two workgroups must run on two different clusters, got {expected_workgroup_cluster} for \
         both"
    );

    let (url, queue_arn) = given_queue(&emulator, "cluster-named-events").await;
    given_rule(
        &emulator,
        "statement-status-changes",
        &statement_event_pattern(),
        &[queue_arn.as_str()],
    )
    .await;

    for row in ROWS {
        let expected = match row.address {
            Address::ClusterIdentifier => expected_cluster.as_str(),
            Address::WorkgroupName(workgroup) | Address::WorkgroupArn(workgroup) => {
                if workgroup == OTHER_WORKGROUP {
                    expected_other_cluster.as_str()
                } else {
                    expected_workgroup_cluster.as_str()
                }
            }
        };
        let case = row.case;
        let request = submit_request(row, |workgroup| {
            if workgroup == OTHER_WORKGROUP {
                other_workgroup_arn.clone()
            } else {
                workgroup_arn.clone()
            }
        });
        let answered = emulator.data_ok("ExecuteStatement", &request).await;
        let id = answered["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no Id in {answered}"))
            .to_string();
        let record = wait_for_terminal(&emulator, case, &id).await;
        assert_eq!(
            record["Status"],
            json!("FINISHED"),
            "case {case:?}: expected the statement to finish, got {record}"
        );

        let delivered = collect(&emulator, &url, 1).await;
        let envelope = envelope_for(case, &delivered, &id);
        let resources = envelope.pointer("/resources").cloned().unwrap_or(Value::Null);
        assert_eq!(
            resources,
            json!([expected]),
            "case {case:?}: expected the announcement to name {expected}, got {resources} in \
             {envelope}"
        );
        // And never the workgroup resource itself, whose ARN belongs to the
        // serverless namespace rather than to Amazon Redshift.
        for workgroup_resource in [workgroup_arn.as_str(), other_workgroup_arn.as_str()] {
            assert_ne!(
                resources,
                json!([workgroup_resource]),
                "case {case:?}: a workgroup's own ARN names no Redshift cluster, got {resources} \
                 in {envelope}"
            );
        }
    }
}
