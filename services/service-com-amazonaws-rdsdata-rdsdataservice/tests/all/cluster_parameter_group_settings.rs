// SPDX-License-Identifier: CC0-1.0

//! The CONFIGURATION PARAMETERS a Data API session reads from the CLUSTER's own DB cluster
//! parameter group, driven end to end against the services that own the cluster and its secret
//! (the `Cloud` harness of `tests/all/call_preconditions.rs`).
//!
//! RULE under test: a DB cluster's engine runs with the parameters of the DB cluster parameter
//! group in force on it, so a parameter that group sets is a parameter of the server behind the
//! Data API: a statement reads it with `current_setting()`, under the name the group holds it —
//! an extension's namespaced option included — and a value the SESSION sets for the same
//! parameter overrides it for the rest of that session. Only a parameter neither the session
//! nor the group holds, and that the server has no value of its own for, is refused as
//! PostgreSQL refuses a parameter it does not have.
//!
//! The rows span what the rule generalises over: which parameter the group sets (one of an
//! extension's dotted namespace, one of the server's own settings, one whose value the
//! session's clock is read in), and whether the session has set a value of its own over it.

use serde_json::{json, Value};

use crate::call_preconditions::{when_cluster_status, Cloud, DATABASE};

/// The engine the cluster of these cases runs, and the parameter group FAMILY of that engine's
/// release line: the parameters below are the PostgreSQL family's
/// (`DBClusterParameterGroup$DBParameterGroupFamily`, "the DB cluster parameter group family
/// name").
const POSTGRESQL: &str = "aurora-postgresql";
const FAMILY: &str = "aurora-postgresql16";

/// The parameters the group of these cases sets, each (name, value).
///
/// `pgaudit.log` is an extension's own option, named in that extension's namespace, and
/// `search_path` and `timezone` are settings of the server itself; the values are this suite's
/// own, because what the rule is about is that the group's value is what the session reads.
const CONFIGURED: &[(&str, &str)] = &[
    ("pgaudit.log", "none"),
    ("search_path", "audit,public"),
    ("timezone", "Asia/Kolkata"),
];

/// The one string a statement answering a single column carries.
fn answered(case: &str, body: &Value) -> String {
    body["records"][0][0]["stringValue"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected one string, got {body}"))
        .to_string()
}

/// Create a DB cluster parameter group that sets [`CONFIGURED`] and put the cluster
/// `identifier` on it, the way a client configures a cluster.
async fn configure(cloud: &Cloud, identifier: &str, group: &str) {
    cloud
        .rds()
        .create_db_cluster_parameter_group()
        .db_cluster_parameter_group_name(group)
        .db_parameter_group_family(FAMILY)
        .description("the parameters this cluster runs with")
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "CreateDBClusterParameterGroup {group} must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
    let mut modify = cloud
        .rds()
        .modify_db_cluster_parameter_group()
        .db_cluster_parameter_group_name(group);
    for (name, value) in CONFIGURED {
        modify = modify.parameters(
            aws_sdk_rds::types::Parameter::builder()
                .parameter_name(*name)
                .parameter_value(*value)
                .apply_method(aws_sdk_rds::types::ApplyMethod::Immediate)
                .build(),
        );
    }
    modify.send().await.unwrap_or_else(|error| {
        panic!(
            "ModifyDBClusterParameterGroup {group} must be served: {}",
            aws_smithy_types::error::display::DisplayErrorContext(&error)
        )
    });
    // A change to a cluster's configuration is applied in the state the control plane settles
    // it to, so the loop waits for that CONDITION before the group is put on the cluster.
    when_cluster_status(cloud, identifier, "available").await;
    cloud
        .rds()
        .modify_db_cluster()
        .db_cluster_identifier(identifier)
        .db_cluster_parameter_group_name(group)
        .apply_immediately(true)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "ModifyDBCluster {identifier} must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
}

/// RULE: a parameter the cluster's DB cluster parameter group sets is a parameter of the server
/// the Data API serves — `current_setting()` answers the group's value for it, whatever the
/// parameter — while a parameter nothing holds is refused as PostgreSQL refuses one.
#[tokio::test]
async fn a_statement_reads_the_parameters_the_clusters_group_sets() {
    let cloud = Cloud::new();
    let identifier = "group-parameters";
    let (cluster, secret) = cloud
        .create_cluster_running(identifier, POSTGRESQL, true)
        .await;
    configure(&cloud, identifier, "group-parameters-cpg").await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(cluster.clone());
        members["secretArn"] = json!(secret.clone());
        members["database"] = json!(DATABASE);
        members
    };

    for (name, value) in CONFIGURED {
        let case = format!("the group's {name}");
        let read = cloud
            .run(call(json!({
                "sql": format!("SELECT current_setting('{name}') AS held"),
            })))
            .await;
        assert_eq!(
            answered(&case, &read),
            *value,
            "case {case:?}: expected the value the group sets, got {read}"
        );
    }

    // A parameter NEITHER the group nor the server holds is still refused, in the words
    // PostgreSQL refuses one it does not have: the group's list is what the server has, not a
    // licence to answer for every name.
    let (status, refused) = cloud
        .execute(call(json!({
            "sql": "SELECT current_setting('pgaudit.log_level') AS held",
        })))
        .await;
    assert_eq!(
        (status, crate::call_preconditions::message(&refused)),
        (
            400,
            "ERROR: unrecognized configuration parameter \"pgaudit.log_level\"; SQLState: 42704"
        ),
        "case \"a parameter nothing holds\": expected PostgreSQL's own refusal, got {refused}"
    );

    // And the zone the session reads its clock in is the one the group sets, which is what a
    // value written out in local time is stated in.
    let zone = cloud
        .run(call(json!({
            "sql": "SELECT current_setting('TimeZone') AS held",
        })))
        .await;
    assert_eq!(
        answered("the zone the group sets", &zone),
        "Asia/Kolkata",
        "case \"the zone the group sets\": expected the session to read its clock in it, got {zone}"
    );
}

/// RULE's other half: a value the SESSION sets for a parameter the group also sets is what the
/// rest of that session reads — and a call of its own, which is a session of its own, reads the
/// group's value again.
#[tokio::test]
async fn a_session_sets_its_own_value_over_the_one_the_group_holds() {
    let cloud = Cloud::new();
    let identifier = "group-parameters-session";
    let (cluster, secret) = cloud
        .create_cluster_running(identifier, POSTGRESQL, true)
        .await;
    configure(&cloud, identifier, "group-parameters-session-cpg").await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(cluster.clone());
        members["secretArn"] = json!(secret.clone());
        members
    };

    // (case, the parameter, the value the session sets, the value the group holds)
    let rows: &[(&str, &str, &str)] = &[
        ("an extension's namespaced option", "pgaudit.log", "ddl,role"),
        ("a setting of the server itself", "search_path", "public"),
    ];
    for (case, parameter, set_to) in rows {
        let (status, opened) = cloud
            .call("/BeginTransaction", call(json!({"database": DATABASE})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: BeginTransaction must be served, got {opened}"
        );
        let transaction = opened["transactionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an opened transaction reports its id"))
            .to_string();
        let inside = |sql: String| call(json!({"sql": sql, "transactionId": transaction.clone()}));

        // The session starts from the group's configuration ...
        let configured = CONFIGURED
            .iter()
            .find(|(name, _)| name == parameter)
            .map(|(_, value)| *value)
            .unwrap_or_else(|| panic!("case {case:?}: the group sets {parameter}"));
        let before = cloud
            .run(inside(format!(
                "SELECT current_setting('{parameter}') AS held"
            )))
            .await;
        assert_eq!(
            answered(case, &before),
            configured,
            "case {case:?}: expected the group's value at the session's start, got {before}"
        );

        // ... and a `SET` of its own overrides it for the rest of the session.
        let (status, set) = cloud
            .execute(inside(format!("SET {parameter} TO '{set_to}'")))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setting the parameter must be served, got {set}"
        );
        let after = cloud
            .run(inside(format!(
                "SELECT current_setting('{parameter}') AS held"
            )))
            .await;
        assert_eq!(
            answered(case, &after),
            *set_to,
            "case {case:?}: expected the value the session set, got {after}"
        );

        let (status, rolled_back) = cloud
            .call(
                "/RollbackTransaction",
                call(json!({"transactionId": transaction})),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the transaction must still roll back, got {rolled_back}"
        );

        // A call quoting no transaction is a session of its own, which starts from the
        // configuration again.
        let outside = cloud
            .run(call(json!({
                "sql": format!("SELECT current_setting('{parameter}') AS held"),
                "database": DATABASE,
            })))
            .await;
        assert_eq!(
            answered(case, &outside),
            configured,
            "case {case:?}: expected a session of its own to read the group's value, got {outside}"
        );
    }
}
