// SPDX-License-Identifier: CC0-1.0

//! The COMMIT an open-table-format `UpdateTable` makes on an Iceberg table: the metadata
//! document the table stands in after the update, and the file that document is written to.
//!
//! A `CreateTable` mints an Iceberg table's FIRST metadata file
//! ([`super::iceberg_metadata::initial_table_metadata`]); an `UpdateTable` carrying an
//! `UpdateOpenTableFormatInput` evolves the table, and an Iceberg table evolves by COMMIT: the
//! updated metadata document is written as a NEW file beside the one the table was read
//! through, the catalog's `metadata_location` is repointed at it, and the file it replaces is
//! left exactly as it was — which is what lets a reader holding the previous file still read
//! the table as it was, and what a table's `metadata-log` records.
//!
//! What one update states is read off the modelled `IcebergTableUpdate`: the `Schema`, and
//! optionally the `PartitionSpec`, the `SortOrder`, the `Location`, the `Properties` and an
//! `EncryptionKey`, under the `Action` naming which part of the table's state it states. The
//! updates "define the new state of the table including schema, partitions, and properties"
//! (`UpdateIcebergInput$UpdateIcebergTableInput`), so a schema an update carries is the schema
//! the table stands under afterwards — which is also what the catalog row's own columns are
//! then read from, so a catalog read and the metadata document cannot disagree about the
//! table's columns.
//!
//! Nothing here reaches the object store or the catalog: it computes the document and the
//! location from the current document and the request, so the handler can write the object and
//! the row in the order a commit has to take them in.

use std::time::SystemTime;

use super::*;

/// What one open-table-format update commits.
#[derive(Debug, Clone)]
pub struct IcebergTableCommit {
    /// The table's metadata document after the update.
    pub document: ::serde_json::Value,
    /// Where that document is written: the SUCCESSOR of the file the table was read through
    /// ([`super::iceberg_metadata::successor_metadata_location`]), so the previous file is
    /// left where it is.
    pub metadata_location: String,
    /// The columns the schema the table now stands under declares, where an update stated
    /// that schema; `None` where none did, so the stored definition keeps its columns.
    pub columns: Option<Vec<Column>>,
    /// The table's own location after the update, where an update stated one.
    pub location: Option<String>,
}

/// `IcebergTableUpdate$Action` of an update that ADDS a schema to the table, and of one that
/// makes a schema the table's current one: of the modelled `IcebergUpdateAction` values.
const ACTION_ADD_SCHEMA: &str = "add-schema";
/// See [`ACTION_ADD_SCHEMA`].
const ACTION_SET_CURRENT_SCHEMA: &str = "set-current-schema";
/// `IcebergTableUpdate$Action` of an update that adds a partition spec, and of one that makes
/// a spec the table's default.
const ACTION_ADD_SPEC: &str = "add-spec";
/// See [`ACTION_ADD_SPEC`].
const ACTION_SET_DEFAULT_SPEC: &str = "set-default-spec";
/// `IcebergTableUpdate$Action` of an update that adds a sort order, and of one that makes a
/// sort order the table's default.
const ACTION_ADD_SORT_ORDER: &str = "add-sort-order";
/// See [`ACTION_ADD_SORT_ORDER`].
const ACTION_SET_DEFAULT_SORT_ORDER: &str = "set-default-sort-order";
/// `IcebergTableUpdate$Action` of an update that moves the table's location.
const ACTION_SET_LOCATION: &str = "set-location";
/// `IcebergTableUpdate$Action` of an update that sets table properties, and of one that
/// removes the ones it names.
const ACTION_SET_PROPERTIES: &str = "set-properties";
/// See [`ACTION_SET_PROPERTIES`].
const ACTION_REMOVE_PROPERTIES: &str = "remove-properties";
/// `IcebergTableUpdate$Action` of an update that adds an encryption key to the table's
/// metadata, and of one that removes the key it names.
const ACTION_ADD_ENCRYPTION_KEY: &str = "add-encryption-key";
/// See [`ACTION_ADD_ENCRYPTION_KEY`].
const ACTION_REMOVE_ENCRYPTION_KEY: &str = "remove-encryption-key";

/// The member a table's encryption keys are stated under in its metadata document, as Iceberg
/// states them: one entry per key the table's encryption scheme holds
/// (`IcebergEncryptedKey`).
const ENCRYPTION_KEYS_MEMBER: &str = "encryption-keys";

/// How deep a field's Iceberg TYPE document is read: a primitive is one level, a nested type a
/// few more. CHOSEN, to bound what is read out of a document a caller wrote — a type nested
/// past it is written as the levels read and no deeper.
const MAX_TYPE_DEPTH: usize = 32;

/// How many updates ONE commit may carry.
///
/// This emulator's own capacity, NOT an AWS quota: the list is the request's own
/// (`UpdateIcebergTableInput$Updates`, which the model bounds by no length), and each entry
/// applied grows the document the commit writes, so the work one request can ask for is
/// bounded here. An update list past the ceiling is refused with the operation's modelled
/// `ResourceNumberLimitExceededException` rather than applied, so the table and its metadata
/// are left exactly as they were.
pub const MAX_ICEBERG_TABLE_UPDATES: usize = 64;

/// Commit `updates` onto the table whose current metadata document is `current`, read through
/// the file at `current_metadata_location`, at the instant `at`.
///
/// The document is carried forward and the updates applied over it in the order they were
/// stated, so an update states only the part of the table's state it names and everything else
/// is the table's own. The file the table was read through is recorded in the document's
/// `metadata-log`, which is the history a reader walks a table's metadata files by, and the
/// commit's own file is the SUCCESSOR of it.
///
/// How many updates may be applied is bounded before this is reached
/// ([`MAX_ICEBERG_TABLE_UPDATES`], which the caller refuses a longer list against), each is
/// applied IN PLACE rather than over a copy of what the document already holds, and the loop
/// YIELDS between updates: the work is a request's own, so a timeout or a cancellation has
/// somewhere to land while it runs.
pub async fn commit_iceberg_table_updates(
    current: &::serde_json::Value,
    current_metadata_location: &str,
    updates: &[IcebergTableUpdate],
    at: SystemTime,
) -> IcebergTableCommit {
    let mut document = current.clone();
    record_in_metadata_log(&mut document, current_metadata_location);
    let mut columns = None;
    let mut location = None;
    for update in updates.iter().take(MAX_ICEBERG_TABLE_UPDATES) {
        ::tokio::task::yield_now().await;
        if let Some(declared) = apply_update(&mut document, update) {
            columns = Some(declared);
        }
        if states_location(update) {
            location = Some(update.location.trim_end_matches('/').to_string());
        }
    }
    // The instant this commit was made, and the greatest field id the table has assigned,
    // which a reader assigns the next new field from.
    set_member(&mut document, "last-updated-ms", super::iceberg_metadata::epoch_millis(at).into());
    let last_column_id = greatest_field_id(&document);
    set_member(&mut document, "last-column-id", last_column_id.into());
    IcebergTableCommit {
        metadata_location: successor_metadata_location(current_metadata_location),
        document,
        columns,
        location,
    }
}

/// Whether `update` states the table's own location: the member is `@required` on every
/// update, so what decides it is whether the update is ABOUT the location or carries it
/// alongside the part of the state it does state — a location moves the table only where the
/// update asks for that, or where it states the table's whole new state.
fn states_location(update: &IcebergTableUpdate) -> bool {
    if update.location.trim().is_empty() {
        return false;
    }
    matches!(
        action_of(update).as_str(),
        "" | ACTION_SET_LOCATION | ACTION_ADD_SCHEMA | ACTION_SET_CURRENT_SCHEMA
    )
}

/// The action `update` asks for, lowercased, or the empty string for an update that names
/// none — which states the table's whole new state.
fn action_of(update: &IcebergTableUpdate) -> String {
    update
        .action
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// Apply ONE update to `document`, answering the catalog columns the schema it made current
/// declares — `None` for an update that made no schema current.
fn apply_update(
    document: &mut ::serde_json::Value,
    update: &IcebergTableUpdate,
) -> Option<Vec<Column>> {
    let action = action_of(update);
    match action.as_str() {
        ACTION_ADD_SPEC | ACTION_SET_DEFAULT_SPEC => {
            if let Some(spec) = &update.partition_spec {
                add_partition_spec(document, spec, action == ACTION_SET_DEFAULT_SPEC);
            }
            None
        }
        ACTION_ADD_SORT_ORDER | ACTION_SET_DEFAULT_SORT_ORDER => {
            if let Some(order) = &update.sort_order {
                add_sort_order(document, order, action == ACTION_SET_DEFAULT_SORT_ORDER);
            }
            None
        }
        ACTION_SET_LOCATION => {
            set_member(
                document,
                "location",
                update.location.trim_end_matches('/').into(),
            );
            None
        }
        ACTION_SET_PROPERTIES => {
            set_properties(document, update.properties.as_ref());
            None
        }
        ACTION_REMOVE_PROPERTIES => {
            remove_properties(document, update.properties.as_ref());
            None
        }
        ACTION_ADD_ENCRYPTION_KEY => {
            if let Some(key) = &update.encryption_key {
                add_encryption_key(document, key);
            }
            None
        }
        ACTION_REMOVE_ENCRYPTION_KEY => {
            remove_encryption_key(document, update.key_id.as_deref());
            None
        }
        // An update that ADDS a schema, one that makes a schema current, and one that names
        // no action at all each state the schema the table stands under afterwards: the
        // updates "define the new state of the table", so the schema an update carries is
        // that state. An update naming no action states the whole of it, so the spec, the
        // sort order, the location and the properties it carries are applied too.
        _ => {
            let added = add_schema(document, &update.schema);
            if action.is_empty() {
                if let Some(spec) = &update.partition_spec {
                    add_partition_spec(document, spec, true);
                }
                if let Some(order) = &update.sort_order {
                    add_sort_order(document, order, true);
                }
                set_properties(document, update.properties.as_ref());
            }
            if states_location(update) {
                set_member(
                    document,
                    "location",
                    update.location.trim_end_matches('/').into(),
                );
            }
            Some(added)
        }
    }
}

/// Add `schema` to the table's schemas and make it the table's current one, answering the
/// catalog columns it declares.
///
/// The schema is given the id the update states where the table holds no schema under it, and
/// otherwise the one past the greatest id the table holds: a schema evolution adds a schema
/// rather than rewriting one, so a table's schema history is every schema it has stood under.
fn add_schema(document: &mut ::serde_json::Value, schema: &IcebergSchema) -> Vec<Column> {
    let assigned = assigned_id(document, "schemas", "schema-id", schema.schema_id);
    let mut written = schema_document(schema);
    set_member(&mut written, "schema-id", assigned.into());
    held_under(document, "schemas", "schema-id", assigned, written);
    set_member(document, "current-schema-id", assigned.into());
    // Version 1 of the format states the current schema in a singular member beside the
    // list, so a version-1 document carries the new one there as well.
    if document
        .get("format-version")
        .and_then(::serde_json::Value::as_u64)
        == Some(1)
    {
        let current = current_schema(document);
        set_member(document, "schema", current);
    }
    super::catalog::iceberg_schema_columns(schema)
}

/// Add `spec` to the table's partition specs, and make it the default where the update asked
/// for that. Numbered the way a schema is ([`add_schema`]).
fn add_partition_spec(
    document: &mut ::serde_json::Value,
    spec: &IcebergPartitionSpec,
    default: bool,
) {
    let assigned = assigned_id(document, "partition-specs", "spec-id", spec.spec_id);
    let fields: Vec<::serde_json::Value> = spec
        .fields
        .iter()
        .map(|field| {
            ::serde_json::json!({
                "source-id": field.source_id,
                "field-id": field.field_id,
                "name": field.name,
                "transform": field.transform,
            })
        })
        .collect();
    held_under(
        document,
        "partition-specs",
        "spec-id",
        assigned,
        ::serde_json::json!({ "spec-id": assigned, "fields": fields }),
    );
    if default {
        set_member(document, "default-spec-id", assigned.into());
    }
}

/// Add `order` to the table's sort orders, and make it the default where the update asked for
/// that. Numbered the way a schema is ([`add_schema`]).
fn add_sort_order(document: &mut ::serde_json::Value, order: &IcebergSortOrder, default: bool) {
    let assigned = assigned_id(document, "sort-orders", "order-id", order.order_id);
    let fields: Vec<::serde_json::Value> = order
        .fields
        .iter()
        .map(|field| {
            ::serde_json::json!({
                "source-id": field.source_id,
                "transform": field.transform,
                "direction": field.direction,
                "null-order": field.null_order,
            })
        })
        .collect();
    held_under(
        document,
        "sort-orders",
        "order-id",
        assigned,
        ::serde_json::json!({ "order-id": assigned, "fields": fields }),
    );
    if default {
        set_member(document, "default-sort-order-id", assigned.into());
    }
}

/// Set the table properties `declared` states, leaving every other property the table carries
/// where it is: "updated key-value pairs of table properties"
/// (`IcebergTableUpdate$Properties`) states the pairs it carries and nothing about the rest.
fn set_properties(
    document: &mut ::serde_json::Value,
    declared: Option<&std::collections::HashMap<String, String>>,
) {
    let Some(properties) = member_map_mut(document, "properties") else {
        return;
    };
    for (key, value) in declared.into_iter().flatten() {
        properties.insert(key.clone(), ::serde_json::Value::from(value.clone()));
    }
}

/// Remove the table properties `declared` NAMES: a removal states which properties go, so only
/// the keys of the map are read.
fn remove_properties(
    document: &mut ::serde_json::Value,
    declared: Option<&std::collections::HashMap<String, String>>,
) {
    let Some(properties) = member_map_mut(document, "properties") else {
        return;
    };
    for key in declared.into_iter().flatten().map(|(key, _)| key) {
        properties.remove(key);
    }
}

/// Add `key` to the table's encryption keys, replacing the entry under the same `KeyId`: a key
/// is identified by its id, so adding one twice leaves the table holding one of it.
fn add_encryption_key(document: &mut ::serde_json::Value, key: &IcebergEncryptedKey) {
    let mut written = ::serde_json::json!({
        "key-id": key.key_id,
        "encrypted-key-metadata": key.encrypted_key_metadata,
    });
    if let Some(encrypted_by) = &key.encrypted_by_id {
        set_member(&mut written, "encrypted-by-id", encrypted_by.clone().into());
    }
    if let Some(properties) = &key.properties {
        let stated: ::serde_json::Map<String, ::serde_json::Value> = properties
            .iter()
            .map(|(name, value)| (name.clone(), ::serde_json::Value::from(value.clone())))
            .collect();
        set_member(&mut written, "properties", stated.into());
    }
    let Some(keys) = member_list_mut(document, ENCRYPTION_KEYS_MEMBER) else {
        return;
    };
    keys.retain(|held| held.get("key-id").and_then(::serde_json::Value::as_str) != Some(&key.key_id));
    keys.push(written);
}

/// Remove the encryption key `key_id` names from the table's encryption keys. A removal naming
/// no key removes none: there is no key it states.
fn remove_encryption_key(document: &mut ::serde_json::Value, key_id: Option<&str>) {
    let Some(key_id) = key_id.filter(|id| !id.is_empty()) else {
        return;
    };
    let Some(keys) = member_list_mut(document, ENCRYPTION_KEYS_MEMBER) else {
        return;
    };
    keys.retain(|held| held.get("key-id").and_then(::serde_json::Value::as_str) != Some(key_id));
}

/// Record the metadata file the table was read through in the document's `metadata-log`: the
/// history of the files a table's metadata has stood in, oldest first, each with the instant
/// the document in it was written.
fn record_in_metadata_log(document: &mut ::serde_json::Value, current_metadata_location: &str) {
    let written_at = document
        .get("last-updated-ms")
        .and_then(::serde_json::Value::as_u64)
        .unwrap_or_default();
    let entry = ::serde_json::json!({
        "timestamp-ms": written_at,
        "metadata-file": current_metadata_location,
    });
    if let Some(log) = member_list_mut(document, "metadata-log") {
        log.push(entry);
    }
}

/// The schema a table's `current-schema-id` names, or a null value where the document states
/// none: read off the document, so what it answers is the schema the table really stands
/// under.
fn current_schema(document: &::serde_json::Value) -> ::serde_json::Value {
    let current = document
        .get("current-schema-id")
        .and_then(::serde_json::Value::as_i64);
    member_list(document, "schemas")
        .iter()
        .find(|schema| schema.get("schema-id").and_then(::serde_json::Value::as_i64) == current)
        .cloned()
        .unwrap_or(::serde_json::Value::Null)
}

/// The greatest field id any schema of the table assigns, which is what `last-column-id`
/// states: the id a reader assigns the next new field from.
fn greatest_field_id(document: &::serde_json::Value) -> i64 {
    member_list(document, "schemas")
        .iter()
        .filter_map(|schema| schema.get("fields").and_then(::serde_json::Value::as_array))
        .flatten()
        .filter_map(|field| field.get("id").and_then(::serde_json::Value::as_i64))
        .max()
        .unwrap_or_default()
}

/// One SCHEMA as the metadata document states it: the struct its fields make up, each field
/// with the id, name, type and required-ness the update declared for it.
fn schema_document(schema: &IcebergSchema) -> ::serde_json::Value {
    let fields: Vec<::serde_json::Value> = schema
        .fields
        .iter()
        .map(|field| {
            let mut written = ::serde_json::json!({
                "id": field.id,
                "name": field.name,
                "required": field.required,
                "type": iceberg_type_document(&field.r#type, 0),
            });
            if let Some(doc) = &field.doc {
                set_member(&mut written, "doc", doc.clone().into());
            }
            if let Some(initial) = &field.initial_default {
                set_member(
                    &mut written,
                    "initial-default",
                    iceberg_type_document(initial, 0),
                );
            }
            if let Some(write_default) = &field.write_default {
                set_member(
                    &mut written,
                    "write-default",
                    iceberg_type_document(write_default, 0),
                );
            }
            written
        })
        .collect();
    let mut written = ::serde_json::json!({
        "type": schema.r#type.clone().unwrap_or_else(|| ICEBERG_STRUCT_TYPE.to_string()),
        "schema-id": schema.schema_id,
        "fields": fields,
    });
    if let Some(identifiers) = &schema.identifier_field_ids {
        set_member(
            &mut written,
            "identifier-field-ids",
            identifiers.clone().into(),
        );
    }
    written
}

/// The root type an Iceberg schema is, which `IcebergStructTypeEnum` admits exactly one value
/// of: the type a schema that states none is.
const ICEBERG_STRUCT_TYPE: &str = "struct";

/// One Iceberg TYPE document as the metadata file states it. A field's `Type` is a document
/// (`IcebergStructField$Type`): a primitive type is a string, a nested one an object or a
/// list, and each is written as the caller declared it.
///
/// `depth` bounds how far a nested declaration is read ([`MAX_TYPE_DEPTH`]): a document nested
/// past it is written as the levels read, because this reading goes no deeper.
fn iceberg_type_document(
    declared: &::aws_smithy_types::Document,
    depth: usize,
) -> ::serde_json::Value {
    use ::aws_smithy_types::{Document, Number};

    if depth >= MAX_TYPE_DEPTH {
        return ::serde_json::Value::Null;
    }
    match declared {
        Document::Null => ::serde_json::Value::Null,
        Document::Bool(value) => (*value).into(),
        Document::String(value) => value.clone().into(),
        Document::Number(Number::PosInt(value)) => (*value).into(),
        Document::Number(Number::NegInt(value)) => (*value).into(),
        Document::Number(Number::Float(value)) => ::serde_json::Number::from_f64(*value)
            .map_or(::serde_json::Value::Null, ::serde_json::Value::Number),
        Document::Array(values) => values
            .iter()
            .map(|value| iceberg_type_document(value, depth + 1))
            .collect(),
        Document::Object(members) => members
            .iter()
            .map(|(name, value)| (name.clone(), iceberg_type_document(value, depth + 1)))
            .collect::<::serde_json::Map<String, ::serde_json::Value>>()
            .into(),
    }
}

/// The list a document states under `member`, borrowed, and empty where it states none — read
/// without copying what the document already holds, so reading it costs nothing per update.
fn member_list<'a>(document: &'a ::serde_json::Value, member: &str) -> &'a [::serde_json::Value] {
    document
        .get(member)
        .and_then(::serde_json::Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The list a document states under `member`, to be MUTATED in place — the member is created
/// as an empty list where the document states none, so one update's entry is pushed onto what
/// is already there rather than onto a copy of it.
///
/// `None` where the document is no object, or states that member as something other than a
/// list: there is no list of the document's to mutate.
fn member_list_mut<'a>(
    document: &'a mut ::serde_json::Value,
    member: &str,
) -> Option<&'a mut Vec<::serde_json::Value>> {
    let members = document.as_object_mut()?;
    members
        .entry(member.to_string())
        .or_insert_with(|| ::serde_json::Value::Array(Vec::new()))
        .as_array_mut()
}

/// The map a document states under `member`, to be MUTATED in place — see
/// [`member_list_mut`], which the same reading of an absent member holds for.
fn member_map_mut<'a>(
    document: &'a mut ::serde_json::Value,
    member: &str,
) -> Option<&'a mut ::serde_json::Map<String, ::serde_json::Value>> {
    let members = document.as_object_mut()?;
    members
        .entry(member.to_string())
        .or_insert_with(|| ::serde_json::Value::Object(::serde_json::Map::new()))
        .as_object_mut()
}

/// The id the entry an update adds is given, under the `id` member of the list `member` holds:
/// the id the update states where the list holds no entry under it, and otherwise the one past
/// the greatest id it holds — an add adds an entry rather than rewriting one, so a table's
/// history is every state it has stood in.
fn assigned_id(
    document: &::serde_json::Value,
    member: &str,
    id: &str,
    stated: i32,
) -> i64 {
    let greatest = member_list(document, member)
        .iter()
        .filter_map(|held| held.get(id).and_then(::serde_json::Value::as_i64))
        .max();
    let stated = i64::from(stated);
    match greatest {
        Some(greatest) if stated <= greatest => greatest + 1,
        Some(_) | None => stated,
    }
}

/// Hold `entry` in the list `member`, under the id `assigned`: the entry the list already held
/// under that id is dropped, so adding one twice leaves the table holding one of it.
fn held_under(
    document: &mut ::serde_json::Value,
    member: &str,
    id: &str,
    assigned: i64,
    entry: ::serde_json::Value,
) {
    let Some(list) = member_list_mut(document, member) else {
        return;
    };
    list.retain(|held| held.get(id).and_then(::serde_json::Value::as_i64) != Some(assigned));
    list.push(entry);
}

/// Write `value` under `member` of `document`, for a document that is an object; a value that
/// is no object states no member, and nothing is written into it.
fn set_member(document: &mut ::serde_json::Value, member: &str, value: ::serde_json::Value) {
    if let Some(members) = document.as_object_mut() {
        members.insert(member.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::IcebergStructField;

    /// A table as a create left it: one column, at format version 2.
    fn created_table() -> ::serde_json::Value {
        initial_table_metadata(
            "s3://lake/events",
            "2",
            "0f0f0f0f-0f0f-0f0f-0f0f-0f0f0f0f0f0f",
            &[("id".to_string(), "string".to_string())],
            None,
            SystemTime::UNIX_EPOCH,
        )
    }

    /// One field of a schema an update carries.
    fn field(id: i32, name: &str, declared: &str) -> IcebergStructField {
        IcebergStructField {
            id,
            name: name.to_string(),
            r#type: ::aws_smithy_types::Document::String(declared.to_string()),
            required: false,
            doc: None,
            initial_default: None,
            write_default: None,
        }
    }

    /// One update carrying `schema` under `action`.
    fn update(action: Option<&str>, fields: Vec<IcebergStructField>) -> IcebergTableUpdate {
        IcebergTableUpdate {
            schema: IcebergSchema {
                schema_id: 0,
                identifier_field_ids: None,
                r#type: Some("struct".to_string()),
                fields,
            },
            partition_spec: None,
            sort_order: None,
            location: "s3://lake/events".to_string(),
            properties: None,
            action: action.map(str::to_string),
            encryption_key: None,
            key_id: None,
        }
    }

    /// A schema update commits the schema it carries as the table's current one, KEEPS the
    /// schema the table stood under, records the file it was read through in the metadata log
    /// and is written to the successor of that file.
    ///
    /// The rows differ along what the rule generalises over: the action the update names, and
    /// how many fields the schema it carries declares.
    #[tokio::test]
    async fn a_schema_update_commits_a_successor_document() {
        let cases: Vec<(&str, Option<&str>, Vec<IcebergStructField>)> = vec![
            (
                "an add-schema update",
                Some("add-schema"),
                vec![field(1, "id", "string"), field(2, "count", "long")],
            ),
            (
                "an update naming no action at all",
                None,
                vec![field(1, "id", "string")],
            ),
            (
                "a set-current-schema update",
                Some("set-current-schema"),
                vec![field(1, "id", "string"), field(2, "when", "timestamp")],
            ),
        ];
        let current_location =
            "s3://lake/events/metadata/00000-0f0f0f0f-0f0f-0f0f-0f0f-0f0f0f0f0f0f.metadata.json";
        for (case, action, fields) in cases {
            let declared = fields.len();
            let committed = commit_iceberg_table_updates(
                &created_table(),
                current_location,
                &[update(action, fields)],
                SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1),
            )
            .await;
            let document = &committed.document;
            assert_ne!(
                committed.metadata_location, current_location,
                "case {case:?}: the commit writes a NEW file, got {:?}",
                committed.metadata_location
            );
            assert!(
                committed.metadata_location.starts_with("s3://lake/events/metadata/00001-"),
                "case {case:?}: the commit's file succeeds the one read, got {:?}",
                committed.metadata_location
            );
            let schemas = document["schemas"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                schemas.len(),
                2,
                "case {case:?}: the table keeps the schema it stood under, got {document}"
            );
            assert_eq!(
                document["current-schema-id"],
                ::serde_json::json!(1),
                "case {case:?}: the schema the update carried is current, got {document}"
            );
            assert_eq!(
                schemas[1]["fields"].as_array().map(Vec::len),
                Some(declared),
                "case {case:?}: the current schema declares the update's fields, got {document}"
            );
            assert_eq!(
                document["metadata-log"][0]["metadata-file"],
                ::serde_json::json!(current_location),
                "case {case:?}: the file read is recorded in the log, got {document}"
            );
            assert_eq!(
                document["last-updated-ms"],
                ::serde_json::json!(1_000),
                "case {case:?}: the commit stamps the instant it was made, got {document}"
            );
            assert_eq!(
                document["last-column-id"],
                ::serde_json::json!(declared),
                "case {case:?}: the greatest field id is the table's, got {document}"
            );
            assert_eq!(
                committed.columns.map(|columns| columns.len()),
                Some(declared),
                "case {case:?}: the catalog columns follow the current schema"
            );
        }
    }

    /// An update that states one part of the table's state states nothing about the rest: the
    /// properties it sets, the ones it removes, the location it moves the table to and the
    /// encryption key it adds each leave every other part of the document as it was.
    #[tokio::test]
    async fn an_update_states_only_the_part_of_the_state_it_names() {
        let mut stated = update(Some("set-properties"), vec![field(1, "id", "string")]);
        stated.properties = Some(std::collections::HashMap::from([(
            "write.format.default".to_string(),
            "orc".to_string(),
        )]));
        let committed = commit_iceberg_table_updates(
            &created_table(),
            "s3://lake/events/metadata/00000-a.metadata.json",
            &[stated],
            SystemTime::UNIX_EPOCH,
        )
        .await;
        assert_eq!(
            committed.document["properties"]["write.format.default"],
            ::serde_json::json!("orc"),
            "case a set-properties update: the property is set, got {}",
            committed.document
        );
        assert_eq!(
            committed.document["current-schema-id"],
            ::serde_json::json!(0),
            "case a set-properties update: the schema is left alone, got {}",
            committed.document
        );
        assert!(
            committed.columns.is_none(),
            "case a set-properties update: the stored columns are left alone"
        );

        let mut moved = update(Some("set-location"), vec![field(1, "id", "string")]);
        moved.location = "s3://lake/moved/".to_string();
        let committed = commit_iceberg_table_updates(
            &created_table(),
            "s3://lake/events/metadata/00000-a.metadata.json",
            &[moved],
            SystemTime::UNIX_EPOCH,
        )
        .await;
        assert_eq!(
            committed.document["location"],
            ::serde_json::json!("s3://lake/moved"),
            "case a set-location update: the table moves, got {}",
            committed.document
        );
        assert_eq!(
            committed.location.as_deref(),
            Some("s3://lake/moved"),
            "case a set-location update: the stored location follows"
        );

        let mut keyed = update(Some("add-encryption-key"), vec![]);
        keyed.encryption_key = Some(IcebergEncryptedKey {
            key_id: "key-1".to_string(),
            encrypted_key_metadata: "bWV0YQ==".to_string(),
            encrypted_by_id: None,
            properties: None,
        });
        let committed = commit_iceberg_table_updates(
            &created_table(),
            "s3://lake/events/metadata/00000-a.metadata.json",
            &[keyed],
            SystemTime::UNIX_EPOCH,
        )
        .await;
        assert_eq!(
            committed.document["encryption-keys"][0]["key-id"],
            ::serde_json::json!("key-1"),
            "case an add-encryption-key update: the key is recorded, got {}",
            committed.document
        );
    }
}
