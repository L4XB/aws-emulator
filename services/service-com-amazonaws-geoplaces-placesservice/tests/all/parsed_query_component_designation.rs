// SPDX-License-Identifier: CC0-1.0

//! The designation a parsed geocode span is reported under —
//! `ParsedQueryComponent$QueryComponent`, "the address component that the parsed
//! query component corresponds to" — is a value the member's modeled length can
//! carry: `SensitiveString` under `@length(min: 0, max: 11)`.
//!
//! The tables span the query FORMS a parse can come from rather than one request:
//! free-form `QueryText`, and every `GeocodeQueryComponents` member a structured
//! query can supply. A span whose source the bound can spell is designated by that
//! source's own name; a span whose source name is longer than the bound carries no
//! designation, since `QueryComponent` is optional and the span is still filed
//! under the `ParsedQuery.Address` key that names its component.

use serde_json::{json, Value};

use crate::places_catalog::{items, Emulator};

/// The inclusive maximum the model declares for
/// `ParsedQueryComponent$QueryComponent` (`@length(min: 0, max: 11)`).
///
/// SOURCE: `com.amazonaws.geoplaces#ParsedQueryComponent`
/// (`smithy_query(query="shape", shape="ParsedQueryComponent")`).
const QUERY_COMPONENT_MAX_LENGTH: usize = 11;

/// `ParsedQueryComponent$QueryComponent` for a span of a free-form query: the text
/// was recognized inside `QueryText` rather than supplied under a named member.
const QUERY_COMPONENT_FREE_TEXT: &str = "Query";

/// Every `QueryComponent` the response carries, with the path it sits at.
fn designations(value: &Value, path: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(members) => {
            for (member, value) in members {
                let child = format!("{path}.{member}");
                if member == "QueryComponent" {
                    if let Some(designation) = value.as_str() {
                        found.push((child.clone(), designation.to_string()));
                    }
                }
                designations(value, &child, found);
            }
        }
        Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                designations(value, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// Every `QueryComponent` in a response body, path and value.
fn all_designations(body: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    designations(body, "$", &mut found);
    found
}

/// The parsed spans a result item reports for one `ParsedQuery.Address` component.
fn spans(item: &Value, component: &str) -> Vec<Value> {
    item.get("ParsedQuery")
        .and_then(|parsed| parsed.get("Address"))
        .and_then(|address| address.get(component))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Assert every designation a response carries fits the modeled length.
fn assert_within_bound(case: &str, body: &Value) {
    for (path, designation) in all_designations(body) {
        let length = designation.chars().count();
        assert!(
            length <= QUERY_COMPONENT_MAX_LENGTH,
            "case {case}: {path} must fit the modeled length of \
             {QUERY_COMPONENT_MAX_LENGTH}, got {designation:?} ({length} characters)"
        );
    }
}

/// A free-form query is parsed out of `QueryText`, so every span it yields is
/// designated as coming from that one member — a designation inside the modeled
/// length whatever address component the span was recognized as.
///
/// The rows differ along WHAT the text names: a point address (which parses an
/// address number, the component whose member name is too long to spell), a bare
/// locality, and a place's own name (parsed as the title rather than an address
/// component).
#[tokio::test]
async fn a_free_form_query_designates_every_span_as_the_query_text_it_came_from() {
    let emulator = Emulator::new();
    for (case, query) in [
        ("point-address", "400 Broad St, Seattle, WA 98109"),
        ("locality", "Seattle"),
        ("place-name", "Pike Place Market"),
    ] {
        let response = emulator
            .post_ok(case, "/v2/geocode", &json!({"QueryText": query}))
            .await;
        assert!(
            !items(&response).is_empty(),
            "case {case}: the catalog holds a place this query names"
        );
        let found = all_designations(&response);
        assert!(
            !found.is_empty(),
            "case {case}: the query names something about a result, so a span is \
             parsed, got {response:?}"
        );
        for (path, designation) in &found {
            assert_eq!(
                designation, QUERY_COMPONENT_FREE_TEXT,
                "case {case}: expected {path} designated \
                 {QUERY_COMPONENT_FREE_TEXT:?}, got {designation:?}"
            );
        }
        assert_within_bound(case, &response);
    }
}

/// One row of the structured table: the components the query supplies, and what the
/// result's `ParsedQuery.Address` must report for each of them — the echoed value,
/// and the designation the modeled length admits for the member it came from.
struct StructuredRow {
    case: &'static str,
    components: Value,
    /// `(ParsedQuery.Address key, echoed value, designation)`, where a designation
    /// of `None` is a member whose name is longer than the modeled maximum.
    parsed: &'static [(&'static str, &'static str, Option<&'static str>)],
}

/// A structured query echoes each supplied component as a parsed span designated by
/// the member it was supplied under — except where that member's name is longer than
/// the modeled maximum, in which case the span carries no designation rather than a
/// value the member cannot hold.
///
/// The rows are every `GeocodeQueryComponents` member (`Country`, `Region`,
/// `SubRegion`, `Locality`, `District`, `Street`, `AddressNumber`, `PostalCode`),
/// whose names are 6 to 13 characters long — so the table spans both sides of the
/// 11-character bound.
#[tokio::test]
async fn a_structured_query_designates_each_span_by_the_member_the_bound_can_spell() {
    let emulator = Emulator::new();
    let rows = [
        StructuredRow {
            case: "country",
            components: json!({"Country": "USA"}),
            parsed: &[("Country", "USA", Some("Country"))],
        },
        StructuredRow {
            case: "region",
            components: json!({"Country": "USA", "Region": "Washington"}),
            parsed: &[
                ("Country", "USA", Some("Country")),
                ("Region", "Washington", Some("Region")),
            ],
        },
        StructuredRow {
            case: "sub-region",
            components: json!({"Country": "USA", "SubRegion": "King County"}),
            parsed: &[("SubRegion", "King County", Some("SubRegion"))],
        },
        StructuredRow {
            case: "locality",
            components: json!({"Country": "USA", "Region": "WA", "Locality": "Seattle"}),
            parsed: &[("Locality", "Seattle", Some("Locality"))],
        },
        StructuredRow {
            case: "district",
            components: json!({"Locality": "Seattle", "District": "Capitol Hill"}),
            parsed: &[("District", "Capitol Hill", Some("District"))],
        },
        StructuredRow {
            case: "street",
            components: json!({"Locality": "Seattle", "Street": "Broad St"}),
            parsed: &[("Street", "Broad St", Some("Street"))],
        },
        StructuredRow {
            // "AddressNumber" is 13 characters, past the modeled maximum of 11, so
            // the span it parses is reported with no designation at all.
            case: "address-number",
            components: json!({
                "Locality": "Seattle",
                "Street": "Broad St",
                "AddressNumber": "400",
                "PostalCode": "98109",
            }),
            parsed: &[
                ("Street", "Broad St", Some("Street")),
                ("AddressNumber", "400", None),
                ("PostalCode", "98109", Some("PostalCode")),
            ],
        },
    ];

    for row in rows {
        let StructuredRow {
            case,
            components,
            parsed,
        } = row;
        let response = emulator
            .post_ok(
                case,
                "/v2/geocode",
                &json!({"QueryComponents": components, "MaxResults": 100}),
            )
            .await;
        let returned = items(&response);
        assert!(
            !returned.is_empty(),
            "case {case}: the catalog holds a place this structured query names"
        );
        let item = returned.first().cloned().unwrap_or(Value::Null);
        for (component, value, designation) in parsed {
            let found = spans(&item, component);
            let span = found.first().cloned().unwrap_or(Value::Null);
            assert_eq!(
                span.get("Value").and_then(Value::as_str),
                Some(*value),
                "case {case}: expected {component} echoed as the supplied {value:?}, \
                 got {span:?}"
            );
            assert_eq!(
                span.get("QueryComponent").and_then(Value::as_str),
                *designation,
                "case {case}: expected {component} designated {designation:?}, got {:?}",
                span.get("QueryComponent")
            );
        }
        assert_within_bound(case, &response);
    }
}
