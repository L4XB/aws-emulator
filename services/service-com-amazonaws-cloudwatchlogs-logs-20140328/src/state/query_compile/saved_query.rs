// SPDX-License-Identifier: CC0-1.0

//! The SAVED QUERY a query string invokes by name, and the text that invocation stands for.
//!
//! A query definition is a saved CloudWatch Logs Insights query (`PutQueryDefinition`), and its
//! query string may reference "placeholder variables … using the `{{parameterName}}` syntax",
//! each parameter able to carry "the default value to use for this query parameter if no value
//! is supplied at execution time" (`QueryParameter`). A query string invokes such a definition by
//! writing `$<name>(<parameter>=<value>, …)`: the invocation stands for the definition's own
//! query string with each placeholder replaced — by the value the invocation supplies for that
//! parameter, and otherwise by the parameter's default.
//!
//! What the EXPANSION leaves is a query string of the language's own commands, which is then
//! compiled and run like any other ([`super::compile`]), so a definition invoked this way runs
//! exactly the pipeline it was saved as.
//!
//! Three faults are refused rather than expanded, each a fault in what the request NAMED and not
//! in the syntax it wrote: an invocation of a name no saved query carries, a parameter the
//! invocation leaves unset that carries no default — there is no text to put in its place — and
//! an expansion longer than one query string this service answers ([`MAX_EXPANDED_CHARS`]).
//!
//! WHAT BOUNDS IT: one left-to-right pass over the query string, which the model constrains to
//! `@length(0..10000)`, expanding at most [`MAX_INVOCATIONS`] invocations; each expansion is
//! itself one left-to-right pass over the saved query string that never reads the text it has
//! written ([`substituted`]) — so a value that writes a placeholder, and a definition that invokes
//! itself, expand once and not for ever — and the text one invocation answers is held to
//! [`MAX_EXPANDED_CHARS`], which bounds the PRODUCT of the placeholders a definition writes and
//! the length of the values a caller supplies for them.

use std::collections::BTreeMap;

/// Why a query string invoking a saved query cannot be expanded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetFault {
    /// The invocations name saved queries this account carries none of.
    Unsaved {
        /// Every such name the query string invoked, in the order they stand in it and each
        /// named once — a query may invoke more than one, and the refusal states them all.
        names: Vec<String>,
    },
    /// A parameter of the saved query was left unset and carries no default, so there is no
    /// value to put in its placeholder's place.
    UnsetParameter {
        /// The saved query the parameter belongs to.
        name: String,
        /// The parameter left without a value.
        parameter: String,
    },
    /// The text the invocations stand for is longer than one query string this service expands
    /// to ([`MAX_EXPANDED_CHARS`]).
    TooLarge {
        /// The saved query being expanded when the ceiling was crossed.
        name: String,
    },
}

impl SnippetFault {
    /// The sentence this fault is refused with: what the request named and what is wrong with
    /// it, which is the whole value of the refusal — a caller has to be able to tell WHICH
    /// definition the service could not resolve or could not fill.
    ///
    /// A name nothing is saved under is stated as the LIST of such names the query invoked,
    /// which is what a caller reads to learn every definition it has to save or rename; an
    /// invocation that leaves a declared parameter without a value and without a default names
    /// the DEFINITION whose arguments are incomplete, the arguments themselves being the ones the
    /// caller writes between the invocation's brackets.
    pub fn message(&self) -> String {
        match self {
            Self::Unsaved { names } => {
                format!("{UNDEFINED_DEFINITIONS_PREFIX}{}", names.join(", "))
            }
            Self::UnsetParameter { name, .. } => {
                format!("{MISSING_ARGUMENTS_PREFIX}{name}")
            }
            Self::TooLarge { name } => format!(
                "The query definition '{name}' expands to more than {MAX_EXPANDED_CHARS} \
                 characters"
            ),
        }
    }
}

/// The text a refusal for invoked names nothing is saved under opens with, the names following
/// it separated by `, `: fixed text, stated once for however many names could not be resolved,
/// which is why it writes the plural as an option.
const UNDEFINED_DEFINITIONS_PREFIX: &str = "Undefined query definition(s): ";

/// The text a refusal for an invocation that supplies no value for a parameter carrying no
/// default opens with, the invoked definition's name following it: fixed text, the count of
/// arguments left out written as an option the same way, since the sentence states the
/// definition and not which of its parameters went unfilled.
const MISSING_ARGUMENTS_PREFIX: &str =
    "Missing required argument(s) in parameterized query definition: ";

/// THE EMULATOR'S OWN CEILING on how many saved queries ONE query string may invoke: each
/// invocation substitutes a saved query string of up to the length the model admits, so their
/// number is a factor of the text one request builds and the caller writes it.
const MAX_INVOCATIONS: usize = 20;

/// THE EMULATOR'S OWN CEILING on how long the text a query string's invocations stand for may be,
/// in bytes: a `QueryDefinitionString` is `@length(1..10000)` and every placeholder in it stands
/// for a value the caller writes, so what ONE invocation expands to is a product of two numbers
/// the caller chooses rather than a length the model bounds. This bounds that product — ten of
/// the longest query string the model admits — and a request whose expansion crosses it is
/// refused rather than expanded further.
const MAX_EXPANDED_CHARS: usize = 100_000;

/// `query` with every saved-query invocation in it replaced by the text it stands for, or the
/// fault that stopped the expansion.
///
/// A query string that invokes none is itself: the expansion changes only the text an invocation
/// occupies, so every other query compiles exactly as it was written.
///
/// An invoked name nothing is saved under does not stop the pass: the refusal states EVERY such
/// name the query wrote ([`SnippetFault::Unsaved`]), so the pass reads the rest of the
/// invocations to collect them, and substitutes nothing further once the query is refused.
pub fn expanded(
    query: &str,
    definitions: &BTreeMap<String, crate::state::QueryDefinitionRecord>,
) -> Result<String, SnippetFault> {
    let mut expanded = String::new();
    let mut rest = query;
    let mut invocations = 0usize;
    let mut undefined: Vec<String> = Vec::new();
    while let Some(at) = rest.find(INVOCATION_SIGIL) {
        let (before, invoked) = rest.split_at(at);
        let Some(invocation) = read_invocation(invoked) else {
            // A `$` the grammar of an invocation cannot be read from is a character of the
            // query like any other, so the compiler judges it where it stands.
            expanded.push_str(before);
            expanded.push_str(INVOCATION_SIGIL);
            rest = &invoked[INVOCATION_SIGIL.len()..];
            continue;
        };
        if invocations >= MAX_INVOCATIONS {
            break;
        }
        invocations += 1;
        rest = &invoked[invocation.length..];
        let saved = definitions
            .values()
            .find(|definition| definition.name == invocation.name);
        let Some(saved) = saved else {
            if !undefined.contains(&invocation.name) {
                undefined.push(invocation.name.clone());
            }
            continue;
        };
        if !undefined.is_empty() {
            // The query is already refused for the names nothing is saved under; what is left of
            // the pass only collects the rest of them.
            continue;
        }
        expanded.push_str(before);
        expanded.push_str(&substituted(saved, &invocation)?);
        if expanded.len() > MAX_EXPANDED_CHARS {
            return Err(SnippetFault::TooLarge {
                name: invocation.name.clone(),
            });
        }
    }
    if !undefined.is_empty() {
        return Err(SnippetFault::Unsaved { names: undefined });
    }
    expanded.push_str(rest);
    Ok(expanded)
}

/// The character a query string invokes a saved query by name with.
const INVOCATION_SIGIL: &str = "$";

/// One invocation as a query string writes it: the saved query it names, the values it supplies
/// for that query's parameters, and how much of the text it occupies.
#[derive(Debug, Clone)]
struct Invocation {
    /// The saved query's name.
    name: String,
    /// One entry per `<parameter>=<value>` pair the invocation wrote.
    values: BTreeMap<String, String>,
    /// How many BYTES of the text the whole invocation occupies, counted from its sigil.
    length: usize,
}

/// Read the invocation `text` opens with — the sigil, the name and the bracketed values — or
/// `None` when the text does not open with one.
fn read_invocation(text: &str) -> Option<Invocation> {
    let after_sigil = text.strip_prefix(INVOCATION_SIGIL)?;
    let name: String = after_sigil
        .chars()
        .take_while(|character| is_name_character(*character))
        .collect();
    if name.is_empty() {
        return None;
    }
    let after_name = &after_sigil[name.len()..];
    // The values stand between brackets that open right after the name: a name with no brackets
    // after it invokes nothing, so the text is read as the query's own.
    let inside = after_name.strip_prefix('(')?;
    let close = closing_bracket(inside)?;
    let length = INVOCATION_SIGIL.len() + name.len() + 1 + close + 1;
    Some(Invocation {
        name,
        values: read_values(&inside[..close]),
        length,
    })
}

/// Whether `character` is part of a saved query's NAME as an invocation writes it: a
/// `QueryDefinitionName` is written from word characters and the punctuation a path-shaped name
/// carries.
fn is_name_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-' | '.' | '/')
}

/// Where the bracket that closes the invocation stands inside its bracketed text — a bracket
/// inside a quoted value being a character of that value.
fn closing_bracket(inside: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (at, character) in inside.char_indices() {
        match quote {
            Some(open) if character == open => quote = None,
            Some(_) => {}
            None => match character {
                '\'' | '"' | '`' => quote = Some(character),
                ')' => return Some(at),
                _ => {}
            },
        }
    }
    None
}

/// The `<parameter>=<value>` pairs an invocation's brackets hold, each value as the invocation
/// WROTE it — the quoting included, since the value stands where the saved query's placeholder
/// stands and a placeholder may stand where a query writes a literal ([`filled`]).
///
/// A pair is written with the `=` the invocation's own grammar writes, and a value may equally
/// stand after a `:`, which is how this query language writes a named operand elsewhere.
fn read_values(inside: &str) -> BTreeMap<String, String> {
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    for item in split_values(inside) {
        let Some((parameter, value)) = item.split_once(['=', ':']) else {
            continue;
        };
        let parameter = parameter.trim().to_string();
        if !parameter.is_empty() {
            values.insert(parameter, value.trim().to_string());
        }
    }
    values
}

/// Split an invocation's bracketed text on the commas that separate its pairs — a comma inside a
/// quoted value being a character of that value.
fn split_values(inside: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for character in inside.chars() {
        match quote {
            Some(open) => {
                if character == open {
                    quote = None;
                }
                current.push(character);
            }
            None => match character {
                '\'' | '"' | '`' => {
                    quote = Some(character);
                    current.push(character);
                }
                ',' => items.push(std::mem::take(&mut current)),
                _ => current.push(character),
            },
        }
    }
    items.push(current);
    items
}

/// The saved query's own query string with each of its placeholders replaced by the value this
/// invocation stands for: the value the invocation supplied for that parameter, and otherwise
/// "the default value to use for this query parameter if no value is supplied at execution time"
/// (`QueryParameter$defaultValue`).
///
/// Every parameter the saved query DECLARES is filled, and so is every value the invocation
/// supplied — a definition may reference a placeholder it declares nothing for, and the value
/// supplied for it is what the invocation asked to run with.
///
/// A parameter the invocation left unset that carries no default has no value to put in its
/// place, so the invocation is refused rather than expanded over a placeholder nothing fills.
///
/// WHAT BOUNDS IT: ONE left-to-right pass over the saved query string, writing each placeholder's
/// value to the text it answers and never reading written text again — so a value that itself
/// writes a placeholder is the text it is and never expands a second time — stopping at
/// [`MAX_EXPANDED_CHARS`], the most one expansion may answer.
fn substituted(
    saved: &crate::state::QueryDefinitionRecord,
    invocation: &Invocation,
) -> Result<String, SnippetFault> {
    // What each placeholder stands for, resolved BEFORE any text is written: the value the
    // invocation supplied, and otherwise the parameter's own default.
    let mut values: BTreeMap<&str, &str> = BTreeMap::new();
    for parameter in saved.parameters.iter().flatten() {
        let value = invocation
            .values
            .get(&parameter.name)
            .map(String::as_str)
            .or(parameter.default_value.as_deref())
            .ok_or_else(|| SnippetFault::UnsetParameter {
                name: saved.name.clone(),
                parameter: parameter.name.clone(),
            })?;
        values.insert(parameter.name.as_str(), value);
    }
    for (parameter, value) in &invocation.values {
        values.insert(parameter.as_str(), value.as_str());
    }
    let too_large = || SnippetFault::TooLarge {
        name: saved.name.clone(),
    };
    let mut filled = String::new();
    let mut rest = saved.query_string.as_str();
    while let Some(at) = rest.find(PLACEHOLDER_OPENS) {
        let (before, placeholder) = rest.split_at(at);
        let after_braces = &placeholder[PLACEHOLDER_OPENS.len()..];
        let Some(close) = after_braces.find(PLACEHOLDER_CLOSES) else {
            break;
        };
        let after = &after_braces[close + PLACEHOLDER_CLOSES.len()..];
        filled.push_str(before);
        match values.get(after_braces[..close].trim()) {
            // The value goes in as the invocation WROTE it, because the placeholder stands where
            // the saved query writes a value — so a value written as a quoted literal fills a
            // placeholder standing where a literal is written. A placeholder standing INSIDE a
            // quoted literal of the saved query is filled with the value's own text instead, the
            // quoting that literal already carries being the quoting the value stands in.
            Some(value) if stands_inside_a_literal(before, after) => {
                filled.push_str(crate::state::insights::trim_identifier(value));
            }
            Some(value) => filled.push_str(value),
            // A placeholder this invocation resolves nothing for is left as it stands: it is text
            // of the saved query like any other, and the compiler judges it where it stands.
            None => {
                filled.push_str(PLACEHOLDER_OPENS);
                filled.push_str(&after_braces[..close]);
                filled.push_str(PLACEHOLDER_CLOSES);
            }
        }
        if filled.len() > MAX_EXPANDED_CHARS {
            return Err(too_large());
        }
        rest = after;
    }
    filled.push_str(rest);
    if filled.len() > MAX_EXPANDED_CHARS {
        return Err(too_large());
    }
    Ok(filled)
}

/// Whether a placeholder standing between `before` and `after` stands inside a QUOTED LITERAL of
/// the saved query: the same quote character closes the text before it and opens the text after
/// it.
fn stands_inside_a_literal(before: &str, after: &str) -> bool {
    let opened = before.chars().next_back();
    let closed = after.chars().next();
    matches!(
        (opened, closed),
        (Some('\''), Some('\'')) | (Some('"'), Some('"')) | (Some('`'), Some('`'))
    )
}

/// What a placeholder opens with.
const PLACEHOLDER_OPENS: &str = "{{";

/// What it closes with.
const PLACEHOLDER_CLOSES: &str = "}}";

#[cfg(test)]
mod tests {
    use super::{expanded, SnippetFault};

    /// One saved query, as the store holds it.
    fn saved(
        name: &str,
        query_string: &str,
        parameters: &[(&str, Option<&str>)],
    ) -> std::collections::BTreeMap<String, crate::state::QueryDefinitionRecord> {
        let record = crate::state::QueryDefinitionRecord {
            query_definition_id: "id".to_string(),
            name: name.to_string(),
            query_string: query_string.to_string(),
            query_language: crate::state::DEFAULT_QUERY_LANGUAGE.to_string(),
            log_group_names: None,
            parameters: Some(
                parameters
                    .iter()
                    .map(|(name, default)| crate::ops::types::QueryParameter {
                        name: name.to_string(),
                        default_value: default.map(ToString::to_string),
                        description: None,
                    })
                    .collect(),
            ),
            last_modified_ms: 0,
            client_token: None,
        };
        [("id".to_string(), record)].into_iter().collect()
    }

    /// RULE: an invocation stands for the saved query's text with each placeholder filled by the
    /// value supplied for it, or by that parameter's default.
    #[test]
    fn an_invocation_stands_for_the_saved_query_with_its_parameters_filled() {
        let definitions = saved(
            "errors",
            "fields @message | filter level = '{{level}}' | limit {{rows}}",
            &[("level", None), ("rows", Some("20"))],
        );
        // (case, the query string, the text it stands for)
        let cases: [(&str, &str, &str); 4] = [
            (
                "a value for every parameter",
                "$errors(level=ERROR, rows=5)",
                "fields @message | filter level = 'ERROR' | limit 5",
            ),
            (
                "the default for the parameter left unset",
                "$errors(level=WARN)",
                "fields @message | filter level = 'WARN' | limit 20",
            ),
            (
                "a quoted value, whose quoting is no part of it",
                "$errors(level='FATAL', rows=1)",
                "fields @message | filter level = 'FATAL' | limit 1",
            ),
            (
                "an invocation followed by further commands",
                "$errors(level=ERROR) | sort @timestamp desc",
                "fields @message | filter level = 'ERROR' | limit 20 | sort @timestamp desc",
            ),
        ];
        for (case, query, want) in cases {
            let answered = expanded(query, &definitions);
            assert_eq!(
                answered.as_deref(),
                Ok(want),
                "case {case:?}: expected {query:?} to expand to {want:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the two faults an invocation is refused for are a name no saved query carries and a
    /// parameter left unset that has no default.
    #[test]
    fn an_invocation_is_refused_for_an_unsaved_name_and_for_an_unset_parameter() {
        let definitions = saved("errors", "fields @message | filter level = '{{level}}'", &[("level", None)]);
        let unsaved = expanded("$other(level=ERROR)", &definitions);
        assert_eq!(
            unsaved,
            Err(SnippetFault::Unsaved {
                names: vec!["other".to_string()]
            }),
            "case \"a name no saved query carries\": got {unsaved:?}"
        );
        let unset = expanded("$errors()", &definitions);
        assert_eq!(
            unset,
            Err(SnippetFault::UnsetParameter {
                name: "errors".to_string(),
                parameter: "level".to_string()
            }),
            "case \"a parameter with no value and no default\": got {unset:?}"
        );
    }

    /// RULE: a name nothing is saved under is refused stating EVERY such name the query invoked,
    /// each once and in the order they stand, and an invocation leaving a declared parameter
    /// without a value and without a default is refused stating the DEFINITION it invoked.
    #[test]
    fn a_refusal_states_every_unresolved_name_and_the_definition_it_could_not_fill() {
        let mut definitions = saved("errors", "fields @message | filter l = '{{level}}'", &[("level", None)]);
        // The helper keys the record it builds by one id, so a second definition is inserted
        // under an id of its own.
        let second = saved(
            "traffic/by-zone",
            "stats count(*) as n by {{zone}}",
            &[("zone", None), ("window", Some("5m"))],
        )
        .remove("id")
        .expect("the record the helper built");
        definitions.insert("second".to_string(), second);

        // (case, the query string, the sentence the refusal states)
        let cases: [(&str, &str, &str); 6] = [
            (
                "one name nothing is saved under",
                "$absent()",
                "Undefined query definition(s): absent",
            ),
            (
                "two such names, in the order they stand",
                "$absent() | $missing()",
                "Undefined query definition(s): absent, missing",
            ),
            (
                "one such name invoked twice, named once",
                "$absent() | $absent(a=1)",
                "Undefined query definition(s): absent",
            ),
            (
                "a name nothing is saved under beside one that is",
                "$errors(level=ERROR) | $absent()",
                "Undefined query definition(s): absent",
            ),
            (
                "a declared parameter with no value and no default",
                "$errors()",
                "Missing required argument(s) in parameterized query definition: errors",
            ),
            (
                "the same, for a definition whose other parameter has a default",
                "$traffic/by-zone(window=1m)",
                "Missing required argument(s) in parameterized query definition: traffic/by-zone",
            ),
        ];
        for (case, query, want) in cases {
            let refused = expanded(query, &definitions).expect_err("a refusal");
            assert_eq!(
                refused.message(),
                want,
                "case {case:?}: expected {want:?}, got {:?}",
                refused.message()
            );
        }
    }

    /// RULE: a query string that invokes no saved query is itself, whatever else it carries.
    #[test]
    fn a_query_string_invoking_nothing_is_itself() {
        let definitions = saved("errors", "fields @message", &[]);
        // (case, the query string)
        let cases: [(&str, &str); 3] = [
            ("a plain pipeline", "fields @message | limit 5"),
            ("a filter against a literal carrying a sigil", "filter cost = '$5'"),
            ("a sigil with no name after it", "fields @message | filter a = $"),
        ];
        for (case, query) in cases {
            let answered = expanded(query, &definitions);
            assert_eq!(
                answered.as_deref(),
                Ok(query),
                "case {case:?}: expected {query:?} unchanged, got {answered:?}"
            );
        }
    }

    /// RULE: an expansion is ONE pass that never reads the text it has written, and the text it
    /// answers is held to the most one expansion may answer.
    #[test]
    fn an_expansion_is_one_pass_and_is_held_to_its_ceiling() {
        // A value that itself writes a placeholder is the text it is: nothing expands it again,
        // so the text a caller supplies cannot multiply.
        let definitions = saved("echo", "fields {{a}}", &[("a", None), ("b", Some("x"))]);
        let answered = expanded("$echo(a={{b}} {{b}})", &definitions);
        assert_eq!(
            answered.as_deref(),
            Ok("fields {{b}} {{b}}"),
            "case \"a value writing a placeholder\": got {answered:?}"
        );
        // A definition whose placeholders stand for values longer than the ceiling is refused
        // rather than expanded further.
        let wide = saved(
            "wide",
            &format!("fields {}", "{{a}} ".repeat(500)),
            &[("a", None)],
        );
        let value = "v".repeat(1_000);
        let answered = expanded(&format!("$wide(a={value})"), &wide);
        assert_eq!(
            answered,
            Err(SnippetFault::TooLarge {
                name: "wide".to_string()
            }),
            "case \"an expansion past the ceiling\": got {answered:?}"
        );
    }
}
