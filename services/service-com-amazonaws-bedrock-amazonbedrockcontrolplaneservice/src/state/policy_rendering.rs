// SPDX-License-Identifier: CC0-1.0

//! RENDERING one rule of an Automated Reasoning policy: the two forms a published rule states
//! its logic in — the formal expression laid out, and that same logic in words.
//!
//! One file per concern of this service's store: the READING of a rule's text and the worlds it
//! admits live in [`super::policy_logic`], what a build makes of those worlds lives in
//! [`super::policy_scenarios`], and how a completed build PUBLISHES a definition lives with the
//! rest of its result assets ([`super::build_result_assets`]). Here is only the rendering.
//!
//! A rule states its logic twice: `expression` is "the formal logic expression of the rule" and
//! `alternateExpression` "the human-readable form of the rule expression, often in natural
//! language or simplified notation"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`). They are two
//! DIFFERENT renderings of one condition, so neither is a copy of the other: the formal one is
//! the S-expression laid out over as many lines as its nesting has ([`rule_expression_layout`]),
//! the human-readable one the sentence that condition reads as ([`rule_expression_in_words`]).
//!
//! Both are read off the rule's own text with [`super::read_expression`], so a text this service
//! does not read as one S-expression — infix notation, an operator nothing here defines,
//! arithmetic inside an operand — is rendered by NEITHER of them: the answer is then `None` and
//! the rule's own text stands as written, rather than a sentence about logic nothing read.

use super::policy_logic::{read_expression, Term};

/// The longest rendering either member admits: `@length(max: 2048)` on both
/// `AutomatedReasoningPolicyDefinitionRuleExpression` and
/// `AutomatedReasoningPolicyDefinitionRuleAlternateExpression`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`), so a
/// rendering longer than this is not one the member carries and the text it was made from
/// stands instead.
const MAX_RENDERED_CHARS: usize = 2048;

/// How far one level of nesting is indented in the formal layout.
const INDENT: usize = 4;

/// `expression` laid out as the formal logic it is: every operand of a group that nests another
/// group begins its own line, indented one level deeper than the operator's own line, and a
/// group whose operands are all bare words stays on one line.
///
/// `None` where the text is not one S-expression this service reads ([`read_expression`]), where
/// it carries a quoted literal — whose quoting the reading does not keep, so re-stating it would
/// state a different literal — or where the layout is longer than the member admits
/// ([`MAX_RENDERED_CHARS`]). The rule's text then stands exactly as it was written.
///
/// The layout is a function of the expression's STRUCTURE alone, so laying out an expression
/// already laid out this way reproduces it: whitespace is not part of what the reading sees.
#[must_use]
pub fn rule_expression_layout(expression: &str) -> Option<String> {
    if expression.contains('"') {
        return None;
    }
    let term = read_expression(expression)?;
    let laid_out = laid_out(&term, 0);
    (laid_out.chars().count() <= MAX_RENDERED_CHARS).then_some(laid_out)
}

/// `term` laid out at `indent`, the column its own first line already stands at.
///
/// The recursion is bounded by the reading that produced `term`: `read_expression` admits no
/// expression nested deeper than `MAX_EXPRESSION_DEPTH`, so a caller cannot make this walk
/// deeper than that however it writes its rule. A group with no operator at all is laid out as
/// the text it is rather than taken apart, so no element of it is ever reached for.
fn laid_out(term: &Term, indent: usize) -> String {
    let Term::Group(terms) = term else {
        return one_line(term);
    };
    let Some((operator, operands)) = terms.split_first() else {
        return one_line(term);
    };
    // A group whose every operand is a bare word states one short condition, so it reads on one
    // line; one that nests another group is what the layout exists for.
    if !operands.iter().any(|operand| matches!(operand, Term::Group(_))) {
        return one_line(term);
    }
    let inner = indent + INDENT;
    let mut rendered = String::from("(");
    rendered.push_str(&one_line(operator));
    for (at, operand) in operands.iter().enumerate() {
        if at == 0 {
            rendered.push(' ');
        } else {
            rendered.push('\n');
            rendered.push_str(&" ".repeat(inner));
        }
        rendered.push_str(&laid_out(operand, inner));
    }
    rendered.push(')');
    rendered
}

/// `term` on ONE line: a bare word as itself, a group as its operator and operands separated by
/// single spaces.
fn one_line(term: &Term) -> String {
    match term {
        Term::Atom(word) => word.clone(),
        Term::Group(terms) => {
            let rendered: Vec<String> = terms.iter().map(one_line).collect();
            format!("({})", rendered.join(" "))
        }
    }
}

/// `expression` as the sentence its condition reads as — the human-readable form of the rule.
///
/// `None` where the text is not one S-expression this service reads, where it states a condition
/// over an operator or an operand this rendering has no words for, or where the sentence is
/// longer than the member admits ([`MAX_RENDERED_CHARS`]).
#[must_use]
pub fn rule_expression_in_words(expression: &str) -> Option<String> {
    let term = read_expression(expression)?;
    let sentence = condition_in_words(&term)?;
    (sentence.chars().count() <= MAX_RENDERED_CHARS).then_some(sentence)
}

/// The condition `term` states, in words.
///
/// Each connective of the fragment reads as the English that connective is: a bare concept as
/// the concept HOLDING, an implication as the `if … , then …` the rule shape itself is stated as
/// ("rules can be expressed as if-then statements that define logical constraints",
/// `smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`), a conjunction
/// and a disjunction as their operands joined, and a comparison as the relation it compares by.
fn condition_in_words(term: &Term) -> Option<String> {
    match term {
        // A bare concept in a condition position states that the concept holds.
        Term::Atom(word) => Some(format!("{word} is true")),
        Term::Group(terms) => {
            let Some(Term::Atom(operator)) = terms.first() else {
                return None;
            };
            let operands = &terms[1..];
            match (operator.to_lowercase().as_str(), operands.len()) {
                ("not", 1) => negation_in_words(&operands[0]),
                ("and", count) if count >= 2 => Some(joined(operands, " and ")?),
                ("or", count) if count >= 2 => Some(joined(operands, " or ")?),
                ("=>" | "implies", count) if count >= 2 => {
                    let (consequent, premises) = operands.split_last()?;
                    Some(format!(
                        "if {}, then {}",
                        joined(premises, " and ")?,
                        condition_in_words(consequent)?
                    ))
                }
                ("iff" | "<=>", 2) => Some(format!(
                    "{} if and only if {}",
                    condition_in_words(&operands[0])?,
                    condition_in_words(&operands[1])?
                )),
                ("=", 2) => equality_in_words(&operands[0], &operands[1]),
                ("distinct", 2) => Some(format!(
                    "{} is not equal to {}",
                    value_in_words(&operands[0])?,
                    value_in_words(&operands[1])?
                )),
                (">=", 2) => Some(relation_in_words(operands, "is at least")?),
                ("<=", 2) => Some(relation_in_words(operands, "is at most")?),
                (">", 2) => Some(relation_in_words(operands, "is greater than")?),
                ("<", 2) => Some(relation_in_words(operands, "is less than")?),
                _ => None,
            }
        }
    }
}

/// The conditions `terms` state, joined by `conjunction`.
fn joined(terms: &[Term], conjunction: &str) -> Option<String> {
    let stated: Vec<String> = terms
        .iter()
        .map(condition_in_words)
        .collect::<Option<Vec<String>>>()?;
    Some(stated.join(conjunction))
}

/// The NEGATIONS of the conditions `terms` state, joined by `conjunction`.
fn negations(terms: &[Term], conjunction: &str) -> Option<String> {
    let stated: Vec<String> = terms
        .iter()
        .map(negation_in_words)
        .collect::<Option<Vec<String>>>()?;
    Some(stated.join(conjunction))
}

/// A comparison of two operands, in words: the left-hand value, the relation and the right-hand
/// value.
fn relation_in_words(operands: &[Term], relation: &str) -> Option<String> {
    Some(format!(
        "{} {relation} {}",
        value_in_words(&operands[0])?,
        value_in_words(&operands[1])?
    ))
}

/// An equality in words: a concept compared against a TRUTH reads as that concept taking it,
/// since "x is true" is how a truth value is stated in words, and every other equality reads as
/// the two values being one.
fn equality_in_words(left: &Term, right: &Term) -> Option<String> {
    if let Some(truth) = truth_literal(right) {
        return Some(format!("{} is {truth}", value_in_words(left)?));
    }
    if let Some(truth) = truth_literal(left) {
        return Some(format!("{} is {truth}", value_in_words(right)?));
    }
    Some(format!(
        "{} is equal to {}",
        value_in_words(left)?,
        value_in_words(right)?
    ))
}

/// The NEGATION of the condition `term` states, in words: the relation it compares by turned
/// over, so a negated rule reads as the condition it rules out rather than as a sentence about a
/// sentence.
fn negation_in_words(term: &Term) -> Option<String> {
    match term {
        Term::Atom(word) => Some(format!("{word} is false")),
        Term::Group(terms) => {
            let Some(Term::Atom(operator)) = terms.first() else {
                return None;
            };
            let operands = &terms[1..];
            match (operator.to_lowercase().as_str(), operands.len()) {
                ("not", 1) => condition_in_words(&operands[0]),
                // A negated conjunction holds where one of its operands fails, and a negated
                // disjunction where all of them do.
                ("and", count) if count >= 2 => Some(negations(operands, " or ")?),
                ("or", count) if count >= 2 => Some(negations(operands, " and ")?),
                ("=", 2) => match (
                    truth_literal(&operands[0]),
                    truth_literal(&operands[1]),
                ) {
                    (_, Some(truth)) => Some(format!(
                        "{} is {}",
                        value_in_words(&operands[0])?,
                        negated_truth(truth)
                    )),
                    (Some(truth), _) => Some(format!(
                        "{} is {}",
                        value_in_words(&operands[1])?,
                        negated_truth(truth)
                    )),
                    _ => Some(format!(
                        "{} is not equal to {}",
                        value_in_words(&operands[0])?,
                        value_in_words(&operands[1])?
                    )),
                },
                ("distinct", 2) => Some(format!(
                    "{} is equal to {}",
                    value_in_words(&operands[0])?,
                    value_in_words(&operands[1])?
                )),
                (">=", 2) => Some(relation_in_words(operands, "is less than")?),
                ("<=", 2) => Some(relation_in_words(operands, "is greater than")?),
                (">", 2) => Some(relation_in_words(operands, "is at most")?),
                ("<", 2) => Some(relation_in_words(operands, "is at least")?),
                _ => None,
            }
        }
    }
}

/// The words of a VALUE an operand denotes: a concept's name, a number, or a value of a custom
/// type, each as the rule spells it. A group states a condition rather than a value, so it has
/// no words here.
fn value_in_words(term: &Term) -> Option<String> {
    match term {
        Term::Atom(word) => Some(word.clone()),
        Term::Group(_) => None,
    }
}

/// The truth `term` literally states, where it states one — the two truth literals a rule's
/// expression may carry, read without regard to case as every other word of one is.
fn truth_literal(term: &Term) -> Option<&'static str> {
    let Term::Atom(word) = term else {
        return None;
    };
    match word.to_lowercase().as_str() {
        "true" => Some("true"),
        "false" => Some("false"),
        _ => None,
    }
}

/// The other truth.
fn negated_truth(truth: &str) -> &'static str {
    if truth == "true" {
        "false"
    } else {
        "true"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two renderings of one rule are two different readings of its logic: the formal layout
    /// breaks a nested operand onto its own line and the human-readable form is the sentence the
    /// condition reads as. The rows span the connectives and the comparisons of the fragment.
    #[test]
    fn a_rule_is_rendered_formally_and_in_words() {
        // Each row: the rule's expression as written, its formal layout, and its human-readable
        // form.
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "(=> attendeesOverFour (= bookedRoom LARGE))",
                "(=> attendeesOverFour\n    (= bookedRoom LARGE))",
                Some("if attendeesOverFour is true, then bookedRoom is equal to LARGE"),
            ),
            (
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                "(=> (>= nightsBooked 7)\n    breakfastIncluded)",
                Some("if nightsBooked is at least 7, then breakfastIncluded is true"),
            ),
            (
                "(>= nightsBooked 1)",
                "(>= nightsBooked 1)",
                Some("nightsBooked is at least 1"),
            ),
            (
                "(<= guestCount 4)",
                "(<= guestCount 4)",
                Some("guestCount is at most 4"),
            ),
            (
                "(> guestCount 4)",
                "(> guestCount 4)",
                Some("guestCount is greater than 4"),
            ),
            (
                "(< guestCount 4)",
                "(< guestCount 4)",
                Some("guestCount is less than 4"),
            ),
            (
                "(and (= isOverdue false) lateFeeCharged)",
                "(and (= isOverdue false)\n    lateFeeCharged)",
                Some("isOverdue is false and lateFeeCharged is true"),
            ),
            (
                "(or refundAllowed (= channel web))",
                "(or refundAllowed\n    (= channel web))",
                Some("refundAllowed is true or channel is equal to web"),
            ),
            (
                "(not refundAllowed)",
                "(not refundAllowed)",
                Some("refundAllowed is false"),
            ),
            (
                "(not (>= nightsBooked 7))",
                "(not (>= nightsBooked 7))",
                Some("nightsBooked is less than 7"),
            ),
            (
                "(not (= bookedRoom LARGE))",
                "(not (= bookedRoom LARGE))",
                Some("bookedRoom is not equal to LARGE"),
            ),
            (
                "(iff refundAllowed (= channel web))",
                "(iff refundAllowed\n    (= channel web))",
                Some("refundAllowed is true if and only if channel is equal to web"),
            ),
            (
                "(distinct bookedRoom LARGE)",
                "(distinct bookedRoom LARGE)",
                Some("bookedRoom is not equal to LARGE"),
            ),
            // Deeper nesting indents one level per group, and the first operand of a group
            // stays on the operator's own line.
            (
                "(=> (and attendeesOverFour (not cancelled)) (= bookedRoom LARGE))",
                "(=> (and attendeesOverFour\n        (not cancelled))\n    (= bookedRoom LARGE))",
                Some(
                    "if attendeesOverFour is true and cancelled is false, then bookedRoom is \
                     equal to LARGE",
                ),
            ),
            // A text this service does not read as one S-expression is rendered by neither form.
            ("days_since_receipt <= 30", "days_since_receipt <= 30", None),
            // An operator nothing here defines states a condition this rendering has no words
            // for, while the layout is a function of the structure alone.
            (
                "(mod (+ nightsBooked 1) 2)",
                "(mod (+ nightsBooked 1)\n    2)",
                None,
            ),
        ];

        for (expression, layout, words) in rows {
            let laid_out = rule_expression_layout(expression).unwrap_or_else(|| (*expression).to_string());
            assert_eq!(
                laid_out, *layout,
                "case {expression:?}: the formal layout must state the expression's nesting, \
                 got {laid_out:?}"
            );
            // Laying out a laid-out expression reproduces it: whitespace is not what the
            // reading sees.
            let again =
                rule_expression_layout(&laid_out).unwrap_or_else(|| laid_out.clone());
            assert_eq!(
                again, laid_out,
                "case {expression:?}: the layout must be the one a laid-out rule already has, \
                 got {again:?}"
            );
            let sentence = rule_expression_in_words(expression);
            assert_eq!(
                sentence.as_deref(),
                *words,
                "case {expression:?}: the human-readable form must read the condition in words, \
                 got {sentence:?}"
            );
        }
    }

    /// A rendering longer than the member admits is no rendering at all: the rule's own text
    /// stands rather than a value the member could not carry.
    #[test]
    fn a_rendering_longer_than_the_member_admits_is_not_made() {
        let wide: Vec<String> = (0..140).map(|at| format!("(= c{at:03} v{at:03})")).collect();
        let expression = format!("(and {})", wide.join(" "));
        assert!(
            expression.chars().count() <= MAX_RENDERED_CHARS,
            "the case must be an expression the member itself admits, got {} characters",
            expression.chars().count()
        );
        assert_eq!(
            rule_expression_layout(&expression),
            None,
            "a layout longer than the member admits must not be made"
        );
        assert_eq!(
            rule_expression_in_words(&expression),
            None,
            "a sentence longer than the member admits must not be made"
        );
    }
}
