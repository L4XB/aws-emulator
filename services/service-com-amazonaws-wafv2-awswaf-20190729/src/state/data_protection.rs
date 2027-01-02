// SPDX-License-Identifier: CC0-1.0

//! The `DataProtectionConfig` a saved web ACL carries: which protections name a COMPONENT
//! WAF can actually protect.
//!
//! A `DataProtection` names the request component it protects with a `FieldToProtect`: its
//! `FieldType` is the component's kind, and its `FieldKeys` name the individual headers,
//! cookies or query arguments inside that component. The two members are read TOGETHER,
//! because whether a component HAS keys to name is a property of that component: "Required
//! for `SINGLE_HEADER`, `SINGLE_COOKIE`, and `SINGLE_QUERY_ARGUMENT`: provide a non-empty
//! array naming the specific headers, cookies, or query arguments to protect. There is no
//! option to protect all keys of these field types, so enumerate each key you intend to
//! protect. Must be omitted for `QUERY_STRING` and `BODY`: the entire component is
//! protected and these field types take no keys. Supplying `FieldKeys` for them is
//! rejected."
//! (`smithy_query(query="doc",shape="FieldToProtect",member="FieldKeys")`). So a protection
//! of a single-key type that names no key protects nothing at all, and one of a
//! whole-component type that names a key asks for a protection WAF has no concept of;
//! neither is stored ([`data_protection_refusal`]) — the member's `@length` floor is 0, so
//! the request boundary accepts both and this cross-member rule is what judges them.
//!
//! A protection of a key-by-key type that names no key is answered with the REQUIREMENT as
//! its message — the member the keys were owed at and the field type they were owed for
//! ([`keys_owed_message`]) — rather than with the sentence
//! `WAFInvalidParameterException` composes from its own members, which is how the recorded
//! WAF responses word that one. The structured members report the call either way.

use super::*;
use crate::ops::types::DataProtectionConfig;

/// The `FieldToProtectType` values that address ONE key of a request component, for which
/// `FieldToProtect$FieldKeys` names which key
/// (`smithy_query(query="shape",shape="FieldToProtectType")` declares the five; the other
/// two — `QUERY_STRING` and `BODY` — are the whole component and take no keys).
pub const SINGLE_KEY_FIELD_TYPES: &[&str] =
    &["SINGLE_HEADER", "SINGLE_COOKIE", "SINGLE_QUERY_ARGUMENT"];

/// The `FieldToProtectType` values that address a WHOLE request component, which take no
/// key at all: "must be omitted for `QUERY_STRING` and `BODY`: the entire component is
/// protected and these field types take no keys. Supplying `FieldKeys` for them is
/// rejected" (`FieldToProtect$FieldKeys`).
///
/// The two lists together are every value the enum declares, so a type is in exactly one of
/// them.
pub const WHOLE_COMPONENT_FIELD_TYPES: &[&str] = &["QUERY_STRING", "BODY"];

/// The `Parameter` WAF quotes a refused `FieldToProtect` as: the structure rendered with
/// its own member names and the values the request carried, `FieldToProtect(fieldType=…,
/// fieldKeys=[…])`, with the keys comma-joined inside the brackets — the empty list
/// rendering as `[]`.
fn rendered_field_to_protect(field_type: &str, field_keys: &[String]) -> String {
    format!(
        "FieldToProtect(fieldType={field_type}, fieldKeys=[{}])",
        field_keys.join(", ")
    )
}

/// What is wrong with the pair a protection wrote, for the refusal each of the two earns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnsuitableKeys {
    /// A field type protected key by key that names no key at all.
    NamesNoKey,
    /// A field type protecting a whole component that names a key.
    NamesAKey,
}

/// Which requirement the keys `field_keys` break for a field of `field_type`, and `None`
/// when they are the keys that type takes.
///
/// One reading of the pair for every value of the type: a type addressing one entry of a
/// component is protected key by key, so it has to name at least one
/// ([`SINGLE_KEY_FIELD_TYPES`]), and a type addressing a whole component protects all of
/// it, so it names none ([`WHOLE_COMPONENT_FIELD_TYPES`]). The member carries no
/// `@length(min 1)`, so a list that is present and EMPTY names no key, which is the same
/// thing as its absence for both readings. A value the enum does not declare at all is
/// refused at the request boundary, so nothing is said about its keys here.
fn unsuitable_keys(field_type: &str, field_keys: &[String]) -> Option<UnsuitableKeys> {
    if SINGLE_KEY_FIELD_TYPES.contains(&field_type) {
        return field_keys.is_empty().then_some(UnsuitableKeys::NamesNoKey);
    }
    if WHOLE_COMPONENT_FIELD_TYPES.contains(&field_type) {
        return (!field_keys.is_empty()).then_some(UnsuitableKeys::NamesAKey);
    }
    None
}

/// The sentence WAF answers a protection of a key-by-key field type that names no key
/// with: the requirement itself, naming the MEMBER the keys were owed at and the field
/// type they were owed for.
///
/// A `WAFInvalidParameterException` usually carries the sentence WAF composes from the
/// response's own `Field`, `Parameter` and `Reason`
/// ([`invalid_parameter_exception_without_field`]); this one requirement is stated in its
/// own words instead, as the recorded WAF responses show it, while those three members
/// still report the call. `field_type` is the type the request wrote, so the sentence names
/// whichever of the key-by-key types ([`SINGLE_KEY_FIELD_TYPES`]) named no key.
fn keys_owed_message(field_type: &str) -> String {
    format!("FieldKeys cannot be null or empty for {field_type} type")
}

/// The refusal the data protections of a save earn, or `None` when every one of them names
/// a component WAF can protect.
///
/// One judgement for every operation that SAVES a `DataProtectionConfig` — the create and
/// the update of a web ACL — made before anything is written, so a refused save stores
/// nothing and rotates no lock token: a protection whose keys are not the ones its own
/// `FieldType` takes ([`unsuitable_keys`]) is the bad parameter
/// `WAFInvalidParameterException` reports, with the whole `FieldToProtect` as the
/// `Parameter` and no `Field` — `ParameterExceptionField` declares no value naming a field
/// to protect (`smithy_query(query="shape",shape="ParameterExceptionField")`), so the
/// member is left out and the message renders it as `field: null`
/// ([`invalid_parameter_exception_without_field`]).
///
/// The one requirement WAF states in its OWN words rather than through that composed
/// sentence is the key-by-key type that names no key ([`keys_owed_message`]): the message
/// then states the requirement, while `Field`, `Parameter` and `Reason` still report the
/// call exactly as they do for every other protection refusal.
///
/// The first offending protection in the order the request wrote them, so the refusal names
/// the entry a caller corrects first. The echo is quoted under the one ceiling this service
/// quotes a caller-supplied value under, so no message is sized by the request.
pub fn data_protection_refusal(
    config: Option<&DataProtectionConfig>,
) -> Option<WAFInvalidParameterException> {
    let protections = config.map(|config| config.data_protections.as_slice())?;
    protections.iter().find_map(|protection| {
        let field_type = protection.field.field_type.as_str();
        let field_keys = protection.field.field_keys.clone().unwrap_or_default();
        let unsuitable = unsuitable_keys(field_type, &field_keys)?;
        let echoed = ::service_common::validation::quoted_echo(&rendered_field_to_protect(
            field_type,
            &field_keys,
        ))
        .into_owned();
        let reported = invalid_parameter_exception_without_field(&echoed, PARAMETER_NOT_VALID_REASON);
        Some(match unsuitable {
            UnsuitableKeys::NamesNoKey => WAFInvalidParameterException {
                message: Some(keys_owed_message(field_type)),
                ..reported
            },
            UnsuitableKeys::NamesAKey => reported,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{DataProtection, FieldToProtect};

    /// One `DataProtectionConfig` holding one protection over `field_type` and `field_keys`.
    fn config(field_type: &str, field_keys: Option<Vec<String>>) -> DataProtectionConfig {
        DataProtectionConfig {
            data_protections: vec![DataProtection {
                field: FieldToProtect {
                    field_type: field_type.to_string(),
                    field_keys,
                },
                action: "SUBSTITUTION".to_string(),
                exclude_rule_match_details: false,
                exclude_rate_based_details: false,
            }],
        }
    }

    /// One row of the table below: a field type, the keys as the request carried them, the
    /// `Parameter` a refused row must quote and the MESSAGE it must carry.
    struct Row {
        case: &'static str,
        field_type: &'static str,
        field_keys: Option<Vec<String>>,
        refused_as: Option<&'static str>,
        /// The message of a refused row: the requirement itself where the type is protected
        /// key by key and no key was named, and the sentence WAF composes from the
        /// response's own members for the whole-component type that named one.
        refused_with: Option<&'static str>,
    }

    /// RULE: a protection of a field type that addresses one key is refused when it names
    /// no key, and accepted when it names any; a field type that protects the whole
    /// component is refused when it names a key, and accepted when it names none. The
    /// key-by-key refusal states the requirement as its message, naming the member and the
    /// field type.
    ///
    /// The rows differ along what the rule generalises over: which of the three single-key
    /// field types is named, which of the two whole-component ones, whether the keys are
    /// absent, empty or present, and how many keys are named.
    #[test]
    fn the_keys_a_protection_names_are_the_ones_its_field_type_takes() {
        let rows: Vec<Row> = vec![
            Row {
                case: "a header protection naming no keys at all",
                field_type: "SINGLE_HEADER",
                field_keys: None,
                refused_as: Some("FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])"),
                refused_with: Some("FieldKeys cannot be null or empty for SINGLE_HEADER type"),
            },
            Row {
                case: "a header protection with an empty key list",
                field_type: "SINGLE_HEADER",
                field_keys: Some(vec![]),
                refused_as: Some("FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])"),
                refused_with: Some("FieldKeys cannot be null or empty for SINGLE_HEADER type"),
            },
            Row {
                case: "a cookie protection with an empty key list",
                field_type: "SINGLE_COOKIE",
                field_keys: Some(vec![]),
                refused_as: Some("FieldToProtect(fieldType=SINGLE_COOKIE, fieldKeys=[])"),
                refused_with: Some("FieldKeys cannot be null or empty for SINGLE_COOKIE type"),
            },
            Row {
                case: "a query-argument protection with an empty key list",
                field_type: "SINGLE_QUERY_ARGUMENT",
                field_keys: Some(vec![]),
                refused_as: Some(
                    "FieldToProtect(fieldType=SINGLE_QUERY_ARGUMENT, fieldKeys=[])",
                ),
                refused_with: Some(
                    "FieldKeys cannot be null or empty for SINGLE_QUERY_ARGUMENT type",
                ),
            },
            Row {
                case: "a header protection naming one key",
                field_type: "SINGLE_HEADER",
                field_keys: Some(vec!["authorization".to_string()]),
                refused_as: None,
                refused_with: None,
            },
            Row {
                case: "a cookie protection naming two keys",
                field_type: "SINGLE_COOKIE",
                field_keys: Some(vec!["session".to_string(), "tracker".to_string()]),
                refused_as: None,
                refused_with: None,
            },
            Row {
                case: "the whole query string",
                field_type: "QUERY_STRING",
                field_keys: None,
                refused_as: None,
                refused_with: None,
            },
            Row {
                case: "the whole body",
                field_type: "BODY",
                field_keys: Some(vec![]),
                refused_as: None,
                refused_with: None,
            },
            Row {
                case: "the whole body, with a key",
                field_type: "BODY",
                field_keys: Some(vec!["password".to_string()]),
                refused_as: Some("FieldToProtect(fieldType=BODY, fieldKeys=[password])"),
                refused_with: Some(
                    "Error reason: Your request in not valid., field: null, parameter: \
                     FieldToProtect(fieldType=BODY, fieldKeys=[password])",
                ),
            },
            Row {
                case: "the whole query string, with two keys",
                field_type: "QUERY_STRING",
                field_keys: Some(vec!["token".to_string(), "session".to_string()]),
                refused_as: Some(
                    "FieldToProtect(fieldType=QUERY_STRING, fieldKeys=[token, session])",
                ),
                refused_with: Some(
                    "Error reason: Your request in not valid., field: null, parameter: \
                     FieldToProtect(fieldType=QUERY_STRING, fieldKeys=[token, session])",
                ),
            },
        ];

        for row in rows {
            let case = row.case;
            let refusal = data_protection_refusal(Some(&config(row.field_type, row.field_keys)));
            match row.refused_as {
                None => assert!(
                    refusal.is_none(),
                    "case {case:?}: expected the save to be accepted, got {refusal:?}"
                ),
                Some(parameter) => {
                    let refusal = refusal
                        .unwrap_or_else(|| panic!("case {case:?}: expected a refusal"));
                    assert_eq!(
                        (
                            refusal.parameter.as_deref(),
                            refusal.field.as_deref(),
                            refusal.reason.as_deref()
                        ),
                        (Some(parameter), None, Some(PARAMETER_NOT_VALID_REASON)),
                        "case {case:?}: expected the whole FieldToProtect as the parameter \
                         and no field, got {refusal:?}"
                    );
                    assert_eq!(
                        refusal.message.as_deref(),
                        row.refused_with,
                        "case {case:?}: expected WAF's own sentence, got {refusal:?}"
                    );
                }
            }
        }
        assert!(
            data_protection_refusal(None).is_none(),
            "a save carrying no data protection configuration is accepted"
        );
    }
}
