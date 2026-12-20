// SPDX-License-Identifier: CC0-1.0

//! The conditions the engine under [`super`] reports in ITS OWN words that Athena's engine
//! publishes a class and a sentence for.
//!
//! Athena answers a statement it will not run with a message whose first token is the failure
//! CLASS (`INVALID_FUNCTION_ARGUMENT: …`), and a client branches on that class rather than on
//! the prose after it. The engine under [`super`] (SQLite) words the same conditions in its
//! own diagnostics, which carry no class at all — so a statement both engines refuse for the
//! same reason reached a caller with a sentence of no published class, and a client could not
//! tell which kind of failure it was.
//!
//! Each row below is ONE such condition: the diagnostic the engine writes for it, and the
//! class and sentence Athena reports it in. Nothing else about a failure changes — the
//! category and the error type a restated message carries follow from its class, exactly as
//! they do for a refusal one of this crate's own readings raised
//! (`super::REFUSAL_CLASSES`) — and a diagnostic no row names is reported as the engine
//! wrote it.

/// The conditions this module restates: the engine's own diagnostic, and the whole message
/// Athena answers that condition with.
///
/// The diagnostic is matched WHOLE rather than searched for inside a longer message: these are
/// the engine's complete sentences for the condition, and a message that merely contains one
/// is a different failure that mentions it.
const RESTATED_DIAGNOSTICS: &[(&str, &str)] = &[(
    // The engine's diagnostic for a `LIKE … ESCAPE <text>` whose escape is not one character.
    "ESCAPE expression must be a single character",
    // Athena's own: an ESCAPE is an ARGUMENT of the pattern match, so a value that is no
    // escape at all belongs to the class of an argument a reading cannot take, and the
    // sentence is Athena's wholly fixed one for it.
    "INVALID_FUNCTION_ARGUMENT: Escape string must be a single character",
)];

/// How Athena states the condition `message` reports, where this module restates it, and
/// `None` for a diagnostic no row names — which is reported as the engine wrote it.
pub(super) fn restated(message: &str) -> Option<&'static str> {
    RESTATED_DIAGNOSTICS
        .iter()
        .find(|(diagnostic, _)| *diagnostic == message.trim())
        .map(|(_, stated)| *stated)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a diagnostic this module names is restated in Athena's own class and sentence,
    /// and every other message is left exactly as the engine wrote it.
    ///
    /// The rows span what the rule generalises over: the diagnostic itself, the same
    /// diagnostic with the surrounding whitespace an engine message can carry, a message that
    /// only CONTAINS it, a message of another condition, and an empty one.
    #[test]
    fn only_a_diagnostic_this_module_names_is_restated() {
        // (case, the engine's message, what this module states for it)
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "the diagnostic itself",
                RESTATED_DIAGNOSTICS[0].0.to_string(),
                Some(RESTATED_DIAGNOSTICS[0].1),
            ),
            (
                "the same diagnostic with surrounding whitespace",
                format!("  {}\n", RESTATED_DIAGNOSTICS[0].0),
                Some(RESTATED_DIAGNOSTICS[0].1),
            ),
            (
                "a message that only contains it",
                format!("near \"{}\": syntax error", RESTATED_DIAGNOSTICS[0].0),
                None,
            ),
            (
                "a message of another condition",
                "no such function: nosuchreading".to_string(),
                None,
            ),
            ("no message at all", String::new(), None),
        ];

        for (case, message, expected) in &rows {
            let actual = restated(message);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every message this module states opens with a class Athena publishes, so a
    /// restated failure carries that class's own category and error type rather than the
    /// generic user-error pair.
    #[test]
    fn every_restated_message_opens_with_a_published_class() {
        for (diagnostic, stated) in RESTATED_DIAGNOSTICS {
            let class = super::super::published_class(stated);
            assert!(
                class.is_some(),
                "case {diagnostic:?}: expected {stated:?} to open with a published class"
            );
        }
    }
}
