// SPDX-License-Identifier: CC0-1.0

//! How a `@range` clause of this service states the BOUND a value missed.
//!
//! [`super`] owns the sentence — which clauses a refusal states, the member each names and
//! whether the value is echoed at all — and this module owns one input to it: the TEXT a
//! `@range` bound is written with inside `Member must have value less than or equal to …`.
//!
//! THE RULE: a bound is stated as the MODEL DECLARES IT. The Smithy `@range` trait carries
//! its bounds as decimals, and a clause prints the decimal the model wrote: a bound declared
//! with a fractional part keeps it (`Temperature` is `@range(0.0, 2.0)`, so its clause reads
//! `… less than or equal to 2.0`), and one declared as a whole number prints without one
//! (`RateConfig$rate` is `@range(0, 10000000)`, so its clause reads
//! `… less than or equal to 10000000`). Two members of one model therefore state a
//! numerically equal bound differently, which no rule over the member's TYPE can produce:
//! both of those are floating-point members.
//!
//! WHY THERE IS ANYTHING TO DO: the framework's validating walk carries a bound as an `f64`
//! and renders a whole one with no fractional part at all, because a compiled member schema
//! keeps no record of the decimal the model declared. So the clause is restated here from
//! the model itself, read through the SAME traversal every member path of a refusal is read
//! against ([`super::MODELLED_PATHS`], rule 10): one parse of the shape graph answers both
//! the path a clause names and the `@range` the model declares at the member it names.
//!
//! WHAT IS LEFT ALONE: a bound whose declared decimal is not the one the walk reported (so
//! the member a path resolved to is not the member the bound came from), a member the model
//! graph does not place, and a path the graph reads two ways with different bounds. Each
//! keeps the framework's own rendering, which is what the clause would state without this
//! module at all.

use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use serde_json::Value;

/// The trait entry a `@range` is declared under.
const RANGE_TRAIT: &str = "smithy.api#range";

/// Which end of a `@range` a clause states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    Min,
    Max,
}

impl Bound {
    /// The member of the `@range` trait this end is declared under.
    const fn declared_under(self) -> &'static str {
        match self {
            Self::Min => "min",
            Self::Max => "max",
        }
    }
}

/// The two ends of one `@range`, each as the decimal the model declared — `None` for an end
/// the model declares no bound at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct DeclaredRange {
    min: Option<String>,
    max: Option<String>,
}

impl DeclaredRange {
    /// The `@range` the model declares at the member `reported` names, read through the
    /// model traversal rule 10 already states.
    fn at(reported: &str) -> Option<Self> {
        let declared = super::MODELLED_PATHS.declared_trait(reported, RANGE_TRAIT)?;
        Some(Self {
            min: declared_decimal(declared.get(Bound::Min.declared_under())),
            max: declared_decimal(declared.get(Bound::Max.declared_under())),
        })
    }

    /// One end of the range, as the model declared it.
    fn end(&self, bound: Bound) -> Option<&str> {
        match bound {
            Bound::Min => self.min.as_deref(),
            Bound::Max => self.max.as_deref(),
        }
    }
}

/// `violation` with a `@range` bound stated as the model declares it, and every other
/// violation — and every bound the model declares exactly as the walk rendered it —
/// returned unchanged.
///
/// The CLAUSE stays [`super`]'s: only the bound's text moves, so the member path, the
/// sentence and the envelope keep coming from the one place that writes them.
pub(super) fn restated(violation: &Violation) -> Violation {
    let (bound, rendered) = match &violation.kind {
        ViolationKind::MinValue(rendered) => (Bound::Min, rendered),
        ViolationKind::MaxValue(rendered) => (Bound::Max, rendered),
        _ => return violation.clone(),
    };
    let declared = DeclaredRange::at(&violation.path);
    let Some(declared) = declared
        .as_ref()
        .and_then(|range| range.end(bound))
        .filter(|declared| states_one_number(declared, rendered))
    else {
        return violation.clone();
    };
    let declared = declared.to_string();
    Violation {
        kind: match bound {
            Bound::Min => ViolationKind::MinValue(declared),
            Bound::Max => ViolationKind::MaxValue(declared),
        },
        ..violation.clone()
    }
}

/// The `@range` the member `path` names declares, for a form that states the whole declared
/// window rather than the one bound a value missed ([`super::windows`]).
pub(super) fn member_range(path: &str) -> Option<DeclaredRange> {
    DeclaredRange::at(path)
}

/// The `@range` the ELEMENT shape of the collection member `path` declares, for the clause a
/// collection states around its element shape's constraint set.
///
/// The element of a collection is reported by the walk at the collection's own path followed
/// by a position and the collection step, so it is asked for here at the position every
/// collection has.
pub(super) fn element_range(path: &str) -> Option<DeclaredRange> {
    DeclaredRange::at(&path::join(&[path.to_string(), path::element(1)]))
}

/// `bound`, a `@range` minimum read off a compiled schema, as a requirement states it.
pub(super) fn stated_min(declared: Option<&DeclaredRange>, bound: f64) -> String {
    stated(declared, Bound::Min, bound)
}

/// `bound`, a `@range` maximum read off a compiled schema, as a requirement states it.
pub(super) fn stated_max(declared: Option<&DeclaredRange>, bound: f64) -> String {
    stated(declared, Bound::Max, bound)
}

/// The decimal `declared` holds for one end of a `@range`, where that is the same number as
/// the `bound` the compiled schema carries; otherwise the rendering the framework gives that
/// bound, which is what the requirement would state without this module.
fn stated(declared: Option<&DeclaredRange>, bound: Bound, value: f64) -> String {
    let rendered = super::render_bound(value);
    declared
        .and_then(|declared| declared.end(bound))
        .filter(|declared| states_one_number(declared, &rendered))
        .map_or(rendered, str::to_string)
}

/// Whether `declared` and `rendered` are two spellings of ONE number.
///
/// What makes the restating safe: the bound read off the model replaces the one the walk
/// rendered only where the two are the same number, so a member path the graph resolves to
/// some other member cannot put a different bound into the clause.
fn states_one_number(declared: &str, rendered: &str) -> bool {
    match (declared.parse::<f64>(), rendered.parse::<f64>()) {
        (Ok(declared), Ok(rendered)) => declared == rendered,
        _ => false,
    }
}

/// One declared bound as the model wrote it: the JSON number's own rendering, which keeps a
/// fractional part the model declared and adds none to a bound declared whole.
fn declared_decimal(bound: Option<&Value>) -> Option<String> {
    match bound? {
        Value::Number(declared) => Some(declared.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The bounds this model declares, read off the model rather than off a request. The
    //! end-to-end half — which clause a refused request is answered with — is
    //! `tests/all/range_bound_rendering.rs`.

    use super::*;

    /// RULE over this model's own `@range` members: the bound a clause states is the decimal
    /// the model declared, whatever the member's type.
    ///
    /// The rows are every member path this model constrains a floating-point value at, plus
    /// an integral one and a whole-number bound on a floating-point member — the two cases a
    /// rule keyed to the member's TYPE would get wrong
    /// (`smithy_query(query="shape", shape="Temperature,TopP,SamplingConfig,RateConfig,\
    /// ListHarnessesRequest")`).
    #[test]
    fn a_bound_is_the_decimal_the_model_declares() {
        // (case, the path the walk reports, the declared minimum, the declared maximum)
        let rows: [(&str, &str, Option<&str>, Option<&str>); 7] = [
            (
                "a Bedrock model's temperature",
                "model.bedrockModelConfig.temperature",
                Some("0.0"),
                Some("2.0"),
            ),
            (
                "a Bedrock model's topP",
                "model.bedrockModelConfig.topP",
                Some("0.0"),
                Some("1.0"),
            ),
            (
                "another provider's temperature under the same union",
                "model.liteLlmModelConfig.temperature",
                Some("0.0"),
                Some("2.0"),
            ),
            (
                "a model member whose @range has a minimum only",
                "model.bedrockModelConfig.maxTokens",
                Some("1"),
                None,
            ),
            (
                "a double bounded by whole numbers",
                "entries.1.member.requests.1.member.rate",
                Some("0"),
                Some("10000000"),
            ),
            (
                "a double bounded by decimals",
                "rule.samplingConfig.samplingPercentage",
                Some("0.01"),
                Some("100.0"),
            ),
            ("an integral page size", "maxResults", Some("1"), Some("100")),
        ];
        for (case, reported, min, max) in rows {
            let actual = DeclaredRange::at(reported);
            let expected = Some(DeclaredRange {
                min: min.map(str::to_string),
                max: max.map(str::to_string),
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a path the model places no `@range` member at declares nothing, so the clause
    /// keeps the framework's own rendering.
    #[test]
    fn a_path_the_model_does_not_bound_declares_nothing() {
        for (case, reported) in [
            ("a member no shape of this model declares", "somethingElse.notAMember"),
            ("a member the model declares no @range on", "harnessName"),
            ("an empty path", ""),
        ] {
            let actual = DeclaredRange::at(reported);
            assert!(
                actual.is_none(),
                "case {case:?}: expected no declared range, got {actual:?}"
            );
        }
    }

    /// RULE: the bound the clause states is the declared decimal only where it is the same
    /// NUMBER the walk reported — so a violation carrying another bound is left alone.
    #[test]
    fn only_the_bound_the_walk_reported_is_restated() {
        // (case, the violation's kind, the bound the clause then states)
        let rows: [(&str, ViolationKind, &str); 4] = [
            (
                "the declared maximum, rendered whole by the walk",
                ViolationKind::MaxValue("2".to_string()),
                "2.0",
            ),
            (
                "the declared minimum, rendered whole by the walk",
                ViolationKind::MinValue("0".to_string()),
                "0.0",
            ),
            (
                "a bound already spelled as the model declares it",
                ViolationKind::MaxValue("2.0".to_string()),
                "2.0",
            ),
            (
                "a bound that is not this member's",
                ViolationKind::MaxValue("7".to_string()),
                "7",
            ),
        ];
        for (case, kind, expected) in rows {
            let violation = Violation {
                path: "model.bedrockModelConfig.temperature".to_string(),
                kind,
                value: Some("2.5".to_string()),
                sensitive: false,
            };
            let actual = match restated(&violation).kind {
                ViolationKind::MinValue(bound) | ViolationKind::MaxValue(bound) => bound,
                other => panic!("case {case:?}: expected a range violation, got {other:?}"),
            };
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the clause to state {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a violation of another class carries no bound, so nothing about it moves.
    #[test]
    fn another_violation_class_is_untouched() {
        let violation = Violation {
            path: "model.bedrockModelConfig.temperature".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        assert_eq!(
            restated(&violation),
            violation,
            "case \"an absent member\": expected the violation to stand unchanged"
        );
    }
}
