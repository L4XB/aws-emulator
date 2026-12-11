// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH cluster parameters a MySQL-compatible DB CLUSTER parameter group
//! family publishes, and for the published record of each: the rows
//! `DescribeEngineDefaultClusterParameters` projects into `EngineDefaults.Parameters`.
//!
//! The rules under test, each asserted over a TABLE spanning the kinds of row the published
//! list holds rather than over one of them:
//!
//! 1. A published row carries the engine catalog's OWN text and columns: `Description` is that
//!    catalog's sentence byte for byte, and `DataType`, `AllowedValues`, `ParameterValue` and
//!    `MinimumEngineVersion` are its own columns, the same answer whichever family of the
//!    engine is asked for.
//! 2. The CLUSTER list publishes what is settled for the cluster as a WHOLE. A setting the
//!    engine settles below the cluster — for the DB instance that runs a query, or for the
//!    session that opens — is in no family's cluster list, and the one of them this front door
//!    publishes a record for is reported by the PER-INSTANCE report of the same family instead.
//! 3. `Parameter$SupportedEngineModes` is "the valid DB engine modes" of the PARAMETER: a row
//!    configuring the DB instances a cluster runs itself publishes the provisioned mode alone,
//!    while a row configuring a facility an Aurora Serverless v1 cluster also runs publishes
//!    that mode beside it.
//! 4. A name the cluster list publishes is a parameter a caller may set on a DB cluster
//!    parameter group of that family, which reads back as that group's own setting: the
//!    published catalog and the engine's settings namespace agree about what exists.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST
//! carrying the SigV4 credential scope the router keys on, and the assertions read the XML the
//! emulator answers with.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::APPLY_TYPE_DYNAMIC;

use crate::db_instances::{call, emulator, expect_ok, subtrees, text, texts};
use crate::engine_default_parameters::{reported, Reported};

/// The cluster-level engine-default report.
const CLUSTER_DEFAULTS: &str = "DescribeEngineDefaultClusterParameters";

/// The per-instance engine-default report of the same family.
const INSTANCE_DEFAULTS: &str = "DescribeEngineDefaultParameters";

/// One published row this suite holds the cluster-level report to.
struct Row {
    /// The case, naming what kind of row it is.
    case: &'static str,
    /// The DB cluster parameter group family the row is read from.
    family: &'static str,
    /// `ParameterName`.
    name: &'static str,
    /// `Description`, the published sentence carried byte for byte.
    description: &'static str,
    /// `DataType`.
    data_type: &'static str,
    /// `AllowedValues`, or `None` where the engine bounds the value by nothing.
    allowed_values: Option<&'static str>,
    /// `ParameterValue`, or `None` where the engine publishes no default of its own.
    value: Option<&'static str>,
    /// `MinimumEngineVersion`, or `None` for a row the engine has carried all along.
    minimum_engine_version: Option<&'static str>,
}

/// The whole published list of `family`, in one page, asserted to answer 200.
async fn cluster_list(router: &MultiServiceRouter, case: &str, family: &str) -> Vec<Reported> {
    let body = expect_ok(
        case,
        call(
            router,
            CLUSTER_DEFAULTS,
            // The largest page the operation admits ("Constraints: Minimum 20, maximum 100"),
            // so a row is looked up in the list rather than paged to.
            &[
                ("DBParameterGroupFamily", family),
                ("MaxRecords", "100"),
            ],
        )
        .await,
    );
    reported(&body)
}

/// The row named `name` of `rows`, or a panic naming the list that lacks it.
fn row<'a>(case: &str, rows: &'a [Reported], name: &str) -> &'a Reported {
    rows.iter()
        .find(|reported| reported.name == name)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the published list to carry {name}, got {:?}",
                rows.iter().map(|row| &row.name).collect::<Vec<_>>()
            )
        })
}

#[tokio::test]
async fn a_published_cluster_row_carries_the_catalogs_own_text_and_columns() {
    let router = emulator();

    // The rows differ along what a published record varies in: the switch whose value comes out
    // of a two-state domain and names the release it arrived in, the engine's own Amazon S3
    // statement roles, and the `aws_default_` integration roles — each bounded by no domain and
    // given no default — read from both Aurora MySQL release lines and from the RDS for MySQL
    // family that runs the same server in a Multi-AZ DB cluster.
    let rows: &[Row] = &[
        Row {
            case: "the reader-isolation switch, on the line that introduced it",
            family: "aurora-mysql5.7",
            name: "aurora_read_replica_read_committed",
            description: "Enable support for ANSI SQL Read Committed isolation level on Aurora \
                          reader nodes",
            data_type: "string",
            allowed_values: Some("ON,OFF"),
            value: Some("OFF"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.07.0"),
        },
        Row {
            case: "the same switch read from the later release line",
            family: "aurora-mysql8.0",
            name: "aurora_read_replica_read_committed",
            description: "Enable support for ANSI SQL Read Committed isolation level on Aurora \
                          reader nodes",
            data_type: "string",
            allowed_values: Some("ON,OFF"),
            value: Some("OFF"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.07.0"),
        },
        Row {
            case: "the role the engine loads from Amazon S3 under",
            family: "aurora-mysql5.7",
            name: "aurora_load_from_s3_role",
            description: "IAM role ARN used to load data from AWS S3",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the role the engine selects data out to Amazon S3 under",
            family: "aurora-mysql5.7",
            name: "aurora_select_into_s3_role",
            description: "IAM role ARN used to select data into AWS S3",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "that same role row read from the RDS for MySQL cluster family",
            family: "mysql8.0",
            name: "aurora_select_into_s3_role",
            description: "IAM role ARN used to select data into AWS S3",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "a machine-learning integration role",
            family: "aurora-mysql5.7",
            name: "aws_default_comprehend_role",
            description: "Default IAM role ARN used for integration with AWS Comprehend",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the second machine-learning integration role",
            family: "aurora-mysql5.7",
            name: "aws_default_sagemaker_role",
            description: "Default IAM role ARN used for integration with AWS Sagemaker",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the role the engine invokes AWS Lambda under",
            family: "aurora-mysql5.7",
            name: "aws_default_lambda_role",
            description: "Default IAM role ARN used to access AWS Lambda Service",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the role the engine reaches Amazon CloudWatch Logs under",
            family: "aurora-mysql5.7",
            name: "aws_default_logs_role",
            description: "Default IAM role ARN used to access AWS CloudWatch Logs Service",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Row {
            case: "the default Amazon S3 role, read from the later release line",
            family: "aurora-mysql8.0",
            name: "aws_default_s3_role",
            description: "Default IAM role ARN used to access AWS S3 Service",
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
    ];

    for expected in rows {
        let case = format!("{} ({} of {})", expected.case, expected.name, expected.family);
        let published = cluster_list(&router, &case, expected.family).await;
        let reported = row(&case, &published, expected.name);
        assert_eq!(
            reported.description.as_deref(),
            Some(expected.description),
            "case {case:?}: expected the published sentence byte for byte, got {reported:?}"
        );
        assert_eq!(
            (
                reported.apply_type.as_deref(),
                reported.data_type.as_deref(),
                reported.allowed_values.as_deref(),
                reported.value.as_deref(),
                reported.minimum_engine_version.as_deref(),
            ),
            (
                Some(APPLY_TYPE_DYNAMIC),
                Some(expected.data_type),
                expected.allowed_values,
                expected.value,
                expected.minimum_engine_version,
            ),
            "case {case:?}: expected the published columns of this row, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn the_cluster_list_publishes_no_setting_settled_below_the_cluster() {
    let router = emulator();

    // Settings the engine settles for ONE instance or ONE session rather than for the cluster:
    // the transaction mode a connection opens in, and whether the instance running a query may
    // run it in parallel.
    const BELOW_THE_CLUSTER: [&str; 2] = ["autocommit", "aurora_parallel_query"];

    for family in ["aurora-mysql5.7", "aurora-mysql8.0", "mysql8.0"] {
        let case = format!("the cluster defaults of {family}");
        let published = cluster_list(&router, &case, family).await;
        let names: Vec<String> = published.iter().map(|row| row.name.clone()).collect();
        assert!(
            !names.is_empty(),
            "case {case:?}: this family publishes cluster-level defaults"
        );
        for name in BELOW_THE_CLUSTER {
            assert!(
                !names.contains(&name.to_string()),
                "case {case:?}: {name} is settled below the cluster, so the cluster list \
                 carries no row for it, got {names:?}"
            );
        }

        // The one of them this front door publishes a record for is the PER-INSTANCE list's,
        // which reports it with the engine's own columns.
        let body = expect_ok(
            &case,
            call(
                &router,
                INSTANCE_DEFAULTS,
                &[
                    ("DBParameterGroupFamily", family),
                    ("MaxRecords", "100"),
                    ("Filters.Filter.1.Name", "parameter-name"),
                    ("Filters.Filter.1.Values.Value.1", "autocommit"),
                ],
            )
            .await,
        );
        let instance = reported(&body);
        let autocommit = row(&case, &instance, "autocommit");
        assert_eq!(
            (
                autocommit.description.as_deref(),
                autocommit.data_type.as_deref(),
                autocommit.value.as_deref(),
            ),
            (Some("Sets the autocommit mode"), Some("boolean"), Some("1")),
            "case {case:?}: expected the per-instance published record of autocommit, got \
             {autocommit:?}"
        );
    }
}

#[tokio::test]
async fn the_engine_modes_a_cluster_row_publishes_are_the_rows_own_column() {
    let router = emulator();

    // `(case, family, parameter, the modes the published record carries)`. The rows span the
    // facility an Aurora Serverless v1 cluster also runs — invoking an AWS Lambda function —
    // against the integration roles, server settings and switches that configure the DB
    // instances a cluster runs itself, read from both release lines.
    let rows: [(&str, &str, &str, &[&str]); 5] = [
        (
            "the Lambda integration role",
            "aurora-mysql5.7",
            "aws_default_lambda_role",
            &["provisioned", "serverless"],
        ),
        (
            "the same role on the later release line",
            "aurora-mysql8.0",
            "aws_default_lambda_role",
            &["provisioned", "serverless"],
        ),
        (
            "another integration role of the same family",
            "aurora-mysql5.7",
            "aws_default_s3_role",
            &["provisioned"],
        ),
        (
            "a switch of the cluster's own instances",
            "aurora-mysql5.7",
            "aurora_read_replica_read_committed",
            &["provisioned"],
        ),
        (
            "a server setting of the whole cluster",
            "aurora-mysql8.0",
            "binlog_format",
            &["provisioned"],
        ),
    ];

    for (case, family, name, expected) in rows {
        let case = format!("{case} ({name} of {family})");
        let body = expect_ok(
            &case,
            call(
                &router,
                CLUSTER_DEFAULTS,
                &[
                    ("DBParameterGroupFamily", family),
                    ("MaxRecords", "100"),
                ],
            )
            .await,
        );
        let row = subtrees(&body, "Parameter")
            .into_iter()
            .find(|parameter| text(parameter, "ParameterName") == name)
            .unwrap_or_else(|| panic!("case {case:?}: expected the list to carry {name}"));
        let modes = subtrees(&row, "SupportedEngineModes");
        assert_eq!(
            modes.len(),
            1,
            "case {case:?}: expected one SupportedEngineModes element, got {row}"
        );
        assert_eq!(
            texts(&modes[0], "member"),
            expected.iter().map(|mode| (*mode).to_string()).collect::<Vec<String>>(),
            "case {case:?}: expected the modes this row is published as valid in, got {row}"
        );
    }
}

#[tokio::test]
async fn a_published_cluster_row_is_a_parameter_a_group_of_the_family_carries() {
    let router = emulator();

    // One row of each kind the list holds: an integration role ARN, the engine's own S3
    // statement role, and the reader-isolation switch set to the other state of its domain.
    let rows: [(&str, &str, &str); 3] = [
        (
            "an integration role ARN",
            "aws_default_logs_role",
            "arn:aws:iam::123456789012:role/aurora-cloudwatch-logs",
        ),
        (
            "the engine's own Amazon S3 statement role",
            "aurora_select_into_s3_role",
            "arn:aws:iam::123456789012:role/aurora-select-into-s3",
        ),
        (
            "the reader-isolation switch, at the other state of its domain",
            "aurora_read_replica_read_committed",
            "ON",
        ),
    ];

    for (index, (case, name, value)) in rows.into_iter().enumerate() {
        let group = format!("published-cluster-row-{index}");
        expect_ok(
            case,
            call(
                &router,
                "CreateDBClusterParameterGroup",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("DBParameterGroupFamily", "aurora-mysql5.7"),
                    ("Description", "a group under test"),
                ],
            )
            .await,
        );
        expect_ok(
            case,
            call(
                &router,
                "ModifyDBClusterParameterGroup",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("Parameters.Parameter.1.ParameterName", name),
                    ("Parameters.Parameter.1.ParameterValue", value),
                ],
            )
            .await,
        );
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeDBClusterParameters",
                &[
                    ("DBClusterParameterGroupName", group.as_str()),
                    ("Source", "user"),
                ],
            )
            .await,
        );
        let held = reported(&body);
        let setting = row(case, &held, name);
        assert_eq!(
            setting.value.as_deref(),
            Some(value),
            "case {case:?}: expected the group to report the value it was given, got {setting:?}"
        );
    }
}
