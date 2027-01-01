// SPDX-License-Identifier: CC0-1.0

//! The whole chain a Data API client provisions before it can run a statement — an Aurora DB
//! cluster, its member DB instances, the admin-user secret Amazon RDS manages for it — read
//! back over the wire, and the statement that follows it.
//!
//! RULE: a resource a create answers in a NON-TERMINAL status reaches its terminal status on
//! the CLOCK alone, at a fixed instant after the call that started it — no read advances it
//! and no read is needed to make it due — and sibling resources are owed their transitions
//! CONCURRENTLY, each from its own create. So a client that waits for the step it started
//! LAST finds every step it started earlier already terminal: a chain of independent
//! provisioning steps converges in about one such span altogether, not one span (nor one
//! client poll) per step. `DescribeDBClusters` then reports `Status` `available`,
//! `DescribeDBInstances` reports `DBInstanceStatus` `available` for each member,
//! `MasterUserSecret$SecretStatus` is `active` with the credentials retrievable from Secrets
//! Manager, and `ExecuteStatement` answers on the cluster's HTTP endpoint.
//!
//! The chain spans three services on one engine — Amazon RDS holds the cluster and its
//! members, Secrets Manager holds the secret RDS minted through a hop dispatched back into the
//! same router, and this service resolves both before it runs a statement — so the suite drives
//! the emulator [`crate::call_preconditions`] assembles, which mounts those owners beside this
//! service over one engine, exactly as the production router mounts them.
//!
//! The rows differ along what the rule generalises over: the Aurora engine family, and how
//! many independent children the cluster is provisioned with (a composite with one member
//! and one with two — more children do not cost more spans).
//!
//! The statement at the end is the one a client makes once the chain has converged, which is
//! what shows the chain really did converge: a `typeHint` of `DATE` names the type its
//! `stringValue` is sent as, so a string that is not a date of the documented `YYYY-MM-DD`
//! form is refused with the fixed parse-error sentence of that type and a date of that form
//! is served. The whole table of hints and faults lives in [`crate::sql_data_api`]; the few
//! rows here are the end of this chain.
//!
//! Sources: `smithy_query(query="operation", operation="CreateDBCluster")` and
//! `smithy_query(query="operation", operation="DescribeDBInstances")` on the rds model for
//! `EnableHttpEndpoint`, `ManageMasterUserPassword`, `Status`, `DBInstanceStatus` and
//! `MasterUserSecret`; `smithy_query(query="shape", shape="SqlParameter")` on the rdsdata
//! model for `typeHint` and the `DATE` form.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::call_preconditions::{error_code, message, Cloud, DATABASE, MASTER_USER};

/// How often a poll looks again, and how long it keeps looking: what the poll waits for is
/// owed by the CLOCK, so it waits for the CONDITION under a generous deadline rather than
/// for a fixed span.
const LOOK: Duration = Duration::from_millis(50);
const DEADLINE: Duration = Duration::from_secs(120);

/// `DBCluster$Status` / `DBInstance$DBInstanceStatus` once the resource is usable.
const AVAILABLE: &str = "available";

/// `MasterUserSecret$SecretStatus` while the secret is being created, and once it can be
/// used.
const SECRET_CREATING: &str = "creating";
const SECRET_ACTIVE: &str = "active";

/// The error a failure to READ a parameter the request SENT as a value of the type its hint
/// named reaches the caller in, and the two faults the reader of a date reports.
const DATABASE_ERROR: &str = "DatabaseErrorException";
const DATE_INVALID_CHARACTERS: &str = "Parse Error for Date: input contains invalid characters";
const DATE_TRAILING_INPUT: &str = "Parse Error for Date: trailing input";

/// One row: the engine family the cluster runs and how many member DB instances it is
/// provisioned with.
struct Row {
    case: &'static str,
    engine: &'static str,
    instance_class: &'static str,
    members: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "an Aurora PostgreSQL cluster with one member",
        engine: "aurora-postgresql",
        instance_class: "db.r6g.large",
        members: 1,
    },
    Row {
        case: "an Aurora MySQL cluster with one member",
        engine: "aurora-mysql",
        instance_class: "db.t3.medium",
        members: 1,
    },
    Row {
        case: "an Aurora PostgreSQL cluster with two members",
        engine: "aurora-postgresql",
        instance_class: "db.r6g.large",
        members: 2,
    },
];

/// One `DATE`-hinted parameter: the string sent, and either the answer it is served as or
/// the sentence it is refused with.
///
/// `DATE` is `YYYY-MM-DD` (`smithy_query(query="shape", shape="SqlParameter")`, member
/// `typeHint`), so the first row is a date of that form and the rest are strings that are
/// not one: another calendar's order, a day the calendar does not have, a month it does not
/// have, and a date of the form with a time left over after it.
const DATE_CASES: &[(&str, Option<&str>)] = &[
    ("2026-10-22", None),
    ("22/10/2026", Some(DATE_INVALID_CHARACTERS)),
    ("2026-02-30", Some(DATE_INVALID_CHARACTERS)),
    ("2026-13-01", Some(DATE_INVALID_CHARACTERS)),
    ("2026-10-22T00:00", Some(DATE_TRAILING_INPUT)),
];

/// The `DBInstanceStatus` a single `DescribeDBInstances` read reports for `identifier`.
async fn instance_status(cloud: &Cloud, case: &str, identifier: &str) -> String {
    let read = cloud
        .rds()
        .describe_db_instances()
        .db_instance_identifier(identifier)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: DescribeDBInstances({identifier:?}) must succeed: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
    read.db_instances()
        .first()
        .and_then(aws_sdk_rds::types::DbInstance::db_instance_status)
        .unwrap_or_else(|| panic!("case {case:?}: the report carries {identifier:?}: {read:?}"))
        .to_string()
}

#[tokio::test]
async fn the_aurora_data_api_provisioning_chain_converges_without_a_poll_per_step() {
    let cloud = Cloud::new();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let cluster_id = format!("emu-chain-cluster-{index}");

        // 1. The cluster is created, and the create answers a NON-TERMINAL status: the span
        //    the clock owes is never zero, so a client really does have to wait for it.
        let created = cloud
            .rds()
            .create_db_cluster()
            .db_cluster_identifier(&cluster_id)
            .engine(row.engine)
            .master_username(MASTER_USER)
            .manage_master_user_password(true)
            .database_name(DATABASE)
            .enable_http_endpoint(true)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: CreateDBCluster({cluster_id:?}) must be served: {}",
                    aws_smithy_types::error::display::DisplayErrorContext(&error)
                )
            });
        let cluster = created
            .db_cluster()
            .unwrap_or_else(|| panic!("case {case:?}: CreateDBCluster reports its cluster"));
        let cluster_arn = cluster
            .db_cluster_arn()
            .unwrap_or_else(|| panic!("case {case:?}: a created cluster carries its ARN"))
            .to_string();
        let reported = cluster.status().unwrap_or_default();
        assert_ne!(
            reported, AVAILABLE,
            "case {case:?}: expected the create of {cluster_id:?} to answer a status the clock \
             still owes, got {reported:?}"
        );
        let minted = cluster.master_user_secret().unwrap_or_else(|| {
            panic!("case {case:?}: a managed-password cluster reports its secret: {cluster:?}")
        });
        let secret_arn = minted
            .secret_arn()
            .unwrap_or_else(|| panic!("case {case:?}: the minted secret carries its ARN"))
            .to_string();
        assert_eq!(
            minted.secret_status(),
            Some(SECRET_CREATING),
            "case {case:?}: expected the minted secret of {cluster_id:?} to answer \
             {SECRET_CREATING:?}, got {minted:?}"
        );

        // 2. Its members are created, each answering a non-terminal status of its own. They
        //    are started one after another and NOT waited for in between: their transitions
        //    are owed concurrently.
        let member_ids: Vec<String> = (0..row.members)
            .map(|member| format!("emu-chain-member-{index}-{member}"))
            .collect();
        for member_id in &member_ids {
            let created = cloud
                .rds()
                .create_db_instance()
                .db_instance_identifier(member_id)
                .db_cluster_identifier(&cluster_id)
                .engine(row.engine)
                .db_instance_class(row.instance_class)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: CreateDBInstance({member_id:?}) must be served: {}",
                        aws_smithy_types::error::display::DisplayErrorContext(&error)
                    )
                });
            let reported = created
                .db_instance()
                .and_then(aws_sdk_rds::types::DbInstance::db_instance_status)
                .unwrap_or_default();
            assert_ne!(
                reported, AVAILABLE,
                "case {case:?}: expected the create of {member_id:?} to answer a status the clock \
                 still owes, got {reported:?}"
            );
        }

        // 3. The client waits for the step it started LAST — the member created last — and
        //    for nothing else.
        let last_member = member_ids
            .last()
            .expect("every row provisions at least one member");
        let deadline = Instant::now() + DEADLINE;
        loop {
            let reported = instance_status(&cloud, case, last_member).await;
            if reported == AVAILABLE {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {last_member:?} must reach {AVAILABLE:?} on its own, last \
                 reported {reported:?}"
            );
            tokio::time::sleep(LOOK).await;
        }

        // 4. And every step it started EARLIER is already terminal, each read ONCE and
        //    polled for no further: no step of the chain costs a poll of its own.
        for member_id in member_ids.iter().rev().skip(1) {
            let reported = instance_status(&cloud, case, member_id).await;
            assert_eq!(
                reported, AVAILABLE,
                "case {case:?}: expected {member_id:?}, started before {last_member:?}, to be \
                 {AVAILABLE:?} already, got {reported:?}"
            );
        }
        let read = cloud
            .rds()
            .describe_db_clusters()
            .db_cluster_identifier(&cluster_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: DescribeDBClusters({cluster_id:?}) must succeed: {}",
                    aws_smithy_types::error::display::DisplayErrorContext(&error)
                )
            });
        let settled = read
            .db_clusters()
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the report carries the cluster: {read:?}"));
        let reported = settled.status().unwrap_or_default();
        assert_eq!(
            reported, AVAILABLE,
            "case {case:?}: expected {cluster_id:?}, started before its members, to be \
             {AVAILABLE:?} already, got {reported:?} in {settled:?}"
        );
        let reported = settled
            .master_user_secret()
            .and_then(aws_sdk_rds::types::MasterUserSecret::secret_status)
            .unwrap_or_default();
        assert_eq!(
            reported, SECRET_ACTIVE,
            "case {case:?}: expected the managed secret of {cluster_id:?} to be {SECRET_ACTIVE:?} \
             already, got {reported:?} in {settled:?}"
        );

        // The credentials that secret holds are retrievable from Secrets Manager, which is
        // what the statement below authenticates with: the status it reports is backed by a
        // secret the owning service really stored.
        let held = cloud
            .secrets()
            .get_secret_value()
            .secret_id(&secret_arn)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: GetSecretValue({secret_arn:?}) must be served: {}",
                    aws_smithy_types::error::display::DisplayErrorContext(&error)
                )
            });
        let document: Value = serde_json::from_str(held.secret_string().unwrap_or_default())
            .unwrap_or_else(|_| {
                panic!("case {case:?}: the managed secret holds a credentials document: {held:?}")
            });
        assert_eq!(
            document.get("username").and_then(Value::as_str),
            Some(MASTER_USER),
            "case {case:?}: expected the secret to hold the master user the create named, got \
             {document}"
        );
        assert!(
            document
                .get("password")
                .and_then(Value::as_str)
                .is_some_and(|password| !password.is_empty()),
            "case {case:?}: expected the secret to hold a generated password, got {document}"
        );

        // 5. The Data API endpoint of that cluster answers, which is the end of the chain.
        let on_the_cluster = |members: Value| {
            let mut members = members;
            members["resourceArn"] = json!(cluster_arn);
            members["secretArn"] = json!(secret_arn);
            members["database"] = json!(DATABASE);
            members
        };
        let (status, answered) = cloud
            .execute(on_the_cluster(json!({"sql": "SELECT 1"})))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a statement on the converged cluster must be served, got {status} \
             with {answered}"
        );

        // And the `DATE` hint decides what the statement's string parameter may be.
        for (sent, refusal) in DATE_CASES {
            let (status, answered) = cloud
                .execute(on_the_cluster(json!({
                    "sql": "SELECT :d",
                    "parameters": [
                        { "name": "d", "value": { "stringValue": sent }, "typeHint": "DATE" },
                    ],
                })))
                .await;
            match refusal {
                None => {
                    assert_eq!(
                        status, 200,
                        "case {case:?} with DATE {sent:?}: a date of the documented form must be \
                         served, got {status} with {answered}"
                    );
                    assert_eq!(
                        answered["records"],
                        json!([[{ "stringValue": sent }]]),
                        "case {case:?} with DATE {sent:?}: expected the date to be selected back \
                         as it was sent, got {answered}"
                    );
                }
                Some(sentence) => {
                    assert_eq!(
                        status, 400,
                        "case {case:?} with DATE {sent:?}: a string that is no date must be \
                         refused, got {status} with {answered}"
                    );
                    assert_eq!(
                        error_code(&answered)
                            .rsplit('#')
                            .next()
                            .unwrap_or_default(),
                        DATABASE_ERROR,
                        "case {case:?} with DATE {sent:?}: expected {DATABASE_ERROR}, got \
                         {answered}"
                    );
                    assert_eq!(
                        message(&answered),
                        *sentence,
                        "case {case:?} with DATE {sent:?}: expected the fixed parse-error \
                         sentence, got {answered}"
                    );
                }
            }
        }
    }
}
