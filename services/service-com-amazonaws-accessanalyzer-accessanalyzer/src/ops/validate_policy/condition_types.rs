// SPDX-License-Identifier: CC0-1.0

//! The policy checks over the DATA TYPE a condition operator requires of its values.
//!
//! IAM's condition operators are typed: a `Date…` comparison reads its values as points in
//! time, a `Numeric…` comparison reads them as numbers, and `Bool` reads them as a boolean.
//! A value the operator's own type cannot read is never compared to anything — IAM has no
//! date to compare `"someday"` against — so the clause binds nothing of what its author
//! meant: a bound that can never match silences a grant, and a `Deny` whose boolean is not
//! one fires where it was not meant to. These checks report that mismatch, one finding per
//! value the operator's type cannot read, located at the value itself.
//!
//! The operator name is parsed by the crate's own policy engine
//! ([`crate::ops::check_no_new_access::policy::parse_operator`]) rather than by a second
//! list of names here, so the whole family is covered however the operator is spelled: the
//! negated (`…Not…`) and `…IfExists` forms, and the set-qualified (`ForAllValues:`,
//! `ForAnyValue:`) spellings, which the parent's [`condition_operator`] strips first. Every
//! policy type is checked, since the typing of an operator is the same wherever the policy
//! is attached.
//!
//! What these checks deliberately do NOT cover, so that silence here is not read as a pass:
//! the operator families whose values have no decidable type of their own (the string
//! comparisons, which read any text, and the `Arn…`, `IpAddress` and `Binary…` families,
//! whose value grammars are not modelled here), and a condition value that is an object, a
//! nested array or `null` — a non-scalar where a value belongs is a grammar defect rather
//! than a value of the wrong type, and no check here reports it.

use super::*;

use crate::ops::check_no_new_access::policy::Operator;

// ---------------------------------------------------------------------------
// The issue codes these checks report, one per data type a value can fail to be.
// ---------------------------------------------------------------------------

/// A date operator's value is not a date.
const TYPE_MISMATCH_DATE: &str = "TYPE_MISMATCH_DATE";
/// A `Bool` operator's value is not a boolean.
const TYPE_MISMATCH_BOOLEAN: &str = "TYPE_MISMATCH_BOOLEAN";
/// A numeric operator's value is not a number.
const TYPE_MISMATCH_NUMBER: &str = "TYPE_MISMATCH_NUMBER";

/// The boolean values IAM's `Bool` operator reads, which it compares without regard to case
/// — the same reading as this crate's policy engine, whose `Bool` comparison is
/// case-insensitive ([`Operator::satisfied_by`]).
const BOOLEANS: &[&str] = &["true", "false"];

/// How long a calendar date with no time of day is: `YYYY-MM-DD`.
const DATE_ONLY_LENGTH: usize = "YYYY-MM-DD".len();

/// The data type a condition operator requires of the values it compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueType {
    /// The `Date…` family: a point in time.
    Date,
    /// `Bool`: a boolean.
    Boolean,
    /// The `Numeric…` family: a number.
    Number,
}

impl ValueType {
    /// The type `operator` requires, or `None` for an operator whose values have no
    /// decidable type of their own (see the module docs).
    fn of(operator: &str) -> Option<Self> {
        let (parsed, _, _) =
            crate::ops::check_no_new_access::policy::parse_operator(condition_operator(operator))?;
        match parsed {
            Operator::Date(_) => Some(Self::Date),
            Operator::Bool => Some(Self::Boolean),
            Operator::Numeric(_) => Some(Self::Number),
            Operator::StringEquals { .. } | Operator::StringLike | Operator::Null => None,
        }
    }

    /// The issue code a value of the wrong type is reported under.
    fn issue_code(self) -> &'static str {
        match self {
            Self::Date => TYPE_MISMATCH_DATE,
            Self::Boolean => TYPE_MISMATCH_BOOLEAN,
            Self::Number => TYPE_MISMATCH_NUMBER,
        }
    }

    /// What the finding says: one FIXED sentence per type, whose only variable part is the
    /// condition operator as the request spells it.
    fn details(self, operator: &str) -> String {
        match self {
            Self::Date => "The date condition operator is used with an invalid value. Specify a valid date using YYYY-MM-DD or other ISO 8601 date/time format."
                .to_string(),
            Self::Boolean => format!(
                "Add a valid Boolean value (true or false) for the condition operator {operator}."
            ),
            Self::Number => {
                format!("Add a valid numeric value for the condition operator {operator}.")
            }
        }
    }

    /// Whether one JSON value is of this type: `None` for a value no check here is about
    /// (an object, a nested array, `null`).
    fn reads(self, value: &JsonValue<'_>) -> Option<bool> {
        match value {
            JsonValue::StringLit(literal) => Some(self.reads_text(literal.value.as_ref())),
            // A JSON number is a number, and a date operator also reads one as epoch
            // seconds; nothing reads it as a boolean.
            JsonValue::NumberLit(literal) => Some(self.reads_text(literal.value.as_ref())),
            JsonValue::BooleanLit(_) => Some(self == Self::Boolean),
            JsonValue::Object(_) | JsonValue::Array(_) | JsonValue::NullKeyword(_) => None,
        }
    }

    /// Whether the value's text is of this type.
    fn reads_text(self, text: &str) -> bool {
        let text = text.trim();
        match self {
            Self::Boolean => BOOLEANS
                .iter()
                .any(|boolean| text.eq_ignore_ascii_case(boolean)),
            Self::Number => is_number(text),
            // IAM's date operators take either an ISO 8601 date/time or epoch (UNIX) time,
            // which is what the finding's own sentence tells an author to write.
            Self::Date => is_number(text) || is_iso8601_date(text),
        }
    }
}

/// Whether the text is a number a condition can compare: a FINITE one, so a spelling the
/// parser accepts but a policy cannot mean (`inf`, `NaN`) is not one.
fn is_number(text: &str) -> bool {
    text.parse::<f64>().is_ok_and(f64::is_finite)
}

/// Whether the text is an ISO 8601 date or date/time.
///
/// Decided by the SDK's own timestamp parser rather than by a grammar written here, so the
/// calendar is the one the rest of this emulator reads timestamps with. Three spellings
/// reach it: a full instant as written, a date/time with no zone designator (read as UTC,
/// as the W3C profile's local-time form is), and a calendar date with no time of day (read
/// as midnight UTC on that date).
fn is_iso8601_date(text: &str) -> bool {
    let parses = |candidate: &str| {
        aws_smithy_types::DateTime::from_str(
            candidate,
            aws_smithy_types::date_time::Format::DateTime,
        )
        .is_ok()
    };
    parses(text)
        || (text.len() == DATE_ONLY_LENGTH && parses(&format!("{text}T00:00:00Z")))
        || parses(&format!("{text}Z"))
}

impl Linter<'_> {
    /// The type checks over one condition operator's clauses: every value the operator's
    /// own data type cannot read, reported where it stands.
    ///
    /// `keys` is the operator's object of condition key to value(s), and `operator_path`
    /// the JSON path that reaches it, so each finding is located at the value itself.
    pub(super) fn lint_condition_value_types(
        &mut self,
        operator_name: &str,
        keys: &JsonObject<'_>,
        operator_path: &[PathElement],
    ) {
        let Some(value_type) = ValueType::of(operator_name) else {
            return;
        };
        let doc = self.doc;
        for clause in &keys.properties {
            if !self.keep_going() {
                return;
            }
            let clause_path = child(operator_path, key(clause.name.as_str()));
            // A clause lists either one value or an array of them, and a condition is met
            // when ANY listed value matches — so each one is read on its own.
            let listed: Vec<(Vec<PathElement>, &JsonValue<'_>)> = match &clause.value {
                JsonValue::Array(values) => values
                    .elements
                    .iter()
                    .enumerate()
                    .map(|(position, item)| (child(&clause_path, index(position)), item))
                    .collect(),
                single => vec![(clause_path, single)],
            };
            for (path, value) in listed {
                if !self.keep_going() {
                    return;
                }
                if value_type.reads(value) == Some(false) {
                    self.flag(
                        FINDING_TYPE_WARNING,
                        value_type.issue_code(),
                        value_type.details(operator_name),
                        vec![doc.location(path, value.range())],
                    );
                }
            }
        }
    }
}
