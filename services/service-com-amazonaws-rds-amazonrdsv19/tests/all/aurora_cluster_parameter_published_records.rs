// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the published RECORD of one Aurora MySQL cluster parameter, as
//! `DescribeEngineDefaultClusterParameters` reports it: the sentence the engine's own catalog
//! gives the parameter, the source the value it runs at comes from, and the apply type, data
//! type, allowed values and earliest engine version published with it.
//!
//! The rules under test, each asserted over a TABLE of entries spanning the kinds of record a
//! cluster parameter has rather than over one of them:
//!
//! 1. `Parameter$Description` is the published sentence of the entry, carried byte for byte —
//!    a report never paraphrases what a parameter does, so the text a caller reads is the text
//!    the engine's own list gives it.
//! 2. `Parameter$Source` is where the value comes from: `system` for a parameter whose value
//!    the managed SERVICE supplies — the pair that bounds the connections its write-forwarding
//!    layer opens — and `engine-default` for one the engine's own build settles. No entry of a
//!    published catalog is reported under `user`, which is a GROUP's own setting.
//! 3. The remaining columns are the entry's own: a value out of a published domain carries
//!    that domain in `AllowedValues`, a value the engine bounds by nothing (an IAM role ARN)
//!    carries neither `AllowedValues` nor `ParameterValue`, and an entry the engine introduced
//!    in a named release carries that release as `MinimumEngineVersion` while one it has
//!    carried all along carries none.
//!
//! The rows cover both spellings of the write-forwarding pair — the 5.7-compatible line
//! publishes the `master` pair and the 8.0-compatible line the `writer` pair — so each row is
//! read from the family that publishes it.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST carrying the SigV4 credential scope the router keys on, and the assertions read the
//! XML the emulator answers with.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::{APPLY_TYPE_DYNAMIC, APPLY_TYPE_STATIC};

use crate::db_instances::{call, emulator, expect_ok};
use crate::engine_default_parameters::{reported, Reported};

/// The operation under test.
const ACTION: &str = "DescribeEngineDefaultClusterParameters";

/// `Parameter$Source` of a value the managed service supplies.
const SOURCE_SYSTEM: &str = "system";

/// `Parameter$Source` of a value the engine's own build settles.
const SOURCE_ENGINE_DEFAULT: &str = "engine-default";

/// One published record this suite holds the report to.
struct Record {
    /// The family the entry is read from: the release line that publishes it.
    family: &'static str,
    /// `ParameterName`.
    name: &'static str,
    /// `Description`, the published sentence carried byte for byte.
    description: &'static str,
    /// `Source`.
    source: &'static str,
    /// `ApplyType`.
    apply_type: &'static str,
    /// `DataType`.
    data_type: &'static str,
    /// `AllowedValues`, or `None` for an entry the engine bounds by nothing.
    allowed_values: Option<&'static str>,
    /// `ParameterValue`, or `None` for an entry the engine runs at no default of its own.
    value: Option<&'static str>,
    /// `MinimumEngineVersion`, or `None` for an entry the engine has carried all along.
    minimum_engine_version: Option<&'static str>,
}

/// The cluster defaults of `family`, asserted to answer 200.
async fn cluster_defaults(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> Vec<Reported> {
    let body = expect_ok(
        case,
        call(
            router,
            ACTION,
            &[
                ("DBParameterGroupFamily", family.to_string()),
                // The whole published list in one page, so a row is looked up in it rather
                // than paged to.
                ("MaxRecords", 100.to_string()),
            ],
        )
        .await,
    );
    reported(&body)
}

#[tokio::test]
async fn a_cluster_parameters_published_record_is_reported_column_by_column() {
    let router = emulator();

    // The rows differ along what a record varies in: the source of its value (the
    // service-supplied write-forwarding pair against the engine's own defaults), the data type
    // and domain of that value (an integer range, a two-state switch, an unbounded role ARN,
    // an integer the engine gives no default), and whether a release introduced it.
    let rows: &[Record] = &[
        Record {
            family: "aurora-mysql5.7",
            name: "aurora_fwd_master_idle_timeout",
            description: "The number of seconds the server waits for activity on a forwarded \
                          Replica connection before closing it.",
            source: SOURCE_SYSTEM,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type: "integer",
            allowed_values: Some("1-86400"),
            value: Some("60"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.08.1"),
        },
        Record {
            family: "aurora-mysql5.7",
            name: "aurora_fwd_master_max_connections_pct",
            description: "The percentage of max_connections that can be used for connections \
                          forwarded from Replicas.",
            source: SOURCE_SYSTEM,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type: "integer",
            allowed_values: Some("0-90"),
            value: Some("10"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.08.1"),
        },
        Record {
            family: "aurora-mysql8.0",
            name: "aurora_fwd_writer_idle_timeout",
            description: "The number of seconds the server waits for activity on a forwarded \
                          Reader connection before closing it.",
            source: SOURCE_SYSTEM,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type: "integer",
            allowed_values: Some("1-86400"),
            value: Some("60"),
            minimum_engine_version: Some("8.0.mysql_aurora.3.01.0"),
        },
        Record {
            family: "aurora-mysql5.7",
            name: "aurora_load_from_s3_role",
            description: "IAM role ARN used to load data from AWS S3",
            source: SOURCE_ENGINE_DEFAULT,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type: "string",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Record {
            family: "aurora-mysql5.7",
            name: "aurora_mask_password_hashes_type",
            description: "Mask MySQL password hashes in GENERAL, SLOW and Audit logs. Allowed \
                          values are 0 and 1 (default).",
            source: SOURCE_ENGINE_DEFAULT,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type: "boolean",
            allowed_values: Some("0,1"),
            value: Some("1"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.11.0"),
        },
        Record {
            family: "aurora-mysql5.7",
            name: "aurora_max_alter_table_log_entries",
            description: "RDS ability to limit the number of maximum outstanding Fast Online \
                          DDL. Set 0 to disable FOD. Does not apply to tables which are \
                          already altered via FOD.",
            source: SOURCE_ENGINE_DEFAULT,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type: "integer",
            allowed_values: None,
            value: None,
            minimum_engine_version: None,
        },
        Record {
            family: "aurora-mysql5.7",
            name: "aurora_read_replica_read_committed",
            description: "Enable support for ANSI SQL Read Committed isolation level on \
                          Aurora reader nodes",
            source: SOURCE_ENGINE_DEFAULT,
            apply_type: APPLY_TYPE_DYNAMIC,
            data_type: "string",
            allowed_values: Some("ON,OFF"),
            value: Some("OFF"),
            minimum_engine_version: Some("5.7.mysql_aurora.2.07.0"),
        },
        Record {
            family: "aurora-mysql8.0",
            name: "aurora_enhanced_binlog",
            description: "Turns on the enhanced binary log for the DB cluster.",
            source: SOURCE_ENGINE_DEFAULT,
            apply_type: APPLY_TYPE_STATIC,
            data_type: "boolean",
            allowed_values: Some("0,1"),
            value: Some("0"),
            minimum_engine_version: Some("8.0.mysql_aurora.3.03.1"),
        },
    ];

    for row in rows {
        let case = format!("{} of {}", row.name, row.family);
        let published = cluster_defaults(&router, &case, row.family).await;
        let reported = published
            .iter()
            .find(|entry| entry.name == row.name)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: this family's published list must carry the entry, got {:?}",
                    published.iter().map(|entry| &entry.name).collect::<Vec<_>>()
                )
            });
        assert_eq!(
            reported.description.as_deref(),
            Some(row.description),
            "case {case:?}: expected the published sentence byte for byte, got {reported:?}"
        );
        assert_eq!(
            reported.source.as_deref(),
            Some(row.source),
            "case {case:?}: expected the source the value comes from, got {reported:?}"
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
                Some(row.apply_type),
                Some(row.data_type),
                row.allowed_values,
                row.value,
                row.minimum_engine_version,
            ),
            "case {case:?}: expected the published columns of this entry, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn no_published_cluster_entry_is_reported_as_a_callers_own_setting() {
    let router = emulator();

    // Every family of the two MySQL-compatible lines, and the PostgreSQL-compatible one
    // beside them: a published default is the engine's or the service's, never a `user`
    // setting, which is what a GROUP reports for a value a caller set.
    for family in [
        "aurora-mysql5.7",
        "aurora-mysql8.0",
        "mysql8.0",
        "aurora-postgresql16",
    ] {
        let case = format!("the cluster defaults of {family}");
        let published = cluster_defaults(&router, &case, family).await;
        assert!(
            !published.is_empty(),
            "case {case:?}: this family publishes cluster-level defaults"
        );
        for entry in &published {
            assert!(
                matches!(
                    entry.source.as_deref(),
                    Some(SOURCE_SYSTEM) | Some(SOURCE_ENGINE_DEFAULT)
                ),
                "case {case:?}: {} must report one of the two published sources, got {entry:?}",
                entry.name
            );
        }
    }
}
