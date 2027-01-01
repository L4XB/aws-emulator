// SPDX-License-Identifier: CC0-1.0

//! The constraints a test parameter's KEY carries, and the refusal a key outside them is
//! answered with.
//!
//! # Why a handler applies them
//!
//! A map's KEY is the one part of a shape the generated schemas do not carry — codegen
//! captures a collection's VALUE constraints only — so the validating walk that runs in front
//! of every handler judges a `parameters` entry against the value shape alone and reports
//! nothing about the key it arrived under. The handler therefore applies the key shape's own
//! constraints ([`parameter_key_rejection`]), and applies them BEFORE the template's own
//! reading of which parameters it declares
//! ([`super::parameter_rejection`]): a key outside the API's own syntax names no parameter any
//! template could declare, so a caller reading the refusal can tell a key that breaks the
//! API's syntax from one the template does not offer.
//!
//! # What it states
//!
//! The refusal is the framework's own envelope and clause over the MAP member, listing what a
//! key has to satisfy — `service_common::validation_message::map_key_refusal`, the tree's one
//! statement of it, so a key refused inside a handler reads exactly like a member the walk
//! itself refused. The bounds and the expression are the MODEL's
//! (`smithy_query(query="shape", shape="ParameterKey")`), with the expression quoted the way
//! AWS quotes one — without the anchors a whole-value expression wraps it in
//! (`service_common::validation::unanchored`).
//!
//! The KEY itself is judged by the framework's own constraint walk, over a restated member
//! schema carrying those constraints ([`PARAMETER_KEY_SCHEMA`]) — one regex engine and one
//! length comparison for the whole tree — rather than by a character walk written beside it.
//! The expression that walk is given is the model's written out as the CLASSES it names
//! ([`PARAMETER_KEY_ASCII_PATTERN`]): `\w` in the dialect this API's expressions are written
//! in is the ASCII word class, which the engine behind that walk reads as the UNICODE one, so
//! a key carrying a letter outside ASCII would otherwise be admitted where the API refuses
//! it. What a refusal QUOTES stays the model's own text.

use ::std::collections::HashMap;
use ::std::sync::LazyLock;

use crate::ops::types::ValidationException;

/// The member a test's parameter map arrives on, as the API spells it — the member a clause
/// about one of its keys names (`CreateTest$parameters`, `UpdateTest$parameters`).
const PARAMETERS_MEMBER: &str = "parameters";

/// The shortest a parameter key is, from the key shape's own `@length`
/// (`smithy_query(query="shape", shape="ParameterKey")`).
const PARAMETER_KEY_MIN_LENGTH: i64 = 1;

/// The longest one is, from that same `@length`.
const PARAMETER_KEY_MAX_LENGTH: i64 = 256;

/// The expression a parameter key has to match, as that shape's `@pattern` writes it — the
/// text a refusal quotes.
const PARAMETER_KEY_PATTERN: &str = r"^[\w.-]+$";

/// That same expression with its word class written out: the characters `\w` names in the
/// dialect this API's expressions are written in — ASCII letters, ASCII digits and the
/// underscore — which is what a key is CHECKED against ([`is_parameter_key`]). The engine
/// behind the framework's constraint walk reads `\w` as the Unicode word class, so a key
/// carrying a letter outside ASCII is admitted by the model's own text and refused by this
/// one, which is the refusal the API itself answers.
const PARAMETER_KEY_ASCII_PATTERN: &str = r"^[A-Za-z0-9_.-]+$";

/// [`PARAMETER_KEY_MIN_LENGTH`], [`PARAMETER_KEY_MAX_LENGTH`] and
/// [`PARAMETER_KEY_ASCII_PATTERN`] as the framework's constraint walk reads them.
static PARAMETER_KEY_TRAITS: LazyLock<::aws_smithy_schema::TraitMap> = LazyLock::new(|| {
    let mut traits = ::aws_smithy_schema::TraitMap::new();
    traits.insert(Box::new(
        ::aws_smithy_schema_server::constraints::PatternTrait::new(PARAMETER_KEY_ASCII_PATTERN),
    ));
    traits.insert(Box::new(
        ::aws_smithy_schema_server::constraints::LengthTrait::new(
            Some(PARAMETER_KEY_MIN_LENGTH),
            Some(PARAMETER_KEY_MAX_LENGTH),
        ),
    ));
    traits
});

/// The key leaf of a `TestParameters` map, as a string member carrying that shape's own
/// constraints — what the framework's constraint walk judges one key against.
static PARAMETER_KEY_SCHEMA: LazyLock<::aws_smithy_schema::Schema> = LazyLock::new(|| {
    ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.resiliencehubv2#TestParameters$key",
            "com.amazonaws.resiliencehubv2",
            PARAMETERS_MEMBER,
        ),
        ::aws_smithy_schema::ShapeType::String,
        PARAMETERS_MEMBER,
        0,
    )
    .with_traits(&PARAMETER_KEY_TRAITS)
});

/// The refusal a `parameters` map carrying a key outside the key shape's own constraints is
/// answered with, or `None` when every key it carries is within them.
///
/// `parameters` is the map as the request stated it — `None` for a request that states no
/// parameter map at all, which carries no key to judge.
pub fn parameter_key_rejection(
    parameters: Option<&HashMap<String, Vec<String>>>,
) -> Option<ValidationException> {
    let keys = parameters?.keys();
    // One clause names the MAP and what a key of it has to satisfy, so the first key outside
    // those constraints refuses the request and a second one adds nothing to the message.
    keys.filter(|key| !is_parameter_key(key))
        .map(|_| ValidationException {
            message: parameter_key_refusal_message(),
            reason: None,
            field_list: None,
        })
        .next()
}

/// Whether `key` satisfies every constraint the key shape declares, judged by the framework's
/// own constraint walk.
fn is_parameter_key(key: &str) -> bool {
    use ::aws_smithy_schema::serde::ShapeSerializer as _;

    let mut validator = ::aws_smithy_schema_server::constraints::ValidatingSerializer::new();
    // Infallible: the validator accumulates violations instead of failing.
    let _ = validator.write_string(&PARAMETER_KEY_SCHEMA, key);
    validator.into_violations().is_empty()
}

/// The message such a refusal states: the counted envelope over one clause naming the map
/// member and, inside it, each requirement a key of that map has to satisfy.
fn parameter_key_refusal_message() -> String {
    ::service_common::validation_message::map_key_refusal(
        PARAMETERS_MEMBER,
        PARAMETER_KEY_MIN_LENGTH,
        PARAMETER_KEY_MAX_LENGTH,
        &::service_common::validation::unanchored(PARAMETER_KEY_PATTERN),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key is accepted exactly when it satisfies the key shape's own `@length` and
    /// `@pattern` — the rows span each published bound, one character past it, and the
    /// characters the expression does and does not admit.
    #[test]
    fn a_parameter_key_is_judged_by_its_modelled_shape() {
        let longest = "k".repeat(PARAMETER_KEY_MAX_LENGTH as usize);
        let over_long = "k".repeat(PARAMETER_KEY_MAX_LENGTH as usize + 1);
        let shortest = "k".repeat(PARAMETER_KEY_MIN_LENGTH as usize);
        // (case, the key a request carried, whether the shape admits it)
        let rows: [(&str, String, bool); 12] = [
            ("a key at the length minimum", shortest, true),
            ("a key at the length maximum", longest, true),
            ("a key one character past it", over_long, false),
            ("a key one character below the minimum", String::new(), false),
            ("word characters, a dot and a hyphen", "a.b-c_1".to_string(), true),
            ("a digit", "9".to_string(), true),
            ("a space inside the key", "two words".to_string(), false),
            ("a slash", "a/b".to_string(), false),
            ("a colon", "a:b".to_string(), false),
            ("a plus sign", "a+b".to_string(), false),
            (
                "a letter outside the ASCII word class",
                "a\u{e9}b".to_string(),
                false,
            ),
            (
                "a digit outside it",
                "a\u{0661}b".to_string(),
                false,
            ),
        ];
        for (case, key, expected) in rows {
            let admitted = is_parameter_key(&key);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected {expected:?} for a key of {} character(s), got \
                 {admitted:?}",
                key.chars().count()
            );
        }
    }

    /// One row of the refusal table: why it is here, the parameter map a request carried, and
    /// whether that map is refused.
    type MapRow = (&'static str, Option<HashMap<String, Vec<String>>>, bool);

    /// RULE: the refusal names the map member and every requirement a key of it has to
    /// satisfy, and nothing of the key that was sent — whichever key broke which requirement.
    #[test]
    fn the_refusal_states_what_a_key_has_to_satisfy() {
        let expected = "1 validation error detected: Value at 'parameters' failed to satisfy \
                        constraint: Map keys must satisfy constraint: [Member must have length \
                        less than or equal to 256, Member must have length greater than or \
                        equal to 1, Member must satisfy regular expression pattern: [\\w.-]+]";
        let rows: [MapRow; 5] = [
            ("no parameter map at all", None, false),
            ("an empty parameter map", Some(HashMap::new()), false),
            (
                "a key the shape admits",
                Some(HashMap::from([("region".to_string(), vec![])])),
                false,
            ),
            (
                "a key outside the expression",
                Some(HashMap::from([("two words".to_string(), vec![])])),
                true,
            ),
            (
                "a key past the length maximum",
                Some(HashMap::from([(
                    "k".repeat(PARAMETER_KEY_MAX_LENGTH as usize + 1),
                    vec![],
                )])),
                true,
            ),
        ];
        for (case, parameters, refused) in rows {
            let stated = parameter_key_rejection(parameters.as_ref());
            assert_eq!(
                stated.is_some(),
                refused,
                "case {case:?}: expected refused={refused:?}, got {stated:?}"
            );
            let Some(stated) = stated else {
                continue;
            };
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }
}
