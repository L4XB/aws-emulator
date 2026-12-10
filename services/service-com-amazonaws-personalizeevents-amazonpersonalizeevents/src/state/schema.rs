// SPDX-License-Identifier: CC0-1.0

//! Validating a metadata record's `properties` against the columns of the dataset it is
//! being put into.
//!
//! `Item$properties` / `User$properties` / `Action$properties` are each "a string map of
//! <entity>-specific metadata" whose "keys use camel case names that match the fields in
//! the schema for the <...> dataset" (`smithy_query(query="doc", shape="User",
//! member="properties")`), so a record's properties are the dataset's own COLUMNS written
//! in another spelling — which is what makes them checkable at all: the dataset's schema
//! says which columns exist, which of them a record must carry and what each one holds.
//! A record that does not fit those columns is not a record of this dataset, and Amazon
//! Personalize refuses the batch as the input fault it is (`InvalidInputException`, 400)
//! rather than admitting a row no import would ever have admitted.
//!
//! The schema is the Avro record document the control plane holds for the dataset
//! ([`super::Dataset::schema`]); this service never mints one. Two rules are read off it,
//! both stated per column and both reported with the same sentence class
//! ([`SCHEMA_VALIDATION_PREFIX`]):
//!
//! * a column whose declared type does not admit `null` must have a value in every
//!   record — a column declared as a union with `"null"` is the optional one;
//! * a value a record does carry must be of a JSON type the column's declared Avro type
//!   holds.
//!
//! ONE column is exempt from the first rule, because no `properties` map carries it: the
//! column named by the one member the record being put carries its identifier in
//! ([`super::MetadataKind::record_id_member`] — `itemId` for an item, `userId` for a user,
//! `actionId` for an action), which Amazon Personalize fills from that member rather than
//! from the properties, so leaving it out of a properties map is not leaving it unset.
//! Nothing else is exempt: a metadata record carries no member but its own id and its
//! `properties`, so every other column of the dataset — whatever it is NAMED, a column
//! named after ANOTHER kind's identifier and the keywords an event's properties map
//! reserves included ([`super::RESERVED_PROPERTY_KEYS`], documented on `Event$properties` /
//! `ActionInteraction$properties` because an EVENT carries those fields as its own
//! members) — can only be filled from the properties map, and is read off the schema by
//! both rules like any other.
//!
//! The exemption is from the FIRST rule only. A record that does write a key naming its
//! own identifier column states a value OF that column, and the second rule is asked of
//! every value a record carries, so that value is type-checked like any other.
//!
//! Both rules are asked of the COLUMN, so they are asked about every key of the map that
//! names it: a key and the schema field it names are two spellings of one name
//! ([`super::names_same_field`]), and a free-form JSON map may spell one column's name more
//! than once, so a column can have several values in one record and each of them is a value
//! of that column.
//!
//! A column whose declared type this module cannot judge is not judged: the point is to
//! refuse what certainly does not fit, never to invent a constraint the document does not
//! state. That covers both ways a declared type can be unjudgeable — an Avro type NAME
//! this module does not match on, and a `type` member it cannot read a name off at all
//! ([`DeclaredType::Unreadable`]) — so such a column is neither required of a record nor
//! checked against the value one carries for it.

use serde_json::Value;

use super::{field_characters, names_same_field};

/// How Amazon Personalize opens the sentence it refuses a record that does not fit its
/// dataset's schema with. The whole class reads
/// `Schema validation failed with <column>: <what is wrong with it>`, where `<column>` is
/// the field's name in the one normal form both of its spellings fold to
/// ([`column_in_message`]) — so the sentence states the column and never a value from the
/// record (every `properties` member is `@sensitive`).
pub const SCHEMA_VALIDATION_PREFIX: &str = "Schema validation failed with ";

/// What a record missing a value for a column its schema requires is refused with.
pub fn missing_required_attribute_message(column: &str) -> String {
    format!(
        "{SCHEMA_VALIDATION_PREFIX}{}: missing required attribute",
        column_in_message(column)
    )
}

/// What a value whose JSON type the column's declared type does not hold is refused with.
pub fn property_type_mismatch_message(column: &str) -> String {
    format!(
        "{SCHEMA_VALIDATION_PREFIX}{}: type mismatch",
        column_in_message(column)
    )
}

/// A column's name as a refusal states it: the one normal form the schema's spelling
/// (`MEMBER_SINCE`) and the properties key's (`memberSince`) both fold to
/// ([`field_characters`]), lower-cased and without the word separators. The two spellings
/// are two renderings of one name, so the refusal states that name once instead of
/// echoing whichever rendering the request happened to use.
pub fn column_in_message(column: &str) -> String {
    field_characters(column).collect()
}

/// One type a schema field declares: the Avro type name, when the document states it in a
/// form this module can read one off, and [`DeclaredType::Unreadable`] for a `type` member
/// — or one branch of a union — it cannot.
///
/// The unreadable case is kept rather than dropped because dropping it would turn "this
/// module cannot say" into "nothing fits": a column left with no declared type at all
/// would admit neither an absent value nor a present one, and so refuse every record of
/// the dataset for a rule the document never stated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclaredType {
    /// An Avro type the document names, whether or not [`type_admits`] matches on it.
    Named(String),
    /// A `type` member this module could not read a name off: absent, a number, a boolean,
    /// a null, an empty union, or a nested type object carrying no `type` of its own.
    Unreadable,
}

impl DeclaredType {
    /// Whether this declared type admits no value: the Avro `null` does, and a type this
    /// module could not read is left unjudged rather than made to require one.
    fn admits_null(&self) -> bool {
        match self {
            DeclaredType::Named(name) => name == "null",
            DeclaredType::Unreadable => true,
        }
    }

    /// Whether this declared type holds `value`'s JSON type ([`type_admits`]); a type this
    /// module could not read is left unjudged rather than made to refuse every value.
    fn admits(&self, value: &Value) -> bool {
        match self {
            DeclaredType::Named(name) => type_admits(name, value),
            DeclaredType::Unreadable => true,
        }
    }
}

/// One column of a dataset schema: the field's name as the document declares it, and the
/// Avro types it admits (a union is flattened, so `["null","string"]` is two).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaColumn {
    pub name: String,
    pub types: Vec<DeclaredType>,
}

impl SchemaColumn {
    /// Whether the column admits no value — an Avro union that includes `"null"`, which is
    /// how a Personalize schema declares a column a record need not carry, or a declared
    /// type this module cannot read, which states no requirement at all.
    pub fn admits_null(&self) -> bool {
        self.types.iter().any(DeclaredType::admits_null)
    }

    /// Whether `value`'s JSON type is one this column's declared type(s) hold.
    pub fn admits(&self, value: &Value) -> bool {
        self.types.iter().any(|declared| declared.admits(value))
    }
}

/// Whether the Avro type `declared` holds `value`'s JSON type.
///
/// The Avro primitive names a Personalize schema declares its fields with, each matched to
/// the JSON type the record writes a value of it as: a whole number for the two integer
/// types (`int` additionally within its 32-bit range), any number for the two
/// floating-point ones, a JSON string for `string` and a JSON boolean for `boolean`.
///
/// Any other declared type — a nested record, an Avro type this emulator cannot judge — is
/// left unchecked rather than refused, so no record is rejected for a rule the document
/// does not state.
fn type_admits(declared: &str, value: &Value) -> bool {
    match declared {
        "null" => value.is_null(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "int" => value
            .as_i64()
            .is_some_and(|number| i32::try_from(number).is_ok()),
        "long" => value.is_i64() || value.is_u64(),
        "float" | "double" => value.is_number(),
        _ => true,
    }
}

/// The columns `schema_document` declares, in the order it declares them.
///
/// The document is the Avro record a dataset's schema is written as, parsed with
/// `serde_json` rather than by hand: its `fields` are the dataset's columns, and a field's
/// `type` is either one type name, a union of them, or a nested object naming one. A
/// document that is not such a record declares no columns, so it constrains nothing.
pub fn schema_columns(schema_document: &str) -> Vec<SchemaColumn> {
    let Ok(parsed) = serde_json::from_str::<Value>(schema_document) else {
        return Vec::new();
    };
    let Some(fields) = parsed.get("fields").and_then(Value::as_array) else {
        return Vec::new();
    };
    fields
        .iter()
        .filter_map(|field| {
            let name = field.get("name").and_then(Value::as_str)?;
            Some(SchemaColumn {
                name: name.to_string(),
                types: declared_types(field.get("type")),
            })
        })
        .collect()
}

/// The types a field's `type` member declares, flattened: one name, the types of a union,
/// or the type a nested type object carries.
///
/// Never empty: a member this module cannot read a name off declares
/// [`DeclaredType::Unreadable`], so the column carries "this module cannot say" instead of
/// carrying nothing — which is what keeps it unjudged rather than unsatisfiable.
fn declared_types(declared: Option<&Value>) -> Vec<DeclaredType> {
    let declared = match declared {
        Some(Value::String(name)) => vec![DeclaredType::Named(name.clone())],
        Some(Value::Array(members)) => members
            .iter()
            .flat_map(|member| declared_types(Some(member)))
            .collect(),
        Some(Value::Object(object)) => declared_types(object.get("type")),
        _ => vec![DeclaredType::Unreadable],
    };
    if declared.is_empty() {
        // An empty union names no type, so it states no rule either.
        vec![DeclaredType::Unreadable]
    } else {
        declared
    }
}

/// Validate one record's `properties` against `columns`, the columns of the dataset it is
/// being put into ([`schema_columns`]). `Ok(())` when the record fits; otherwise the
/// sentence the caller's `InvalidInputException` carries.
///
/// `properties` is the parsed object the record submitted, or `None` for a record that
/// sent none at all — which is a record carrying no column, not a record exempt from the
/// schema. An empty column list constrains nothing, and neither does a column whose
/// declared type this module cannot read ([`DeclaredType::Unreadable`]): both of its rules
/// are read off the declared type, so a column that declares none states neither.
///
/// `record_id_member` is the ONE member the record being put carries its identifier in
/// ([`super::MetadataKind::record_id_member`]): the column that member names is the only
/// one the required-value rule does not ask of the properties map, because the service
/// fills it from the member instead. Every other column — a column named after another
/// kind's identifier included, since this record carries no such member — is asked for,
/// and even that one column is type-checked against a value the record does write for it.
///
/// The columns are walked in the order the document declared them, so a record breaking
/// two rules is always reported for the same one: the first column of the dataset it does
/// not fit.
///
/// EVERY value the record carries for a column is judged, not one of them. A key and the
/// field it names are two spellings of ONE name ([`names_same_field`]), while a
/// `properties` map is free-form JSON, so a record may write one column's name more than
/// once (`MEMBER_SINCE` beside `memberSince`): each of those keys names that one column,
/// so each of their values is a value OF it and each has to fit it. Judging one of them
/// would leave the others stored — and readable, since a reader matches a stored key to a
/// column by the same correspondence — without ever being checked against the column they
/// name, and which one got judged would be decided by the order the map holds its keys in.
pub fn validate_properties(
    columns: &[SchemaColumn],
    record_id_member: &str,
    properties: Option<&Value>,
) -> Result<(), String> {
    for column in columns {
        // The required-value rule, asked of this column: a column whose declared type
        // admits no null needs a value, unless it is the one column the record states
        // outside its properties.
        let requires_a_value = !column.admits_null()
            && !filled_from_the_records_own_member(record_id_member, &column.name);
        let values = property_values(properties, &column.name);
        if values.is_empty() {
            // The record carries no key naming the column: having no value at all is a
            // value the column has to admit.
            if requires_a_value {
                return Err(missing_required_attribute_message(&column.name));
            }
            continue;
        }
        for value in values {
            match value {
                // The explicit JSON `null` says the same as an absent key.
                Value::Null => {
                    if requires_a_value {
                        return Err(missing_required_attribute_message(&column.name));
                    }
                }
                value => {
                    if !column.admits(value) {
                        return Err(property_type_mismatch_message(&column.name));
                    }
                }
            }
        }
    }
    Ok(())
}

/// EVERY value `properties` carries for the schema column `column`: one per key naming
/// that column, in whichever of the column's spellings the key is written
/// ([`names_same_field`]), in the order the map holds them.
///
/// Empty when the record sent no `properties` at all, when what it sent is not an object,
/// and when no key of it names the column.
fn property_values<'a>(properties: Option<&'a Value>, column: &str) -> Vec<&'a Value> {
    properties
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .filter(|(key, _)| names_same_field(key, column))
                .map(|(_, value)| value)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the column `name` is the one Amazon Personalize fills from the record's OWN
/// member rather than from its `properties`: the column named by `record_id_member`, the
/// sole member the record being put carries beside its properties.
///
/// That column alone is never required OF a properties map, because the record states it
/// elsewhere. A column named anything else — the identifier member of ANOTHER kind of
/// record included, which this record does not carry — has no member to be filled from, so
/// it is judged against the properties map however the dataset happens to name it.
fn filled_from_the_records_own_member(record_id_member: &str, name: &str) -> bool {
    names_same_field(record_id_member, name)
}
