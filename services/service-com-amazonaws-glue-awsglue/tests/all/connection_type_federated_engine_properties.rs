// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a `DescribeConnectionType` publishes about a RELATIONAL ENGINE a
//! federated catalog queries, and about a credential whose key the connector itself defines.
//!
//! RULES under test:
//!
//! 1. A relational engine the catalog publishes as queryable through a federated catalog is
//!    configured in that environment with what the engine running the query hands the connector
//!    it reads a relational engine through: the query's own spill, and beside it the version of
//!    the engine being read and the scale a decimal value with none of its own is read at. The
//!    rule follows the SOURCE and not how many runtimes the type is published for, so an engine
//!    published for the federated catalog alone carries those parameters exactly as one
//!    published for a Glue runtime beside it does — while a source queried that way that is no
//!    relational engine (a store of this cloud, a document store) carries the spill alone.
//! 2. Such an engine publishes the create properties of an engine reached over JDBC: the server
//!    and the port it listens on, the database, the encryption of the connection under the
//!    ENGINE's own key rather than the legacy JDBC one its family carries, the parameters the
//!    driver appends to the address it connects with, and the casing a federated catalog
//!    matches its object names by — each at the position the catalog presents it at.
//! 3. A credential whose key the CONNECTOR itself defines is published under the label its own
//!    row records — the key as the provider writes it where that is what the row records — with
//!    that row's own account of what to supply under it.
//!
//! Each rule is asserted over a TABLE whose rows span what it generalises over: engines
//! published for the federated catalog alone and engines published for a Glue runtime beside it,
//! sources queried that way that are no relational engine at all, and two connectors whose
//! credential keys their own providers name. `CLOUDERAHIVE` and `CLOUDERAIMPALA` are the
//! engines the recorded listing discloses; `DB2`, `MYSQL` and `POSTGRESQL` are engines it does
//! not cite, carried here so each rule is read over a type this issue did not name.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! Members read: `DescribeConnectionTypeResponse$AthenaConnectionProperties`,
//! `$ConnectionProperties` and `$AuthenticationConfiguration` with the `Property` structure
//! beneath each (`smithy_query(query="operation", operation="DescribeConnectionType")`,
//! `smithy_query(query="shape", shape="Property,AuthConfiguration")`).

use std::collections::BTreeSet;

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

/// The keys of one descriptor map of a read.
fn keys(read: &Value, member: &str) -> BTreeSet<String> {
    read.get(member)
        .and_then(Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// The spill the engine running a federated query hands every connector it queries a source
/// through, which the parameters of a relational engine are published beside.
const FEDERATED_QUERY_SPILL: &[&str] = &[
    "spill_kms_key_id",
    "disable_spill_encryption",
    "spill_bucket",
    "spill_prefix",
];

/// One row of the first table: a type queried through a federated catalog, and whether the
/// source it queries is a relational engine.
struct QueriedSource {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// Whether the connector that query reaches the source through reads a relational ENGINE,
    /// which is what decides the parameters published beside the spill.
    relational_engine: bool,
}

/// One row per class the rule distinguishes: the two engines published for the federated catalog
/// alone, two engines published for a Glue runtime beside it, a warehouse read as a database
/// user of its own, and two sources queried that way that are no relational engine.
const QUERIED_SOURCES: &[QueriedSource] = &[
    QueriedSource {
        case: "an engine published for the federated catalog alone",
        connection_type: "CLOUDERAHIVE",
        relational_engine: true,
    },
    QueriedSource {
        case: "the other engine published that way",
        connection_type: "CLOUDERAIMPALA",
        relational_engine: true,
    },
    QueriedSource {
        case: "an engine published for a Glue runtime beside the federated catalog",
        connection_type: "DB2",
        relational_engine: true,
    },
    QueriedSource {
        case: "another engine published both ways",
        connection_type: "MYSQL",
        relational_engine: true,
    },
    QueriedSource {
        case: "a warehouse the federated query reads as a database user of its own",
        connection_type: "POSTGRESQL",
        relational_engine: true,
    },
    QueriedSource {
        case: "a store of this cloud queried through a federated catalog",
        connection_type: "DYNAMODB",
        relational_engine: false,
    },
    QueriedSource {
        case: "a document store queried through a federated catalog",
        connection_type: "DOCUMENTDB",
        relational_engine: false,
    },
];

/// What the catalog states the version of the engine being read IS, as it records the
/// descriptor, and the position it presents it at.
const DATABASE_VERSION_DESCRIPTION: &str = "The database version being used for this connection";

/// The same for the scale a decimal value with none of its own is read at.
const DEFAULT_SCALE_DESCRIPTION: &str =
    "Default value for scale of type Numeric, representing the decimal digits in the fractional \
     part, to the right of the decimal point.";

/// Every relational engine a federated catalog queries is configured in that environment with the
/// parameters the connector reading a relational engine takes, whichever runtimes the type is
/// also published for — and a source queried that way that is no relational engine is configured
/// with the spill alone.
#[tokio::test]
async fn a_federated_query_over_an_engine_publishes_that_engines_own_parameters() {
    let router = emulator();

    for row in QUERIED_SOURCES {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let published = keys(&read, "AthenaConnectionProperties");
        for key in FEDERATED_QUERY_SPILL {
            assert!(
                published.contains(*key),
                "case {case:?}: the federated engine hands {} its spill, so {key} is published, \
                 got {published:?}",
                row.connection_type
            );
        }
        for key in ["database_version", "default_scale"] {
            assert_eq!(
                published.contains(key),
                row.relational_engine,
                "case {case:?}: {} publishes {key} exactly when the query reads a relational \
                 engine, got {published:?}",
                row.connection_type
            );
        }
        if !row.relational_engine {
            continue;
        }
        let athena = &read["AthenaConnectionProperties"];
        let version = &athena["database_version"];
        assert_eq!(
            version["Description"].as_str(),
            Some(DATABASE_VERSION_DESCRIPTION),
            "case {case:?}: the engine version carries the catalog's own account of it, got \
             {version}"
        );
        assert_eq!(
            version["Updatable"].as_bool(),
            Some(true),
            "case {case:?}: the engine a connection reads is upgraded without the connection \
             being created again, got {version}"
        );
        assert_eq!(
            version["Order"].as_i64(),
            Some(5),
            "case {case:?}: the engine version is presented after the spill, got {version}"
        );
        let scale = &athena["default_scale"];
        assert_eq!(
            scale["Description"].as_str(),
            Some(DEFAULT_SCALE_DESCRIPTION),
            "case {case:?}: the default scale carries the catalog's own account of it, got {scale}"
        );
        assert_eq!(
            scale["Order"].as_i64(),
            Some(6),
            "case {case:?}: the default scale is presented after the engine version, got {scale}"
        );
    }
}

/// The create properties of an engine reached over JDBC, each at the position the catalog
/// presents it at: the server, the port it listens on, the database, the encryption of the
/// connection under the engine's own key, the driver's parameters and the casing filter.
const ENGINE_PROPERTY_POSITIONS: &[(&str, i64)] = &[
    ("HOST", 1),
    ("PORT", 2),
    ("DATABASE", 3),
    ("ENFORCE_SSL", 4),
    ("JDBC_PARAMS", 5),
    ("CATALOG_CASING_FILTER", 6),
];

/// The key the LEGACY JDBC connection states the encryption of the connection under, which the
/// engine's own key replaces: published once, and under the engine's key.
const LEGACY_ENCRYPTION_KEY: &str = "JDBC_ENFORCE_SSL";

/// An engine published as a federated-catalog connector publishes the create properties of an
/// engine reached over JDBC — under the engine's OWN encryption key, never the legacy one beside
/// it — exactly as the engines published for a Glue runtime beside the federated catalog do.
#[tokio::test]
async fn a_federated_engine_publishes_the_create_properties_of_an_engine_reached_over_jdbc() {
    let router = emulator();

    for connection_type in ["CLOUDERAHIVE", "CLOUDERAIMPALA", "DB2", "MYSQL"] {
        let case = connection_type;
        let read = describe(&router, connection_type).await;
        let properties = &read["ConnectionProperties"];
        for (key, order) in ENGINE_PROPERTY_POSITIONS {
            let descriptor = properties.get(*key).unwrap_or_else(|| {
                panic!(
                    "case {case}: an engine reached over JDBC publishes {key}, got {:?}",
                    keys(&read, "ConnectionProperties")
                )
            });
            assert_eq!(
                descriptor["Order"].as_i64(),
                Some(*order),
                "case {case}/{key}: expected the recorded position {order}, got {descriptor}"
            );
        }
        assert!(
            properties.get(LEGACY_ENCRYPTION_KEY).is_none(),
            "case {case}: the engine states the encryption of its connection under its own key, \
             so {LEGACY_ENCRYPTION_KEY} is not published beside it, got {:?}",
            keys(&read, "ConnectionProperties")
        );
        // The port a client writes is the number a server listens on, which is the form the
        // catalog publishes for the value.
        let port = &properties["PORT"];
        assert_eq!(
            port["Validations"][0]["Description"].as_str(),
            Some("Entry must be a port number"),
            "case {case}: the port is published with what its form requires, got {port}"
        );
        // The encryption switch is published with the two values it admits, which is what a
        // client renders the choice from.
        let encryption = &properties["ENFORCE_SSL"];
        let admitted: Vec<&str> = encryption["AllowedValues"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: the switch admits two values, got {encryption}"))
            .iter()
            .filter_map(|value| value["Value"].as_str())
            .collect();
        assert_eq!(
            admitted,
            vec!["true", "false"],
            "case {case}: the encryption switch admits the two literals, got {encryption}"
        );
    }
}

/// One row of the credential table: a connector whose own provider names the keys of its
/// credentials, one of those keys, and what the catalog publishes for it.
struct CredentialRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The key the credential is addressed by.
    key: &'static str,
    /// The label the catalog publishes it under.
    display_name: &'static str,
    /// What the catalog states about supplying it.
    description: &'static str,
}

/// One row per kind of key a connector defines: three members of the key document a warehouse's
/// vendor issues (one of them cited by the issue, two it did not name) and the two halves of the
/// key pair a CRM's provider issues.
const CREDENTIAL_ROWS: &[CredentialRow] = &[
    CredentialRow {
        case: "the endpoint member of a vendor's service-account key",
        connection_type: "BIGQUERY",
        key: "token_uri",
        display_name: "token_uri",
        description: "Enter your token_uri.",
    },
    CredentialRow {
        case: "the certificate member of that same key",
        connection_type: "BIGQUERY",
        key: "client_x509_cert_url",
        display_name: "client_x509_cert_url",
        description: "Enter your client_x509_cert_url.",
    },
    CredentialRow {
        case: "the project member of that same key",
        connection_type: "BIGQUERY",
        key: "project_id",
        display_name: "project_id",
        description: "Enter your project_id.",
    },
    CredentialRow {
        case: "the first half of a CRM's own key pair",
        connection_type: "FRESHSALES",
        key: "apiKey",
        display_name: "apiKey",
        description: "Please provide 'token' as value.",
    },
    CredentialRow {
        case: "the second half of that key pair",
        connection_type: "FRESHSALES",
        key: "apiSecretKey",
        display_name: "apiSecretKey",
        description: "Please provide your Freshsales API key as value.",
    },
];

/// A credential the connector itself defines the key of is published under the label its own row
/// records, with that row's own account of what to supply.
#[tokio::test]
async fn a_connector_defined_credential_is_published_as_its_own_row_records_it() {
    let router = emulator();

    for row in CREDENTIAL_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let credentials = &read["AuthenticationConfiguration"]["CustomAuthenticationProperties"];
        let descriptor = credentials.get(row.key).unwrap_or_else(|| {
            panic!(
                "case {case:?}: {} publishes the credential {}, got {credentials}",
                row.connection_type, row.key
            )
        });
        assert_eq!(
            descriptor["DisplayName"].as_str(),
            Some(row.display_name),
            "case {case:?}: expected the recorded label {:?}, got {descriptor}",
            row.display_name
        );
        assert_eq!(
            descriptor["Description"].as_str(),
            Some(row.description),
            "case {case:?}: expected the recorded account {:?}, got {descriptor}",
            row.description
        );
        assert_eq!(
            descriptor["Required"].as_bool(),
            Some(true),
            "case {case:?}: a credential the connector defines is due of every create of such a \
             connection, got {descriptor}"
        );
    }
}

/// Every member of the key document a vendor issues is presented at the one position the
/// catalog presents that connector's credentials at: the document is supplied as one document,
/// so its members are not numbered against each other.
#[tokio::test]
async fn the_members_of_one_key_document_are_presented_at_one_position() {
    let router = emulator();

    let read = describe(&router, "BIGQUERY").await;
    let credentials = read["AuthenticationConfiguration"]["CustomAuthenticationProperties"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "the warehouse's own credential keys must be published, got {}",
                read["AuthenticationConfiguration"]
            )
        });
    assert!(
        !credentials.is_empty(),
        "the warehouse's own credential keys must be published, got {credentials:?}"
    );
    for (key, descriptor) in &credentials {
        assert_eq!(
            descriptor["Order"].as_i64(),
            Some(1),
            "case \"a member of the key document\": {key} is presented at the position the \
             catalog records for this connector's credentials, got {descriptor}"
        );
    }
}
