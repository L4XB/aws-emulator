// SPDX-License-Identifier: CC0-1.0

//! What a served harness turn can state because this emulator COMPUTED it from the
//! conversation the invocation carried.
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR, and nothing here pretends otherwise: none of
//! the text below is prose synthesised to look like inference. Every clause is a fact about
//! the conversation in front of the loop, obtained by doing the work the clause reports:
//!
//! * the VALUE of the arithmetic the instruction in force asks for, computed by the
//!   expression engine this workspace already runs formulas through (`evalexpr`) — both the
//!   arithmetic it STATES as an expression and the arithmetic it NAMES in words over the
//!   numbers it lists, so a turn asked to add two operands answers with the number the
//!   engine really evaluated, not with a constant and not with a value read back out of the
//!   request;
//! * what each TOOL the caller ran for a previous turn RETURNED, quoted from the
//!   `toolResult` blocks the conversation carries — the point of a tool round trip is that
//!   the next turn acts on the result, so a turn that says nothing about it leaves the
//!   exchange pointless.
//!
//! The clauses are handed to the generation stage of this emulator's inference plane
//! ([`super::harness_text_turn`]), which states them after the notice that no model ran and
//! admits each one only while the caller's generation ceiling still has room for it. A
//! conversation this emulator can compute nothing from adds no clause at all, so a client
//! is never told a value nothing computed.
//!
//! What a caller can make this cost is bounded in every direction: the instruction is
//! scanned up to [`MAX_SCANNED_INSTRUCTION_CHARS`], at most
//! [`MAX_EVALUATED_EXPRESSIONS`] expressions of at most [`MAX_EXPRESSION_CHARS`] each are
//! evaluated, and at most [`MAX_REPORTED_TOOL_RESULTS`] results of at most
//! [`MAX_QUOTED_RESULT_CHARS`] characters each are quoted.

use ::service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state as runtime_state;

use crate::ops::types::{
    HarnessContentBlock, HarnessMessage, HarnessToolResultBlock, HarnessToolResultContentBlock,
};

/// `HarnessToolUseStatus` for a tool call that produced the tool's own result (source:
/// `smithy_query(query="shape", shape="HarnessToolUseStatus")`, values `success | error`).
pub const HARNESS_TOOL_RESULT_STATUS_SUCCESS: &str = "success";

/// The most characters of the instruction in force one turn is scanned for arithmetic.
///
/// An EMULATOR bound, not an AWS one: the text of a content block carries no modelled
/// maximum, so without a ceiling one request would decide how much of this process's CPU a
/// scan spends.
pub const MAX_SCANNED_INSTRUCTION_CHARS: usize = 8 * 1024;

/// The most expressions one turn evaluates. The EMULATOR's bound, for the same reason.
pub const MAX_EVALUATED_EXPRESSIONS: usize = 4;

/// The most characters one evaluated expression is. The EMULATOR's bound: a longer run of
/// arithmetic is left unevaluated rather than handed to the engine.
pub const MAX_EXPRESSION_CHARS: usize = 128;

/// The most tool results one turn reports. The EMULATOR's bound, for the same reason.
pub const MAX_REPORTED_TOOL_RESULTS: usize = 8;

/// The most characters of ONE tool result a clause quotes. The EMULATOR's bound, so a large
/// result cannot grow the turn without limit.
pub const MAX_QUOTED_RESULT_CHARS: usize = 512;

/// The characters an arithmetic run is made of, beside the digits of its operands.
const EXPRESSION_PUNCTUATION: [char; 9] = ['.', '+', '-', '*', '/', '%', '^', '(', ')'];

/// The operators a run has to carry at least one of to be arithmetic a turn answers: a bare
/// number in prose (a parcel code, a quantity) asks for nothing to be computed.
const EXPRESSION_OPERATORS: [char; 6] = ['+', '-', '*', '/', '%', '^'];

/// The operations an instruction can NAME instead of stating in symbols, with the operator
/// each names: an instruction asking for the sum of the numbers it lists is asking for the
/// same thing as one stating them with a `+` between them. Matched as whole words of the
/// instruction, lower-cased.
///
/// There is no modelled list to take these from — the model says nothing about the content
/// of a harness turn's text — so they are the English names of the arithmetic the engine
/// below computes, and a word that is not among them names no operation rather than one
/// guessed at.
const NAMED_OPERATIONS: [(&str, char); 18] = [
    ("sum", '+'),
    ("summed", '+'),
    ("add", '+'),
    ("adds", '+'),
    ("added", '+'),
    ("adding", '+'),
    ("addition", '+'),
    ("plus", '+'),
    ("total", '+'),
    ("combined", '+'),
    ("difference", '-'),
    ("subtract", '-'),
    ("minus", '-'),
    ("product", '*'),
    ("multiply", '*'),
    ("multiplied", '*'),
    ("times", '*'),
    ("quotient", '/'),
];

/// The most numbers one named operation is applied to. The EMULATOR's bound, so the count
/// of numbers an instruction lists cannot decide how long the expression handed to the
/// engine is.
const MAX_NAMED_OPERANDS: usize = 16;

/// The most sentences of one instruction that are read for a named operation. The
/// EMULATOR's bound, for the same reason.
const MAX_SCANNED_SENTENCES: usize = 32;

/// The most candidate runs of one instruction that are handed to the engine. The EMULATOR's
/// bound: an instruction made of nothing but punctuation cannot decide how many evaluations
/// one turn attempts.
const MAX_SCANNED_RUNS: usize = 64;

/// What ends a sentence of an instruction: the operation an instruction names applies to
/// the numbers stated WITH it, so the numbers are taken from the sentence that names it.
const SENTENCE_ENDS: [char; 5] = ['.', '?', '!', '\n', ';'];

/// One result a tool the caller ran returned, as the conversation carries it.
#[derive(Debug, Clone)]
pub struct ReturnedToolResult {
    /// The tool request this result answers, as the caller addressed it.
    pub tool_use_id: String,
    /// How the call ended, as `HarnessToolUseStatus` spells it: the status the caller
    /// reported, and the status of a call that produced a result when it reported none.
    pub status: String,
    /// The result's own content, quoted up to [`MAX_QUOTED_RESULT_CHARS`] characters.
    pub text: String,
}

/// The results the conversation's LATEST turn hands back: one per `toolResult` block it
/// carries, in the order it carries them.
///
/// Only the latest turn counts. An earlier tool exchange in the same conversation is
/// finished business the loop already answered; the turn in front of the loop is the one
/// these results are for.
pub fn returned_tool_results(messages: &[HarnessMessage]) -> Vec<ReturnedToolResult> {
    let Some(latest) = messages.last() else {
        return Vec::new();
    };
    latest
        .content
        .iter()
        .filter_map(|block| match block {
            HarnessContentBlock::toolResult(result) => Some(result),
            _ => None,
        })
        .take(MAX_REPORTED_TOOL_RESULTS)
        .map(|result| ReturnedToolResult {
            tool_use_id: result.tool_use_id.clone(),
            status: result
                .status
                .clone()
                .filter(|status| !status.is_empty())
                .unwrap_or_else(|| HARNESS_TOOL_RESULT_STATUS_SUCCESS.to_string()),
            text: quoted_result(result),
        })
        .collect()
}

/// The clauses one served turn states because they were computed from the conversation:
/// the value of the arithmetic the instruction in force asks for, and what the tools the
/// caller ran returned.
///
/// Empty for a conversation nothing could be computed from, which is what keeps a turn from
/// stating a value nothing computed.
pub fn computed_answer_clauses(messages: &[HarnessMessage]) -> Vec<String> {
    let instruction = instruction_in_force(messages);
    let mut computed = evaluated_expressions(&instruction);
    if computed.is_empty() {
        computed = named_operations(&instruction);
    }
    let mut clauses: Vec<String> = computed
        .into_iter()
        .map(|(expression, value)| format!(" The expression {expression} evaluates to {value}."))
        .collect();
    for result in returned_tool_results(messages) {
        clauses.push(format!(
            " The tool call {} returned {}.",
            result.tool_use_id, result.text
        ));
    }
    clauses
}

/// Whether this conversation is one a turn can answer out of what the loop computed from
/// it, which is what decides whether the turn needs a TOOL at all
/// ([`super::tool_request_for_turn`]).
pub fn is_answerable_from_the_conversation(messages: &[HarnessMessage]) -> bool {
    !computed_answer_clauses(messages).is_empty()
}

/// The INSTRUCTION one turn answers: the text of the latest message of the conversation
/// that carries any, cut at [`MAX_SCANNED_INSTRUCTION_CHARS`] characters.
///
/// The latest message is not always the instruction: a turn handed a tool's result carries
/// `toolResult` blocks and no text of its own, and what it is still being asked for is the
/// text that came before them.
fn instruction_in_force(messages: &[HarnessMessage]) -> String {
    for message in messages.iter().rev() {
        let said: Vec<&str> = message
            .content
            .iter()
            .filter_map(|block| match block {
                HarnessContentBlock::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        if !said.is_empty() {
            return said
                .join("\n")
                .chars()
                .take(MAX_SCANNED_INSTRUCTION_CHARS)
                .collect();
        }
    }
    String::new()
}

/// The arithmetic an instruction NAMES rather than states: the operation one of its
/// sentences names, applied to the numbers that sentence lists, evaluated by the same
/// engine.
///
/// The operation applies to the numbers stated WITH it, so they are taken from the sentence
/// that names it; a sentence that names an operation but lists fewer than two numbers is
/// applied to the numbers the whole instruction lists, which is the only other place they
/// can be. An instruction that names no operation, or that lists fewer than two numbers at
/// all, asks for nothing to be computed.
fn named_operations(instruction: &str) -> Vec<(String, String)> {
    let listed = numbers_of(instruction);
    for sentence in instruction
        .split(|character| SENTENCE_ENDS.contains(&character))
        .take(MAX_SCANNED_SENTENCES)
    {
        let Some(operator) = named_operator(sentence) else {
            continue;
        };
        let mut operands = numbers_of(sentence);
        if operands.len() < 2 {
            operands = listed.clone();
        }
        if operands.len() < 2 {
            continue;
        }
        let expression = operands.join(&format!(" {operator} "));
        if let Some(evaluated) = evaluate(&expression) {
            return vec![evaluated];
        }
    }
    Vec::new()
}

/// The operator the first operation `sentence` names, read off its words.
fn named_operator(sentence: &str) -> Option<char> {
    sentence
        .split(|character: char| !character.is_alphanumeric())
        .filter_map(|word| {
            let word = word.to_ascii_lowercase();
            NAMED_OPERATIONS
                .iter()
                .find(|(named, _)| *named == word)
                .map(|(_, operator)| *operator)
        })
        .next()
}

/// The numbers `text` lists, in order, at most [`MAX_NAMED_OPERANDS`] of them: a word made
/// of digits alone, which is what keeps an identifier's digits (`nova-micro-v1`) out of the
/// operands.
fn numbers_of(text: &str) -> Vec<String> {
    text.split(|character: char| !(character.is_alphanumeric() || character == '_'))
        .filter(|word| !word.is_empty() && word.chars().all(|digit| digit.is_ascii_digit()))
        .take(MAX_NAMED_OPERANDS)
        .map(ToString::to_string)
        .collect()
}

/// Every arithmetic expression `text` carries, with the value the expression engine
/// computed for it, in the order they occur.
///
/// A run of operand-and-operator characters is a CANDIDATE; what makes it an expression is
/// that the engine evaluates it to a number. A run is never started glued to the end of a
/// word, so an identifier's digits (a model id's version, a code with a dash in it) are not
/// read as arithmetic, and a run carrying no operator at all asks for nothing to be
/// computed.
fn evaluated_expressions(text: &str) -> Vec<(String, String)> {
    let mut computed: Vec<(String, String)> = Vec::new();
    for run in arithmetic_runs(text).into_iter().take(MAX_SCANNED_RUNS) {
        if computed.len() >= MAX_EVALUATED_EXPRESSIONS {
            break;
        }
        if let Some(evaluated) = evaluate(run) {
            computed.push(evaluated);
        }
    }
    computed
}

/// The runs of `text` that could be arithmetic: maximal stretches of operand digits,
/// operators, parentheses and the whitespace between them.
fn arithmetic_runs(text: &str) -> Vec<&str> {
    let mut runs: Vec<&str> = Vec::new();
    let mut start: Option<usize> = None;
    let mut previous: Option<char> = None;
    for (index, character) in text.char_indices() {
        let glued_to_a_word = previous.is_some_and(|before| before.is_alphanumeric() || before == '_');
        let part_of_a_run = character.is_ascii_digit()
            || EXPRESSION_PUNCTUATION.contains(&character)
            || (start.is_some() && character == ' ');
        if part_of_a_run {
            if start.is_none() && !glued_to_a_word {
                start = Some(index);
            }
        } else if let Some(from) = start.take() {
            runs.push(&text[from..index]);
        }
        previous = Some(character);
    }
    if let Some(from) = start {
        runs.push(&text[from..]);
    }
    runs
}

/// The value the expression engine computes for one candidate run, or `None` for a run
/// that is not arithmetic.
///
/// Prose puts punctuation against the arithmetic it states ("Compute 4093 + 5724."), so a
/// run the engine refuses is retried without its last character a bounded number of times;
/// a run that still does not evaluate to a number is not an expression.
fn evaluate(run: &str) -> Option<(String, String)> {
    let mut candidate = run.trim();
    for _ in 0..=EXPRESSION_PUNCTUATION.len() {
        if candidate.is_empty() || candidate.len() > MAX_EXPRESSION_CHARS {
            return None;
        }
        if carries_arithmetic(candidate) {
            // Only digits, operators, parentheses and spaces reach the engine, so a run can
            // name no variable and call no function: what it evaluates is arithmetic over
            // its own literals.
            match ::evalexpr::eval(candidate) {
                Ok(::evalexpr::Value::Int(number)) => {
                    return Some((candidate.to_string(), number.to_string()))
                }
                Ok(::evalexpr::Value::Float(number)) => {
                    return Some((candidate.to_string(), number.to_string()))
                }
                _ => {}
            }
        }
        // The shorter candidate is cut at the last character's own boundary, so a run
        // carrying anything multi-byte cannot be split through one.
        let (cut, _) = candidate.char_indices().next_back()?;
        candidate = candidate.get(..cut)?.trim_end();
    }
    None
}

/// Whether a candidate states arithmetic at all: at least one operator applied to at least
/// two operands.
fn carries_arithmetic(candidate: &str) -> bool {
    let operators = candidate
        .chars()
        .filter(|character| EXPRESSION_OPERATORS.contains(character))
        .count();
    let operands = candidate
        .split(|character: char| !character.is_ascii_digit() && character != '.')
        .filter(|operand| operand.chars().any(|digit| digit.is_ascii_digit()))
        .count();
    operators > 0 && operands > 1
}

/// One tool result's content, as a clause quotes it: the text of a text block and the
/// compact JSON of a JSON one, in the order the result lists them, cut at
/// [`MAX_QUOTED_RESULT_CHARS`] characters on a character boundary.
fn quoted_result(result: &HarnessToolResultBlock) -> String {
    let mut quoted = String::new();
    for block in &result.content {
        if quoted.chars().count() >= MAX_QUOTED_RESULT_CHARS {
            break;
        }
        let piece = match block {
            HarnessToolResultContentBlock::Text(text) => text.clone(),
            HarnessToolResultContentBlock::Json(document) => {
                runtime_state::document_to_json(document).to_string()
            }
        };
        if piece.is_empty() {
            continue;
        }
        if !quoted.is_empty() {
            quoted.push(' ');
        }
        let room = MAX_QUOTED_RESULT_CHARS.saturating_sub(quoted.chars().count());
        quoted.extend(piece.chars().take(room));
    }
    if quoted.is_empty() {
        return "no content".to_string();
    }
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> HarnessMessage {
        HarnessMessage {
            role: super::super::HARNESS_ROLE_USER.to_string(),
            content: vec![HarnessContentBlock::Text(text.to_string())],
        }
    }

    /// RULE: the value a turn states for the arithmetic an instruction carries is the one
    /// the expression engine computes for it, whatever the operands, the operator and the
    /// prose around them are; an instruction carrying no arithmetic has no value computed
    /// for it.
    #[test]
    fn the_value_stated_is_the_one_the_engine_computed() {
        // One row per thing the rule generalises over: the operator, the size and sign of
        // the operands, the grouping, the decimals, and the prose the arithmetic sits in.
        let rows: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "an addition the prose ends with a full stop",
                "Compute 4093 + 5724. Reply with ONLY the resulting integer digits.",
                Some("9817"),
            ),
            (
                "an addition with no spaces around the operator",
                "What is 37+50?",
                Some("87"),
            ),
            (
                "a subtraction",
                "Compute 10318 - 501 and reply with the digits.",
                Some("9817"),
            ),
            (
                "a multiplication of large operands",
                "Compute 123456 * 654321.",
                Some("80779853376"),
            ),
            ("a grouped expression", "Compute (2 + 3) * 4.", Some("20")),
            (
                "an expression over decimals",
                "Compute 2.5 * 4.",
                Some("10"),
            ),
            (
                "an exponentiation",
                "Compute 2 ^ 10 and nothing else.",
                Some("1024"),
            ),
            (
                "an addition named in words",
                "Add 1234 and 5412. Reply with only the digits.",
                Some("6646"),
            ),
            (
                "a sum asked for over the numbers of the same sentence",
                "What is the sum of 40 and 42? Answer with the digits only.",
                Some("82"),
            ),
            (
                "a total over three numbers",
                "Give me the total of 5, 10 and 20.",
                Some("35"),
            ),
            (
                "a difference named in words",
                "What is the difference of 100 and 58?",
                Some("42"),
            ),
            (
                "a product named in words",
                "Multiply 6 and 7, digits only.",
                Some("42"),
            ),
            (
                "an operation named in a later sentence than the numbers",
                "Here are the numbers: 19 and 23. Reply with their sum.",
                Some("42"),
            ),
            (
                "an operation named over a single number",
                "Add 5 to the total.",
                None,
            ),
            (
                "a bare quantity, which asks for nothing to be computed",
                "Look up parcel 4093 and report its weight.",
                None,
            ),
            (
                "digits inside an identifier",
                "Run this against us.amazon.nova-micro-v1:0 please.",
                None,
            ),
            ("no digits at all", "Plan the trip.", None),
        ];
        for (case, instruction, expected) in rows {
            let clauses = computed_answer_clauses(&[user(instruction)]);
            match expected {
                Some(value) => assert!(
                    clauses
                        .iter()
                        .any(|clause| clause.contains(&format!("evaluates to {value}."))),
                    "case {case:?}: expected a clause stating the value {value:?}, got \
                     {clauses:?}"
                ),
                None => assert!(
                    clauses.is_empty(),
                    "case {case:?}: expected nothing to be computed, got {clauses:?}"
                ),
            }
        }
    }

    /// RULE: the instruction one turn answers is the latest text the conversation carries,
    /// so a turn handed a tool's result still answers what it was asked, and it reports the
    /// result the caller returned under the id the caller addressed it to.
    #[test]
    fn a_turn_handed_a_result_answers_the_instruction_and_reports_the_result() {
        let messages = vec![
            user("Compute 19 + 23 and look up the parcel."),
            HarnessMessage {
                role: super::super::HARNESS_ROLE_USER.to_string(),
                content: vec![HarnessContentBlock::toolResult(HarnessToolResultBlock {
                    tool_use_id: "tooluse_000000000000002a".to_string(),
                    content: vec![HarnessToolResultContentBlock::Text("4.25 kg".to_string())],
                    status: None,
                    r#type: None,
                })],
            },
        ];
        let clauses = computed_answer_clauses(&messages);
        assert!(
            clauses
                .iter()
                .any(|clause| clause.contains("evaluates to 42.")),
            "case \"a turn handed a result\": expected the instruction's value to be stated, \
             got {clauses:?}"
        );
        assert!(
            clauses
                .iter()
                .any(|clause| clause.contains("tooluse_000000000000002a")
                    && clause.contains("4.25 kg")),
            "case \"a turn handed a result\": expected the result to be reported under its \
             own id, got {clauses:?}"
        );
        let returned = returned_tool_results(&messages);
        assert_eq!(
            returned
                .iter()
                .map(|result| result.status.as_str())
                .collect::<Vec<&str>>(),
            vec![HARNESS_TOOL_RESULT_STATUS_SUCCESS],
            "case \"a result the caller reported no status for\": expected the status of a \
             call that produced a result, got {returned:?}"
        );
    }

    /// RULE: what is quoted for a result is the result's own content, whatever kind of
    /// block carries it, and the status the caller reported for the call.
    #[test]
    fn a_reported_result_carries_the_callers_own_content_and_status() {
        /// One row: the case, the content the result carries, the status the caller
        /// reported, the content expected to be quoted and the status expected to be read.
        type Row = (
            &'static str,
            Vec<HarnessToolResultContentBlock>,
            Option<&'static str>,
            &'static str,
            &'static str,
        );
        let rows: Vec<Row> = vec![
            (
                "a text result",
                vec![HarnessToolResultContentBlock::Text("4.25 kg".to_string())],
                None,
                "4.25 kg",
                HARNESS_TOOL_RESULT_STATUS_SUCCESS,
            ),
            (
                "a JSON result the caller reported an error for",
                vec![HarnessToolResultContentBlock::Json(
                    ::aws_smithy_types::Document::String("not found".to_string()),
                )],
                Some("error"),
                "\"not found\"",
                "error",
            ),
            (
                "a result carrying nothing",
                Vec::new(),
                Some(HARNESS_TOOL_RESULT_STATUS_SUCCESS),
                "no content",
                HARNESS_TOOL_RESULT_STATUS_SUCCESS,
            ),
        ];
        for (case, content, status, quoted, expected_status) in rows {
            let messages = vec![HarnessMessage {
                role: super::super::HARNESS_ROLE_USER.to_string(),
                content: vec![HarnessContentBlock::toolResult(HarnessToolResultBlock {
                    tool_use_id: "tooluse_0000000000000007".to_string(),
                    content,
                    status: status.map(ToString::to_string),
                    r#type: None,
                })],
            }];
            let returned = returned_tool_results(&messages);
            assert_eq!(
                returned
                    .iter()
                    .map(|result| (result.text.as_str(), result.status.as_str()))
                    .collect::<Vec<(&str, &str)>>(),
                vec![(quoted, expected_status)],
                "case {case:?}: expected the caller's own content and status, got {returned:?}"
            );
        }
    }

    /// RULE: a conversation nothing can be computed from is one no turn can answer out of
    /// itself, which is what sends the loop to a tool.
    #[test]
    fn a_conversation_nothing_is_computed_from_is_not_answerable() {
        assert!(
            !is_answerable_from_the_conversation(&[user("look up the code for the dock")]),
            "case \"an instruction asking for a lookup\": expected the turn to need a tool"
        );
        assert!(
            is_answerable_from_the_conversation(&[user("Compute 1 + 1.")]),
            "case \"an instruction asking for arithmetic\": expected the turn to answer out \
             of the conversation"
        );
        assert!(
            !is_answerable_from_the_conversation(&[]),
            "case \"an empty conversation\": expected nothing to be computed"
        );
    }

    /// RULE: how much one turn computes is bounded, whatever the request's size: at most
    /// [`MAX_EVALUATED_EXPRESSIONS`] expressions are evaluated and at most
    /// [`MAX_REPORTED_TOOL_RESULTS`] results reported.
    #[test]
    fn what_one_turn_computes_is_bounded() {
        let many = (0..MAX_EVALUATED_EXPRESSIONS * 4)
            .map(|operand| format!("{operand} + 1"))
            .collect::<Vec<String>>()
            .join(", and ");
        let clauses = computed_answer_clauses(&[user(&many)]);
        assert_eq!(
            clauses.len(),
            MAX_EVALUATED_EXPRESSIONS,
            "case \"more expressions than the bound\": expected {MAX_EVALUATED_EXPRESSIONS} \
             clauses, got {clauses:?}"
        );
        let results = (0..MAX_REPORTED_TOOL_RESULTS * 2)
            .map(|index| {
                HarnessContentBlock::toolResult(HarnessToolResultBlock {
                    tool_use_id: format!("tooluse_{index:016x}"),
                    content: vec![HarnessToolResultContentBlock::Text("ok".to_string())],
                    status: None,
                    r#type: None,
                })
            })
            .collect();
        let returned = returned_tool_results(&[HarnessMessage {
            role: super::super::HARNESS_ROLE_USER.to_string(),
            content: results,
        }]);
        assert_eq!(
            returned.len(),
            MAX_REPORTED_TOOL_RESULTS,
            "case \"more results than the bound\": expected {MAX_REPORTED_TOOL_RESULTS} \
             reported, got {}",
            returned.len()
        );
    }
}
