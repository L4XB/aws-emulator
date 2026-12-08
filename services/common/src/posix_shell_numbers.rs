// SPDX-License-Identifier: CC0-1.0

//! The two utilities a bounded shell session performs that write a NUMBER the program asked
//! for: `seq`, which writes a sequence of them, and `expr`, which writes what an expression
//! comes to.
//!
//! # The rule this module implements
//!
//! Both are utilities whose WHOLE effect is inside the session that runs them — the lines they
//! write on standard output and the status they answer — so a session performs them itself
//! rather than needing a program of the environment for them, exactly as it performs `printf`
//! ([`super::posix_shell_printf`]) and `date` ([`super::posix_shell_clock`]). They are held
//! here, in one place, because more than one session performs caller-supplied shell text
//! ([`super::posix_shell_session`] and the container session of the Amazon ECS data plane): a
//! program written for one of them reads the same numbers in the other.
//!
//! `seq` is "print numbers from FIRST to LAST, in steps of INCREMENT", in its three operand
//! forms (`seq LAST`, `seq FIRST LAST`, `seq FIRST INCREMENT LAST`) — the utility a program
//! written as "try this a few times" iterates over (`for i in $(seq 1 20)`). `expr` is "expr —
//! evaluate arguments as an expression", which is how a program computes a number without an
//! arithmetic expansion of its own (`total=$(expr $total + 1)`).
//!
//! # What is here and what stays with the session
//!
//! What one invocation of `seq` WRITES follows from its own words alone, so it is answered here
//! ([`sequence_written`]). An `expr` expression is EVALUATED by the one arithmetic evaluator
//! this workspace has ([`super::posix_shell_arithmetic`]), under the bounds the session reads
//! its program's own text under — those bounds are the session's, so what is answered here is
//! WHICH words such an expression is made of and the text they make ([`expression_text`]), and
//! the session parses and evaluates that text under its own ceilings.
//!
//! # Bounds
//!
//! The operands are a caller's text, so how many numbers one `seq` invocation writes is bounded
//! ([`MAX_SEQUENCE_NUMBERS`]): a sequence past it is one the utility performs nothing of rather
//! than output this process holds. An expression's own bound is the session's, for the reason
//! above. Nothing here opens a file, reaches a socket or starts a process.

/// The name a command line invokes the sequence utility by.
pub const SEQUENCE_COMMAND: &str = "seq";

/// The name it invokes the expression utility by.
pub const EXPRESSION_COMMAND: &str = "expr";

/// How many numbers ONE invocation of [`SEQUENCE_COMMAND`] writes.
///
/// The EMULATOR's number: the operands are a caller's text, so what one of them can make this
/// process build is bounded here rather than by the numbers it was given. Far above the few a
/// retry loop iterates over and far below what would cost this process anything noticeable.
pub const MAX_SEQUENCE_NUMBERS: usize = 4_096;

/// The words of an [`EXPRESSION_COMMAND`] expression which are OPERATORS rather than values: the
/// arithmetic ones and the grouping a program writes around them.
///
/// Every other word of the expression has to be an integer: a word that is neither is an
/// expression this utility does not evaluate — its STRING operators (`:` and the ones that
/// compare or join strings) are forms whose value does not follow from arithmetic at all — so
/// such an invocation answers the status the utility answers for an expression it cannot
/// evaluate rather than a number read out of a word that is not one.
pub const EXPRESSION_OPERATORS: &[&str] = &["+", "-", "*", "/", "%", "(", ")"];

/// What one `seq` invocation WRITES: the numbers its operands name, one per line — and `None`
/// for a form this utility performs nothing of.
///
/// `-s` writes a separator of its own between the numbers instead of a line ending, and `-w`
/// pads them with leading zeros to a common width, as the utility does. A sequence that does not
/// reach its last number writes nothing, which is what `seq 5 1` does — answered as the empty
/// text rather than as a form that performed nothing.
///
/// `None` for a sequence past [`MAX_SEQUENCE_NUMBERS`], for a non-integer operand, for an
/// increment of zero, for a wrong number of operands and for an option this reading does not
/// read: each is an invocation nothing is written for.
#[must_use]
pub fn sequence_written(arguments: &[String]) -> Option<String> {
    let mut separator: Option<String> = None;
    let mut equal_width = false;
    let mut operands: Vec<i64> = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if word == "--" {
            for operand in words.by_ref() {
                operands.push(operand.parse::<i64>().ok()?);
            }
            break;
        }
        // A negative number is an operand, not an option, which is what makes the leading-dash
        // test a test of the WHOLE word.
        if let Ok(number) = word.parse::<i64>() {
            operands.push(number);
            continue;
        }
        if word == "-s" || word == "--separator" {
            separator = Some(words.next()?.clone());
            continue;
        }
        if let Some(given) = word
            .strip_prefix("--separator=")
            .or_else(|| word.strip_prefix("-s"))
        {
            separator = Some(given.to_string());
            continue;
        }
        if word == "-w" || word == "--equal-width" {
            equal_width = true;
            continue;
        }
        // Anything else — an option this reading does not read, and an operand that is no
        // integer — is an invocation it performs nothing of.
        return None;
    }
    let (first, increment, last) = match operands.as_slice() {
        [last] => (1, 1, *last),
        [first, last] => (*first, 1, *last),
        [first, increment, last] => (*first, *increment, *last),
        _ => return None,
    };
    if increment == 0 {
        return None;
    }
    let mut numbers: Vec<i64> = Vec::new();
    let mut at = first;
    while (increment > 0 && at <= last) || (increment < 0 && at >= last) {
        if numbers.len() >= MAX_SEQUENCE_NUMBERS {
            return None;
        }
        numbers.push(at);
        match at.checked_add(increment) {
            Some(next) => at = next,
            None => break,
        }
    }
    let width = if equal_width {
        numbers
            .iter()
            .map(|number| number.to_string().len())
            .max()
            .unwrap_or(0)
    } else {
        0
    };
    let written: Vec<String> = numbers
        .iter()
        .map(|number| format!("{:0>width$}", number.to_string()))
        .collect();
    // The sequence ends with a line ending whichever separator the invocation named, which is
    // what the utility writes.
    Some(if written.is_empty() {
        String::new()
    } else {
        format!("{}\n", written.join(separator.as_deref().unwrap_or("\n")))
    })
}

/// The TEXT one `expr` invocation's expression is read from: its words joined by a space — and
/// `None` for an invocation whose words are no expression this utility evaluates.
///
/// The words are JOINED because the grammar this workspace reads an arithmetic expansion with is
/// what evaluates them, so one evaluator answers both forms. The expression carries no variable:
/// a program's own values reach this utility already expanded by the shell that ran it, and a
/// word that is not an integer and not one of [`EXPRESSION_OPERATORS`] is refused here rather
/// than read as a name.
///
/// The TEXT is answered rather than the value because the ceilings a program's own text is read
/// under are the SESSION's: reading an expression costs the grammar a level of recursion per
/// group it nests, and the session is what holds the bound on that.
#[must_use]
pub fn expression_text(arguments: &[String]) -> Option<String> {
    if arguments.is_empty() {
        return None;
    }
    for word in arguments {
        if !EXPRESSION_OPERATORS.contains(&word.as_str()) && word.parse::<i64>().is_err() {
            return None;
        }
    }
    Some(arguments.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of one invocation, as a session hands them over: the ARGUMENTS, with the
    /// utility's own name — which the line below writes for readability — taken off.
    fn words(line: &str) -> Vec<String> {
        line.split_whitespace()
            .skip(1)
            .map(str::to_string)
            .collect()
    }

    /// RULE: `seq` writes the numbers its operands name, one per line, in the steps between
    /// them — and writes nothing at all for a form it performs nothing of.
    ///
    /// The rows span what the rule generalises over: each of the three operand forms, a
    /// descending sequence, a sequence that does not reach its last number, a separator named
    /// in both spellings, the equal-width option, a negative operand, the operand terminator,
    /// a sequence past the bound, a zero increment, an unread option and no operand at all.
    #[test]
    fn a_sequence_is_the_numbers_its_operands_name() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("one operand: from one to it", "seq 3", Some("1\n2\n3\n")),
            ("two operands", "seq 2 4", Some("2\n3\n4\n")),
            ("three operands: the increment between them", "seq 1 2 7", Some("1\n3\n5\n7\n")),
            ("a descending sequence", "seq 3 -1 1", Some("3\n2\n1\n")),
            ("a sequence that does not reach its last number", "seq 5 1", Some("")),
            ("a separator of its own", "seq -s , 1 3", Some("1,2,3\n")),
            ("that separator joined to the option", "seq -s, 1 3", Some("1,2,3\n")),
            ("the long spelling of it", "seq --separator=: 1 3", Some("1:2:3\n")),
            ("the equal-width option", "seq -w 8 11", Some("08\n09\n10\n11\n")),
            ("a negative operand, which is no option", "seq -2 0", Some("-2\n-1\n0\n")),
            ("the operand terminator", "seq -- 1 3", Some("1\n2\n3\n")),
            ("a zero increment", "seq 1 0 9", None),
            ("an option this reading does not read", "seq -f %g 1 3", None),
            ("a non-integer operand", "seq one", None),
            ("four operands", "seq 1 2 3 4", None),
            ("no operand at all", "seq", None),
        ];
        for (case, line, expected) in rows {
            let written = sequence_written(&words(line));
            assert_eq!(
                written.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
        }
        // A sequence past the bound is one nothing is written for: the operands are a caller's
        // text, so what they can make this process build is bounded.
        let past = format!("seq 1 {}", MAX_SEQUENCE_NUMBERS + 1);
        let written = sequence_written(&words(&past));
        assert_eq!(
            written, None,
            "case \"a sequence past the bound\": expected nothing written, got {written:?}"
        );
        let at = format!("seq 1 {MAX_SEQUENCE_NUMBERS}");
        let written = sequence_written(&words(&at));
        assert!(
            written.is_some_and(|text| text.lines().count() == MAX_SEQUENCE_NUMBERS),
            "case \"a sequence at the bound\": expected the whole sequence written"
        );
    }

    /// RULE: an `expr` expression is made of integers and this utility's arithmetic operators,
    /// joined into the text the one evaluator of the workspace reads — and an invocation
    /// carrying any other word is one it evaluates nothing of.
    ///
    /// The rows span what the rule generalises over: each operator, a grouped expression, a
    /// negative operand, a word that is no integer, one of the utility's STRING operators, and
    /// no word at all.
    #[test]
    fn an_expression_is_the_integers_and_operators_its_words_make() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a sum", "expr 1 + 2", Some("1 + 2")),
            ("a difference", "expr 7 - 2", Some("7 - 2")),
            ("a product", "expr 6 * 7", Some("6 * 7")),
            ("a quotient", "expr 9 / 3", Some("9 / 3")),
            ("a remainder", "expr 9 % 4", Some("9 % 4")),
            ("a grouped expression", "expr ( 1 + 2 ) * 3", Some("( 1 + 2 ) * 3")),
            ("a negative operand", "expr -3 + 1", Some("-3 + 1")),
            ("one integer on its own", "expr 0", Some("0")),
            ("a word that is no integer", "expr x + 1", None),
            ("one of the utility's string operators", "expr abc : a", None),
            ("no word at all", "expr", None),
        ];
        for (case, line, expected) in rows {
            let text = expression_text(&words(line));
            assert_eq!(
                text.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {text:?}"
            );
        }
    }
}
