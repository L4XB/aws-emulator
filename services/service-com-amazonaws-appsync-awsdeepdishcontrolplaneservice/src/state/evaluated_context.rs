// SPDX-License-Identifier: CC0-1.0

//! WHAT a `context` an evaluating operation was handed STATES, and WHY one that is not JSON
//! is not JSON, as the operation REPORTS it.
//!
//! `EvaluateCode` "evaluates the given code and returns the response", whose `error` member
//! is "the payload of the response error" — so a context the service could not read is an
//! outcome of the call rather than a refusal of it: the call is served (200) and the
//! parser's own diagnosis of the document is what the `error` payload carries, exactly as a
//! diagnostic of the submitted CODE is (`crate::state::code_diagnostics`). That is what a
//! caller debugging a template needs: the refusal says only that something was wrong,
//! where the diagnosis says what stopped the parse and where.
//!
//! The readings are the shared ones (`::service_common::json_parse_fault`), which every
//! service that reports a JSON parser's diagnostic takes them from, so two services handed
//! the same document cannot disagree about where it went wrong. Only the SENTENCE around
//! them is stated here. The source of each location clause is reported as REDACTED: the
//! submitted document is not echoed back into the answer.
//!
//! WHICH value a document states is [`stated_context`], the one reading of a `context`
//! document both halves of the sandbox take: the member's `@pattern` admits every character,
//! so neither the whitespace framing a document nor anything past the one value it states
//! puts a request outside the modelled input space.

use ::service_common::json_parse_fault as fault;

/// The diagnosis of a `context` that is not JSON, or `None` for one that parses — whatever
/// the document then describes, which is a question about the context's SHAPE
/// (`crate::state::mock_context`) rather than about the parse.
pub fn unreadable_context(context: &str) -> Option<String> {
    let error = ::serde_json::from_str::<::serde_json::Value>(context).err()?;
    Some(diagnosis(context, &error))
}

/// What a `context` document STATES, as the reader of one answers.
#[derive(Debug, Clone)]
pub enum StatedContext {
    /// The one value the document states.
    Stated(::serde_json::Value),
    /// NO value at all: the document is whitespace from end to end, so there is nothing in
    /// it a context could be read out of.
    Nothing,
    /// A value that is not JSON, as the parse diagnoses it ([`unreadable_context`]).
    Unreadable(String),
}

/// The value a sandbox evaluation's `context` document states, read the way the service
/// reads one.
///
/// Two readings the member's own form asks for, both of them outside what a strict
/// whole-document parse admits, and both of them inside `Context`'s `@pattern` `^[\s\S]*$`
/// — which "admits every character", so neither an exotic space nor a character past the
/// document's one value puts a request outside the modelled input space:
///
/// * the document is read from its first non-whitespace character to its last, so any
///   whitespace framing it — a line separator, a no-break or an ideographic space among them
///   — is no part of the value it states;
/// * only the FIRST value is read, and whatever follows that value is ignored, so a document
///   that carries something past the context it states still states that context.
///
/// A document every character of which is whitespace states no value at all, which is
/// [`StatedContext::Nothing`] rather than a parse fault: there is no malformed value in it
/// to diagnose. A document whose first value IS malformed is diagnosed against the whole
/// submitted document, so the position each clause reports is a position in what the caller
/// sent.
#[must_use]
pub fn stated_context(context: &str) -> StatedContext {
    let document = context.trim();
    if document.is_empty() {
        return StatedContext::Nothing;
    }
    match ::serde_json::Deserializer::from_str(document)
        .into_iter::<::serde_json::Value>()
        .next()
    {
        Some(Ok(stated)) => StatedContext::Stated(stated),
        // The first value of the trimmed document is malformed, so the whole document's own
        // parse refuses it too and has the diagnosis; a document that reads as nothing at
        // all was answered above.
        _ => unreadable_context(context).map_or(StatedContext::Nothing, StatedContext::Unreadable),
    }
}

/// The whole diagnostic for a context the parse `error` refused: the fault, the start marker
/// of a container the document left open, and the position the parse ended at.
///
/// `error` is the parse that refused `context`: call this where that parse failed, and
/// nowhere else.
///
/// A bare word where a VALUE belongs is named WHOLE, at the position just PAST it (every
/// character of the word was read before it could be judged); every other fault names the
/// character, or the end of the input, the parse stopped on, at the position the parse
/// itself reports.
fn diagnosis(context: &str, error: &::serde_json::Error) -> String {
    let (reading, line, column) = match fault::unrecognized_token(context, error) {
        Some((word, line, column)) => (
            format!(
                "Unrecognized token '{word}': was expecting ({})",
                fault::VALUE_CLASSES
            ),
            line,
            column + word.chars().count(),
        ),
        None => {
            let (line, column) = fault::stopped_at(context, error);
            (fault::unexpected_input(context, error), line, column)
        }
    };
    // A document that ran out of input inside a collection reports where that collection
    // OPENED as well, which is what says which brace was left unmatched.
    let framed = match fault::unclosed_container_start(context, error) {
        Some((marker_line, marker_column)) => format!(
            "{reading} (start marker at {})",
            fault::location_clause(fault::REDACTED_SOURCE, marker_line, marker_column)
        ),
        None => reading,
    };
    format!("{framed}{}", fault::source_location(line, column))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `context` document is read as ONE value — whitespace of any kind framing it is
    /// no part of that value, and whatever follows it is ignored — while a document that is
    /// whitespace from end to end states no value at all and one whose value is malformed
    /// states the parse's own diagnosis.
    ///
    /// The rows differ along what the rule generalises over: which whitespace frames the
    /// document (an ordinary blank line, a line separator, a paragraph separator, a next
    /// line, a form feed, a no-break space, an ideographic space), what follows the value
    /// (nothing, a second document, text), the kind of value stated (a map, a list, a
    /// scalar), and — for a document stating nothing — which whitespace it is made of.
    #[test]
    fn a_context_document_states_one_value_however_it_is_framed() {
        // Every character used as whitespace here is inside `Context`'s `@pattern`
        // `^[\s\S]*$` (`smithy_query(query="shape", shape="Context")`), which admits every
        // character.
        let stated: &[(&str, &str, &str)] = &[
            ("a map with no framing", "{\"n\":1}", r#"{"n":1}"#),
            ("a map framed by blank lines", "\n {\"n\":1} \n", r#"{"n":1}"#),
            (
                "a map closed by a line separator",
                "{\"n\":1}\u{2028}",
                r#"{"n":1}"#,
            ),
            (
                "a map opened by a paragraph separator",
                "\u{2029}{\"n\":1}",
                r#"{"n":1}"#,
            ),
            (
                "a map framed by no-break spaces",
                "\u{a0}{\"n\":1}\u{a0}",
                r#"{"n":1}"#,
            ),
            (
                "a map framed by ideographic spaces",
                "\u{3000}{\"n\":1}\u{3000}",
                r#"{"n":1}"#,
            ),
            (
                "a map closed by a next line and a form feed",
                "{\"n\":1}\u{85}\u{c}",
                r#"{"n":1}"#,
            ),
            (
                "a map followed by a second document",
                "{\"n\":1}\n{\"n\":2}",
                r#"{"n":1}"#,
            ),
            (
                "a map followed by text",
                "{\"n\":1}\u{2028}not a document",
                r#"{"n":1}"#,
            ),
            ("a list", "[1, 2]", "[1,2]"),
            ("a scalar", " 12 ", "12"),
        ];
        for (case, document, expected) in stated {
            let read = stated_context(document);
            let StatedContext::Stated(value) = &read else {
                panic!("case {case:?}: expected the one value the document states, got {read:?}");
            };
            assert_eq!(
                value.to_string(),
                *expected,
                "case {case:?}: expected {expected:?}, got {value}"
            );
        }

        for (case, document) in [
            ("two spaces", "  "),
            ("two newlines", "\n\n"),
            ("a tab and a newline", "\t\n"),
            ("blank lines spanning three lines", "\n \n "),
            ("two line separators", "\u{2028}\u{2028}"),
            ("a paragraph separator and a newline", "\u{2029}\n"),
            ("two no-break spaces", "\u{a0}\u{a0}"),
            ("a form feed and a space", "\u{c} "),
            ("two ideographic spaces", "\u{3000}\u{3000}"),
        ] {
            let read = stated_context(document);
            assert!(
                matches!(read, StatedContext::Nothing),
                "case {case:?}: expected a document stating no value at all, got {read:?}"
            );
        }

        for (case, document, opening) in [
            ("a bare word", "not json", "Unrecognized token 'not'"),
            (
                "a word where a member name belongs",
                "{\n  oops\n}",
                "Unexpected character ('o' (code 111))",
            ),
            (
                "a map left open",
                "{\"n\":1",
                "Unexpected end-of-input: expected close marker for Object",
            ),
        ] {
            let read = stated_context(document);
            let StatedContext::Unreadable(diagnosis) = &read else {
                panic!("case {case:?}: expected the parse's own diagnosis, got {read:?}");
            };
            assert!(
                diagnosis.starts_with(opening),
                "case {case:?}: expected the diagnosis to open with {opening:?}, got \
                 {diagnosis:?}"
            );
        }
    }

    /// RULE: a context that is not JSON reads as the fault the parse stopped on, at the
    /// position it stopped — the position just PAST an unrecognised word — and a context
    /// that IS JSON carries no fault here at all, whatever it describes.
    ///
    /// The rows differ along the class of fault (a bare word, a word a literal starts like,
    /// a character no value begins, an unquoted member name, a collection left open), where
    /// in the document the fault sits, and which LINE it is on.
    #[test]
    fn a_context_that_is_not_json_reads_as_the_fault_the_parse_stopped_on() {
        let redacted = fault::REDACTED_SOURCE;
        let classes = fault::VALUE_CLASSES;
        let rows: &[(&str, &str, Option<String>)] = &[
            ("an empty resolver context", "{}", None),
            (
                "a context carrying arguments",
                r#"{"arguments":{"n":1}}"#,
                None,
            ),
            ("a document that is JSON but not a map", "[1]", None),
            (
                "a bare word where a value belongs",
                "arguments are not json",
                Some(format!(
                    "Unrecognized token 'arguments': was expecting ({classes})\n at [Source: \
                     {redacted}; line: 1, column: 10]"
                )),
            ),
            (
                "a bare word a literal starts like",
                "not json",
                Some(format!(
                    "Unrecognized token 'not': was expecting ({classes})\n at [Source: \
                     {redacted}; line: 1, column: 4]"
                )),
            ),
            (
                "a word on the second line of the document",
                "{\n  oops\n}",
                Some(format!(
                    "Unexpected character ('o' (code 111)): was expecting double-quote to start \
                     field name\n at [Source: {redacted}; line: 2, column: 3]"
                )),
            ),
        ];
        for (case, context, expected) in rows {
            let read = unreadable_context(context);
            assert_eq!(
                read.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected the parse's own diagnosis, got {read:?}"
            );
        }
    }

    /// RULE's position half: the word a diagnosis names is the WHOLE word, and the position
    /// it reports is one past that word — so a longer word moves the column by its own
    /// length and by nothing else.
    #[test]
    fn the_reported_position_is_one_past_the_unrecognised_word() {
        for word in ["a", "ab", "arguments", "argumentsAndMore"] {
            let read = unreadable_context(word).unwrap_or_default();
            let expected = format!(
                "Unrecognized token '{word}': was expecting ({})\n at [Source: {}; line: 1, \
                 column: {}]",
                fault::VALUE_CLASSES,
                fault::REDACTED_SOURCE,
                word.chars().count() + 1
            );
            assert_eq!(
                read, expected,
                "case {word:?}: expected the position one past the word, got {read:?}"
            );
        }
    }
}
