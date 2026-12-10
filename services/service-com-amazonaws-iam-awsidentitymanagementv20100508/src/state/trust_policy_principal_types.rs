// SPDX-License-Identifier: CC0-1.0

//! Whether a policy document's `Principal`/`NotPrincipal` element is one the IAM policy
//! language can READ at all, and how IAM refuses one that is not.
//!
//! The clause this module holds sits one stage EARLIER than the principal clauses beside it
//! ([`super::trust_policy_principal_forms`], [`super::trust_policy_principals`],
//! [`super::trust_policy_identity_principals`]): those ask what a principal VALUE denotes,
//! and they can only be asked once the element has been read into principals at all. The
//! grammar of the element itself is fixed — "use the `Principal` element … to specify the
//! principal that is allowed or denied access to a resource", written either as the `"*"`
//! wildcard or as a map keyed by the principal TYPE, each type naming one string or an array
//! of them ("AWS JSON policy elements: Principal", IAM User Guide, whose type keys are the
//! tree's one list of them, `::service_common::iam_policy_principals::PRINCIPAL_TYPES`). An
//! element written any other way — keyed by a name that is no principal type, carrying a
//! value that is no string and no array of strings, or written as a scalar other than the
//! wildcard — describes no principal the parser can build, so the document is not a policy
//! it can read.
//!
//! IAM refuses such a write with the modelled `MalformedPolicyDocumentException` (awsQuery
//! code `MalformedPolicyDocument`, HTTP 400) and the PARSE-stage sentence of that error
//! class, which carries WHERE IN THE DOCUMENT the parser stopped
//! ([`policy_syntax_error_at`]) rather than any name or value out of it — recorded behaviour
//! for a trust-policy write whose principal element is keyed by a name the language does not
//! define. Nothing is stored: without this refusal the role is minted carrying a document no
//! policy engine can evaluate, every later assume of it fails somewhere else entirely, and
//! each read of the role republishes a document AWS would never have stored.
//!
//! The position is measured with the span-preserving JSON reader this crate already reads a
//! document's text with ([`super::statement_positions`]) rather than by searching the text,
//! so the value a position names is the value the walk rejected, and the row and column are
//! the ones every position of a policy document is counted in.
//!
//! The reading is shared by every operation that WRITES a role's trust policy — `CreateRole`,
//! `UpdateAssumeRolePolicy`, and `AcquireRole`, which renders one from a role template — so
//! one document is judged the same way whichever of them was handed it, and it is read BEFORE
//! anything is written.

use jsonc_parser::common::Ranged;

use crate::ops::types::Position;

#[allow(unused_imports)]
use super::*;

/// The document's AST as the span-preserving reader hands it back, aliased the way
/// [`super::statement_positions`] aliases it so the names cannot collide with a modelled
/// shape of `crate::ops::types`.
type JsonValue<'a> = jsonc_parser::ast::Value<'a>;

/// The wildcard an element may be written as instead of a map of principal types: "you can
/// specify `"Principal": "*"` … in a resource-based policy" to name every principal ("AWS
/// JSON policy elements: Principal"). It is the ONE scalar the element takes.
const EVERY_PRINCIPAL: &str = "*";

/// The element of a policy document that carries its statements, spelled as every reader of
/// one spells it.
const STATEMENT_ELEMENT: &str = "Statement";

/// How IAM words the PARSE-stage refusal of a policy document: the fixed sentence over the
/// POSITION the parser reached, which is the only variable part and comes from the submitted
/// document's own text.
///
/// It names nothing else of the document — no element, no key and no value — because at this
/// stage the parser has not read one: the document is text it could not turn into a policy.
/// That is what tells this refusal apart from the clauses that DID read the document and
/// report what they found in it ([`super::invalid_policy_principal`], which names the
/// principal type and the value).
#[must_use]
pub fn policy_syntax_error_at(position: &Position) -> String {
    let Position { line, column } = position;
    format!("Syntax error at position ({line},{column})")
}

/// Where the parser stops on a `document` whose `Principal`/`NotPrincipal` element is
/// written outside the element's grammar, or `None` when every such element of every
/// statement is one the parser can read.
///
/// The position reported is where the text of the unreadable VALUE begins — the value the
/// offending key names, which for a quoted value is its first character inside the quote:
/// that is the text the parser was reading when it stopped. The offending key is the
/// principal TYPE for a map entry outside the element's grammar, and the element itself for
/// an element that is no map and not the wildcard.
///
/// Every statement is read, in the order the document writes them, and both elements that
/// name principals, so where in the document the offending element sits does not change the
/// answer. The LAST `Statement` element wins when a document repeats the key, because that is
/// the value a JSON reader keeps — the same reading the spans take of one
/// ([`super::statement_positions`]). A `document` no reader admits reports nothing here: that
/// is the grammar's own clause ([`super::trust_policy_document_defect`]), which the
/// operations read first.
#[must_use]
pub fn unreadable_principal_element(document: &str) -> Option<Position> {
    let parsed = jsonc_parser::parse_to_ast(
        document,
        &jsonc_parser::CollectOptions::default(),
        &super::statement_positions::STRICT_JSON,
    )
    .ok()?;
    let Some(JsonValue::Object(policy)) = parsed.value else {
        return None;
    };
    let element = policy
        .properties
        .iter()
        .rfind(|property| property.name.as_str() == STATEMENT_ELEMENT)?;
    let statements: Vec<&JsonValue<'_>> = match &element.value {
        JsonValue::Array(entries) => entries.elements.iter().collect(),
        single => vec![single],
    };
    let offset = statements.into_iter().find_map(|statement| {
        let JsonValue::Object(elements) = statement else {
            return None;
        };
        ::service_common::iam_policy_principals::PRINCIPAL_STATEMENT_ELEMENTS
            .into_iter()
            .find_map(|named| {
                let property = elements
                    .properties
                    .iter()
                    .rfind(|property| property.name.as_str() == named)?;
                unreadable_value_start(&property.value)
            })
    })?;
    Some(super::statement_positions::position_at(document, offset))
}

/// The byte offset the parser stops at in one statement's principal element `named`, or
/// `None` when the element is one it can read: the wildcard, or a map of principal types each
/// naming one string or an array of them.
fn unreadable_value_start(named: &JsonValue<'_>) -> Option<usize> {
    match named {
        // The wildcard names every principal; any other scalar names none, and the parser
        // stops on the element's own value.
        JsonValue::StringLit(literal) => {
            (literal.value.as_ref() != EVERY_PRINCIPAL).then(|| text_start(named))
        }
        JsonValue::Object(types) => types.properties.iter().find_map(|entry| {
            let key = entry.name.as_str();
            let defined =
                ::service_common::iam_policy_principals::PRINCIPAL_TYPES.contains(&key);
            (!defined || !names_strings(&entry.value)).then(|| text_start(&entry.value))
        }),
        // A list, a number, a boolean or a null names no principal under any type.
        other => Some(text_start(other)),
    }
}

/// Whether a principal type's value is written as the type's values are: one string, or an
/// array of them.
fn names_strings(value: &JsonValue<'_>) -> bool {
    match value {
        JsonValue::StringLit(_) => true,
        JsonValue::Array(entries) => entries
            .elements
            .iter()
            .all(|entry| matches!(entry, JsonValue::StringLit(_))),
        _ => false,
    }
}

/// The byte offset the TEXT of `value` begins at: the first character of the value, which for
/// a quoted string is the one inside its opening quote, since the quote delimits the literal
/// rather than being part of the text the parser reads out of it.
fn text_start(value: &JsonValue<'_>) -> usize {
    let start = value.range().start;
    match value {
        JsonValue::StringLit(_) => start + JSON_STRING_DELIMITER.len_utf8(),
        _ => start,
    }
}

/// The character a JSON string literal is delimited by.
const JSON_STRING_DELIMITER: char = '"';

#[cfg(test)]
mod tests {
    use super::*;

    /// A trust policy whose single statement names `principal` as written (a JSON fragment,
    /// so a row can write the element any way at all).
    fn trust(principal: &str) -> String {
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":{principal},\"Action\":\"sts:AssumeRole\"}}]}}"
        )
    }

    /// RULE: a principal element written outside the element's grammar stops the parser, and
    /// one written as the wildcard or as a map of principal types naming strings does not.
    #[test]
    fn an_element_outside_the_grammar_stops_the_parser() {
        // The rows differ along what the rule generalises over: HOW the element misses the
        // grammar (an undefined type key, a value of the wrong JSON type, a scalar element,
        // a list element), which principal type it is written under, and the readable forms
        // each type takes.
        let rows: [(&str, String, bool); 14] = [
            (
                "a service principal under its own type",
                trust("{\"Service\":\"lambda.amazonaws.com\"}"),
                false,
            ),
            (
                "a list of accounts under the account type",
                trust("{\"AWS\":[\"210987654321\",\"123456789012\"]}"),
                false,
            ),
            (
                "several defined types at once",
                trust(
                    "{\"AWS\":\"210987654321\",\"Service\":[\"lambda.amazonaws.com\"],\
                     \"Federated\":\"accounts.google.com\",\"CanonicalUser\":\"abc\"}",
                ),
                false,
            ),
            (
                "the wildcard, which names every principal",
                trust("\"*\""),
                false,
            ),
            (
                "a statement naming no principal at all",
                "{\"Statement\":[{\"Effect\":\"Allow\",\"Action\":\"sts:AssumeRole\"}]}"
                    .to_string(),
                false,
            ),
            ("not a policy at all", "not a policy".to_string(), false),
            (
                "a document holding no statement element",
                "{\"Version\":\"2012-10-17\"}".to_string(),
                false,
            ),
            (
                "a type key the language does not define",
                trust("{\"Lambda\":\"lambda.amazonaws.com\"}"),
                true,
            ),
            (
                "another undefined type key, beside a defined one",
                trust("{\"Service\":\"lambda.amazonaws.com\",\"Account\":\"210987654321\"}"),
                true,
            ),
            (
                "a defined type miscased, which is not the key the language defines",
                trust("{\"service\":\"lambda.amazonaws.com\"}"),
                true,
            ),
            (
                "a defined type naming an object instead of a string",
                trust("{\"AWS\":{\"Id\":\"210987654321\"}}"),
                true,
            ),
            (
                "a defined type naming a number",
                trust("{\"AWS\":210987654321}"),
                true,
            ),
            (
                "a scalar element that is not the wildcard",
                trust("\"lambda.amazonaws.com\""),
                true,
            ),
            ("an element written as a list", trust("[\"210987654321\"]"), true),
        ];

        for (case, document, stops) in rows {
            let position = unreadable_principal_element(&document);
            assert_eq!(
                position.is_some(),
                stops,
                "case {case:?}: expected the parser to stop? {stops}, got {position:?} for \
                 {document}"
            );
        }
    }

    /// RULE, continued: the position reported is where the text of the unreadable value
    /// begins — the row and column every position of a policy document's text is counted in
    /// — and the refusal is the fixed sentence over it.
    #[test]
    fn the_position_is_where_the_unreadable_value_begins() {
        // One row per place the offending value can sit: a compact document, one carrying
        // whitespace between its tokens, one written over several lines, and a value that is
        // no quoted string at all. Each row states the TEXT the position must name, and the
        // expected row and column are counted over the document's own characters.
        let compact = trust("{\"Lambda\":\"lambda.amazonaws.com\"}");
        for (case, document, stops_at) in [
            ("the compact document", compact.clone(), "lambda.amazonaws.com\"}"),
            (
                "a document with a space after each colon",
                "{\"Statement\": [{\"Principal\": {\"Lambda\": \"lambda.amazonaws.com\"}}]}"
                    .to_string(),
                "lambda.amazonaws.com\"}",
            ),
            (
                "a document written over several lines",
                "{\n  \"Statement\": [\n    {\"Principal\": {\"Lambda\": \
                 \"lambda.amazonaws.com\"}}\n  ]\n}"
                    .to_string(),
                "lambda.amazonaws.com\"}",
            ),
            (
                "a value that is no quoted string",
                trust("{\"AWS\":210987654321}"),
                "210987654321}",
            ),
        ] {
            let offset = document
                .find(stops_at)
                .unwrap_or_else(|| panic!("case {case:?}: {document} must carry {stops_at:?}"));
            let read = &document[..offset];
            let expected_line = read.matches('\n').count() + 1;
            let expected_column = read
                .rsplit_once('\n')
                .map_or(read, |(_, last)| last)
                .chars()
                .count()
                + 1;
            let position = unreadable_principal_element(&document)
                .unwrap_or_else(|| panic!("case {case:?}: expected a position for {document}"));
            assert_eq!(
                (position.line as usize, position.column as usize),
                (expected_line, expected_column),
                "case {case:?}: expected ({expected_line},{expected_column}), got \
                 ({},{}) for {document}",
                position.line,
                position.column
            );
            let message = policy_syntax_error_at(&position);
            let expected = format!("Syntax error at position ({expected_line},{expected_column})");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE, continued: the element is read in every statement and under both elements that
    /// name principals, so the clause does not depend on where the document writes it.
    #[test]
    fn every_statement_and_both_elements_are_read() {
        for (case, document) in [
            (
                "the second statement names it",
                "{\"Statement\":[{\"Principal\":{\"AWS\":\"210987654321\"}},\
                 {\"Principal\":{\"Lambda\":\"lambda.amazonaws.com\"}}]}"
                    .to_string(),
            ),
            (
                "the complement element names it",
                "{\"Statement\":[{\"NotPrincipal\":{\"Lambda\":\"lambda.amazonaws.com\"}}]}"
                    .to_string(),
            ),
            (
                "the single statement object the grammar admits names it",
                "{\"Statement\":{\"Principal\":{\"Lambda\":\"lambda.amazonaws.com\"}}}"
                    .to_string(),
            ),
        ] {
            let position = unreadable_principal_element(&document);
            assert!(
                position.is_some(),
                "case {case:?}: expected the parser to stop, got {position:?} for {document}"
            );
        }
    }
}
