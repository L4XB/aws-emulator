// SPDX-License-Identifier: CC0-1.0

//! Which filter names a list operation supports, and which records its filters keep.
//!
//! Two list operations of this API take a `FilterList`, and each "documents the names
//! that it supports" (`Filter$name`): `ListAgreements` supports `agreementName` and
//! `agreementStatus`, `ListAgreementAcceptances` supports `agreementName` and
//! `acceptanceStatus`. What a filter MEANS is the same for both — a filter keeps a record
//! whose value for the named field is one of the values the filter lists, and a request
//! carrying several filters keeps the records every one of them keeps — so the rule is
//! stated once here, with the supported names and the field each one reads coming from
//! the operation.

use crate::ops::types::{Filter, ValidationException, ValidationExceptionField};

/// Refuse `filters` when it names a field the operation does not support.
///
/// The supported names are the operation's own, and a name outside them can select
/// nothing in any state: it is a bad request rather than a filter that keeps no record,
/// so it is refused before anything is read. The elements are judged in the order the
/// request gave them, so one request is always refused for the same element.
pub fn supported_filters(
    filters: &[Filter],
    supported: &[&str],
) -> Result<(), ValidationException> {
    for (index, filter) in filters.iter().enumerate() {
        if !supported.contains(&filter.name.as_str()) {
            return Err(unsupported_filter(index, &filter.name, supported));
        }
    }
    Ok(())
}

/// `ValidationException` for a filter naming a field the operation does not support.
///
/// The fixed text is this refusal's; the variable parts are the name the request gave and
/// the names the operation supports, which is what the caller needs to correct it.
/// `fieldList` names the element at fault as the JSON pointer of the nested member in the
/// request document — the 0-based element position RFC 6901 gives an array element, as
/// this service's other refusals of a list element name it
/// (`crate::state::requested_tags`).
fn unsupported_filter(index: usize, name: &str, supported: &[&str]) -> ValidationException {
    ValidationException {
        message: format!("Unsupported filter name: {name}"),
        field_list: Some(vec![ValidationExceptionField {
            path: format!("/filters/{index}/name"),
            message: format!(
                "The supported filter names are {}",
                supported.join(" and ")
            ),
        }]),
    }
}

/// Whether every filter keeps the record whose field values `value_of` reads.
///
/// A filter keeps a record when the record's value for the field it names is one of the
/// values it lists (any of them), and a record is kept when every filter keeps it — the
/// `OR` inside one filter and the `AND` across them a `Filters` member of an AWS list
/// operation carries. A record that has no value for a named field is kept by no filter
/// naming it, since no value of that field can match.
pub fn kept_by_filters<'a>(
    filters: &[Filter],
    value_of: impl Fn(&str) -> Option<&'a str>,
) -> bool {
    filters.iter().all(|filter| {
        value_of(&filter.name)
            .is_some_and(|value| filter.values.iter().any(|wanted| wanted == value))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A supported name passes the gate and an unsupported one is refused, naming the
    /// element at fault and the names the operation does support.
    #[test]
    fn only_the_names_the_operation_supports_pass_the_gate() {
        const SUPPORTED: &[&str] = &["agreementName", "agreementStatus"];
        let filter = |name: &str| Filter {
            name: name.to_string(),
            values: vec!["whatever".to_string()],
        };
        assert!(
            supported_filters(&[], SUPPORTED).is_ok(),
            "case \"no filter\": a request filtering on nothing is served"
        );
        assert!(
            supported_filters(
                &[filter("agreementStatus"), filter("agreementName")],
                SUPPORTED
            )
            .is_ok(),
            "case \"every supported name\": each of them is served, in any order"
        );
        // The rows differ along which element is at fault and how the name is wrong.
        for (case, filters, pointer) in [
            ("the only element", vec![filter("agreementUrl")], "/filters/0/name"),
            (
                "a later element",
                vec![filter("agreementName"), filter("acceptanceStatus")],
                "/filters/1/name",
            ),
            (
                "a supported name in another case",
                vec![filter("AgreementName")],
                "/filters/0/name",
            ),
        ] {
            let refused = supported_filters(&filters, SUPPORTED)
                .expect_err(&format!("case {case:?}: an unsupported name is refused"));
            let named = refused
                .field_list
                .as_ref()
                .and_then(|fields| fields.first())
                .map(|field| field.path.clone());
            assert_eq!(
                named.as_deref(),
                Some(pointer),
                "case {case:?}: expected the element at {pointer}, got {refused:?}"
            );
            assert!(
                refused
                    .message
                    .starts_with("Unsupported filter name: ")
                    && refused
                        .field_list
                        .as_ref()
                        .is_some_and(|fields| fields[0]
                            .message
                            .contains("agreementName and agreementStatus")),
                "case {case:?}: the refusal names the supported names, got {refused:?}"
            );
        }
    }

    /// One filter keeps a record matching ANY of its values; several keep only a record
    /// every one of them keeps.
    #[test]
    fn a_record_is_kept_when_every_filter_keeps_it() {
        let values = |name: &str| match name {
            "agreementName" => Some("NotifyCodeDelivery"),
            "agreementStatus" => Some("ACTIVE"),
            _ => None,
        };
        let filter = |name: &str, wanted: &[&str]| Filter {
            name: name.to_string(),
            values: wanted.iter().map(|value| (*value).to_string()).collect(),
        };
        // The rows differ along the number of filters, the number of values in one, and
        // whether the record's value is among them.
        for (case, filters, kept) in [
            ("no filter at all", vec![], true),
            (
                "one value that matches",
                vec![filter("agreementName", &["NotifyCodeDelivery"])],
                true,
            ),
            (
                "one value that does not",
                vec![filter("agreementName", &["BrandProfileRegistration"])],
                false,
            ),
            (
                "several values, one of which matches",
                vec![filter(
                    "agreementName",
                    &["BrandProfileRegistration", "NotifyCodeDelivery"],
                )],
                true,
            ),
            (
                "two filters both matching",
                vec![
                    filter("agreementName", &["NotifyCodeDelivery"]),
                    filter("agreementStatus", &["ACTIVE", "INACTIVE"]),
                ],
                true,
            ),
            (
                "two filters, one of which does not match",
                vec![
                    filter("agreementName", &["NotifyCodeDelivery"]),
                    filter("agreementStatus", &["ARCHIVED"]),
                ],
                false,
            ),
            (
                "a field the record has no value for",
                vec![filter("acceptanceStatus", &["ACCEPTED"])],
                false,
            ),
        ] {
            let actual = kept_by_filters(&filters, values);
            assert_eq!(
                actual, kept,
                "case {case:?}: expected kept={kept}, got {actual}"
            );
        }
    }
}
