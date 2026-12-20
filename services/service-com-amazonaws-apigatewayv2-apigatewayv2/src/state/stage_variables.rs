// SPDX-License-Identifier: CC0-1.0

//! The stage variables a stage may carry: how MANY of them, how long a NAME and a VALUE may
//! be, and the alphabet a NAME is drawn from — one rule for both writers of a stage
//! (`CreateStage` and `UpdateStage`), so the two can never disagree about which map is
//! storable or about the words a refusal carries.
//!
//! None of these is a modelled trait — `StageVariablesMap` is "a map whose key is `__string`"
//! and whose value is `StringWithLengthBetween0And2048`
//! (`smithy_query(query="shape", shape="StageVariablesMap")`) — so no walk ahead of a handler
//! reports one and this module does. The map is a QUOTA'd configuration: the service bounds
//! the number of entries per stage and the length of each entry's name and value well inside
//! the shape's own 2048, and refuses a map past any of those bounds rather than storing
//! configuration it would not serve.
//!
//! What is NOT a bound here is the character set the member's documentation states for a
//! VALUE: that sentence states the rule for variable NAMES, and the map's value carries
//! neither a `@pattern` nor a `@length` trait, so a value carrying a character the sentence
//! does not list (a space among them) is stored and reported back rather than refused.

/// The most stage variables one stage carries.
pub const MAX_STAGE_VARIABLES: usize = 100;

/// The longest stage variable NAME the service accepts, in characters. The service states a
/// variable's name as its KEY in the map, which is the word its refusal uses.
pub const MAX_STAGE_VARIABLE_NAME_LEN: usize = 64;

/// The longest stage variable VALUE the service accepts, in characters. Well inside the 2048
/// of `StringWithLengthBetween0And2048`, the value shape of `StageVariablesMap`: the shape
/// bounds what the wire will carry, this bounds what the service will store.
pub const MAX_STAGE_VARIABLE_VALUE_LEN: usize = 512;

/// Refuse a stage variable map the service will not store.
///
/// The rules, in the order the service weighs them: the map carries at most
/// [`MAX_STAGE_VARIABLES`] entries; each name is at most [`MAX_STAGE_VARIABLE_NAME_LEN`]
/// characters and each value at most [`MAX_STAGE_VARIABLE_VALUE_LEN`]; and "variable names
/// can have alphanumeric and underscore characters" (`Stage$StageVariables`), which is the
/// alphabet rule the member states and the one the service holds a request to (see the module
/// docs for the VALUE, which has none).
///
/// `Ok(())` or the message for the operation's `BadRequestException`. Each refusal is in the
/// service's own words for the rule it broke: the two quota sentences state the limit and, for
/// a name or a value, quote the offending one from the request; a NAME outside the alphabet
/// names the kind of thing that was invalid, quotes the name and states the rule as the remedy
/// to apply — "Invalid stage variable name: <name>.  Please use names with only word
/// characters." (the doubled space before the second sentence is the service's own, so it is
/// reproduced rather than normalised, in every one of these sentences). A name's LENGTH is
/// stated over its KEY in the map, which is the word the service uses there.
///
/// `count` is how many entries the map carries, which an iterator of its entries cannot be
/// asked for without consuming it.
pub fn validate_stage_variable_map<'a, I>(count: usize, variables: I) -> Result<(), String>
where
    I: IntoIterator<Item = (&'a String, &'a String)>,
{
    if count > MAX_STAGE_VARIABLES {
        return Err(format!(
            "Too many stage variables defined.  Limit is {MAX_STAGE_VARIABLES}."
        ));
    }
    validate_stage_variables(variables)
}

/// The per-entry half of [`validate_stage_variable_map`]: every rule a single stage variable's
/// name and value are held to, whatever map it arrived in.
pub fn validate_stage_variables<'a, I>(variables: I) -> Result<(), String>
where
    I: IntoIterator<Item = (&'a String, &'a String)>,
{
    for (name, value) in variables {
        if name.chars().count() > MAX_STAGE_VARIABLE_NAME_LEN {
            return Err(format!(
                "The stage variable key '{name}' is too long.  The maximum length is \
                 {MAX_STAGE_VARIABLE_NAME_LEN}."
            ));
        }
        if name.is_empty()
            || !name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            return Err(format!(
                "Invalid stage variable name: {name}.  Please use names with only word \
                 characters."
            ));
        }
        if value.chars().count() > MAX_STAGE_VARIABLE_VALUE_LEN {
            return Err(format!(
                "The stage variable value '{value}' is too long.  The maximum length is \
                 {MAX_STAGE_VARIABLE_VALUE_LEN}."
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A map of `count` storable variables, named `var0`..`var<count-1>`.
    fn filled(count: usize) -> BTreeMap<String, String> {
        (0..count)
            .map(|index| (format!("var{index}"), format!("value{index}")))
            .collect()
    }

    /// `name` carrying `value`, as a one-entry map.
    fn one(name: &str, value: &str) -> BTreeMap<String, String> {
        [(name.to_string(), value.to_string())].into_iter().collect()
    }

    /// Weigh `variables` exactly as a writer of a stage does.
    fn weigh(variables: &BTreeMap<String, String>) -> Result<(), String> {
        validate_stage_variable_map(variables.len(), variables.iter())
    }

    /// RULE: a map of at most [`MAX_STAGE_VARIABLES`] entries is storable and one entry past
    /// that is refused, stating the limit.
    ///
    /// The rows span the count the rule generalises over: none, one, the published bound, one
    /// past it, and far past it.
    #[test]
    fn the_number_of_stage_variables_is_bounded() {
        let rows: Vec<(String, usize, bool)> = vec![
            ("the empty map".to_string(), 0, true),
            ("one variable".to_string(), 1, true),
            (
                format!("one short of the {MAX_STAGE_VARIABLES} bound"),
                MAX_STAGE_VARIABLES - 1,
                true,
            ),
            (
                format!("the {MAX_STAGE_VARIABLES} bound itself"),
                MAX_STAGE_VARIABLES,
                true,
            ),
            (
                "one past the bound".to_string(),
                MAX_STAGE_VARIABLES + 1,
                false,
            ),
            (
                "far past the bound".to_string(),
                MAX_STAGE_VARIABLES * 3,
                false,
            ),
        ];
        let expected = Err(format!(
            "Too many stage variables defined.  Limit is {MAX_STAGE_VARIABLES}."
        ));
        for (case, count, storable) in rows {
            let weighed = weigh(&filled(count));
            if storable {
                assert_eq!(
                    weighed,
                    Ok(()),
                    "case {case:?}: expected {count} variables to be storable, got {weighed:?}"
                );
            } else {
                assert_eq!(
                    weighed, expected,
                    "case {case:?}: expected the count refusal for {count} variables, got \
                     {weighed:?}"
                );
            }
        }
    }

    /// RULE: a name at most [`MAX_STAGE_VARIABLE_NAME_LEN`] characters is storable and one
    /// character past it is refused, quoting the name and stating the maximum.
    #[test]
    fn a_stage_variable_name_is_bounded_in_length() {
        let at_bound = "n".repeat(MAX_STAGE_VARIABLE_NAME_LEN);
        let one_past = "n".repeat(MAX_STAGE_VARIABLE_NAME_LEN + 1);
        let far_past = "n".repeat(MAX_STAGE_VARIABLE_NAME_LEN * 4);
        let rows: Vec<(&str, &str, bool)> = vec![
            ("a one-character name", "a", true),
            ("a name at the bound", at_bound.as_str(), true),
            ("a name one character past the bound", one_past.as_str(), false),
            ("a name far past the bound", far_past.as_str(), false),
        ];
        for (case, name, storable) in rows {
            let weighed = weigh(&one(name, "backend"));
            if storable {
                assert_eq!(
                    weighed,
                    Ok(()),
                    "case {case:?}: expected a name of {} characters to be storable, got \
                     {weighed:?}",
                    name.chars().count()
                );
            } else {
                assert_eq!(
                    weighed,
                    Err(format!(
                        "The stage variable key '{name}' is too long.  The maximum length is \
                         {MAX_STAGE_VARIABLE_NAME_LEN}."
                    )),
                    "case {case:?}: expected the name-length refusal, got {weighed:?}"
                );
            }
        }
    }

    /// RULE: a value at most [`MAX_STAGE_VARIABLE_VALUE_LEN`] characters is storable and one
    /// character past it is refused, quoting the value and stating the maximum.
    #[test]
    fn a_stage_variable_value_is_bounded_in_length() {
        let at_bound = "v".repeat(MAX_STAGE_VARIABLE_VALUE_LEN);
        let one_past = "v".repeat(MAX_STAGE_VARIABLE_VALUE_LEN + 1);
        let far_past = "v".repeat(MAX_STAGE_VARIABLE_VALUE_LEN * 4);
        let rows: Vec<(&str, &str, bool)> = vec![
            ("a one-character value", "a", true),
            ("a value at the bound", at_bound.as_str(), true),
            (
                "a value one character past the bound",
                one_past.as_str(),
                false,
            ),
            ("a value far past the bound", far_past.as_str(), false),
        ];
        for (case, value, storable) in rows {
            let weighed = weigh(&one("backend", value));
            if storable {
                assert_eq!(
                    weighed,
                    Ok(()),
                    "case {case:?}: expected a value of {} characters to be storable, got \
                     {weighed:?}",
                    value.chars().count()
                );
            } else {
                assert_eq!(
                    weighed,
                    Err(format!(
                        "The stage variable value '{value}' is too long.  The maximum length is \
                         {MAX_STAGE_VARIABLE_VALUE_LEN}."
                    )),
                    "case {case:?}: expected the value-length refusal, got {weighed:?}"
                );
            }
        }
    }

    /// The alphabet rule the length bounds sit beside: a NAME outside the word-character set
    /// is refused in the service's own words, while a VALUE is the opaque string its shape
    /// makes it — the character set the member's documentation states for one is no rule a
    /// write is refused against, so each of these values is storable.
    #[test]
    fn the_documented_alphabet_decides_what_a_variable_is_named() {
        let weighed = weigh(&one("backend-url", "host"));
        assert_eq!(
            weighed,
            Err(
                "Invalid stage variable name: backend-url.  Please use names with only word \
                 characters."
                    .to_string()
            ),
            "case \"a name carrying a hyphen\": expected the name-alphabet refusal, got \
             {weighed:?}"
        );
        // The rows vary the character the documented set leaves out and where it sits.
        for (case, value) in [
            ("a value carrying a space", "example.com /v1"),
            ("a value carrying a bracket", "items[0]"),
            ("a value carrying a sigil", "$default"),
            ("a value outside ASCII", "héllo✓"),
            ("an empty value", ""),
        ] {
            let weighed = weigh(&one("backend", value));
            assert_eq!(
                weighed,
                Ok(()),
                "case {case:?}: expected {value:?} to be storable, got {weighed:?}"
            );
        }
    }
}
