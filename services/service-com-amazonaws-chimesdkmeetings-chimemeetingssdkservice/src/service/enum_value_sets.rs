// SPDX-License-Identifier: CC0-1.0

//! The ORDER this front door lists an enumerated type's admissible values in when it refuses
//! a value outside that type.
//!
//! A boundary refusal of such a value names the values the type admits — `Member must satisfy
//! enum value set: [ … ]` — and the order they are listed in is NOT the order the model
//! declares them in: the set is listed in LEXICOGRAPHIC order of the values' own text
//! ([`::service_common::validation_message::in_sorted_enum_order`], this tree's one home for
//! that order). The two-value type a media placement's network family is named by is declared
//! `Ipv4Only`, `DualStack` and listed the other way round, which is what a client matching the
//! refusal sentence for that member reads.
//!
//! The order is computed from the declared values themselves, a total order on strings, so it
//! belongs to the enumerated TYPE and not to a member, an operation, a binding or a depth:
//! every member of every operation targeting one type is listed alike, a type nested inside a
//! structure or a list element is listed alike, and a type this model gains is listed by the
//! same derivation without a row anywhere. Nothing is added to or dropped from the set — only
//! its order moves, so a set the model already declares sorted is listed exactly as declared.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the member
//! path, the echoed value and the requirement each constraint class states stay with the
//! shared home for boundary-refusal wording ([`::service_common::validation_message`]) and
//! with the framework behind it, so this service cannot word a constraint differently from the
//! services that state the same sentence.

use ::service_common::validation_message::in_sorted_enum_order;
use ::smithy_server_runtime::Violation;

/// One violation as this front door states it: an enumerated type's admissible values listed
/// in lexicographic order, and every other violation handed back unchanged.
pub(super) fn as_stated(violation: &Violation) -> Violation {
    in_sorted_enum_order(violation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// The violation the framework's walk hands over for a value outside the enumerated type
    /// whose admissible values are `declared`, in the order the model declares them.
    fn enum_violation(declared: &[&str]) -> Violation {
        Violation {
            path: "mediaPlacementNetworkType".to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some("NotAModelledValue".to_string()),
            sensitive: false,
        }
    }

    /// The values a clause lists, read back off the restated violation.
    fn listed(violation: &Violation) -> Vec<String> {
        match &violation.kind {
            ViolationKind::EnumValue(values) => values.clone(),
            other => panic!("expected an enum value set, got {other:?}"),
        }
    }

    /// Every enumerated type this model declares that a row drives, each as the MODEL declares
    /// it. Source: `smithy_query(query="shape",shape="MediaPlacementNetworkType,
    /// MeetingFeatureStatus,TranscribePartialResultsStability,TranscribeVocabularyFilterMethod,
    /// TranscribeMedicalType,TranscribeMedicalSpecialty,TranscribeRegion,
    /// TranscribeMedicalContentIdentificationType",
    /// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/\
    /// smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`. The
    /// generated `crate::ops::types::*_VALUES` constants hold the same sets already sorted, so
    /// the declaration order is written out here rather than read off them.
    const DECLARED: &[(&str, &[&str])] = &[
        ("MediaPlacementNetworkType", &["Ipv4Only", "DualStack"]),
        ("MeetingFeatureStatus", &["AVAILABLE", "UNAVAILABLE"]),
        (
            "TranscribePartialResultsStability",
            &["low", "medium", "high"],
        ),
        (
            "TranscribeVocabularyFilterMethod",
            &["remove", "mask", "tag"],
        ),
        ("TranscribeMedicalType", &["CONVERSATION", "DICTATION"]),
        (
            "TranscribeMedicalSpecialty",
            &[
                "PRIMARYCARE",
                "CARDIOLOGY",
                "NEUROLOGY",
                "ONCOLOGY",
                "RADIOLOGY",
                "UROLOGY",
            ],
        ),
        (
            "TranscribeRegion",
            &[
                "us-east-2",
                "us-east-1",
                "us-west-2",
                "ap-northeast-2",
                "ap-southeast-2",
                "ap-northeast-1",
                "ca-central-1",
                "eu-central-1",
                "eu-west-1",
                "eu-west-2",
                "sa-east-1",
                "auto",
                "us-gov-west-1",
            ],
        ),
        ("TranscribeMedicalContentIdentificationType", &["PHI"]),
    ];

    /// RULE: a set is RE-ORDERED, never changed — every value the model declares for the type
    /// is listed exactly once, whatever the size of the set.
    ///
    /// The rows span the widths this model declares, from a one-value type through the
    /// two-value one the refusal of a network family names to a thirteen-value region set.
    #[test]
    fn every_declared_value_is_listed_exactly_once() {
        for (case, declared) in DECLARED {
            let stated = listed(&as_stated(&enum_violation(declared)));
            let mut sorted_stated = stated.clone();
            sorted_stated.sort_unstable();
            let mut sorted_declared: Vec<String> =
                declared.iter().map(|value| (*value).to_string()).collect();
            sorted_declared.sort_unstable();
            assert_eq!(
                sorted_stated, sorted_declared,
                "case {case:?}: the listed set is the declared one re-ordered, got {stated:?}"
            );
        }
    }

    /// RULE: the set is listed in lexicographic order of the values' own text, whatever order
    /// the model declares them in — so a set the model happens to declare sorted is listed
    /// exactly as declared, and one it does not is moved.
    #[test]
    fn a_set_is_listed_in_lexicographic_order() {
        for (case, declared) in DECLARED {
            let got = listed(&as_stated(&enum_violation(declared)));
            let mut expected: Vec<String> =
                declared.iter().map(|value| (*value).to_string()).collect();
            expected.sort_unstable();
            assert_eq!(
                got, expected,
                "case {case:?}: expected the set listed as {expected:?}, got {got:?}"
            );
        }
    }

    /// RULE: the listed set is what moves and nothing else — the member path, the rejected
    /// value and whether that value is withheld reach the clause exactly as the framework's
    /// walk reported them, whatever the constraint class.
    #[test]
    fn only_the_listed_set_is_restated() {
        let refused = enum_violation(DECLARED[0].1);
        // (case, the violation the walk reported)
        let rows = [
            ("a value outside an enum", refused.clone()),
            (
                "a length maximum",
                Violation {
                    kind: ViolationKind::MaxLength(64),
                    ..refused.clone()
                },
            ),
            (
                "a length minimum",
                Violation {
                    kind: ViolationKind::MinLength(2),
                    ..refused.clone()
                },
            ),
            (
                "a range maximum",
                Violation {
                    kind: ViolationKind::MaxValue("100".to_string()),
                    ..refused.clone()
                },
            ),
            (
                "a pattern",
                Violation {
                    kind: ViolationKind::Pattern("^[-_a-zA-Z0-9]*$".to_string()),
                    ..refused.clone()
                },
            ),
            (
                "a value the walk withholds",
                Violation {
                    sensitive: true,
                    ..refused.clone()
                },
            ),
            (
                "an absent required member",
                Violation {
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    ..refused.clone()
                },
            ),
        ];

        for (case, violation) in rows {
            let stated = as_stated(&violation);
            assert_eq!(
                (&stated.path, &stated.value, stated.sensitive),
                (&violation.path, &violation.value, violation.sensitive),
                "case {case:?}: expected the path and value half of {violation:?}, got {stated:?}"
            );
        }
    }
}
