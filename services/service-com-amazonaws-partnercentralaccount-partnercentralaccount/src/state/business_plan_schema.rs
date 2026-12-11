// SPDX-License-Identifier: CC0-1.0

//! The item schema of a business plan, and the change records its `Detail` produces.
//!
//! `GetBusinessPlanItemSchema` answers "the JSON Schema (draft-07) that the items of a
//! business plan must follow", and `CreateBusinessPlanItem`/`UpdateBusinessPlanItem`
//! refuse a `Detail` that does not follow it. The model declares the member as an
//! untyped `@document`, so the schema is this service's own: it lives here, once, and
//! the constraints the handlers check are exactly the ones it declares — there is no
//! second, hand-written notion of a valid `Detail` anywhere else.
//!
//! The same place also owns the projection of a `Detail` into the summary's
//! `DisplayName` and into the `Detail.<field>` entries a change records, so the schema
//! and the two things read out of a document that follows it cannot drift apart.

use std::collections::{BTreeSet, HashMap};
use std::time::SystemTime;

use ::aws_smithy_types::Document;

use crate::ops::types::BusinessPlanHistoryAttributeChange;

use super::{ITEM_TYPE_ACTIVITY, ITEM_TYPE_INITIATIVE};

/// The `Detail` field a goal or key performance indicator takes its display name
/// from: `BusinessPlanItemSummary$DisplayName` is "the metric name of a goal or key
/// performance indicator (KPI)".
pub const DETAIL_METRIC_NAME: &str = "MetricName";

/// The `Detail` field an initiative or activity takes its display name from: the same
/// member documents it as "the name of an initiative or activity".
pub const DETAIL_NAME: &str = "Name";

/// The `Detail` field that carries a goal's or KPI's target, so a schema that declares
/// it is the one `BusinessPlanItemSummary$Status`' `MISSED`/`COMPLETED` pair is
/// measured against ("whether the item met its target").
pub const DETAIL_TARGET: &str = "Target";

/// The prefix a change to a field inside an item's `Detail` is recorded under:
/// `BusinessPlanHistoryAttributeChange$AttributeName` documents "Fields in an item's
/// `Detail` start with `Detail.`, for example `Detail.Priority`".
pub const DETAIL_ATTRIBUTE_PREFIX: &str = "Detail.";

/// The attribute name a change to the whole `Detail` document is recorded under, used
/// when neither side of the change is an object to compare field by field.
pub const DETAIL_ATTRIBUTE: &str = "Detail";

/// The `Detail` field an item of `item_type` takes its `DisplayName` from.
///
/// An initiative and an activity are named; every other item type measures a metric,
/// so it is the metric that names it.
pub fn detail_display_name_key(item_type: &str) -> &'static str {
    match item_type {
        ITEM_TYPE_INITIATIVE | ITEM_TYPE_ACTIVITY => DETAIL_NAME,
        _ => DETAIL_METRIC_NAME,
    }
}

/// A JSON object document built from `members`, in one place so the schema below and
/// the change values beside it are spelled the same way.
fn object(members: Vec<(&str, Document)>) -> Document {
    let mut map = HashMap::with_capacity(members.len());
    for (name, value) in members {
        map.insert(name.to_string(), value);
    }
    Document::Object(map)
}

/// A JSON string document.
fn text(value: &str) -> Document {
    Document::String(value.to_string())
}

/// A JSON array of strings.
fn text_list(values: &[&str]) -> Document {
    Document::Array(values.iter().map(|value| text(value)).collect())
}

/// The JSON Schema (draft-07) every item of a business plan follows.
///
/// Two constraints, and the handlers refuse exactly these: a `Detail` is an object,
/// and it carries the string field that names the item — `MetricName` for an item that
/// measures a metric, `Name` for an initiative or an activity
/// ([`detail_display_name_key`]). Everything else a plan's author puts in a `Detail`
/// is kept as sent, which is what `additionalProperties` says here.
pub fn business_plan_item_schema() -> Document {
    object(vec![
        ("$schema", text("http://json-schema.org/draft-07/schema#")),
        ("title", text("BusinessPlanItemDetail")),
        ("type", text("object")),
        (
            "properties",
            object(vec![
                (
                    DETAIL_METRIC_NAME,
                    object(vec![
                        ("type", text("string")),
                        (
                            "description",
                            text("The metric that a goal or key performance indicator measures."),
                        ),
                        ("minLength", Document::Number(::aws_smithy_types::Number::PosInt(1))),
                    ]),
                ),
                (
                    DETAIL_NAME,
                    object(vec![
                        ("type", text("string")),
                        (
                            "description",
                            text("The name of an initiative or an activity."),
                        ),
                        ("minLength", Document::Number(::aws_smithy_types::Number::PosInt(1))),
                    ]),
                ),
                (
                    DETAIL_TARGET,
                    object(vec![
                        ("type", text("number")),
                        (
                            "description",
                            text("The target that a goal or key performance indicator is measured against."),
                        ),
                    ]),
                ),
            ]),
        ),
        (
            "anyOf",
            Document::Array(vec![
                object(vec![("required", text_list(&[DETAIL_METRIC_NAME]))]),
                object(vec![("required", text_list(&[DETAIL_NAME]))]),
            ]),
        ),
        ("additionalProperties", Document::Bool(true)),
    ])
}

/// Why `detail` does not follow the item schema, or `None` when it does.
///
/// The message names the field the schema requires and the item type that requires it,
/// so a caller can fix the document from the refusal alone.
pub fn detail_violation(item_type: &str, detail: &Document) -> Option<String> {
    let Document::Object(fields) = detail else {
        return Some(
            "Detail must be a JSON object, as the business plan item schema requires."
                .to_string(),
        );
    };
    let key = detail_display_name_key(item_type);
    match fields.get(key) {
        Some(Document::String(value)) if !value.is_empty() => None,
        _ => Some(format!(
            "Detail must contain a non-empty string {key}, as the business plan item schema \
             requires for an item of type {item_type}."
        )),
    }
}

/// The display name an item takes from its `Detail`, or `None` when the document
/// carries none.
pub fn detail_display_name(item_type: &str, detail: &Document) -> Option<String> {
    let Document::Object(fields) = detail else {
        return None;
    };
    match fields.get(detail_display_name_key(item_type)) {
        Some(Document::String(value)) if !value.is_empty() => Some(value.clone()),
        _ => None,
    }
}

/// One recorded attribute change.
pub fn attribute_change(
    name: &str,
    old_value: Option<Document>,
    new_value: Option<Document>,
) -> BusinessPlanHistoryAttributeChange {
    BusinessPlanHistoryAttributeChange {
        attribute_name: name.to_string(),
        old_value,
        new_value,
    }
}

/// A string-valued attribute change.
pub fn text_change(
    name: &str,
    old_value: Option<&str>,
    new_value: Option<&str>,
) -> BusinessPlanHistoryAttributeChange {
    attribute_change(
        name,
        old_value.map(text),
        new_value.map(text),
    )
}

/// An instant as the value a change records: the same ISO 8601 (UTC) rendering every
/// `DateTime` member of this service carries on the wire.
pub fn instant_value(at: SystemTime) -> Document {
    text(
        &::aws_smithy_types::DateTime::from(at)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default(),
    )
}

/// The changes between two `Detail` documents, one entry per field that differs.
///
/// Field names carry the [`DETAIL_ATTRIBUTE_PREFIX`] the model documents. Two
/// documents that are not both objects cannot be compared field by field, so such a
/// change is recorded against the whole document instead.
pub fn detail_changes(
    old: &Document,
    new: &Document,
) -> Vec<BusinessPlanHistoryAttributeChange> {
    let (Document::Object(old_fields), Document::Object(new_fields)) = (old, new) else {
        if old == new {
            return Vec::new();
        }
        return vec![attribute_change(
            DETAIL_ATTRIBUTE,
            Some(old.clone()),
            Some(new.clone()),
        )];
    };
    // Sorted, so the entries a change records are in one stable order rather than the
    // hash order of whichever document was walked first.
    let names: BTreeSet<&String> = old_fields.keys().chain(new_fields.keys()).collect();
    names
        .into_iter()
        .filter(|name| old_fields.get(*name) != new_fields.get(*name))
        .map(|name| {
            attribute_change(
                &format!("{DETAIL_ATTRIBUTE_PREFIX}{name}"),
                old_fields.get(name).cloned(),
                new_fields.get(name).cloned(),
            )
        })
        .collect()
}
