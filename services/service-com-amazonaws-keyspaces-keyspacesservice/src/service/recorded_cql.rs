// SPDX-License-Identifier: CC0-1.0

//! The CQL statement a control-plane call of this service RAN, as the record of that call
//! reports it.
//!
//! Amazon Keyspaces is a Cassandra-compatible API whose control plane performs every schema
//! change by running one CQL data-definition statement, and CloudTrail records such a call with
//! that statement BESIDE the members it was dispatched with: the record's `requestParameters`
//! carries the member [`RAW_QUERY_MEMBER`] holding the statement, so a reader of event history
//! sees what the control plane ran as well as what the caller submitted. So the recorder
//! ([`super::management_events`]) hands the document rendered from the request to
//! [`statement_for`], and what comes back is added to that document — which is then what a reader
//! of event history, and any rule matching the `AWS API Call via CloudTrail` event built from
//! that same record, sees for the call.
//!
//! What is rendered, per class of call:
//!
//! * a keyspace create, alter or drop, whose statement names the keyspace and, for the two
//!   that state it, its replication;
//! * a table create, alter, drop or restore, whose statement names the keyspace-qualified
//!   table and carries the schema the request defined and the table settings it set;
//! * a type create or drop, whose statement names the keyspace-qualified type and, for the
//!   create, its field definitions.
//!
//! A call that runs no such statement — a read of what the account holds, and the two tag
//! operations, which address a resource by ARN rather than by a CQL identifier — renders nothing
//! here, and its record carries the members the request carried alone.
//!
//! Identifiers are written double-quoted, which is how Cassandra spells an identifier whose
//! case is significant and how a Keyspaces record carries one. A statement's clauses are the
//! ones the request carried: a setting the caller did not state is left out rather than
//! rendered at its default, because the statement reports what the call RAN.

use serde_json::Value;

/// The member a Keyspaces record's `requestParameters` carries the statement the call ran
/// under, beside the members the call was dispatched with.
pub const RAW_QUERY_MEMBER: &str = "rawquery";

/// The replication class of a keyspace held in ONE Region, as CQL names it.
const SINGLE_REGION_CLASS: &str = "SingleRegionStrategy";

/// The replication class of a keyspace replicated across several Regions, as CQL names it:
/// Cassandra's topology-aware class, with one entry per Region.
const MULTI_REGION_CLASS: &str = "NetworkTopologyStrategy";

/// The replication factor a multi-Region keyspace carries in each of its Regions: Amazon
/// Keyspaces replicates a keyspace's data three times within every Region it is in, and the
/// CQL form of a multi-Region keyspace states that factor per Region.
const REPLICAS_PER_REGION: &str = "3";

/// The `eventName` a record of a call to `operation` carries: the name of the CQL
/// data-definition statement this control plane RUNS for that call, and the operation's own
/// modelled name for a call that runs none.
///
/// A Cassandra-compatible control plane performs each schema change by running one CQL
/// statement ([`statement_for`]), and event history names such a call after the statement
/// rather than after the API operation that submitted it: an update of a table is recorded as
/// the `ALTER TABLE` it ran, a delete as the `DROP`. So the name is the statement's own leading
/// keywords in CloudTrail's PascalCase — one row per arm of [`statement_for`], whose rendering
/// each name is read off — and a call that runs no statement (a read of what the account holds,
/// and the two tag operations, which address a resource by ARN rather than by a CQL identifier)
/// keeps the operation's modelled name.
#[must_use]
pub fn recorded_event_name(operation: &str) -> &str {
    match operation {
        // `CREATE KEYSPACE`, `ALTER KEYSPACE`, `DROP KEYSPACE`.
        "UpdateKeyspace" => "AlterKeyspace",
        "DeleteKeyspace" => "DropKeyspace",
        // `CREATE TABLE`, `ALTER TABLE`, `DROP TABLE`, `RESTORE TABLE`.
        "UpdateTable" => "AlterTable",
        "DeleteTable" => "DropTable",
        // `CREATE TYPE`, `DROP TYPE`.
        "DeleteType" => "DropType",
        // `CreateKeyspace`, `CreateTable`, `RestoreTable` and `CreateType` run a statement
        // whose name is already the operation's, and every other call runs none.
        named => named,
    }
}

/// The statement the call to `operation` ran, rendered from `parameters` — the document the
/// record would otherwise carry — or `None` for a call this service serves without running a
/// data-definition statement.
#[must_use]
pub fn statement_for(operation: &str, parameters: &Value) -> Option<String> {
    match operation {
        "CreateKeyspace" => Some(create_keyspace(parameters)),
        "UpdateKeyspace" => Some(alter_keyspace(parameters)),
        "DeleteKeyspace" => Some(format!("DROP KEYSPACE {}", keyspace(parameters))),
        "CreateTable" => Some(create_table(parameters)),
        "UpdateTable" => Some(alter_table(parameters)),
        "DeleteTable" => Some(format!("DROP TABLE {}", qualified_table(parameters))),
        "RestoreTable" => Some(restore_table(parameters)),
        "CreateType" => Some(create_type(parameters)),
        "DeleteType" => Some(format!("DROP TYPE {}", qualified_type(parameters))),
        _ => None,
    }
}

/// `CREATE KEYSPACE "<name>" WITH REPLICATION = {…}`, with the tags the create attached.
fn create_keyspace(parameters: &Value) -> String {
    let mut clauses = vec![replication_clause(parameters.get("replicationSpecification"))];
    clauses.extend(tags_clause(parameters.get("tags")));
    format!("CREATE KEYSPACE {}{}", keyspace(parameters), with(&clauses))
}

/// `ALTER KEYSPACE "<name>" WITH REPLICATION = {…}`: the one property of a keyspace this API
/// changes.
fn alter_keyspace(parameters: &Value) -> String {
    let clauses = vec![replication_clause(parameters.get("replicationSpecification"))];
    format!("ALTER KEYSPACE {}{}", keyspace(parameters), with(&clauses))
}

/// `CREATE TABLE "<keyspace>"."<table>"(…columns…, PRIMARY KEY(…)) WITH …`.
fn create_table(parameters: &Value) -> String {
    let schema = parameters.get("schemaDefinition");
    let mut clauses = clustering_order_clause(schema);
    clauses.extend(custom_properties_clause(parameters, ""));
    clauses.extend(default_time_to_live_clause(parameters));
    clauses.extend(tags_clause(parameters.get("tags")));
    format!(
        "CREATE TABLE {}({}){}",
        qualified_table(parameters),
        table_schema(schema),
        with(&clauses)
    )
}

/// `ALTER TABLE "<keyspace>"."<table>" ADD (…)` for a call that adds columns, and
/// `ALTER TABLE … WITH …` for one that only changes the table's settings.
///
/// One call can do both, and one statement cannot: CQL states either the columns a table gains
/// or the settings it takes, so a call that carries columns is rendered as the statement that
/// adds them.
fn alter_table(parameters: &Value) -> String {
    let table = qualified_table(parameters);
    let added = column_list(parameters.get("addColumns"), &[]);
    if !added.is_empty() {
        return format!("ALTER TABLE {table} ADD ({added})");
    }
    let mut clauses = custom_properties_clause(parameters, "");
    clauses.extend(default_time_to_live_clause(parameters));
    format!("ALTER TABLE {table}{}", with(&clauses))
}

/// `RESTORE TABLE "<target>" FROM TABLE "<source>" WITH restore_timestamp = '…'`, carrying the
/// settings the restore overrode.
fn restore_table(parameters: &Value) -> String {
    let target = format!(
        "{}.{}",
        quoted(text(parameters.get("targetKeyspaceName"))),
        quoted(text(parameters.get("targetTableName")))
    );
    let source = format!(
        "{}.{}",
        quoted(text(parameters.get("sourceKeyspaceName"))),
        quoted(text(parameters.get("sourceTableName")))
    );
    let mut clauses = Vec::new();
    if let Some(at) = parameters.get("restoreTimestamp").and_then(Value::as_str) {
        clauses.push(format!("restore_timestamp = {}", literal(at)));
    }
    // The overrides a restore states are the target table's settings, so they are the same
    // custom properties a create states — under the member names a restore carries them by.
    clauses.extend(custom_properties_clause(parameters, "Override"));
    clauses.extend(tags_clause(parameters.get("tagsOverride")));
    format!("RESTORE TABLE {target} FROM TABLE {source}{}", with(&clauses))
}

/// `CREATE TYPE "<keyspace>"."<type>"(…fields…)`.
fn create_type(parameters: &Value) -> String {
    format!(
        "CREATE TYPE {}({})",
        qualified_type(parameters),
        column_list(parameters.get("fieldDefinitions"), &[])
    )
}

/// The keyspace a call addressed, quoted.
fn keyspace(parameters: &Value) -> String {
    quoted(text(parameters.get("keyspaceName")))
}

/// The table a call addressed, as the keyspace-qualified identifier CQL names it by.
fn qualified_table(parameters: &Value) -> String {
    format!(
        "{}.{}",
        keyspace(parameters),
        quoted(text(parameters.get("tableName")))
    )
}

/// The user-defined type a call addressed, keyspace-qualified.
fn qualified_type(parameters: &Value) -> String {
    format!(
        "{}.{}",
        keyspace(parameters),
        quoted(text(parameters.get("typeName")))
    )
}

/// The table body of a create: every column with its type, the static ones marked, and the
/// primary key the schema defined.
fn table_schema(schema: Option<&Value>) -> String {
    let statics = named(schema.and_then(|schema| schema.get("staticColumns")));
    let columns = column_list(schema.and_then(|schema| schema.get("allColumns")), &statics);
    let primary_key = primary_key(schema);
    match columns.is_empty() {
        true => primary_key,
        false => format!("{columns}, {primary_key}"),
    }
}

/// `PRIMARY KEY(…)`: the partition key, parenthesised as a group when it is compound, then the
/// clustering columns in the order the schema listed them.
fn primary_key(schema: Option<&Value>) -> String {
    let partition = named(schema.and_then(|schema| schema.get("partitionKeys")));
    let clustering = named(schema.and_then(|schema| schema.get("clusteringKeys")));
    let partition = match partition.len() {
        1 => quoted(&partition[0]),
        _ => format!("({})", quoted_all(&partition)),
    };
    match clustering.is_empty() {
        true => format!("PRIMARY KEY({partition})"),
        false => format!("PRIMARY KEY({partition}, {})", quoted_all(&clustering)),
    }
}

/// `CLUSTERING ORDER BY ("c" ASC)` for a schema whose clustering columns state an order, and
/// nothing for a table that has no clustering column at all.
fn clustering_order_clause(schema: Option<&Value>) -> Vec<String> {
    let ordered: Vec<String> = schema
        .and_then(|schema| schema.get("clusteringKeys"))
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .map(|key| {
                    format!(
                        "{} {}",
                        quoted(text(key.get("name"))),
                        text(key.get("orderBy"))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    match ordered.is_empty() {
        true => Vec::new(),
        false => vec![format!("CLUSTERING ORDER BY ({})", ordered.join(", "))],
    }
}

/// `REPLICATION = {…}`: the class of the keyspace's replication and, for a multi-Region
/// keyspace, each Region it is replicated in.
///
/// A request that states no replication at all creates a keyspace in one Region, which is the
/// single-Region class — the same default the handler applies.
fn replication_clause(specification: Option<&Value>) -> String {
    let strategy = specification
        .and_then(|specification| specification.get("replicationStrategy"))
        .and_then(Value::as_str)
        .unwrap_or(crate::state::SINGLE_REGION_STRATEGY);
    if strategy != crate::state::MULTI_REGION_STRATEGY {
        return format!("REPLICATION = {{{}}}", class_entry(SINGLE_REGION_CLASS));
    }
    let mut entries = vec![class_entry(MULTI_REGION_CLASS)];
    if let Some(regions) = specification
        .and_then(|specification| specification.get("regionList"))
        .and_then(Value::as_array)
    {
        entries.extend(
            regions
                .iter()
                .filter_map(Value::as_str)
                .map(|region| format!("{}: {}", literal(region), literal(REPLICAS_PER_REGION))),
        );
    }
    format!("REPLICATION = {{{}}}", entries.join(", "))
}

/// The `'class': '…'` entry every replication map opens with.
fn class_entry(class: &str) -> String {
    format!("{}: {}", literal("class"), literal(class))
}

/// `TAGS = {'key':'value', …}` for a call that attached tags, and nothing for one that did
/// not.
fn tags_clause(tags: Option<&Value>) -> Vec<String> {
    let pairs: Vec<String> = tags
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .map(|tag| {
                    format!(
                        "{}:{}",
                        literal(text(tag.get("key"))),
                        literal(text(tag.get("value")))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    match pairs.is_empty() {
        true => Vec::new(),
        false => vec![format!("TAGS = {{{}}}", pairs.join(", "))],
    }
}

/// `default_time_to_live = <seconds>`, the standard table option this API's own
/// `defaultTimeToLive` member sets.
fn default_time_to_live_clause(parameters: &Value) -> Vec<String> {
    match parameters.get("defaultTimeToLive").and_then(Value::as_i64) {
        Some(seconds) => vec![format!("default_time_to_live = {seconds}")],
        None => Vec::new(),
    }
}

/// `CUSTOM_PROPERTIES = {…}`: the table settings CQL carries in that map, each under the
/// property name Amazon Keyspaces gives it, and nothing at all for a call that set none.
///
/// `suffix` is what this call's members name those settings with — empty for a create or an
/// alter, and the override suffix for a restore, whose members state the same settings for the
/// table it makes.
fn custom_properties_clause(parameters: &Value, suffix: &str) -> Vec<String> {
    let mut properties: Vec<String> = Vec::new();
    if let Some(capacity) = parameters.get(format!("capacitySpecification{suffix}")) {
        properties.push(format!("{}: {}", literal("capacity_mode"), capacity_mode(capacity)));
    }
    if let Some(encryption) = parameters.get(format!("encryptionSpecification{suffix}")) {
        properties.push(format!(
            "{}: {}",
            literal("encryption_specification"),
            encryption_properties(encryption)
        ));
    }
    if let Some(recovery) = parameters.get(format!("pointInTimeRecovery{suffix}")) {
        properties.push(status_property("point_in_time_recovery", recovery));
    }
    // The settings below are a table's own and have no override form, so they are read under
    // their plain member names whatever call carried them.
    if let Some(ttl) = parameters.get("ttl") {
        properties.push(status_property("ttl", ttl));
    }
    if let Some(timestamps) = parameters.get("clientSideTimestamps") {
        properties.push(status_property("client_side_timestamps", timestamps));
    }
    if let Some(cdc) = parameters.get("cdcSpecification") {
        properties.push(format!("{}: {}", literal("cdc_specification"), cdc_properties(cdc)));
    }
    match properties.is_empty() {
        true => Vec::new(),
        false => vec![format!("CUSTOM_PROPERTIES = {{{}}}", properties.join(", "))],
    }
}

/// `'<property>': {'status': '…'}`, the form every setting that is only on or off takes.
fn status_property(property: &str, setting: &Value) -> String {
    format!(
        "{}: {{{}}}",
        literal(property),
        status_entry(setting.get("status"))
    )
}

/// The `'status': '…'` entry of a setting, in the lower case CQL states a status in.
fn status_entry(status: Option<&Value>) -> String {
    format!(
        "{}: {}",
        literal("status"),
        literal(text(status).to_lowercase())
    )
}

/// The capacity map: the throughput mode, and the provisioned units for a table that states
/// them.
fn capacity_mode(capacity: &Value) -> String {
    let mut entries = vec![format!(
        "{}: {}",
        literal("throughput_mode"),
        literal(text(capacity.get("throughputMode")))
    )];
    for (member, property) in [
        ("readCapacityUnits", "read_capacity_units"),
        ("writeCapacityUnits", "write_capacity_units"),
    ] {
        if let Some(units) = capacity.get(member).and_then(Value::as_i64) {
            entries.push(format!("{}: {units}", literal(property)));
        }
    }
    format!("{{{}}}", entries.join(", "))
}

/// The encryption map: the key type, and the identifier of a customer managed key.
fn encryption_properties(encryption: &Value) -> String {
    let mut entries = vec![format!(
        "{}: {}",
        literal("encryption_type"),
        literal(text(encryption.get("type")))
    )];
    if let Some(key) = encryption.get("kmsKeyIdentifier").and_then(Value::as_str) {
        entries.push(format!("{}: {}", literal("kms_key_identifier"), literal(key)));
    }
    format!("{{{}}}", entries.join(", "))
}

/// The CDC map: whether the table's stream is on, and which images it records.
fn cdc_properties(cdc: &Value) -> String {
    let mut entries = vec![status_entry(cdc.get("status"))];
    if let Some(view) = cdc.get("viewType").and_then(Value::as_str) {
        entries.push(format!("{}: {}", literal("view_type"), literal(view)));
    }
    format!("{{{}}}", entries.join(", "))
}

/// A list of `"name" type` definitions, with `STATIC` appended to each column the schema
/// declared static.
fn column_list(columns: Option<&Value>, statics: &[String]) -> String {
    columns
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .map(|column| {
                    let name = text(column.get("name"));
                    let statically = match statics.iter().any(|held| held.as_str() == name) {
                        true => " STATIC",
                        false => "",
                    };
                    format!("{} {}{statically}", quoted(name), text(column.get("type")))
                })
                .collect::<Vec<String>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// The `name` of each entry of a list of named things, in the order the list holds them.
fn named(list: Option<&Value>) -> Vec<String> {
    list.and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry.get("name")).to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The clauses of a statement, as the `WITH … AND …` tail they are written in; empty for a
/// statement that has none.
fn with(clauses: &[String]) -> String {
    match clauses.is_empty() {
        true => String::new(),
        false => format!(" WITH {}", clauses.join(" AND ")),
    }
}

/// A string member's value, or the empty string for one the document does not hold.
fn text(member: Option<&Value>) -> &str {
    member.and_then(Value::as_str).unwrap_or_default()
}

/// `identifier` as the double-quoted, case-significant identifier CQL spells one by, with an
/// embedded quote doubled as CQL escapes it.
fn quoted(identifier: impl AsRef<str>) -> String {
    format!("\"{}\"", identifier.as_ref().replace('"', "\"\""))
}

/// Several identifiers, each quoted, in the order they were given.
fn quoted_all(identifiers: &[String]) -> String {
    identifiers
        .iter()
        .map(quoted)
        .collect::<Vec<String>>()
        .join(", ")
}

/// `value` as the single-quoted CQL string literal, with an embedded quote doubled as CQL
/// escapes it.
fn literal(value: impl AsRef<str>) -> String {
    format!("'{}'", value.as_ref().replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    /// RULE: a call that changes the account's schema is recorded as the CQL statement it ran,
    /// naming every identifier double-quoted and carrying the clauses the request stated.
    ///
    /// The rows span what the rule generalises over: each class of statement (create, alter,
    /// drop and restore, over a keyspace, a table and a type), the replication of a keyspace in
    /// one Region and in several, a primary key of one and of several partition columns with
    /// and without clustering columns, a static column, and the table settings a call can
    /// state.
    #[test]
    fn every_schema_change_renders_the_statement_it_ran() {
        let rows: Vec<(&str, &str, Value, &str)> = vec![
            (
                "a keyspace created in one Region",
                "CreateKeyspace",
                json!({"keyspaceName": "my_keyspace"}),
                "CREATE KEYSPACE \"my_keyspace\" WITH REPLICATION = \
                 {'class': 'SingleRegionStrategy'}",
            ),
            (
                "a keyspace created with tags",
                "CreateKeyspace",
                json!({
                    "keyspaceName": "Tagged9",
                    "replicationSpecification": {"replicationStrategy": "SINGLE_REGION"},
                    "tags": [{"key": "env", "value": "prod"}, {"key": "team", "value": "a"}],
                }),
                "CREATE KEYSPACE \"Tagged9\" WITH REPLICATION = \
                 {'class': 'SingleRegionStrategy'} AND TAGS = {'env':'prod', 'team':'a'}",
            ),
            (
                "a keyspace created across Regions",
                "CreateKeyspace",
                json!({
                    "keyspaceName": "wide",
                    "replicationSpecification": {
                        "replicationStrategy": "MULTI_REGION",
                        "regionList": ["us-east-1", "eu-west-1"],
                    },
                }),
                "CREATE KEYSPACE \"wide\" WITH REPLICATION = \
                 {'class': 'NetworkTopologyStrategy', 'us-east-1': '3', 'eu-west-1': '3'}",
            ),
            (
                "a Region added to a keyspace",
                "UpdateKeyspace",
                json!({
                    "keyspaceName": "wide",
                    "replicationSpecification": {
                        "replicationStrategy": "MULTI_REGION",
                        "regionList": ["us-east-1", "eu-west-1", "ap-south-1"],
                    },
                }),
                "ALTER KEYSPACE \"wide\" WITH REPLICATION = \
                 {'class': 'NetworkTopologyStrategy', 'us-east-1': '3', 'eu-west-1': '3', \
                 'ap-south-1': '3'}",
            ),
            (
                "a keyspace dropped",
                "DeleteKeyspace",
                json!({"keyspaceName": "my_keyspace"}),
                "DROP KEYSPACE \"my_keyspace\"",
            ),
            (
                "a table of one partition column",
                "CreateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "orders",
                    "schemaDefinition": {
                        "allColumns": [
                            {"name": "id", "type": "text"},
                            {"name": "total", "type": "int"},
                        ],
                        "partitionKeys": [{"name": "id"}],
                    },
                }),
                "CREATE TABLE \"shop\".\"orders\"(\"id\" text, \"total\" int, \
                 PRIMARY KEY(\"id\"))",
            ),
            (
                "a table of a compound key, a clustering column and a static column",
                "CreateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "lines",
                    "schemaDefinition": {
                        "allColumns": [
                            {"name": "order_id", "type": "text"},
                            {"name": "region", "type": "text"},
                            {"name": "line_no", "type": "int"},
                            {"name": "owner", "type": "text"},
                        ],
                        "partitionKeys": [{"name": "order_id"}, {"name": "region"}],
                        "clusteringKeys": [{"name": "line_no", "orderBy": "DESC"}],
                        "staticColumns": [{"name": "owner"}],
                    },
                }),
                "CREATE TABLE \"shop\".\"lines\"(\"order_id\" text, \"region\" text, \
                 \"line_no\" int, \"owner\" text STATIC, \
                 PRIMARY KEY((\"order_id\", \"region\"), \"line_no\")) \
                 WITH CLUSTERING ORDER BY (\"line_no\" DESC)",
            ),
            (
                "a table created with every setting a call can state",
                "CreateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "settings",
                    "schemaDefinition": {
                        "allColumns": [{"name": "id", "type": "text"}],
                        "partitionKeys": [{"name": "id"}],
                    },
                    "capacitySpecification": {
                        "throughputMode": "PROVISIONED",
                        "readCapacityUnits": 5,
                        "writeCapacityUnits": 7,
                    },
                    "encryptionSpecification": {
                        "type": "CUSTOMER_MANAGED_KMS_KEY",
                        "kmsKeyIdentifier": "arn:aws:kms:us-east-1:111:key/abc",
                    },
                    "pointInTimeRecovery": {"status": "ENABLED"},
                    "ttl": {"status": "ENABLED"},
                    "clientSideTimestamps": {"status": "ENABLED"},
                    "cdcSpecification": {"status": "ENABLED", "viewType": "NEW_IMAGE"},
                    "defaultTimeToLive": 3600,
                    "tags": [{"key": "env", "value": "prod"}],
                }),
                "CREATE TABLE \"shop\".\"settings\"(\"id\" text, PRIMARY KEY(\"id\")) \
                 WITH CUSTOM_PROPERTIES = \
                 {'capacity_mode': {'throughput_mode': 'PROVISIONED', \
                 'read_capacity_units': 5, 'write_capacity_units': 7}, \
                 'encryption_specification': \
                 {'encryption_type': 'CUSTOMER_MANAGED_KMS_KEY', \
                 'kms_key_identifier': 'arn:aws:kms:us-east-1:111:key/abc'}, \
                 'point_in_time_recovery': {'status': 'enabled'}, \
                 'ttl': {'status': 'enabled'}, \
                 'client_side_timestamps': {'status': 'enabled'}, \
                 'cdc_specification': {'status': 'enabled', 'view_type': 'NEW_IMAGE'}} \
                 AND default_time_to_live = 3600 AND TAGS = {'env':'prod'}",
            ),
            (
                "columns added to a table",
                "UpdateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "orders",
                    "addColumns": [
                        {"name": "shipped", "type": "boolean"},
                        {"name": "notes", "type": "text"},
                    ],
                }),
                "ALTER TABLE \"shop\".\"orders\" ADD (\"shipped\" boolean, \"notes\" text)",
            ),
            (
                "a table's capacity changed",
                "UpdateTable",
                json!({
                    "keyspaceName": "shop",
                    "tableName": "orders",
                    "capacitySpecification": {"throughputMode": "PAY_PER_REQUEST"},
                }),
                "ALTER TABLE \"shop\".\"orders\" WITH CUSTOM_PROPERTIES = \
                 {'capacity_mode': {'throughput_mode': 'PAY_PER_REQUEST'}}",
            ),
            (
                "a table dropped",
                "DeleteTable",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                "DROP TABLE \"shop\".\"orders\"",
            ),
            (
                "a table restored to an instant",
                "RestoreTable",
                json!({
                    "sourceKeyspaceName": "shop",
                    "sourceTableName": "orders",
                    "targetKeyspaceName": "shop",
                    "targetTableName": "orders_restored",
                    "restoreTimestamp": "2026-01-02T03:04:05Z",
                    "pointInTimeRecoveryOverride": {"status": "DISABLED"},
                }),
                "RESTORE TABLE \"shop\".\"orders_restored\" FROM TABLE \"shop\".\"orders\" \
                 WITH restore_timestamp = '2026-01-02T03:04:05Z' AND CUSTOM_PROPERTIES = \
                 {'point_in_time_recovery': {'status': 'disabled'}}",
            ),
            (
                "a type created",
                "CreateType",
                json!({
                    "keyspaceName": "shop",
                    "typeName": "address",
                    "fieldDefinitions": [
                        {"name": "street", "type": "text"},
                        {"name": "zip", "type": "int"},
                    ],
                }),
                "CREATE TYPE \"shop\".\"address\"(\"street\" text, \"zip\" int)",
            ),
            (
                "a type dropped",
                "DeleteType",
                json!({"keyspaceName": "shop", "typeName": "address"}),
                "DROP TYPE \"shop\".\"address\"",
            ),
        ];

        for (case, operation, parameters, expected) in rows {
            let actual = statement_for(operation, &parameters);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a call that runs no data-definition statement — every read, and the two calls that
    /// address a resource by its ARN — renders none, so its record carries the members the
    /// request carried alone.
    #[test]
    fn a_call_that_runs_no_statement_renders_none() {
        for operation in [
            "GetKeyspace",
            "GetTable",
            "GetTableAutoScalingSettings",
            "GetType",
            "ListKeyspaces",
            "ListTables",
            "ListTypes",
            "ListTagsForResource",
            "TagResource",
            "UntagResource",
        ] {
            let actual = statement_for(operation, &json!({"keyspaceName": "shop"}));
            assert!(
                actual.is_none(),
                "case {operation:?}: expected no statement, got {actual:?}"
            );
        }
    }

    /// RULE: an identifier is double-quoted and a value single-quoted, each with an embedded
    /// quote doubled, so a name carrying one cannot end the identifier it names.
    #[test]
    fn a_quote_inside_a_name_is_doubled() {
        let statement = statement_for(
            "CreateType",
            &json!({
                "keyspaceName": "shop",
                "typeName": "odd",
                "fieldDefinitions": [{"name": "we\"ird", "type": "text"}],
            }),
        );
        assert_eq!(
            statement.as_deref(),
            Some("CREATE TYPE \"shop\".\"odd\"(\"we\"\"ird\" text)"),
            "expected the embedded quote doubled, got {statement:?}"
        );
        let tagged = statement_for(
            "CreateKeyspace",
            &json!({
                "keyspaceName": "k",
                "tags": [{"key": "it's", "value": "fine"}],
            }),
        );
        assert_eq!(
            tagged.as_deref(),
            Some(
                "CREATE KEYSPACE \"k\" WITH REPLICATION = {'class': 'SingleRegionStrategy'} \
                 AND TAGS = {'it''s':'fine'}"
            ),
            "expected the embedded apostrophe doubled, got {tagged:?}"
        );
    }
}
