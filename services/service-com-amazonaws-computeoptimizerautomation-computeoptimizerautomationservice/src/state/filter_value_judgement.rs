// SPDX-License-Identifier: CC0-1.0

//! What ONE filter value of a paginated listing MEANS to the filter carrying it
//! — the comparand it names — and the refusal for a value that names none.
//!
//! A filter's `values` are the alternatives it accepts for its dimension, and a
//! value arrives as a string whatever the member the dimension selects on is
//! typed as. For a dimension compared as the string itself the spelling IS the
//! comparand; for one whose documentation states another FORM — a number of
//! days, `true` or `false` — the comparand is what that form reads out of the
//! value ([`canonical_filter_value`]). One home for both halves of that reading,
//! so the selection a walk performs, the selection a page token digests and the
//! judgement of whether a value states a condition that can hold at all are read
//! off the same table rather than three copies of it.

use super::*;

/// ONE filter value as the filter of `name` COMPARES it, or `None` when that
/// comparison can read no comparand out of it.
///
/// A filter value arrives as a string, but a filter over a member that is not
/// one is not compared as a string: `LookBackPeriodInDays` "matches when the
/// lookback period of the recommended action EQUALS the value", spelled as "a
/// number of days", and `RestartNeeded` matches on "whether implementing them
/// requires a resource restart", spelled `true` or `false`
/// (`smithy_query(query="doc",shape="RecommendedActionFilter",member="values")`),
/// so the one reads the number the value names and the other the boolean it
/// names ([`TypedFilterReading`]). Every other name of the three filter sets is
/// compared as the string itself — exactly, "including case", or as a substring
/// of a composite — so for those the spelling IS the compared value.
///
/// This is the reading a page token digests ([`canonical_filters`]), the same
/// way a date-typed query member is digested as the instant it names
/// ([`instant_key`]): two spellings of one compared value — a differently cased
/// boolean, a number written with padding or leading zeros, one of them repeated
/// beside the other — perform the identical selection over the identical
/// sequence, so they continue ONE walk, while a value that really compares
/// differently still digests differently. A value the reading can read nothing
/// out of names no comparand, and a walk never digests one: such a value states
/// a condition nothing can satisfy, so the request carrying it is refused before
/// a page is served ([`unreadable_filter_value_violation`]).
pub(super) fn canonical_filter_value(name: &str, value: &str) -> Option<String> {
    match typed_filter_reading(name) {
        Some(reading) => reading.comparand(value),
        None => Some(value.to_string()),
    }
}

/// How the filter of `name` reads a value into the comparand it compares, or
/// `None` for a dimension compared as the string the value is.
///
/// The ONE place the filter dimensions of this service whose values are not
/// compared as strings are named, so the reading a walk compares by, the reading
/// a page token digests and the refusal of a value that names no comparand
/// cannot disagree about which dimensions those are.
fn typed_filter_reading(name: &str) -> Option<TypedFilterReading> {
    match name {
        "LookBackPeriodInDays" => Some(TypedFilterReading::Days),
        "RestartNeeded" => Some(TypedFilterReading::Boolean),
        _ => None,
    }
}

/// The form a filter dimension's own documentation states its values are spelled
/// in, where that form is not "the string the value is".
#[derive(Debug, Clone, Copy)]
enum TypedFilterReading {
    /// "Specify a number of days, such as `14`": the value names a whole number
    /// of days, compared against the lookback period the action carries.
    Days,
    /// "Specify `true` or `false`": the value names a boolean, compared against
    /// the flag the action carries.
    Boolean,
}

impl TypedFilterReading {
    /// `value` as the comparand this form reads out of it, rendered so that two
    /// spellings of one comparand render alike, or `None` when the form reads
    /// nothing out of it.
    fn comparand(self, value: &str) -> Option<String> {
        match self {
            Self::Days => look_back_period_filter_value(value).map(|days| days.to_string()),
            Self::Boolean => restart_needed_filter_value(value).map(|needed| needed.to_string()),
        }
    }

    /// The `InvalidParameterValueException` message for a `value` of the `name`
    /// dimension this form reads nothing out of.
    ///
    /// Both word the dimension the value was sent for and the value exactly as
    /// sent — a caller that sent several of them needs to know which one is being
    /// refused — and then what to send instead, which is whatever the member
    /// documents for that form: a boolean's two spellings are a closed set, so
    /// the refusal enumerates them through this service's one wording for a value
    /// outside a value set ([`invalid_enum_value_message`]), exactly as a filter
    /// value outside a documented set is refused
    /// ([`undocumented_filter_value_violation`]); a number of days is not an
    /// enumerable set, so the refusal states the form itself.
    fn refusal(self, name: &str, value: &str) -> String {
        match self {
            Self::Days => format!("Invalid {name} value: {value}. Specify a number of days."),
            Self::Boolean => invalid_enum_value_message(name, value, BOOLEAN_FILTER_VALUES),
        }
    }
}

/// The spellings a dimension read as a BOOLEAN documents its values as
/// ("Specify `true` or `false`",
/// `smithy_query(query="doc",shape="RecommendedActionFilter",member="values")`),
/// as the refusal of a value naming no boolean enumerates them. The comparison
/// itself reads any spelling that NAMES one of these
/// ([`restart_needed_filter_value`]), so this is what a caller is told to send,
/// not a set of accepted spellings.
const BOOLEAN_FILTER_VALUES: &[&str] = &["true", "false"];

/// The number a `LookBackPeriodInDays` filter value names: its decimal
/// rendering, read past surrounding whitespace. A value naming no number is no
/// comparand at all.
pub(super) fn look_back_period_filter_value(value: &str) -> Option<i32> {
    value.trim().parse::<i32>().ok()
}

/// The boolean a `RestartNeeded` filter value names, read past surrounding
/// whitespace and without regard to case, so neither JSON's nor the console's
/// spelling is rejected. A value naming no boolean is no comparand at all.
pub(super) fn restart_needed_filter_value(value: &str) -> Option<bool> {
    value.trim().to_ascii_lowercase().parse::<bool>().ok()
}

/// The refusal for the FIRST value of `filter` that lies outside the set its
/// member documents as valid for the dimension it selects on, or `None` when the
/// member documents no such set or every value is in it.
///
/// The message is this service's own wording for a value outside a modelled
/// value set ([`invalid_enum_value_message`]): the dimension the value was sent
/// for, the value exactly as sent — a caller that sent several of them needs to
/// know which one is being refused — and the valid values, so the caller is told
/// what to send instead.
pub(super) fn undocumented_filter_value_violation<F: SelectionFilter>(
    filter: &F,
) -> Option<String> {
    let documented = filter.documented_filter_values()?;
    let refused = filter
        .filter_values()
        .iter()
        .find(|value| !documented.contains(&value.as_str()))?;
    Some(invalid_enum_value_message(
        filter.filter_name(),
        refused,
        documented,
    ))
}

/// The refusal for the FIRST value of `filter` the dimension it selects on can
/// read NO comparand out of, or `None` when every value names one (which every
/// value of a dimension compared as the string it is does).
///
/// A filter matches an item when the item's dimension equals — or, for a
/// composite, contains — ANY of the filter's values, so a value that names no
/// comparand is an alternative nothing can match: a filter whose every value is
/// one selects nothing whatever the store holds, and one carrying it beside a
/// readable value would silently narrow to the readable ones. Either way the
/// caller asked a question the service cannot answer with a result set, so it is
/// refused instead ([`filters_violation`]) rather than answered with a page that
/// reads as the authoritative statement that the account holds nothing like
/// that.
pub(super) fn unreadable_filter_value_violation<F: SelectionFilter>(filter: &F) -> Option<String> {
    let name = filter.filter_name();
    let reading = typed_filter_reading(name)?;
    let refused = filter
        .filter_values()
        .iter()
        .find(|value| reading.comparand(value).is_none())?;
    Some(reading.refusal(name, refused))
}
