// SPDX-License-Identifier: CC0-1.0

//! The metadata ATTRIBUTES one document is ingested with, as the knowledge base
//! records them with that document's chunk.
//!
//! A knowledge base takes a document's own attributes in beside its bytes, and
//! those attributes are what a retrieval both REPORTS with a result
//! (`RetrievalResultMetadata`) and FILTERS on (`RetrievalFilter`, whose `equals`
//! is documented "data sources are returned if they contain a metadata attribute
//! whose name matches the `key` and whose value matches the `value`"). So the
//! attributes have to be recorded with the chunk's vector at ingestion time:
//! nothing later can derive them, since a document's attributes are not a
//! function of its text.
//!
//! The attributes reach an ingestion by two routes, and this module is the ONE
//! place each is read, so a document carries the same attributes however it was
//! taken in:
//!
//! * beside a source document of an object store, in the sibling metadata file
//!   `<source file name>.metadata.json` ([`crate::state::METADATA_FILE_SUFFIX`]),
//!   whose JSON object holds them under `metadataAttributes`
//!   ([`METADATA_ATTRIBUTES_MEMBER`]);
//! * in an `IngestKnowledgeBaseDocuments` request, as `DocumentMetadata`:
//!   `IN_LINE_ATTRIBUTE` carries them in the request itself
//!   (`inlineAttributes`), and `S3_LOCATION` names a metadata file to read them
//!   from — the same file form as the sidecar above.
//!
//! ## What is recorded, and what bounds it
//!
//! An attribute's VALUE is one of the kinds the API models a document attribute
//! as (`smithy_query(query="shape",shape="MetadataAttributeValue")` ->
//! `BOOLEAN`, `NUMBER`, `STRING`, `STRING_LIST`), so a metadata file's value is
//! recorded when it is one of those and dropped when it is not: an object or a
//! nested array is no attribute value this API can carry, and a retrieval filter
//! compares none.
//!
//! Every bound below is a MODEL constant rather than anything a request carries,
//! which is what keeps what one document retains bounded: at most
//! [`MAX_DOCUMENT_ATTRIBUTES`] attributes (the `@length` maximum of
//! `DocumentMetadata$inlineAttributes`), a string of at most
//! [`MAX_STRING_VALUE`] characters (`StringValue`'s `@length` maximum) and a
//! string list of at most [`MAX_STRING_LIST_VALUE`] of them
//! (`StringListValue`'s).

use std::collections::BTreeMap;

use ::aws_smithy_types::{Document, Number};

use crate::ops::types::{MetadataAttribute, MetadataAttributeValue};

/// The member a metadata file holds a document's attributes under: AWS documents
/// a metadata file as the JSON object `{"metadataAttributes": {...}}`.
pub const METADATA_ATTRIBUTES_MEMBER: &str = "metadataAttributes";

/// How many attributes one document's chunk records at most: the `@length`
/// maximum the API puts on the attributes one ingestion request defines inline
/// (`smithy_query(query="shape",shape="DocumentMetadata")` -> `inlineAttributes`
/// `@length 1..50`), applied to both routes so a document read from a metadata
/// file carries no more than one pushed in with its attributes in the request.
pub const MAX_DOCUMENT_ATTRIBUTES: usize = 50;

/// The longest string one attribute value carries: the `@length` maximum of
/// `MetadataAttributeValue$stringValue`
/// (`smithy_query(query="shape",shape="MetadataAttributeValue")`).
pub const MAX_STRING_VALUE: usize = 2048;

/// The most strings one `STRING_LIST` attribute value carries: the `@length`
/// maximum of `MetadataAttributeValue$stringListValue`.
pub const MAX_STRING_LIST_VALUE: usize = 10;

/// The `MetadataValueType` values, which say which member of an attribute value
/// carries it (`smithy_query(query="shape",shape="MetadataValueType")` ->
/// BOOLEAN, NUMBER, STRING, STRING_LIST).
const VALUE_TYPE_BOOLEAN: &str = "BOOLEAN";
/// See [`VALUE_TYPE_BOOLEAN`].
const VALUE_TYPE_NUMBER: &str = "NUMBER";
/// See [`VALUE_TYPE_BOOLEAN`].
const VALUE_TYPE_STRING: &str = "STRING";
/// See [`VALUE_TYPE_BOOLEAN`].
const VALUE_TYPE_STRING_LIST: &str = "STRING_LIST";

/// The attributes the metadata file `body` declares, and nothing else: the
/// members of its `metadataAttributes` object whose value is one of the kinds a
/// document attribute carries.
///
/// A body that is not the JSON object a metadata file has to be declares no
/// attribute at all, which is the same thing it declares when it holds no
/// `metadataAttributes` member: the file is read here only for the attributes,
/// and whether it PARSES is decided where a document is taken in
/// (`crate::state::ingestion`).
pub fn metadata_file_attributes(body: &[u8]) -> BTreeMap<String, Document> {
    let Ok(::serde_json::Value::Object(parsed)) =
        ::serde_json::from_slice::<::serde_json::Value>(body)
    else {
        return BTreeMap::new();
    };
    let Some(::serde_json::Value::Object(declared)) = parsed.get(METADATA_ATTRIBUTES_MEMBER) else {
        return BTreeMap::new();
    };
    let mut attributes = BTreeMap::new();
    for (key, value) in declared {
        if attributes.len() >= MAX_DOCUMENT_ATTRIBUTES {
            break;
        }
        if let Some(value) = attribute_value(value) {
            attributes.insert(key.clone(), value);
        }
    }
    attributes
}

/// The attributes an ingestion request defines INLINE, read off the member the
/// kind each value declares carries it in.
pub fn inline_attributes(attributes: &[MetadataAttribute]) -> BTreeMap<String, Document> {
    let mut recorded = BTreeMap::new();
    for attribute in attributes.iter().take(MAX_DOCUMENT_ATTRIBUTES) {
        if let Some(value) = declared_attribute_value(&attribute.value) {
            recorded.insert(attribute.key.clone(), value);
        }
    }
    recorded
}

/// One attribute value as the modelled kind it declares carries it: the member
/// `type` names, which is how `MetadataAttributeValue` is discriminated ("choose
/// a `type` and include the field that corresponds to it"), so a value naming one
/// kind and carrying another's member declares none.
fn declared_attribute_value(value: &MetadataAttributeValue) -> Option<Document> {
    match value.r#type.as_str() {
        VALUE_TYPE_STRING => value
            .string_value
            .as_deref()
            .filter(|text| text.chars().count() <= MAX_STRING_VALUE)
            .map(|text| Document::String(text.to_string())),
        VALUE_TYPE_NUMBER => value
            .number_value
            .filter(|number| number.is_finite())
            .map(|number| Document::Number(Number::Float(number))),
        VALUE_TYPE_BOOLEAN => value.boolean_value.map(Document::Bool),
        VALUE_TYPE_STRING_LIST => value.string_list_value.as_ref().map(|items| {
            Document::Array(
                items
                    .iter()
                    .take(MAX_STRING_LIST_VALUE)
                    .filter(|text| text.chars().count() <= MAX_STRING_VALUE)
                    .map(|text| Document::String(text.clone()))
                    .collect(),
            )
        }),
        _ => None,
    }
}

/// One value of a metadata FILE as the attribute it declares, or `None` for a
/// value that is no attribute value this API carries.
fn attribute_value(value: &::serde_json::Value) -> Option<Document> {
    match value {
        ::serde_json::Value::String(text) => (text.chars().count() <= MAX_STRING_VALUE)
            .then(|| Document::String(text.clone())),
        ::serde_json::Value::Bool(flag) => Some(Document::Bool(*flag)),
        ::serde_json::Value::Number(number) => number_value(number),
        // A STRING_LIST is the one collection an attribute carries, so a list of
        // anything else is no attribute value.
        ::serde_json::Value::Array(items) => {
            let strings: Option<Vec<Document>> = items
                .iter()
                .take(MAX_STRING_LIST_VALUE)
                .map(|item| match item {
                    ::serde_json::Value::String(text) => (text.chars().count()
                        <= MAX_STRING_VALUE)
                        .then(|| Document::String(text.clone())),
                    _ => None,
                })
                .collect();
            strings.map(Document::Array)
        }
        _ => None,
    }
}

/// One JSON number as the attribute value it declares, keeping the integer form a
/// literal was written in: a filter compares a held value against the one a
/// request carries, and both are read as numbers whichever of the three forms
/// they travelled in (`crate::state::retrieval_filter` of the runtime plane).
fn number_value(number: &::serde_json::Number) -> Option<Document> {
    if let Some(unsigned) = number.as_u64() {
        return Some(Document::Number(Number::PosInt(unsigned)));
    }
    if let Some(signed) = number.as_i64() {
        return Some(Document::Number(Number::NegInt(signed)));
    }
    number
        .as_f64()
        .filter(|float| float.is_finite())
        .map(|float| Document::Number(Number::Float(float)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The attribute `name` of the metadata file `body` declares, as [`metadata_file_attributes`]
    /// reads it.
    fn attribute(body: &str, name: &str) -> Option<Document> {
        metadata_file_attributes(body.as_bytes()).get(name).cloned()
    }

    /// Every kind of value a document attribute carries is read out of a metadata file as that
    /// kind, and a value of no such kind is no attribute at all.
    #[test]
    fn a_metadata_file_declares_one_attribute_per_kind_the_api_models() {
        // One row per `MetadataValueType` the API declares
        // (`smithy_query(query="shape",shape="MetadataValueType")` -> BOOLEAN, NUMBER, STRING,
        // STRING_LIST), plus the values that are no attribute value at all. The rows name
        // kinds, not one recorded attribute.
        let rows: Vec<(&str, &str, Option<Document>)> = vec![
            (
                "a STRING",
                r#"{"metadataAttributes": {"a": "red"}}"#,
                Some(Document::String("red".to_string())),
            ),
            (
                "a BOOLEAN",
                r#"{"metadataAttributes": {"a": true}}"#,
                Some(Document::Bool(true)),
            ),
            (
                "a NUMBER written as a whole number",
                r#"{"metadataAttributes": {"a": 30}}"#,
                Some(Document::Number(Number::PosInt(30))),
            ),
            (
                "a NUMBER written as a negative whole number",
                r#"{"metadataAttributes": {"a": -4}}"#,
                Some(Document::Number(Number::NegInt(-4))),
            ),
            (
                "a NUMBER written with a fraction",
                r#"{"metadataAttributes": {"a": 1.5}}"#,
                Some(Document::Number(Number::Float(1.5))),
            ),
            (
                "a STRING_LIST",
                r#"{"metadataAttributes": {"a": ["x", "y"]}}"#,
                Some(Document::Array(vec![
                    Document::String("x".to_string()),
                    Document::String("y".to_string()),
                ])),
            ),
            (
                "a list of values that are not strings, which is no attribute value",
                r#"{"metadataAttributes": {"a": [1, 2]}}"#,
                None,
            ),
            (
                "a nested object, which is no attribute value",
                r#"{"metadataAttributes": {"a": {"b": 1}}}"#,
                None,
            ),
            ("a null, which is no attribute value", r#"{"metadataAttributes": {"a": null}}"#, None),
            ("no metadataAttributes member at all", r#"{"other": {"a": 1}}"#, None),
            ("a body that is not JSON", "not json", None),
            ("a body that is a JSON array", r#"[{"metadataAttributes": {"a": 1}}]"#, None),
        ];

        for (case, body, expected) in rows {
            let read = attribute(body, "a");
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// What one document retains is bounded by the model's own maxima, not by the file.
    #[test]
    fn a_metadata_file_records_no_more_than_the_model_admits() {
        let many: String = (0..MAX_DOCUMENT_ATTRIBUTES + 10)
            .map(|index| format!("\"k{index:03}\": {index}"))
            .collect::<Vec<String>>()
            .join(",");
        let body = format!("{{\"metadataAttributes\": {{{many}}}}}");
        let read = metadata_file_attributes(body.as_bytes());
        assert_eq!(
            read.len(),
            MAX_DOCUMENT_ATTRIBUTES,
            "case \"more attributes than the model admits\": expected \
             {MAX_DOCUMENT_ATTRIBUTES}, got {}",
            read.len()
        );

        // One character past the longest string the model admits, and one at that length.
        let at_bound = "s".repeat(MAX_STRING_VALUE);
        let past_bound = "s".repeat(MAX_STRING_VALUE + 1);
        for (case, value, expected) in [
            ("a string of the longest length the model admits", &at_bound, true),
            ("a string one character longer", &past_bound, false),
        ] {
            let body = format!("{{\"metadataAttributes\": {{\"a\": \"{value}\"}}}}");
            let read = attribute(&body, "a");
            assert_eq!(
                read.is_some(),
                expected,
                "case {case:?}: expected recorded={expected}, got {read:?}"
            );
        }

        // A string list past the count the model admits keeps the leading entries.
        let items: Vec<String> = (0..MAX_STRING_LIST_VALUE + 5)
            .map(|index| format!("\"v{index}\""))
            .collect();
        let body = format!(
            "{{\"metadataAttributes\": {{\"a\": [{}]}}}}",
            items.join(",")
        );
        let Some(Document::Array(read)) = attribute(&body, "a") else {
            panic!("case \"a longer string list\": expected a list, got {body}");
        };
        assert_eq!(
            read.len(),
            MAX_STRING_LIST_VALUE,
            "case \"a longer string list\": expected {MAX_STRING_LIST_VALUE}, got {}",
            read.len()
        );
    }

    /// An ingestion request's INLINE attributes are read off the member the kind each value
    /// declares carries it in, and a value naming one kind while carrying another's member
    /// declares none.
    #[test]
    fn inline_attributes_are_read_off_the_member_their_declared_kind_names() {
        /// One row: the case, the value as a request carries it, and the attribute it
        /// declares.
        struct Row {
            case: &'static str,
            value: MetadataAttributeValue,
            declares: Option<Document>,
        }

        /// A value of kind `kind` carrying nothing else; each row fills the member it means.
        fn of_kind(kind: &str) -> MetadataAttributeValue {
            MetadataAttributeValue {
                r#type: kind.to_string(),
                ..MetadataAttributeValue::default()
            }
        }

        let rows: Vec<Row> = vec![
            Row {
                case: "STRING carrying its own member",
                value: MetadataAttributeValue {
                    string_value: Some("red".to_string()),
                    ..of_kind("STRING")
                },
                declares: Some(Document::String("red".to_string())),
            },
            Row {
                case: "NUMBER carrying its own member",
                value: MetadataAttributeValue {
                    number_value: Some(2.0),
                    ..of_kind("NUMBER")
                },
                declares: Some(Document::Number(Number::Float(2.0))),
            },
            Row {
                case: "BOOLEAN carrying its own member",
                value: MetadataAttributeValue {
                    boolean_value: Some(false),
                    ..of_kind("BOOLEAN")
                },
                declares: Some(Document::Bool(false)),
            },
            Row {
                case: "STRING_LIST carrying its own member",
                value: MetadataAttributeValue {
                    string_list_value: Some(vec!["x".to_string()]),
                    ..of_kind("STRING_LIST")
                },
                declares: Some(Document::Array(vec![Document::String("x".to_string())])),
            },
            Row {
                case: "STRING carrying the NUMBER member instead",
                value: MetadataAttributeValue {
                    number_value: Some(2.0),
                    ..of_kind("STRING")
                },
                declares: None,
            },
            Row {
                case: "a kind the enumerated type does not admit",
                value: MetadataAttributeValue {
                    string_value: Some("2026-01-01".to_string()),
                    ..of_kind("DATE")
                },
                declares: None,
            },
        ];

        for row in rows {
            let case = row.case;
            let read = inline_attributes(&[MetadataAttribute {
                key: "a".to_string(),
                value: row.value,
            }])
            .get("a")
            .cloned();
            assert_eq!(
                read, row.declares,
                "case {case:?}: expected {:?}, got {read:?}",
                row.declares
            );
        }
    }
}
