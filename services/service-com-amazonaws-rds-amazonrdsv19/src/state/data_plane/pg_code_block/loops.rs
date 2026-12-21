// SPDX-License-Identifier: CC0-1.0

//! The INTEGER `FOR` loop of a code block: `FOR <variable> IN [REVERSE] <lo>..<hi> [BY <step>]
//! LOOP <body> END LOOP`.
//!
//! PL/pgSQL's integer loop is "a form of FOR loop that iterates over a range of integer
//! values": the variable is created for the loop alone, "the lower bound and upper bound of
//! the range … are evaluated once when entering the loop", `REVERSE` counts down, and `BY`
//! names the step, which "must be greater than zero". The body runs once per value, with the
//! variable bound to it.
//!
//! What runs is the SAME body a statement outside a loop runs
//! ([`super::run_body_statement`]): each iteration hands the body's statements to that one
//! path, so a `RAISE` inside a loop produces the server messages a `RAISE` outside one does
//! and a SQL statement inside it takes effect per iteration, in the session's own transaction.
//! Nothing here computes a value: the bounds are EVALUATED BY THE ENGINE ([`super::evaluated`],
//! as a `SELECT` of the expression) and the body's statements are the engine's to run.
//!
//! The variable is BOUND by substituting its value into the body's own text
//! ([`bound_statement`]), token by token, so the statement the engine is handed is the client's
//! own with the loop value in the variable's place — which is also why a column of the same
//! name is shadowed, exactly as PL/pgSQL shadows one.
//!
//! Every iteration is charged to the statement's one budget ([`super::BlockBudget`]), the
//! iteration itself beside each statement it runs, so a loop over a range of any size is
//! bounded by what one client statement may spend rather than by the range it names.
//!
//! The other `FOR` forms — over a query, over an array, over a cursor — are refused as the
//! capability this endpoint's engine does not have ([`unserved_form`]), never run as something
//! else.

use super::*;

/// The keyword that introduces the loop's range.
const IN_KEYWORD: &str = "IN";

/// The keyword that makes the loop count DOWN.
const REVERSE_KEYWORD: &str = "REVERSE";

/// The keyword that names the loop's step.
const BY_KEYWORD: &str = "BY";

/// The keyword that opens the loop's body.
const LOOP_KEYWORD: &str = "LOOP";

/// The keyword that closes it, before a second `LOOP`.
const END_KEYWORD: &str = "END";

/// The two characters that separate the range's bounds.
const RANGE_SEPARATOR: &str = "..";

/// Serve one `FOR` statement of a block's body.
///
/// `statement` is the statement as the client wrote it, which is what the loop is read off:
/// the tokens are taken WITH their whitespace, so every text this hands on — the bound
/// expressions and the body — is the client's own rather than a re-rendering of it.
pub(super) fn integer_for_loop(
    database: &InstanceDatabase,
    facts: &SessionFacts,
    statement: &str,
    block: &mut BlockBudget,
    answer: &mut StatementAnswer,
) -> Result<(), EngineError> {
    let tokens = wire_session::statement_tokens(EngineWire::Postgres, statement)?;
    let Some(header) = loop_header(&tokens) else {
        return Err(unserved_form());
    };
    // "The lower bound and upper bound of the range are evaluated once when entering the
    // loop": the engine computes each one, before the first iteration.
    let first = integer_bound(database, facts, &header.lower, block)?;
    let last = integer_bound(database, facts, &header.upper, block)?;
    let step = match &header.step {
        Some(expression) => integer_bound(database, facts, expression, block)?,
        None => 1,
    };
    if step <= 0 {
        // PostgreSQL's own sentence for a step that cannot advance the loop.
        return Err(EngineError::new(
            EngineErrorKind::DataError,
            "BY value of FOR loop must be greater than zero",
        ));
    }
    let body = super::split_statements(&header.body)?;
    // "If the lower bound is greater than the upper bound … the loop body is not executed at
    // all". `REVERSE` counts DOWN from the first bound to the second, so the pair is read from
    // the same two expressions either way: the loop starts at the first and stops when it has
    // passed the second.
    let mut value = first;
    loop {
        if header.reverse {
            if value < last {
                break;
            }
        } else if value > last {
            break;
        }
        // The ITERATION itself is charged, beside every statement it runs: a loop whose body
        // carries no statement at all is then bounded by the same budget as one that does.
        block.take_statement()?;
        for statement in &body {
            let bound = bound_statement(statement, &header.variable, value)?;
            super::run_body_statement(database, facts, &bound, block, answer)?;
        }
        value = match header.reverse {
            true => match value.checked_sub(step) {
                Some(next) => next,
                None => break,
            },
            false => match value.checked_add(step) {
                Some(next) => next,
                None => break,
            },
        };
    }
    Ok(())
}

/// The refusal for a `FOR` this endpoint does not serve: every form but the integer range.
///
/// The other forms iterate over the ROWS of a query, the elements of an array or a cursor,
/// each of which binds a record variable the engine would have to hold for the body — which is
/// the procedural half of PL/pgSQL this endpoint does not run. Named rather than guessed at, so
/// a loop it DOES serve is never refused.
fn unserved_form() -> EngineError {
    EngineError::new(
        EngineErrorKind::FeatureNotSupported,
        "this endpoint runs a FOR loop over a range of integers; a FOR loop over a query, an \
         array or a cursor is not served",
    )
}

/// The loop's header and body, as the client wrote each part.
struct LoopHeader {
    /// The loop variable, which the body's occurrences of that name are bound to.
    variable: String,
    /// Whether the loop counts DOWN (`REVERSE`).
    reverse: bool,
    /// The expression the range starts at, as written — the FIRST bound, which is where the
    /// loop starts whichever direction it runs in.
    lower: String,
    /// The expression it stops at: the SECOND bound.
    upper: String,
    /// The `BY` step, where the loop names one.
    step: Option<String>,
    /// The body between `LOOP` and the matching `END LOOP`, as written.
    body: String,
}

/// Read the header above off `tokens`, or `None` for a `FOR` of another form.
fn loop_header(tokens: &[Token]) -> Option<LoopHeader> {
    let mut at = 0usize;
    // `FOR`.
    word_at(tokens, &mut at)?;
    let variable = word_at(tokens, &mut at)?;
    if !word_at(tokens, &mut at)?.eq_ignore_ascii_case(IN_KEYWORD) {
        return None;
    }
    let mut reverse = false;
    if let Some(peeked) = peek_word(tokens, at) {
        if peeked.eq_ignore_ascii_case(REVERSE_KEYWORD) {
            reverse = true;
            let _ = word_at(tokens, &mut at);
        }
    }
    let opens_at = opening_loop(tokens, at)?;
    let header = render(&tokens[at..opens_at]);
    let closes_at = closing_loop(tokens, opens_at + 1)?;
    let body = render(&tokens[opens_at + 1..closes_at]);
    // The range, and the step the loop may name after it.
    let (lower, rest) = header.split_once(RANGE_SEPARATOR)?;
    let (upper, step) = match split_trailing_step(rest) {
        Some((upper, step)) => (upper, Some(step)),
        None => (rest.to_string(), None),
    };
    Some(LoopHeader {
        variable,
        reverse,
        lower: lower.trim().to_string(),
        upper: upper.trim().to_string(),
        step: step.map(|step| step.trim().to_string()),
        body,
    })
}

/// `text` split at a trailing `BY <step>`, or `None` where it names no step.
///
/// The keyword is matched as a WORD — bounded by whitespace on its left and followed by
/// whitespace or a bracket — so a bound whose own text ends in those two letters is not read as
/// one.
fn split_trailing_step(text: &str) -> Option<(String, String)> {
    let upper = text.to_ascii_uppercase();
    let mut found: Option<usize> = None;
    for (at, _) in upper.match_indices(BY_KEYWORD) {
        let before = upper[..at].chars().next_back();
        let after = upper[at + BY_KEYWORD.len()..].chars().next();
        let stands_alone = before.is_none_or(char::is_whitespace)
            && after.is_none_or(|character| !character.is_alphanumeric() && character != '_');
        if stands_alone {
            found = Some(at);
        }
    }
    let at = found?;
    Some((
        text[..at].to_string(),
        text[at + BY_KEYWORD.len()..].to_string(),
    ))
}

/// The index of the `LOOP` that OPENS this loop's body, searching from `at`.
fn opening_loop(tokens: &[Token], at: usize) -> Option<usize> {
    (at..tokens.len()).find(|index| is_word(&tokens[*index], LOOP_KEYWORD))
}

/// The index of the `END` that closes the body opened at `from`, with nested loops skipped.
fn closing_loop(tokens: &[Token], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut index = from;
    while index < tokens.len() {
        if is_word(&tokens[index], END_KEYWORD) {
            if let Some(next) = next_word_index(tokens, index + 1) {
                if is_word(&tokens[next], LOOP_KEYWORD) {
                    if depth == 0 {
                        return Some(index);
                    }
                    depth -= 1;
                    index = next + 1;
                    continue;
                }
            }
        } else if is_word(&tokens[index], LOOP_KEYWORD) {
            depth += 1;
        }
        index += 1;
    }
    None
}

/// The index of the next WORD token at or after `from`.
fn next_word_index(tokens: &[Token], from: usize) -> Option<usize> {
    (from..tokens.len()).find(|index| matches!(tokens[*index], Token::Word(_)))
}

/// Whether `token` is the unquoted word `word`, in any case.
fn is_word(token: &Token, word: &str) -> bool {
    matches!(token, Token::Word(carried)
        if carried.quote_style.is_none() && carried.value.eq_ignore_ascii_case(word))
}

/// The next WORD from `at`, advancing past it; `None` when the next token is not one.
fn word_at(tokens: &[Token], at: &mut usize) -> Option<String> {
    let index = next_word_index(tokens, *at)?;
    let Token::Word(word) = &tokens[index] else {
        return None;
    };
    *at = index + 1;
    Some(word.value.clone())
}

/// The next WORD from `at` WITHOUT advancing.
fn peek_word(tokens: &[Token], at: usize) -> Option<String> {
    let index = next_word_index(tokens, at)?;
    match &tokens[index] {
        Token::Word(word) => Some(word.value.clone()),
        _ => None,
    }
}

/// `tokens` as the text they were read from: the whitespace is carried in the token list, so
/// concatenating them reproduces what the client wrote.
fn render(tokens: &[Token]) -> String {
    tokens.iter().map(Token::to_string).collect()
}

/// The INTEGER one bound expression evaluates to, as the engine computes it.
///
/// A value that is no integer is PostgreSQL's own refusal for the conversion the loop makes:
/// the bounds of an integer loop are integers.
fn integer_bound(
    database: &InstanceDatabase,
    facts: &SessionFacts,
    expression: &str,
    block: &mut BlockBudget,
) -> Result<i64, EngineError> {
    if expression.trim().is_empty() {
        return Err(EngineError::new(
            EngineErrorKind::Syntax,
            "syntax error at end of input",
        ));
    }
    let evaluated = super::evaluated(database, facts, expression, block)?;
    evaluated.trim().parse::<i64>().map_err(|_| {
        EngineError::new(
            EngineErrorKind::DataError,
            format!("invalid input syntax for type integer: \"{evaluated}\""),
        )
    })
}

/// `statement` with every occurrence of the loop `variable` replaced by `value`.
///
/// Substituted token by token, so the name is bound only where it stands as an unquoted
/// identifier: a string literal carrying the same letters is left exactly as the client wrote
/// it, and the statement handed to the engine is otherwise the client's own text.
fn bound_statement(statement: &str, variable: &str, value: i64) -> Result<String, EngineError> {
    let tokens = wire_session::statement_tokens(EngineWire::Postgres, statement)?;
    let mut text = String::with_capacity(statement.len());
    for token in &tokens {
        if is_word(token, variable) {
            text.push_str(&value.to_string());
            continue;
        }
        text.push_str(&token.to_string());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the header of an integer loop is read as the client wrote it — the variable, the
    /// direction, the two bounds and the step — and a `FOR` of any other form is read as no
    /// integer loop at all. The rows span the forms the statement can take: the spacing around
    /// the range, `REVERSE`, `BY`, an expression bound, a nested loop in the body, and the
    /// query form the endpoint does not serve.
    #[test]
    fn the_header_of_an_integer_loop_is_read_as_written() {
        // (case, statement, variable, reverse, lower, upper, step, body)
        type Row = (
            &'static str,
            &'static str,
            Option<(&'static str, bool, &'static str, &'static str, Option<&'static str>, &'static str)>,
        );
        let rows: [Row; 7] = [
            (
                "the form every client writes",
                "FOR i IN 1..40 LOOP RAISE WARNING 'x'; END LOOP",
                Some(("i", false, "1", "40", None, " RAISE WARNING 'x'; ")),
            ),
            (
                "the range spaced out",
                "FOR counter IN 1 .. 3 LOOP RAISE LOG 'y'; END LOOP",
                Some(("counter", false, "1", "3", None, " RAISE LOG 'y'; ")),
            ),
            (
                "counting down",
                "FOR i IN REVERSE 5..1 LOOP RAISE LOG 'y'; END LOOP",
                Some(("i", true, "5", "1", None, " RAISE LOG 'y'; ")),
            ),
            (
                "a step",
                "FOR i IN 1..9 BY 2 LOOP RAISE LOG 'y'; END LOOP",
                Some(("i", false, "1", "9", Some("2"), " RAISE LOG 'y'; ")),
            ),
            (
                "bounds the engine evaluates",
                "FOR i IN greatest(1, 0)..length('abcd') LOOP RAISE LOG 'y'; END LOOP",
                Some((
                    "i",
                    false,
                    "greatest(1, 0)",
                    "length('abcd')",
                    None,
                    " RAISE LOG 'y'; ",
                )),
            ),
            (
                "a nested loop, whose own END LOOP does not close the outer one",
                "FOR i IN 1..2 LOOP FOR j IN 1..2 LOOP RAISE LOG 'y'; END LOOP; END LOOP",
                Some((
                    "i",
                    false,
                    "1",
                    "2",
                    None,
                    " FOR j IN 1..2 LOOP RAISE LOG 'y'; END LOOP; ",
                )),
            ),
            (
                "the query form, which names no range",
                "FOR row IN SELECT id FROM orders LOOP RAISE LOG 'y'; END LOOP",
                None,
            ),
        ];

        for (case, statement, expected) in rows {
            let tokens = wire_session::statement_tokens(EngineWire::Postgres, statement)
                .unwrap_or_else(|error| panic!("case {case:?}: {statement:?} tokenizes: {error:?}"));
            let read = loop_header(&tokens);
            match (read, expected) {
                (Some(header), Some((variable, reverse, lower, upper, step, body))) => {
                    let carried = (
                        header.variable.as_str(),
                        header.reverse,
                        header.lower.as_str(),
                        header.upper.as_str(),
                        header.step.as_deref(),
                        header.body.as_str(),
                    );
                    assert_eq!(
                        carried,
                        (variable, reverse, lower, upper, step, body),
                        "case {case:?}: expected the header as written, got {carried:?}"
                    );
                }
                (None, None) => {}
                (read, expected) => panic!(
                    "case {case:?}: expected a header {}, got one {}",
                    match expected {
                        Some(_) => "to be read",
                        None => "not to be read",
                    },
                    match read {
                        Some(_) => "read",
                        None => "not read",
                    }
                ),
            }
        }
    }

    /// RULE: the loop variable is bound only where it stands as an unquoted identifier — a
    /// string literal and a quoted identifier carrying the same letters are left as written —
    /// and everything else of the statement is the client's own text.
    #[test]
    fn the_loop_variable_is_bound_where_it_is_an_identifier() {
        // (case, statement, expected)
        let rows = [
            (
                "the identifier itself, in an expression",
                "RAISE WARNING 'fill-%', lpad(i::text, 3, '0')",
                "RAISE WARNING 'fill-%', lpad(7::text, 3, '0')",
            ),
            (
                "the same letters inside a string literal",
                "RAISE WARNING 'i is the variable'",
                "RAISE WARNING 'i is the variable'",
            ),
            (
                "a quoted identifier of that name, which is a column and not the variable",
                "INSERT INTO t (\"i\") VALUES (i)",
                "INSERT INTO t (\"i\") VALUES (7)",
            ),
            (
                "a name the variable is only a prefix of",
                "SELECT index FROM t WHERE id = i",
                "SELECT index FROM t WHERE id = 7",
            ),
        ];
        for (case, statement, expected) in rows {
            let bound = bound_statement(statement, "i", 7)
                .unwrap_or_else(|error| panic!("case {case:?}: {statement:?} binds: {error:?}"));
            assert_eq!(
                bound, expected,
                "case {case:?}: expected {expected:?}, got {bound:?}"
            );
        }
    }
}
