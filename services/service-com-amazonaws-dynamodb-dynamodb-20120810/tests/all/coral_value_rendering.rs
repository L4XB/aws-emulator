// SPDX-License-Identifier: CC0-1.0

//! The OBJECT rendering a DynamoDB constraint clause quotes a refused structure value in,
//! written here from the REQUEST the suites send — so a suite asserts the whole message AWS
//! states rather than a transcribed one.
//!
//! A clause of AWS's request validator quotes the value that broke the constraint, and for the
//! one member carrying request OBJECTS whose clause states them — a batched write's request
//! map — that value is the service's own rendering of those objects: every attribute value
//! written over the whole frame of the service's attribute value object, and every map's
//! entries in name order. A suite builds the rendering of what it SENT and compares the
//! refusal with it, so no row carries a value transcribed from one recorded run.
//!
//! A clause about a capped LIST member states no value at all (the member path and the bound
//! alone), so nothing here renders one.

use serde_json::Value;

/// The fields of the service's own attribute value object, in the order it states them. Six
/// of them belong to no member this model declares, so nothing a request sends can fill one;
/// they are part of the frame all the same, because the frame is what the refusal states.
const ATTRIBUTE_VALUE_FIELDS: [&str; 16] = [
    "s", "n", "b", "iNT", "dECIMAL", "dOUBLE", "sS", "nS", "bS", "iNTSET", "dECIMALSET",
    "dOUBLESET", "m", "l", "nULL", "bOOL",
];

/// How the rendering writes a member the request left unset.
const NULL: &str = "null";

/// The field this rendering writes one wire datatype under.
fn field_of(datatype: &str) -> &'static str {
    match datatype {
        "S" => "s",
        "N" => "n",
        "B" => "b",
        "SS" => "sS",
        "NS" => "nS",
        "BS" => "bS",
        "M" => "m",
        "L" => "l",
        "NULL" => "nULL",
        "BOOL" => "bOOL",
        other => panic!("{other} is no AttributeValue datatype"),
    }
}

/// One `AttributeValue` as the rendering states it: its whole frame, with the one datatype it
/// carries filled in and every other field unset.
pub(crate) fn attribute_value(value: &Value) -> String {
    let members = value
        .as_object()
        .unwrap_or_else(|| panic!("an AttributeValue is an object, got {value}"));
    let (datatype, held) = members
        .iter()
        .next()
        .unwrap_or_else(|| panic!("an AttributeValue carries one datatype, got {value}"));
    let rendered = match datatype.as_str() {
        "S" | "N" | "B" => held.as_str().unwrap_or_default().to_string(),
        "BOOL" | "NULL" => held.to_string(),
        "SS" | "NS" | "BS" => {
            let members: Vec<String> = held
                .as_array()
                .unwrap_or_else(|| panic!("a set carries a list, got {held}"))
                .iter()
                .map(|member| member.as_str().unwrap_or_default().to_string())
                .collect();
            format!("[{}]", members.join(", "))
        }
        "L" => {
            let elements: Vec<String> = held
                .as_array()
                .unwrap_or_else(|| panic!("a list carries a list, got {held}"))
                .iter()
                .map(attribute_value)
                .collect();
            format!("[{}]", elements.join(", "))
        }
        "M" => value_map(held),
        other => panic!("{other} is no AttributeValue datatype"),
    };
    frame(field_of(datatype), &rendered)
}

/// The attribute value frame with `field` carrying `rendered`.
fn frame(field: &str, rendered: &str) -> String {
    let fields: Vec<String> = ATTRIBUTE_VALUE_FIELDS
        .iter()
        .map(|declared| {
            if *declared == field {
                format!("{declared}={rendered}")
            } else {
                format!("{declared}={NULL}")
            }
        })
        .collect();
    format!("AttributeValue({})", fields.join(", "))
}

/// A map of attribute values — an `Item`, a `Key`, an `ExpressionAttributeValues` table — as
/// the rendering states it: the entries in NAME order, because the map a request sent does not
/// keep the order it wrote them in.
pub(crate) fn value_map(map: &Value) -> String {
    let entries: Vec<String> = ordered(map)
        .into_iter()
        .map(|(name, value)| format!("{name}={}", attribute_value(value)))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// One map's entries in name order.
fn ordered(map: &Value) -> Vec<(&String, &Value)> {
    let mut entries: Vec<(&String, &Value)> = map
        .as_object()
        .unwrap_or_else(|| panic!("a map is an object, got {map}"))
        .iter()
        .collect();
    entries.sort_by(|one, two| one.0.cmp(two.0));
    entries
}
