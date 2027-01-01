// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PARAMETERS a `DescribeConnectionType` publishes for the connector a
//! FEDERATED CATALOG queries a source through, and for the position, the label and the account
//! of the value each of them is published with.
//!
//! The rule under test: every descriptor of a compute environment's own property map is the one
//! the catalog records for THAT connector and that environment — the label it is published
//! under, what the catalog states the value IS, and the POSITION it is presented at — so the
//! parameters the connector framework itself takes are published alike wherever a source is
//! queried that way, a connector that takes parameters of its own publishes them after those at
//! the positions recorded for them, and a boolean-looking switch is published as text admitting
//! the two literals rather than as a value of another type.
//!
//! The rows differ along what the rule generalises over: which connector is read (a relational
//! engine both runtimes reach, a document store, a wide-column store whose cluster
//! authenticates its callers, a vendor's warehouse, a service of this cloud and a warehouse that
//! exports a queried result set), which environment's map the descriptor lands in
//! (`AthenaConnectionProperties`, `PythonConnectionProperties`), and which part of the
//! descriptor is read (position, label, prose, type, admitted values).
//!
//! The members read are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AllowedValue")`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// One descriptor of one environment's property map, and what the catalog records for it.
struct ParameterRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The environment's property map the descriptor lives in.
    member: &'static str,
    /// The key the value is addressed by.
    key: &'static str,
    /// The label the catalog publishes it under.
    display_name: &'static str,
    /// What the catalog states the value is.
    description: &'static str,
    /// The position the catalog presents it at.
    order: i64,
}

/// The spill the connector framework takes, as the catalog publishes it for every source
/// queried through a federated catalog: the key the spilled rows are encrypted with first, then
/// whether they are written unencrypted at all, then the bucket and the prefix.
const SPILL_POSITIONS: &[(&str, i64)] = &[
    ("spill_kms_key_id", 1),
    ("disable_spill_encryption", 2),
    ("spill_bucket", 3),
    ("spill_prefix", 4),
];

/// The types published as queryable through a federated catalog whose spill the rule is checked
/// on: a relational engine, a document store, a wide-column store, a vendor's warehouse, a
/// service of this cloud and a warehouse that exports a queried result set.
const QUERIED_TYPES: &[&str] = &[
    "POSTGRESQL",
    "DOCUMENTDB",
    "HBASE",
    "BIGQUERY",
    "DYNAMODB",
    "VERTICA",
];

/// One row per kind of parameter: the framework's own spill as two connectors publish it, the
/// parameter a document store's connector takes beside it, the four the cluster of a wide-column
/// store authenticates its callers with, the endpoint a vendor's warehouse is called at, and the
/// location an exporting warehouse writes a result set to.
const PARAMETER_ROWS: &[ParameterRow] = &[
    ParameterRow {
        case: "the key a relational engine's spill is encrypted with",
        connection_type: "POSTGRESQL",
        member: "AthenaConnectionProperties",
        key: "spill_kms_key_id",
        display_name: "KMS Key ID",
        description: "KMS Key ID.",
        order: 1,
    },
    ParameterRow {
        case: "the prefix a document store's spill is written under",
        connection_type: "DOCUMENTDB",
        member: "AthenaConnectionProperties",
        key: "spill_prefix",
        display_name: "Spill Prefix",
        description: "Spill prefix.",
        order: 4,
    },
    ParameterRow {
        case: "the name matching that store's own connector takes beside the spill",
        connection_type: "DOCUMENTDB",
        member: "AthenaConnectionProperties",
        key: "enable_case_insensitive_match",
        display_name: "Enable Case Insensitive Match",
        description: "Enable case insensitive match.",
        order: 6,
    },
    ParameterRow {
        case: "whether a wide-column store's cluster authenticates the connector's calls",
        connection_type: "HBASE",
        member: "AthenaConnectionProperties",
        key: "kerberos_auth_enabled",
        display_name: "Kerberos authentication",
        description: "Kerberos authentication enabled or not",
        order: 5,
    },
    ParameterRow {
        case: "where that cluster's configuration files are read from",
        connection_type: "HBASE",
        member: "AthenaConnectionProperties",
        key: "kerberos_config_files_s3_reference",
        display_name: "Kerberos config files",
        description: "S3 reference to Kerberos config files",
        order: 6,
    },
    ParameterRow {
        case: "the principal those calls are made as",
        connection_type: "HBASE",
        member: "AthenaConnectionProperties",
        key: "principal_name",
        display_name: "Kerberos principal name",
        description: "Kerberos principal name",
        order: 7,
    },
    ParameterRow {
        case: "the protection the cluster's own calls are made under",
        connection_type: "HBASE",
        member: "AthenaConnectionProperties",
        key: "hbase_rpc_protection",
        display_name: "HBase RPC protection",
        description: "HBase RPC protection value for Kerberos authentication",
        order: 8,
    },
    ParameterRow {
        // The same connector is what the Python shell runtime loads, so it is configured there
        // with the same keys, the same labels and the same positions.
        case: "that same protection, as the other runtime that loads the connector takes it",
        connection_type: "HBASE",
        member: "PythonConnectionProperties",
        key: "hbase_rpc_protection",
        display_name: "HBase RPC protection",
        description: "HBase RPC protection value for Kerberos authentication",
        order: 8,
    },
    ParameterRow {
        case: "the endpoint a vendor's warehouse is called at",
        connection_type: "BIGQUERY",
        member: "AthenaConnectionProperties",
        key: "big_query_endpoint",
        display_name: "BigQuery endpoint",
        description: "The URL of a BigQuery private endpoint. Use this parameter when you want \
                      to access BigQuery over a private endpoint.",
        order: 5,
    },
    ParameterRow {
        case: "the location an exporting warehouse writes a queried result set to",
        connection_type: "VERTICA",
        member: "AthenaConnectionProperties",
        key: "export_bucket",
        display_name: "Export Bucket",
        description: "Export bucket.",
        order: 5,
    },
];

/// Every part of such a descriptor is the one the catalog records for that connector and that
/// environment: the label, the prose and the position.
#[tokio::test]
async fn a_federated_querys_parameters_are_published_as_the_catalog_records_them() {
    let router = emulator();

    for row in PARAMETER_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read[row.member][row.key];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: {} publishes {} in {}, got {}",
            row.connection_type,
            row.key,
            row.member,
            read[row.member]
        );
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the recorded label {:?}, got {descriptor}",
            row.display_name
        );
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected the recorded account {:?}, got {descriptor}",
            row.description
        );
        assert_eq!(
            descriptor.get("Order").and_then(Value::as_i64),
            Some(row.order),
            "case {case:?}: expected the recorded position {}, got {descriptor}",
            row.order
        );
    }
}

/// The descriptors of one map, keyed by the key each is addressed under.
fn descriptors(map: &Value) -> BTreeMap<String, Value> {
    map.as_object()
        .map(|map| {
            map.iter()
                .map(|(key, descriptor)| (key.clone(), descriptor.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Wherever a source is queried through a federated catalog, the framework's own spill is
/// published at the same four positions — and no two parameters of one map are presented at one
/// position, whichever parameters that connector takes beside the spill.
#[tokio::test]
async fn the_spill_every_federated_query_takes_is_published_at_one_set_of_positions() {
    let router = emulator();

    for connection_type in QUERIED_TYPES {
        let case = *connection_type;
        let read = describe(&router, connection_type).await;
        let published = descriptors(&read["AthenaConnectionProperties"]);
        for (key, order) in SPILL_POSITIONS {
            let descriptor = published.get(*key).unwrap_or_else(|| {
                panic!(
                    "case {case}: the federated engine hands the connector {key}, got {:?}",
                    published.keys()
                )
            });
            assert_eq!(
                descriptor.get("Order").and_then(Value::as_i64),
                Some(*order),
                "case {case}/{key}: expected the recorded position {order}, got {descriptor}"
            );
        }
        let mut presented: BTreeSet<i64> = BTreeSet::new();
        for (key, descriptor) in &published {
            let order = descriptor.get("Order").and_then(Value::as_i64).unwrap_or_else(|| {
                panic!(
                    "case {case}/{key}: a parameter of that environment is presented at a \
                     position, got {descriptor}"
                )
            });
            assert!(
                presented.insert(order),
                "case {case}/{key}: two parameters cannot be presented at the position {order}, \
                 got {published:?}"
            );
        }
    }
}

/// One compute environment of one connector, and the authentication types a connection
/// reached from it may be created with.
struct EnvironmentAuthenticationRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The environment whose configuration is read.
    environment: &'static str,
    /// The authentication types that configuration publishes.
    supported: &'static [&'static str],
}

/// One row per case the rule distinguishes: the environment whose own driver reaches the
/// warehouse one way alone, the other environment of that same connector, and two connectors
/// whose catalogs record no set of their own for the environment read.
const ENVIRONMENT_AUTHENTICATION_ROWS: &[EnvironmentAuthenticationRow] = &[
    EnvironmentAuthenticationRow {
        case: "the federated query of a warehouse reached as a database user of its own",
        connection_type: "REDSHIFT",
        environment: "ATHENA",
        supported: &["BASIC"],
    },
    EnvironmentAuthenticationRow {
        case: "the Spark runtime of that same warehouse, which reaches it either way",
        connection_type: "REDSHIFT",
        environment: "SPARK",
        supported: &["BASIC", "IAM"],
    },
    EnvironmentAuthenticationRow {
        case: "an engine whose row records no set of its own for the federated query",
        connection_type: "POSTGRESQL",
        environment: "ATHENA",
        supported: &["BASIC", "IAM"],
    },
    EnvironmentAuthenticationRow {
        case: "a store of this cloud reached with the caller's own identity",
        connection_type: "DYNAMODB",
        environment: "ATHENA",
        supported: &["IAM"],
    },
];

/// A compute environment's configuration publishes the authentication types ITS own driver
/// supports where the catalog records a set for that connector and that environment, and the
/// type's own set where it records none.
#[tokio::test]
async fn a_compute_environment_publishes_the_authentication_types_its_driver_supports() {
    let router = emulator();

    for row in ENVIRONMENT_AUTHENTICATION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["ComputeEnvironmentConfigurations"][row.environment];
        let supported: Vec<String> = configuration["SupportedAuthenticationTypes"]
            .as_array()
            .map(|types| {
                types
                    .iter()
                    .filter_map(|kind| kind.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            supported,
            row.supported
                .iter()
                .map(|kind| (*kind).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected {:?} from {}/{}, got {configuration}",
            row.supported,
            row.connection_type,
            row.environment
        );
    }
}

/// One switch a connector's parameters are published with, and the connector publishing it.
const SWITCHES: &[(&str, &str)] = &[
    ("HBASE", "kerberos_auth_enabled"),
    ("DOCUMENTDB", "enable_case_insensitive_match"),
    ("DOCUMENTDB", "disable_spill_encryption"),
    ("POSTGRESQL", "disable_spill_encryption"),
];

/// A parameter whose value is one of the two boolean literals is published as TEXT admitting
/// those two literals, which is what such a connector takes: a client that sent a value of
/// another type would have it refused by the connector itself.
#[tokio::test]
async fn a_switch_of_a_federated_querys_parameters_is_published_as_text() {
    let router = emulator();

    for (connection_type, key) in SWITCHES {
        let case = format!("{connection_type}/{key}");
        let read = describe(&router, connection_type).await;
        let descriptor = &read["AthenaConnectionProperties"][*key];
        assert_eq!(
            descriptor.get("DataType").and_then(Value::as_str),
            Some("STRING"),
            "case {case}: a switch between the two literals carries its value as text, got \
             {descriptor}"
        );
        let admitted: Vec<String> = descriptor["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(|value| value["Value"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            admitted,
            vec!["true".to_string(), "false".to_string()],
            "case {case}: expected the two literals, got {descriptor}"
        );
    }
}
