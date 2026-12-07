// SPDX-License-Identifier: CC0-1.0

//! The CATALOG a Cassandra client reads this data plane's shape out of: the node's own
//! `system` views and the `system_schema` views of the keyspaces, tables and types the control
//! plane holds.
//!
//! A driver's first conversation with a node is not a statement of the application's: it reads
//! `system.local` and `system.peers` to learn which nodes serve the cluster, and the
//! `system_schema` views to learn the schema it will be addressing. Amazon Keyspaces publishes
//! those views too — they are tables of the `system` and `system_schema` keyspaces of this
//! service's own catalog (`crate::state::SYSTEM_TABLES`,
//! `crate::state::SYSTEM_SCHEMA_TABLES`) — so a read of one here is answered from the SAME
//! state every control-plane report is derived from: a keyspace `CreateKeyspace` created is a
//! row of `system_schema.keyspaces`, its tables are rows of `system_schema.tables`, and each
//! table's stored `schemaDefinition` is the rows of `system_schema.columns`.
//!
//! Nothing is kept here: every view is projected per read, so a table the control plane has
//! just created is in the catalog and one it has dropped is gone.

use ::std::net::IpAddr;

use super::protocol::{ColumnSpec, ResultSet};
use super::rows::{ColumnType, CqlValue};
use crate::state::{ComAmazonawsKeyspacesKeyspacesserviceState, Keyspace};

/// The keyspace holding the node-local views a driver reads on connect.
pub const SYSTEM_KEYSPACE: &str = "system";

/// The keyspace holding the schema views.
pub const SYSTEM_SCHEMA_KEYSPACE: &str = "system_schema";

/// The Cassandra release Amazon Keyspaces is compatible with, which is what `system.local`
/// reports and what a driver reads to decide which features it may use: "Amazon Keyspaces
/// supports … Cassandra 3.11.2 API" (Amazon Keyspaces, supported Cassandra APIs).
pub const RELEASE_VERSION: &str = "3.11.2";

/// The partitioner the node reports: the one Apache Cassandra uses by default, which is the
/// token order a driver's own token map is built in.
pub const PARTITIONER: &str = "org.apache.cassandra.dht.Murmur3Partitioner";

/// The cluster a connection reports it reached.
pub const CLUSTER_NAME: &str = "Amazon Keyspaces";

/// The rack a single-node emulated cluster reports, which is Cassandra's own default name for
/// one.
pub const RACK: &str = "rack1";

/// How many copies of a write Amazon Keyspaces keeps, which is what the replication of every
/// keyspace of this service reports per Region: "Amazon Keyspaces replicates all write
/// operations three times across multiple Availability Zones" (Amazon Keyspaces, high
/// availability and durability).
const REPLICATION_FACTOR: &str = "3";

/// The replication strategy class a keyspace of this service reports.
const REPLICATION_CLASS: &str = "org.apache.cassandra.locator.NetworkTopologyStrategy";

/// WHICH node this plane is, as `system.local` reports it.
#[derive(Debug, Clone)]
pub struct NodeIdentity {
    /// The node's own id, minted once when the plane opened: stable for as long as the plane
    /// answers, so a driver that caches it keeps naming the same node.
    pub host_id: [u8; 16],
    /// The address the plane is listening on, which is the address it reports as its own.
    pub address: IpAddr,
    /// The Amazon Web Services Region this plane serves, which is the data centre a driver
    /// sees.
    pub data_centre: String,
}

/// The view `keyspace`.`table` names, or `None` when the catalog holds no view of that name —
/// in which case the read is answered as any other table of the catalog is.
#[must_use]
pub fn system_view(
    keyspace: &str,
    table: &str,
    store: &ComAmazonawsKeyspacesKeyspacesserviceState,
    node: &NodeIdentity,
) -> Option<ResultSet> {
    let keyspaces = store.keyspaces(&node.data_centre);
    match (keyspace, table) {
        (SYSTEM_KEYSPACE, "local") => Some(local_view(&keyspaces, node)),
        (SYSTEM_KEYSPACE, "peers") => Some(peers_view()),
        (SYSTEM_SCHEMA_KEYSPACE, "keyspaces") => Some(keyspaces_view(&keyspaces)),
        (SYSTEM_SCHEMA_KEYSPACE, "tables") => Some(tables_view(&keyspaces)),
        (SYSTEM_SCHEMA_KEYSPACE, "columns") => Some(columns_view(&keyspaces)),
        (SYSTEM_SCHEMA_KEYSPACE, "types") => Some(types_view(&keyspaces)),
        (SYSTEM_SCHEMA_KEYSPACE, "views") => Some(views_view()),
        (SYSTEM_SCHEMA_KEYSPACE, "functions") => Some(functions_view()),
        (SYSTEM_SCHEMA_KEYSPACE, "aggregates") => Some(aggregates_view()),
        (SYSTEM_SCHEMA_KEYSPACE, "indexes") => Some(indexes_view()),
        (SYSTEM_SCHEMA_KEYSPACE, "triggers") => Some(triggers_view()),
        (SYSTEM_SCHEMA_KEYSPACE, "dropped_columns") => Some(dropped_columns_view()),
        _ => None,
    }
}

/// One column of a view.
fn column(keyspace: &str, table: &str, name: &str, declared: ColumnType) -> ColumnSpec {
    ColumnSpec {
        keyspace: keyspace.to_string(),
        table: table.to_string(),
        name: name.to_string(),
        declared,
    }
}

/// A text value.
fn text(value: &str) -> CqlValue {
    CqlValue::Text(value.to_string())
}

/// `system.local`: the one row a driver reads the node's own identity, version and
/// partitioner from.
fn local_view(keyspaces: &[::std::borrow::Cow<'_, Keyspace>], node: &NodeIdentity) -> ResultSet {
    let columns = vec![
        column(SYSTEM_KEYSPACE, "local", "key", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "bootstrapped", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "broadcast_address", ColumnType::Inet),
        column(SYSTEM_KEYSPACE, "local", "cluster_name", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "cql_version", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "data_center", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "host_id", ColumnType::Uuid),
        column(SYSTEM_KEYSPACE, "local", "listen_address", ColumnType::Inet),
        column(
            SYSTEM_KEYSPACE,
            "local",
            "native_protocol_version",
            ColumnType::Text,
        ),
        column(SYSTEM_KEYSPACE, "local", "partitioner", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "rack", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "release_version", ColumnType::Text),
        column(SYSTEM_KEYSPACE, "local", "rpc_address", ColumnType::Inet),
        column(SYSTEM_KEYSPACE, "local", "schema_version", ColumnType::Uuid),
        column(
            SYSTEM_KEYSPACE,
            "local",
            "tokens",
            ColumnType::Set(Box::new(ColumnType::Text)),
        ),
    ];
    let row = vec![
        text("local"),
        text("COMPLETED"),
        CqlValue::Address(node.address),
        text(CLUSTER_NAME),
        text(super::protocol::CQL_VERSION),
        text(&node.data_centre),
        CqlValue::Uuid(node.host_id),
        CqlValue::Address(node.address),
        text(&super::protocol::REQUEST_VERSION.to_string()),
        text(PARTITIONER),
        text(RACK),
        text(RELEASE_VERSION),
        CqlValue::Address(node.address),
        CqlValue::Uuid(schema_version(keyspaces)),
        // One node owns the whole ring, so it holds no token of a ring shared with others.
        CqlValue::Elements(Vec::new()),
    ];
    ResultSet {
        columns,
        rows: vec![row],
    }
}

/// `system.peers`: no row, because this plane is the whole cluster — a driver reads that as a
/// single-node cluster and talks to this address alone.
fn peers_view() -> ResultSet {
    ResultSet {
        columns: vec![
            column(SYSTEM_KEYSPACE, "peers", "peer", ColumnType::Inet),
            column(SYSTEM_KEYSPACE, "peers", "data_center", ColumnType::Text),
            column(SYSTEM_KEYSPACE, "peers", "host_id", ColumnType::Uuid),
            column(SYSTEM_KEYSPACE, "peers", "preferred_ip", ColumnType::Inet),
            column(SYSTEM_KEYSPACE, "peers", "rack", ColumnType::Text),
            column(SYSTEM_KEYSPACE, "peers", "release_version", ColumnType::Text),
            column(SYSTEM_KEYSPACE, "peers", "rpc_address", ColumnType::Inet),
            column(SYSTEM_KEYSPACE, "peers", "schema_version", ColumnType::Uuid),
            column(
                SYSTEM_KEYSPACE,
                "peers",
                "tokens",
                ColumnType::Set(Box::new(ColumnType::Text)),
            ),
        ],
        rows: Vec::new(),
    }
}

/// `system_schema.keyspaces`: one row per keyspace this Region holds.
fn keyspaces_view(keyspaces: &[::std::borrow::Cow<'_, Keyspace>]) -> ResultSet {
    let table = "keyspaces";
    let columns = vec![
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "keyspace_name",
            ColumnType::Text,
        ),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "durable_writes",
            ColumnType::Boolean,
        ),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "replication",
            ColumnType::Map(Box::new(ColumnType::Text), Box::new(ColumnType::Text)),
        ),
    ];
    let rows = keyspaces
        .iter()
        .map(|keyspace| {
            let mut replication = vec![(text("class"), text(REPLICATION_CLASS))];
            let regions = keyspace
                .table_replica_regions()
                .map_or_else(Vec::new, <[String]>::to_vec);
            match regions.is_empty() {
                // A single-Region keyspace keeps its copies in the Region it was created in.
                true => replication.push((
                    text(&keyspace.replication_regions.join(",")),
                    text(REPLICATION_FACTOR),
                )),
                false => replication.extend(
                    regions
                        .iter()
                        .map(|region| (text(region), text(REPLICATION_FACTOR))),
                ),
            }
            replication.sort_by(|left, right| left.0.cmp(&right.0));
            vec![
                text(&keyspace.name),
                CqlValue::Bool(true),
                CqlValue::Entries(replication),
            ]
        })
        .collect();
    ResultSet { columns, rows }
}

/// `system_schema.tables`: one row per table of every keyspace this Region holds.
fn tables_view(keyspaces: &[::std::borrow::Cow<'_, Keyspace>]) -> ResultSet {
    let table = "tables";
    let columns = vec![
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "keyspace_name",
            ColumnType::Text,
        ),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "table_name", ColumnType::Text),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "id", ColumnType::Uuid),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "flags",
            ColumnType::Set(Box::new(ColumnType::Text)),
        ),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "comment", ColumnType::Text),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "default_time_to_live",
            ColumnType::Int,
        ),
    ];
    let mut rows = Vec::new();
    for keyspace in keyspaces {
        for stored in keyspace.tables.values() {
            rows.push(vec![
                text(&keyspace.name),
                text(&stored.table_name),
                CqlValue::Uuid(super::derived_uuid(&format!(
                    "{}/{}",
                    keyspace.name, stored.table_name
                ))),
                // A table of this service has a compound primary key: a partition key and the
                // clustering keys it declared.
                CqlValue::Elements(vec![text("compound")]),
                stored
                    .comment
                    .as_ref()
                    .map_or_else(|| text(""), |comment| text(&comment.message)),
                CqlValue::Integer(i128::from(stored.default_time_to_live.unwrap_or(0))),
            ]);
        }
    }
    ResultSet { columns, rows }
}

/// `system_schema.columns`: one row per column of every table whose schema the control plane
/// holds, with the kind, position and clustering direction that column has in the key.
fn columns_view(keyspaces: &[::std::borrow::Cow<'_, Keyspace>]) -> ResultSet {
    let table = "columns";
    let columns = vec![
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "keyspace_name",
            ColumnType::Text,
        ),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "table_name", ColumnType::Text),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "column_name",
            ColumnType::Text,
        ),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "clustering_order",
            ColumnType::Text,
        ),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "column_name_bytes",
            ColumnType::Blob,
        ),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "kind", ColumnType::Text),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "position", ColumnType::Int),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "type", ColumnType::Text),
    ];
    let mut rows = Vec::new();
    for keyspace in keyspaces {
        for stored in keyspace.tables.values() {
            let Some(schema) = stored.schema_definition.as_ref() else {
                continue;
            };
            for definition in &schema.all_columns {
                let partition_at = schema
                    .partition_keys
                    .iter()
                    .position(|key| key.name == definition.name);
                let clustering = schema.clustering_keys.as_deref().unwrap_or_default();
                let clustering_at = clustering
                    .iter()
                    .position(|key| key.name == definition.name);
                let is_static = schema
                    .static_columns
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .any(|static_column| static_column.name == definition.name);
                let (kind, position) = match (partition_at, clustering_at) {
                    (Some(at), _) => ("partition_key", i128::try_from(at).unwrap_or(0)),
                    (None, Some(at)) => ("clustering", i128::try_from(at).unwrap_or(0)),
                    (None, None) if is_static => ("static", -1),
                    (None, None) => ("regular", -1),
                };
                let order = clustering_at.map_or("none", |at| {
                    match clustering
                        .get(at)
                        .is_some_and(|key| key.order_by.eq_ignore_ascii_case("DESC"))
                    {
                        true => "desc",
                        false => "asc",
                    }
                });
                rows.push(vec![
                    text(&keyspace.name),
                    text(&stored.table_name),
                    text(&definition.name),
                    text(order),
                    CqlValue::Blob(definition.name.as_bytes().to_vec()),
                    text(kind),
                    CqlValue::Integer(position),
                    text(&definition.r#type),
                ]);
            }
        }
    }
    ResultSet { columns, rows }
}

/// `system_schema.types`: one row per user-defined type of every keyspace this Region holds.
fn types_view(keyspaces: &[::std::borrow::Cow<'_, Keyspace>]) -> ResultSet {
    let table = "types";
    let columns = vec![
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "keyspace_name",
            ColumnType::Text,
        ),
        column(SYSTEM_SCHEMA_KEYSPACE, table, "type_name", ColumnType::Text),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "field_names",
            ColumnType::List(Box::new(ColumnType::Text)),
        ),
        column(
            SYSTEM_SCHEMA_KEYSPACE,
            table,
            "field_types",
            ColumnType::List(Box::new(ColumnType::Text)),
        ),
    ];
    let mut rows = Vec::new();
    for keyspace in keyspaces {
        for stored in keyspace.types.values() {
            rows.push(vec![
                text(&keyspace.name),
                text(&stored.type_name),
                CqlValue::Elements(
                    stored
                        .field_definitions
                        .iter()
                        .map(|field| text(&field.name))
                        .collect(),
                ),
                CqlValue::Elements(
                    stored
                        .field_definitions
                        .iter()
                        .map(|field| text(&field.r#type))
                        .collect(),
                ),
            ]);
        }
    }
    ResultSet { columns, rows }
}

/// `system_schema.views`: no row — this service creates no materialized view.
fn views_view() -> ResultSet {
    let table = "views";
    ResultSet {
        columns: vec![
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "keyspace_name",
                ColumnType::Text,
            ),
            column(SYSTEM_SCHEMA_KEYSPACE, table, "view_name", ColumnType::Text),
            column(SYSTEM_SCHEMA_KEYSPACE, table, "base_table_name", ColumnType::Text),
        ],
        rows: Vec::new(),
    }
}

/// `system_schema.functions`: no row — this service creates no user-defined function.
fn functions_view() -> ResultSet {
    let table = "functions";
    ResultSet {
        columns: vec![
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "keyspace_name",
                ColumnType::Text,
            ),
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "function_name",
                ColumnType::Text,
            ),
        ],
        rows: Vec::new(),
    }
}

/// `system_schema.aggregates`: no row — this service creates no user-defined aggregate.
fn aggregates_view() -> ResultSet {
    let table = "aggregates";
    ResultSet {
        columns: vec![
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "keyspace_name",
                ColumnType::Text,
            ),
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "aggregate_name",
                ColumnType::Text,
            ),
        ],
        rows: Vec::new(),
    }
}

/// `system_schema.indexes`: no row — this service creates no secondary index.
fn indexes_view() -> ResultSet {
    let table = "indexes";
    ResultSet {
        columns: vec![
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "keyspace_name",
                ColumnType::Text,
            ),
            column(SYSTEM_SCHEMA_KEYSPACE, table, "table_name", ColumnType::Text),
            column(SYSTEM_SCHEMA_KEYSPACE, table, "index_name", ColumnType::Text),
        ],
        rows: Vec::new(),
    }
}

/// `system_schema.triggers`: no row — this service creates no trigger.
fn triggers_view() -> ResultSet {
    let table = "triggers";
    ResultSet {
        columns: vec![
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "keyspace_name",
                ColumnType::Text,
            ),
            column(SYSTEM_SCHEMA_KEYSPACE, table, "table_name", ColumnType::Text),
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "trigger_name",
                ColumnType::Text,
            ),
        ],
        rows: Vec::new(),
    }
}

/// `system_schema.dropped_columns`: no row — a column of this service's tables is never
/// dropped (`UpdateTable` only adds columns).
fn dropped_columns_view() -> ResultSet {
    let table = "dropped_columns";
    ResultSet {
        columns: vec![
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "keyspace_name",
                ColumnType::Text,
            ),
            column(SYSTEM_SCHEMA_KEYSPACE, table, "table_name", ColumnType::Text),
            column(
                SYSTEM_SCHEMA_KEYSPACE,
                table,
                "column_name",
                ColumnType::Text,
            ),
        ],
        rows: Vec::new(),
    }
}

/// The version the node reports for the schema it is serving: DERIVED from that schema, so two
/// reads of an unchanged schema report the same version and a schema a control-plane call has
/// changed reports a different one — which is exactly what a driver compares to decide whether
/// its cached metadata is still current.
fn schema_version(keyspaces: &[::std::borrow::Cow<'_, Keyspace>]) -> [u8; 16] {
    let mut spelled = String::new();
    for keyspace in keyspaces {
        spelled.push_str(&keyspace.name);
        spelled.push('/');
        for table in keyspace.tables.values() {
            spelled.push_str(&table.table_name);
            spelled.push(':');
            if let Some(schema) = table.schema_definition.as_ref() {
                for definition in &schema.all_columns {
                    spelled.push_str(&definition.name);
                    spelled.push(' ');
                    spelled.push_str(&definition.r#type);
                    spelled.push(',');
                }
            }
            spelled.push(';');
        }
        for user_type in keyspace.types.values() {
            spelled.push_str(&user_type.type_name);
            spelled.push(';');
        }
    }
    super::derived_uuid(&spelled)
}
