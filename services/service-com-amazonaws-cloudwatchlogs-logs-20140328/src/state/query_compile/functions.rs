// SPDX-License-Identifier: CC0-1.0

//! The functions a CloudWatch Logs Insights QL query may CALL, and finding a call the query
//! language does not accept.
//!
//! A call to a name the language defines no function for is a query that cannot be compiled —
//! there is nothing to compute — so it is a `MalformedQueryException` at `StartQuery` rather
//! than a query that runs and produces nothing. The fault is SEMANTIC: `stats bogusfn(ms) as
//! z` parses as a `stats` command over one call, and only the function's name is wrong. A call
//! to a function the language DOES define, handing it a number of arguments that function does
//! not take, is wrong in the same way ([`FUNCTION_ARITIES`]) — and so is a call standing where
//! a command's grammar admits none: inside a `filterIndex` operand ([`index_filter_call`]), or
//! over a GROUP in a command that folds none ([`aggregate_call_failure`]).
//!
//! [`NAMED_FUNCTIONS`] is the closed catalogue, read off the operations-and-functions list of
//! the CloudWatch Logs Insights query syntax `StartQuery` refers to ("For more information,
//! see CloudWatch Logs Insights Query Syntax"), which groups them as the comments below do,
//! AND the functions the service is recorded compiling though that list does not write them.
//! A function the language adds later is refused here until it is added to this one list —
//! the same deliberate trade the command vocabulary ([`super::COMMANDS`]) makes.
//!
//! Beside the catalogue, every function this emulator can actually EVALUATE is admitted
//! (`insights::expression`), so the compiler never refuses a call the execution would have
//! computed; the unit test at the foot of this module pins that.
//!
//! WHAT BOUNDS IT: one left-to-right pass over a command's arguments, which are part of a
//! query string the model constrains to `@length(0..10000)`.

use super::QueryCompileFailure;
use crate::state::insights::expression::{
    AggregateFunction, GROUPING_FUNCTIONS, JSON_STRINGIFY, REGEX_REPLACE, SCALAR_FUNCTIONS,
};

/// The functions the query language defines, lowercased, as the query-syntax documentation
/// lists them — and, beside them, the ones the service is RECORDED compiling though that
/// documentation writes none of them (`variance` beside `stddev`, `regexReplace` beside
/// `replace`, `jsonStringify` beside `jsonParse`), each standing with the group whose work it
/// does:
///
/// * aggregation functions a `stats` command computes over a group — with the spellings that
///   documentation gives as synonyms (`avg`/`average`/`mean`,
///   `count_distinct`/`countDistinct`/`dc`);
/// * the non-aggregation `stats` functions, which pick a value out of a group;
/// * arithmetic functions;
/// * string functions;
/// * datetime functions, including the `bin` a `by` clause buckets time with;
/// * IP-address functions;
/// * the general functions `ispresent`, `coalesce`, `jsonParse`, `jsonStringify` and `unmask`.
const NAMED_FUNCTIONS: [&str; 59] = [
    // Aggregation.
    "avg",
    "average",
    "count",
    "count_distinct",
    "countdistinct",
    "distinct_count",
    "dc",
    "max",
    "mean",
    "min",
    "pct",
    "percentile",
    "stddev",
    "sum",
    "topk",
    "values",
    "variance",
    // Non-aggregation `stats` functions.
    "earliest",
    "latest",
    "sortsfirst",
    "sortslast",
    // Arithmetic.
    "abs",
    "ceil",
    "floor",
    "greatest",
    "least",
    "log",
    "sqrt",
    // Strings.
    "concat",
    "isblank",
    "isempty",
    "ltrim",
    "lower",
    "replace",
    REGEX_REPLACE,
    "rtrim",
    "strcontains",
    "strlen",
    "substr",
    "tolower",
    "toupper",
    "trim",
    "upper",
    // Datetime.
    "bin",
    "dateceil",
    "datefloor",
    "frommillis",
    "tomillis",
    // IP addresses.
    "isipinsubnet",
    "isipv4insubnet",
    "isipv6insubnet",
    "isvalidip",
    "isvalidipv4",
    "isvalidipv6",
    // General.
    "coalesce",
    "ispresent",
    JSON_PARSE,
    JSON_STRINGIFY,
    "unmask",
];

/// Whether `name` names a function of the query language — one of [`NAMED_FUNCTIONS`], or one
/// this emulator evaluates, which it must admit whatever that catalogue says.
fn is_named_function(name: &str) -> bool {
    let lowercased = name.to_lowercase();
    NAMED_FUNCTIONS.contains(&lowercased.as_str())
        || SCALAR_FUNCTIONS.contains(&lowercased.as_str())
        || GROUPING_FUNCTIONS.contains(&lowercased.as_str())
        || AggregateFunction::parse(&lowercased).is_some()
}

/// The first call in `arguments` the query language does not accept, as the failure the query
/// is refused with — `None` for a stage whose calls are all calls of the language, which is
/// every stage that calls none.
///
/// Two faults are found here, both SEMANTIC — the text parses as the call it is written as,
/// and what is wrong is what the language defines for that name: a call to a name the language
/// defines no function for, and a call to one of its functions with a number of arguments that
/// function does not take ([`FUNCTION_ARITIES`]).
///
/// `command` says which command's arguments these are, because that decides what text inside
/// them is a LITERAL rather than something to read as a call: the pattern a `parse` or
/// `filter` command matches with is the caller's own text and names no function
/// ([`masked_literals`]). `counted` says which clause a failure about the CALL'S OPERANDS,
/// rather than about its name, points at ([`ArgumentCountClause`]).
pub(super) fn function_call_failure(
    command: &str,
    arguments: &str,
    arguments_offset: usize,
    counted: ArgumentCountClause,
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = masked_literals(command, arguments).chars().collect();
    // The same text with its literals left in place, which is what an operand that IS a literal
    // is read from: the two carry the same characters at the same offsets, so a span read off
    // one is a span of the other ([`masked_literals`]).
    let written: Vec<char> = arguments.chars().collect();
    // Where a failure about the operands of `call` is placed, read off the clause the stage
    // counts them in ([`ArgumentCountClause`]).
    let counted_clause = |call: &Call| match counted {
        ArgumentCountClause::Command(span) => span,
        ArgumentCountClause::OffendingCall => (
            arguments_offset + call.at,
            arguments_offset + counted_expression_end(&characters, call),
        ),
    };
    for call in calls(&characters) {
        if !is_named_function(&call.name) {
            // The offending clause is the whole CALL — the name, its brackets and the
            // arguments between them — so the span covers it from the first character of
            // the name to the bracket that closes it, which is what points a caller (or a
            // console underlining the span) at the text that is wrong rather than at a
            // truncated part of it.
            let (start_char_offset, end_char_offset) =
                (arguments_offset + call.at, arguments_offset + call.end);
            return Some(QueryCompileFailure {
                message: format!("The function {} is not a valid query function.", call.name),
                // The sentence states the rule the query broke and where in the query
                // string the call stands: the name parses fine, so a diagnostic naming a
                // symbol the compiler stopped on would misreport a query that is wrong
                // about what the language defines. The pair it states is the clause's
                // FIRST and LAST character, while the modelled location carries one PAST
                // the last, the way every compile failure of this service reports one.
                refusal: Some(format!(
                    "{UNKNOWN_FUNCTION_PREFIX}{} ([{start_char_offset},{}])",
                    call.name,
                    end_char_offset.saturating_sub(1)
                )),
                start_char_offset,
                end_char_offset,
            });
        }
        // A function computes over the arguments it is DEFINED to take, so a call handing it a
        // number of them its signature does not admit — fewer than it requires, or more than it
        // is written over — computes nothing ([`FUNCTION_ARITIES`]). What is wrong is not the
        // name but the CALL, so the text at fault is the clause whose operands the compiler
        // counted ([`ArgumentCountClause`]) — and WHICH SENTENCE it states follows from how the
        // compiler reads the call ([`argument_count_failure`]).
        if let Some(arity) = function_arity(&call.name) {
            let given = readable_argument_count(&characters, &written, &call);
            if let Some(detail) = arity.unmet_by(&call.name, given) {
                return Some(argument_count_failure(
                    &call.name,
                    given < arity.least,
                    detail,
                    counted_clause(&call),
                ));
            }
        }
        // A PERIOD is the span of time a call buckets or truncates to, written as a number and a
        // unit (`1m`, `1h`): text that is no span of time is no period, so the call is short of
        // an argument it is defined over, which is the same fault — and is stated at the same
        // clause — as handing it a count its signature does not admit.
        if let Some(period) = period_argument(&characters, &call) {
            if !is_written_as_a_period(&period.text) {
                return Some(argument_count_failure(
                    &call.name,
                    true,
                    format!("The function {} takes a period, such as 1m.", call.name),
                    counted_clause(&call),
                ));
            }
            // A period is written in the unit that COUNTS the span, and each unit counts a span
            // inside the next larger one: a count past the greatest that unit counts names a span
            // the next unit expresses, so the call is written over no period the compiler builds
            // ([`period_past_its_unit_cap`]). The text at fault is the period itself.
            if let Some(over) = period_past_its_unit_cap(&period.text) {
                return Some(period_cap_failure(
                    &over,
                    &inside_text(&written, &call),
                    (
                        arguments_offset + period.at,
                        arguments_offset + period.at + period.text.chars().count(),
                    ),
                ));
            }
        }
        // A PERCENTILE answers the value standing at a rank among the group's values, and that
        // rank is a PERCENT: a number outside the percents is no rank, so the call computes
        // nothing and the literal the rank was written as is one the compiler cannot build the
        // call over.
        if let Some(rank) = percentile_rank(&characters, &call) {
            if !(LEAST_PERCENTILE_RANK..=GREATEST_PERCENTILE_RANK).contains(&rank.value) {
                return Some(invalid_literal_failure(
                    &rank.literal,
                    (
                        arguments_offset + rank.at,
                        arguments_offset + rank.at + rank.written.chars().count(),
                    ),
                ));
            }
        }
        // Every operand a call is written over carries a value of the TYPE that function computes
        // over there ([`OPERAND_TYPES`]): a literal of another type is a value the function is not
        // defined over, so the compiler cannot build the call.
        if let Some(failure) =
            operand_type_failure(&characters, &written, &call, counted_clause(&call))
        {
            return Some(failure);
        }
    }
    None
}

/// The least and the greatest rank a percentile may be asked at.
///
/// Source: the aggregation-functions list of the CloudWatch Logs Insights query syntax
/// `StartQuery` refers to, which writes the rank as a PERCENT (`pct(fieldName, value)`) — so the
/// percents are what it is named between, and a number outside them names no rank at all.
const LEAST_PERCENTILE_RANK: f64 = 0.0;

/// See [`LEAST_PERCENTILE_RANK`].
const GREATEST_PERCENTILE_RANK: f64 = 100.0;

/// A NUMBER the compiler read where the call it stands in cannot be built over it, as the
/// failure the query is refused with.
///
/// Such a query PARSES — the text is the number it is written as — so the diagnostic is about
/// the EXPRESSION rather than a symbol the parser stopped on: it names the literal the compiler
/// read, as the compiler writes a number of that kind ([`numeric_literal`]), and where that
/// literal stands. The pair it states is the literal's FIRST and LAST character, while the
/// modelled location carries one PAST the last, the way every compile failure of this service
/// reports one.
fn invalid_literal_failure(literal: &str, span: (usize, usize)) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = span;
    QueryCompileFailure {
        message: format!("{INVALID_EXPRESSION_PREFIX}{literal}"),
        refusal: Some(format!(
            "{INVALID_EXPRESSION_PREFIX}{literal} ([{start_char_offset},{}])",
            end_char_offset.saturating_sub(1)
        )),
        start_char_offset,
        end_char_offset,
    }
}

/// The fixed text such a refusal opens with, the literal the compiler read following it.
const INVALID_EXPRESSION_PREFIX: &str = "Expression is invalid: ";

/// `text` as the compiler WRITES the number it read it as, or `None` when it is no number.
///
/// A number carries the suffix of its type where the compiler names it: a whole number is read
/// as a long (recorded: a rank written `101` is named `101L`), and one with a fractional part as
/// a double.
///
/// A SIGN is no part of the number: it is an operator of the language's arithmetic
/// ([`EXPRESSION_OPERATORS`]) written over the number's magnitude, so the compiler names the
/// expression it BUILT — that operator applied to that magnitude, bracketed the way an
/// application is written — rather than the text it read the two from (recorded: a rank written
/// `-1` is named `(- 1L)`).
fn numeric_literal(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let (sign, magnitude) = match trimmed.chars().next()? {
        operator @ ('-' | '+') => (Some(operator), &trimmed[operator.len_utf8()..]),
        _ => (None, trimmed),
    };
    let literal = if let Ok(whole) = magnitude.parse::<i64>() {
        format!("{whole}{LONG_SUFFIX}")
    } else {
        format!("{}{DOUBLE_SUFFIX}", magnitude.parse::<f64>().ok()?)
    };
    Some(match sign {
        Some(operator) => format!("({operator} {literal})"),
        None => literal,
    })
}

/// The suffix the compiler writes a whole number with, and the one it writes a fractional number
/// with.
const LONG_SUFFIX: char = 'L';

/// See [`LONG_SUFFIX`].
const DOUBLE_SUFFIX: char = 'D';

/// The RANK a percentile call names: its value, the literal the compiler read it as and where
/// the text stands inside the command's arguments.
struct PercentileRank {
    /// The percent the call named.
    value: f64,
    /// That number as the compiler writes it ([`numeric_literal`]).
    literal: String,
    /// The text the query wrote, trimmed of the blanks around it.
    written: String,
    /// Where that text starts inside the command's arguments.
    at: usize,
}

/// The rank a percentile call names — its SECOND argument, read as the percent it is written as
/// — or `None` for a call to any other function, for one that names no rank (which the argument
/// count judges) and for one naming it as something other than a number, which is a question
/// about a record's values rather than about the query string.
fn percentile_rank(characters: &[char], call: &Call) -> Option<PercentileRank> {
    if !PERCENTILE_FUNCTIONS
        .iter()
        .any(|function| call.name.eq_ignore_ascii_case(function))
    {
        return None;
    }
    let written = argument_spans(characters, call).into_iter().nth(1)?;
    let value = written.text.parse::<f64>().ok()?;
    Some(PercentileRank {
        value,
        literal: numeric_literal(&written.text)?,
        written: written.text,
        at: written.at,
    })
}

/// The spellings of the aggregate that answers the value at a RANK, lowercased the way a call's
/// name is matched ([`crate::state::insights::expression::AggregateFunction::parse`] reads the
/// same two).
const PERCENTILE_FUNCTIONS: [&str; 2] = ["pct", "percentile"];

/// One argument of a call: its text as the query wrote it, trimmed, and where that text starts
/// inside the command's arguments.
struct Argument {
    text: String,
    at: usize,
}

/// Every TOP-LEVEL argument of `call`, each with its place: the argument text split on the
/// commas standing at the call's OWN bracket depth — a comma inside a nested call separates that
/// call's arguments instead, so `datefloor(coalesce(a, b), 1m)` is two arguments and not three.
///
/// Empty for a call whose brackets hold nothing but blank space: such a call was given none.
/// This is the ONE reading of a call's arguments, so a count and a failure about one of them
/// cannot disagree about where an argument starts or how many there are.
fn argument_spans(characters: &[char], call: &Call) -> Vec<Argument> {
    split_arguments(characters, characters, call)
}

/// The same split, reading each argument's TEXT from `source` rather than from the text the
/// split reads its structure in: the two carry the same characters at the same offsets, so an
/// argument's span is the same either way, and reading the text from the query's own characters
/// is what lets an argument that IS a literal read as that literal rather than as the blanks
/// standing for it ([`masked_literals`]).
///
/// Whether the call was given an argument AT ALL is read from `source` too: a call whose
/// brackets hold a LITERAL was handed that literal as an operand, however the structural text
/// stands for it.
fn split_arguments(characters: &[char], source: &[char], call: &Call) -> Vec<Argument> {
    let from = call.arguments_at.min(characters.len());
    let inside = arguments_text(characters, call);
    if arguments_text(source, call).trim().is_empty() {
        return Vec::new();
    }
    let mut arguments: Vec<Argument> = Vec::new();
    let mut text = String::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (index, character) in inside.chars().enumerate() {
        match character {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                arguments.push(trimmed_argument(&text, from + start));
                text.clear();
                start = index + 1;
                continue;
            }
            _ => {}
        }
        text.push(*source.get(from + index).unwrap_or(&character));
    }
    arguments.push(trimmed_argument(&text, from + start));
    arguments
}

/// One argument's text without the blanks around it, and where the text itself starts.
fn trimmed_argument(text: &str, at: usize) -> Argument {
    let leading = text.chars().count() - text.trim_start().chars().count();
    Argument {
        text: text.trim().to_string(),
        at: at + leading,
    }
}

/// How many operands the compiler READS inside `call`'s brackets: the arguments the call was
/// given ([`split_arguments`]), with every PERIOD among them that the call takes no span of time
/// for counted as the TWO operands it is written from.
///
/// A period is a number and the unit it counts (`5m`), and the grammar reads the two as one
/// operand where a span of time is TAKEN — the period argument of a bucketing or a truncation
/// ([`period_argument`]). A call that takes none has no such reading in hand there, so the number
/// and the unit written against it are two operands of its own list: a call written over one
/// period was handed two, which is the same fault — and is stated at the same clause — as handing
/// it any other count its signature does not admit ([`argument_count_failure`]).
///
/// The operands are counted in the text the QUERY wrote (`written`): an operand written as a
/// literal is one operand, so a call handed one is not a call short of an operand.
fn readable_argument_count(characters: &[char], written: &[char], call: &Call) -> usize {
    let operands = split_arguments(characters, written, call);
    if GROUPING_FUNCTIONS
        .iter()
        .chain(TRUNCATION_FUNCTIONS.iter())
        .any(|function| call.name.eq_ignore_ascii_case(function))
    {
        return operands.len();
    }
    operands
        .iter()
        .map(|argument| {
            if is_written_as_a_period(&argument.text) {
                2
            } else {
                1
            }
        })
        .sum()
}

/// The first call in `arguments` written over an operand the grammar does not admit THERE, as
/// the failure the query is refused with — `None` for a stage whose calls are all written over
/// operands of the form their function takes.
///
/// Two forms are judged:
///
/// * the all-records WILDCARD, which stands for the records of the group rather than for a value
///   read off one, so it is the operand of the one function the language writes over it
///   ([`WILDCARD_FUNCTION`]) and of no other;
/// * the operand of a function written over a FIELD ([`FIELD_OPERAND_FUNCTIONS`]): such a
///   function answers a property of the field itself — whether the record carries it, what it
///   holds unmasked — so its operand is a REFERENCE to a field and not a value. An arithmetic or
///   comparison expression and a call to another function each compute such a value, and a
///   LITERAL is one written out in the query, so none of the three is an operand the compiler can
///   build this call over.
///
/// The ways that goes wrong are reported the way the compiler reads each. A call written over a
/// value parses as the call it is written as, and the rule it broke is one CloudWatch Logs states
/// no sentence of its own for: the refusal is the fixed text a compile failure the service does
/// not diagnose carries ([`super::QUERY_NOT_COMPILED_MESSAGE`]) and the located clause is the
/// whole call. Written over NO operand at all — a separator with nothing between it and the
/// bracket that closes the call — there is no expression for the compiler to read, so the parse
/// STOPS where the field was owed: the symbol standing there and the place it sits
/// ([`super::stopped_at`]). `query` is the whole query the compiler read, which is the text that
/// place is a place in.
///
/// Only calls to functions the language DEFINES are judged: a name it defines none for is
/// reported as that ([`function_call_failure`]) rather than for the operands it was handed.
pub(super) fn operand_form_failure(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = masked_literals(command, arguments).chars().collect();
    // The operands as the QUERY wrote them: a literal operand is read as the literal it is here,
    // where the scan that finds the calls sees only the blanks standing for it
    // ([`masked_literals`]). Both carry the same characters at the same offsets, so a call found
    // in the one is a call of the other.
    let written: Vec<char> = arguments.chars().collect();
    for call in calls(&characters) {
        if !is_named_function(&call.name) {
            continue;
        }
        let operands = split_arguments(&written, &written, &call);
        if operands
            .iter()
            .any(|operand| operand.text.trim() == WILDCARD_OPERAND)
            && !call.name.eq_ignore_ascii_case(WILDCARD_FUNCTION)
        {
            return Some(unreadable_operand(
                &call,
                arguments_offset,
                WILDCARD_OPERAND_MESSAGE,
            ));
        }
        if !FIELD_OPERAND_FUNCTIONS
            .iter()
            .any(|function| call.name.eq_ignore_ascii_case(function))
        {
            continue;
        }
        for operand in operands {
            if operand.text.is_empty() {
                return Some(super::stopped_at(
                    query,
                    MISSING_FIELD_OPERAND_MESSAGE.to_string(),
                    arguments_offset + operand.at,
                ));
            }
            if is_a_computed_value(&operand.text) {
                return Some(unreadable_operand(
                    &call,
                    arguments_offset,
                    FIELD_OPERAND_MESSAGE,
                ));
            }
            if literal_type(&operand.text).is_some() {
                return Some(unreadable_operand(
                    &call,
                    arguments_offset,
                    LITERAL_FIELD_OPERAND_MESSAGE,
                ));
            }
        }
    }
    None
}

/// A call the compiler cannot read the operands of as the operands its function is written
/// over, as the failure the query is refused with: the rule is one CloudWatch Logs states no
/// sentence of its own for, so the refusal is the fixed text such a compile failure carries and
/// the clause located beside it is the whole call. `message` is the compiler's own account,
/// which the modelled `QueryCompileError` detail carries.
fn unreadable_operand(
    call: &Call,
    arguments_offset: usize,
    message: &str,
) -> QueryCompileFailure {
    QueryCompileFailure {
        message: message.to_string(),
        refusal: Some(super::QUERY_NOT_COMPILED_MESSAGE.to_string()),
        start_char_offset: arguments_offset + call.at,
        end_char_offset: arguments_offset + call.end,
    }
}

/// The operand standing for the RECORDS of a group rather than for a value read off one.
///
/// Source: the aggregation-functions list of the CloudWatch Logs Insights query syntax
/// `StartQuery` refers to, which writes it in the one signature that counts the records
/// themselves (`count(*)`); every other function of that list is written over a field or over a
/// value, so this operand is no operand of theirs.
const WILDCARD_OPERAND: &str = "*";

/// The one function the language writes over it, lowercased the way a call's name is matched.
const WILDCARD_FUNCTION: &str = "count";

/// What the compile error states for a call to any other function written over it. Fixed text —
/// it names nothing of the query, the clause at fault being located beside it.
const WILDCARD_OPERAND_MESSAGE: &str =
    "The query writes the all-records operand where a field is required.";

/// Whether `argument` COMPUTES a value rather than naming a field: a call to another function, or
/// an arithmetic or comparison expression — text carrying one of the operators the query language
/// writes those with ([`EXPRESSION_OPERATORS`]) where the operator is the argument's OWN, outside
/// any quoted name, inside which the characters belong to that name instead.
///
/// A call is a NAME the brackets holding its arguments open right after
/// ([`is_opened_by_a_name`]), which is how the language writes every one of its functions. A
/// bracket standing after no name GROUPS what it wraps, and a group around a field reference is
/// that same reference — `(a)` and `a` name one field — so the brackets alone compute nothing and
/// what they wrap is read on the same terms as the text around them.
fn is_a_computed_value(argument: &str) -> bool {
    let mut quote: Option<char> = None;
    // The last character read outside a quoted name, which is what says whether a bracket
    // opens a call's arguments or a group; the blanks a call may be written with before its
    // bracket are not part of either ([`is_opened_by_a_name`]).
    let mut preceding: Option<char> = None;
    for character in argument.chars() {
        match quote {
            Some(open) => {
                if character == open {
                    quote = None;
                }
            }
            None => match character {
                '\'' | '"' | '`' => quote = Some(character),
                // The brackets of a nested call, which is a value computed per record.
                '(' | '[' if preceding.is_some_and(is_opened_by_a_name) => return true,
                _ if EXPRESSION_OPERATORS.contains(&character) => return true,
                _ => {}
            },
        }
        if !character.is_whitespace() {
            preceding = Some(character);
        }
    }
    false
}

/// Whether a bracket written straight after `character` opens the ARGUMENTS of a call rather than
/// a group: a call's brackets stand after the name of the function
/// ([`is_name_character`], and the `@` and `.` a field's name carries), and a bracket after
/// anything else — the start of the text, a separator, another bracket — opens a group.
fn is_opened_by_a_name(character: char) -> bool {
    is_word_character(character)
}

/// The characters an ARITHMETIC or COMPARISON expression of the query language is written with:
/// the arithmetic operators the query syntax lists (`+`, `-`, `*`, `/`, `%`, `^`) and the
/// characters its comparisons are written from (`=`, `!`, `<`, `>`, `~`).
const EXPRESSION_OPERATORS: [char; 11] =
    ['+', '-', '*', '/', '%', '^', '=', '!', '<', '>', '~'];

/// The functions written over a FIELD rather than over a value, lowercased the way a call's name
/// is matched.
///
/// Source: the operations-and-functions list of the CloudWatch Logs Insights query syntax
/// `StartQuery` refers to, which writes each of these over a field name — `isPresent(fieldName)`,
/// `unmask(fieldName)` — and each answers a property of the FIELD and not of a value: whether the
/// record carries that field at all, and what the field holds with the masking of a data
/// protection policy taken off. A value computed per record is no field, so it is no operand of
/// one of these.
const FIELD_OPERAND_FUNCTIONS: [&str; 2] = ["ispresent", "unmask"];

/// What the compile error states for a call to one of [`FIELD_OPERAND_FUNCTIONS`] written over
/// something other than a field. Fixed text — it names nothing of the query, the clause at fault
/// being located beside it.
const FIELD_OPERAND_MESSAGE: &str = "The query writes an expression where a field is required.";

/// What the compile error states for such a call written over NO operand where a field was owed.
const MISSING_FIELD_OPERAND_MESSAGE: &str = "The query names no field where one is required.";

/// What the compile error states for such a call written over a LITERAL — a value the query
/// wrote out rather than a field of the records. Fixed text, like the two above.
const LITERAL_FIELD_OPERAND_MESSAGE: &str = "The query writes a literal where a field is required.";

/// The failure a call written over a LITERAL of another type than the one its function computes
/// over at that position is refused with — `None` for a call whose literals are all of the type
/// it takes, which is every call written over fields alone.
///
/// A function is defined over values of a TYPE: an arithmetic function computes over numbers and
/// a string function over text ([`OPERAND_TYPES`]), so a literal of the other type is a value
/// that function is not defined over and the compiler cannot build the call. Only a LITERAL is
/// judged — a field reference and a nested call carry whatever the record holds, which is a
/// question about the log events rather than about the query string.
///
/// Such a query PARSES — the text is the call it is written as — so the refusal states which way
/// the call is wrong and the span of the clause the compiler read the operands in, the way this
/// service's other diagnostics about the operands a call was given state one
/// ([`TYPE_MISMATCH_LABEL`], [`ArgumentCountClause`]). The modelled detail beside it names the two
/// types.
fn operand_type_failure(
    characters: &[char],
    written: &[char],
    call: &Call,
    clause: (usize, usize),
) -> Option<QueryCompileFailure> {
    let taken = OPERAND_TYPES
        .iter()
        .find(|(function, _)| call.name.eq_ignore_ascii_case(function))
        .map(|(_, types)| *types)?;
    for (position, argument) in split_arguments(characters, written, call)
        .iter()
        .enumerate()
    {
        // A signature written over a LIST of operands types every operand of the list, which is
        // the last position it names.
        let Some(required) = taken.get(position).or_else(|| taken.last()).copied() else {
            break;
        };
        let Some(carried) = literal_type(&argument.text) else {
            continue;
        };
        if required == OperandType::Either || carried == required {
            continue;
        }
        let (start_char_offset, end_char_offset) = clause;
        return Some(QueryCompileFailure {
            message: format!(
                "The query writes {} where {} is required.",
                carried.named(),
                required.named()
            ),
            refusal: Some(format!(
                "{TYPE_MISMATCH_LABEL} ([{start_char_offset},{}])",
                end_char_offset.saturating_sub(1)
            )),
            start_char_offset,
            end_char_offset,
        });
    }
    None
}

/// The TYPE of value a function computes over at one position of its signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OperandType {
    /// A number, which is what an arithmetic function computes over.
    Number,
    /// A string, which is what a string function computes over.
    Text,
    /// Anything a record may carry, for a position whose signature names no one type.
    Either,
}

impl OperandType {
    /// The type as a compile diagnostic names it.
    fn named(self) -> &'static str {
        match self {
            Self::Number => "a number",
            Self::Text => "a string",
            Self::Either => "a value",
        }
    }
}

/// The type each operand of a function carries, by position, for the functions whose signature
/// names one — lowercased the way a call's name is matched. The LAST position also types every
/// further operand, which is what types the whole list of a function written over one.
///
/// Source: the operations-and-functions list of the CloudWatch Logs Insights query syntax
/// `StartQuery` refers to, the same document [`FUNCTION_ARITIES`] is read off, which names the
/// operands of each signature: the ARITHMETIC functions are written over numbers
/// (`abs(a)`, `sqrt(a)`, and `greatest`/`least` over a list of them), and the STRING functions
/// over strings — `strlen(string)`, `strcontains(string1, string2)`, `replace(string1, string2,
/// string3)`, `substr(string1, number1[, number2])`, whose index operands are numbers, and the
/// IP-address functions, which read an address and a subnet written as text. A function whose
/// signature names no one type for an operand (`coalesce`, `concat`, an aggregation over
/// whatever a field holds) is absent, and an operand of no definite type inside a signature that
/// is here is [`OperandType::Either`].
const OPERAND_TYPES: [(&str, &[OperandType]); 27] = [
    // Arithmetic.
    ("abs", &[OperandType::Number]),
    ("ceil", &[OperandType::Number]),
    ("floor", &[OperandType::Number]),
    ("sqrt", &[OperandType::Number]),
    ("log", &[OperandType::Number]),
    ("greatest", &[OperandType::Number]),
    ("least", &[OperandType::Number]),
    // Strings.
    ("strlen", &[OperandType::Text]),
    ("isempty", &[OperandType::Text]),
    ("isblank", &[OperandType::Text]),
    ("lower", &[OperandType::Text]),
    ("tolower", &[OperandType::Text]),
    ("upper", &[OperandType::Text]),
    ("toupper", &[OperandType::Text]),
    ("trim", &[OperandType::Text]),
    ("ltrim", &[OperandType::Text]),
    ("rtrim", &[OperandType::Text]),
    (
        "replace",
        &[OperandType::Text, OperandType::Text, OperandType::Text],
    ),
    (
        "strcontains",
        &[OperandType::Text, OperandType::Text, OperandType::Either],
    ),
    (
        "substr",
        &[OperandType::Text, OperandType::Number, OperandType::Number],
    ),
    // IP addresses.
    ("isvalidip", &[OperandType::Text]),
    ("isvalidipv4", &[OperandType::Text]),
    ("isvalidipv6", &[OperandType::Text]),
    ("isipinsubnet", &[OperandType::Text, OperandType::Text]),
    ("isipv4insubnet", &[OperandType::Text, OperandType::Text]),
    ("isipv6insubnet", &[OperandType::Text, OperandType::Text]),
    // Datetime: the instant a conversion reads is epoch milliseconds, which is a number.
    ("frommillis", &[OperandType::Number]),
];

/// The type the LITERAL `text` carries, or `None` for text that is no literal at all — a field
/// reference, an expression or a call, each of which carries whatever the record holds.
///
/// A literal is written the way the query language writes one: a quoted string, and a number
/// written as its digits (with the sign and the fractional part a number may carry). Text that
/// opens with a digit and goes on with something else is no number — a period (`5m`) is read
/// where a span of time is taken ([`is_written_as_a_period`]) and is no literal of a type here.
fn literal_type(text: &str) -> Option<OperandType> {
    let trimmed = text.trim();
    let first = trimmed.chars().next()?;
    if matches!(first, '\'' | '"') {
        return Some(OperandType::Text);
    }
    if !first.is_ascii_digit() && !matches!(first, '-' | '+' | '.') {
        return None;
    }
    trimmed.parse::<f64>().ok().map(|_| OperandType::Number)
}

/// Refuse a `filterIndex` command whose operand CALLS a function.
///
/// That command compares a field with a value or with a list of values, and the comparison is
/// answered from the index the log group keeps over that field; a call computes a value per
/// record, which no index holds, so a call is no operand of this command. Such a query PARSES
/// — the text is the call it is written as — and the rule it broke is one CloudWatch Logs
/// states no sentence of its own for: the refusal is the fixed text a compile failure the
/// service does not diagnose carries ([`super::QUERY_NOT_COMPILED_MESSAGE`]), so the message
/// explains no rule this emulator would be alone in wording. The location is the clause at
/// fault, the whole call, and the modelled detail beside it carries the compiler's own account
/// of what it is.
///
/// Whether the field the command names is one the group INDEXES is a question about the
/// account's index policies rather than about the query string, so it is not asked here.
pub(super) fn index_filter_call(
    arguments: &str,
    arguments_offset: usize,
) -> Result<(), QueryCompileFailure> {
    let masked: Vec<char> = masked_literals(super::FILTER_INDEX, arguments)
        .chars()
        .collect();
    let Some(call) = calls(&masked).into_iter().next() else {
        return Ok(());
    };
    Err(QueryCompileFailure {
        message: INDEX_FILTER_FIELD_MESSAGE.to_string(),
        refusal: Some(super::QUERY_NOT_COMPILED_MESSAGE.to_string()),
        start_char_offset: arguments_offset + call.at,
        end_char_offset: arguments_offset + call.end,
    })
}

/// The compiler's own account of a `filterIndex` command whose operand is a CALL, which the
/// modelled `QueryCompileError` detail carries: the rule the command broke, which is about its
/// operand. Fixed text, naming nothing of the query.
const INDEX_FILTER_FIELD_MESSAGE: &str =
    "FilterIndex compilation Failed : FilterIndex operation does not support a function \
     expression as an operand";

/// Refuse a `sort` or `dedup` command whose key CALLS a function.
///
/// Those commands take the FIELDS they name — `sort` orders the records by them and `dedup` keeps
/// the first record of each distinct combination of them — so a key of either is a reference to a
/// field: the grammar reads the name and then the next key, the order to sort it in, or the end of
/// the command, and a bracket opening a call's operands is none of those — so the parse STOPS at
/// that bracket, which is the symbol the compiler reports and where it sits
/// ([`super::stopped_at`]). `query` is the whole query the compiler read, which is the text that
/// place is a place in.
///
/// Whether the field a key names is one the records carry is a question about the log events
/// rather than about the query string, so it is not asked here.
pub(super) fn field_key_call(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Result<(), QueryCompileFailure> {
    let masked: Vec<char> = masked_literals(command, arguments).chars().collect();
    let Some(call) = calls(&masked).into_iter().next() else {
        return Ok(());
    };
    Err(super::stopped_at(
        query,
        field_key_message(command),
        arguments_offset + call.at + call.name.chars().count(),
    ))
}

/// What the compile error states for such a command. It names the COMMAND the query wrote — its
/// one variable part — and nothing else of the query, the symbol the parse stopped on being stated
/// beside it.
fn field_key_message(command: &str) -> String {
    format!("The {command} command takes the fields it names, not a value computed per record.")
}

/// The failure a stage that writes a function's NAME where the brackets its operands go in never
/// open is refused with — `None` for a stage whose function names are all written as calls.
///
/// Every function of the query language is written as a CALL: the name, and right after it the
/// brackets its operands stand between (`latest(fieldName)`). A name the language defines a
/// function for, written with an operand BESIDE it instead, is therefore no call — and the
/// grammar writes nothing else there either, so the parse STOPS at that operand: the symbol
/// standing where the brackets were owed and the place it sits ([`super::stopped_at`]). A bare
/// name with no operand after it is left alone: nothing says the name was meant as a call rather
/// than as a field a record carries under it.
///
/// `query` is the whole query the compiler read, which is the text that place is a place in.
pub(super) fn uncalled_function_failure(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = masked_literals(command, arguments).chars().collect();
    let written = words(&characters);
    for (index, word) in written.iter().enumerate() {
        if !is_named_function(&word.text) {
            continue;
        }
        let after = word.at + word.text.chars().count();
        // A name the arguments it is given open right after IS a call.
        if characters.get(after) == Some(&'(') {
            continue;
        }
        // A QUOTED name is a field reference, which is how a query writes a field whose name
        // carries anything a bare name may not — the function the language defines under that
        // name is not what such a reference means.
        if word.at > 0 && matches!(characters[word.at - 1], '`' | '"' | '\'') {
            continue;
        }
        let Some(next) = written.get(index + 1) else {
            continue;
        };
        // Only BLANKS stand between the name and what follows it: an operator or a separator
        // between the two makes the name an operand of its own rather than a call missing its
        // brackets.
        if characters
            .get(after..next.at.min(characters.len()))
            .unwrap_or_default()
            .iter()
            .any(|character| !character.is_whitespace())
        {
            continue;
        }
        // A KEYWORD after the name opens a clause of the command, so the name stands on its own
        // there and is read as a field.
        if CLAUSE_WORDS
            .iter()
            .any(|keyword| next.text.eq_ignore_ascii_case(keyword))
        {
            continue;
        }
        return Some(super::stopped_at(
            query,
            format!(
                "The function {} takes the operands it computes over in brackets.",
                word.text
            ),
            arguments_offset + after,
        ));
    }
    None
}

/// The words the query language writes as KEYWORDS rather than as operands, lowercased: the
/// clause keywords (`as`, `by`, `into`, `OUTPUT`), the operators it writes as words, the sort
/// orders, and the keyword a row bound may be written with.
///
/// Source: the CloudWatch Logs Insights query syntax `StartQuery` refers to, which writes each of
/// these as part of a command's own grammar — so a word standing after a name is an OPERAND only
/// when it is none of them.
pub(super) const CLAUSE_WORDS: [&str; 12] = [
    super::AS, "by", "into", "output", "asc", "desc", "any", "like", "in", "and", "or", "not",
];

/// One WORD of a command's arguments: a run of the characters a name is written from, and where
/// that run starts.
///
/// A field reference is part of the same word as the name it refers to, so the `@` a system field
/// opens with and the `.` a member of a structure is addressed through belong to the word.
fn words(characters: &[char]) -> Vec<Argument> {
    let mut found: Vec<Argument> = Vec::new();
    let mut index = 0usize;
    while index < characters.len() {
        if !is_word_character(characters[index]) {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < characters.len() && is_word_character(characters[end]) {
            end += 1;
        }
        found.push(Argument {
            text: characters[index..end].iter().collect(),
            at: index,
        });
        index = end.max(index + 1);
    }
    found
}

/// Whether `character` stands inside one such word.
fn is_word_character(character: char) -> bool {
    is_name_character(character) || matches!(character, '@' | '.')
}

/// One function CALL inside a command's arguments: a name the arguments it is given open right
/// after, which is how every one of the language's functions is written.
struct Call {
    /// The name the call used, as the query string wrote it.
    name: String,
    /// The character offset of the first character of that name.
    at: usize,
    /// The offset of the first character INSIDE the call's brackets.
    arguments_at: usize,
    /// One past the bracket that closes the call.
    end: usize,
}

/// Every call in `characters`, in the order a left-to-right read finds them — so a call
/// another call's arguments carry is found as well, after the call that carries it.
fn calls(characters: &[char]) -> Vec<Call> {
    let mut found: Vec<Call> = Vec::new();
    let mut index = 0usize;
    while index < characters.len() {
        if !is_name_start(characters[index]) {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < characters.len() && is_name_character(characters[end]) {
            end += 1;
        }
        // A name is a function CALL only where the arguments it is given open right after it,
        // which is how every one of the language's functions is written.
        if characters.get(end) == Some(&'(') {
            found.push(Call {
                name: characters[index..end].iter().collect(),
                at: index,
                arguments_at: end + 1,
                end: call_end(characters, end),
            });
        }
        index = end.max(index + 1);
    }
    found
}

/// The text standing INSIDE `call`'s brackets, as the query wrote it (with its literals blanked
/// out, the way the scan reads them).
///
/// Empty for a call whose brackets hold nothing and for one the query never closed, whose
/// opening bracket is the last character there is: the end of the text is then where the
/// arguments would have started, so there is nothing between the two.
fn arguments_text(characters: &[char], call: &Call) -> String {
    let from = call.arguments_at.min(characters.len());
    let until = call.end.saturating_sub(1).min(characters.len()).max(from);
    characters[from..until].iter().collect()
}

/// The function that parses a field's JSON text into an addressable structure, lowercased the
/// way a call's name is matched.
pub const JSON_PARSE: &str = "jsonparse";

/// One PAST the last character of the function call whose opening bracket stands at `open` in
/// `characters` — the bracket that closes it, counting the brackets nested inside the
/// arguments so a call taking another call is one clause.
///
/// A call the query never closed runs to the end of the text in hand, which is all there is of
/// it to point at.
fn call_end(characters: &[char], open: usize) -> usize {
    let mut depth = 0usize;
    for (offset, character) in characters.iter().enumerate().skip(open) {
        match character {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return offset + 1;
                }
            }
            _ => {}
        }
    }
    characters.len()
}

/// The fixed text such a refusal opens with, the name the call used following it.
const UNKNOWN_FUNCTION_PREFIX: &str = "Unrecognized function name: ";

/// The clause a failure about the OPERANDS a call was given points at
/// ([`argument_count_failure`]) — which is the clause whose operands the compiler counted, and
/// that follows from the grammar of the command the call stands in.
#[derive(Debug, Clone, Copy)]
pub(super) enum ArgumentCountClause {
    /// The span given: the offending COMMAND, which is what a command acting on ONE operand
    /// clause has its calls counted in (recorded: the pair spans the whole command, the command
    /// word before the call included).
    Command((usize, usize)),
    /// The EXPRESSION the offending call stands in — the offending call's own name through the
    /// last character of that expression, its `as <alias>` clause included — which is what a
    /// command acting on a LIST of expressions, each read as an expression of its own, has its
    /// calls counted in (recorded: a spread given a second argument inside a `stats` is reported
    /// from its own name through the end of the aliased expression it heads, and a bucketing call
    /// in the grouping clause of a `stats` from its own name to its own closing bracket, which is
    /// where the expression it stands in ends, and not from the aggregation before it).
    OffendingCall,
}

/// One PAST the last character of the EXPRESSION `call` stands in, inside a clause written as a
/// LIST of expressions ([`ArgumentCountClause::OffendingCall`]).
///
/// Such a clause is read expression by expression, and ONE expression is everything from where it
/// opens up to the next separator of the list: a comma standing at the clause's own bracket
/// depth, or the keyword that opens the clause a `stats` command groups by, which is a clause of
/// its own rather than another item of the list. An expression's `as <alias>` clause is part of
/// it — the alias names what the expression computes — so a count failure about a call inside one
/// is placed through the end of the aliased expression and not at the call's own closing bracket.
/// The blanks between one expression and the next belong to neither, so the span closes on the
/// last character the expression itself wrote.
///
/// A call standing INSIDE another call reads the expression that carries it, because the
/// expression the compiler could not build is the whole item either way; the span still OPENS at
/// the offending call ([`function_call_failure`]).
fn counted_expression_end(characters: &[char], call: &Call) -> usize {
    let at = call.at.min(characters.len());
    let mut depth = 0usize;
    let mut index = 0usize;
    let mut end = characters.len();
    while index < characters.len() {
        match characters[index] {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        let separator = if depth == 0 {
            expression_separator(characters, index)
        } else {
            None
        };
        match separator {
            Some(_) if index > at => {
                end = index;
                break;
            }
            Some(width) => index += width,
            None => index += 1,
        }
    }
    while end > at && characters[end - 1].is_whitespace() {
        end -= 1;
    }
    end.max(call.end.min(characters.len()))
}

/// How many characters the separator standing at `index` is long, or `None` where no separator of
/// a list of expressions stands there ([`counted_expression_end`]): a comma, and the whole word
/// that opens the clause a `stats` command groups by.
fn expression_separator(characters: &[char], index: usize) -> Option<usize> {
    if characters[index] == ',' {
        return Some(1);
    }
    let width = GROUPING_CLAUSE_KEYWORD.chars().count();
    let opens = index == 0 || !is_name_character(characters[index - 1]);
    let ends = characters
        .get(index + width)
        .is_none_or(|character| !is_name_character(*character));
    let word: String = characters[index..].iter().take(width).collect();
    (opens && ends && word.eq_ignore_ascii_case(GROUPING_CLAUSE_KEYWORD)).then_some(width)
}

/// The keyword a `stats` command writes the keys it groups by after, which separates that clause
/// from the aggregations before it: "the aggregates come first and the grouping follows a `by`
/// clause" (`stats count(*) as total by level, bin(5m)`).
pub(super) const GROUPING_CLAUSE_KEYWORD: &str = "by";

/// A call handed a number of arguments its function is not written over, as the failure the
/// query is refused with: `detail` is the compiler's own account of what is wrong, which the
/// modelled `QueryCompileError` carries beside the place, `too_few` says which way the count is
/// wrong, and `clause` is the span of the text whose operands the compiler counted
/// ([`ArgumentCountClause`]).
///
/// WHICH SENTENCE the refusal states follows from how the compiler reads the call:
///
/// * a function the compiler reads AS A CALL — one it resolves by name, and one whose grammar
///   form is written over a LIST of operands, where the list itself is what that form writes —
///   has its operands counted after the call is read, so the refusal names which way the count
///   is wrong and the span of that clause, the way this service's positional
///   diagnostics state one ([`TOO_FEW_ARGUMENTS_LABEL`], [`super::already_defined_failure`]);
/// * a function the query grammar admits only in a FIXED operand form of its own
///   ([`is_fixed_operand_form`]) is not read as a call at all when its operands are not the
///   ones that form writes, so there is no call for the compiler to report a count for: the
///   refusal is the fixed text a compile failure the service states no diagnosis for carries
///   ([`super::QUERY_NOT_COMPILED_MESSAGE`]), naming nothing of the query and no place.
///
/// Either way the place is in the modelled detail beside the sentence, which is where this
/// structure reports one.
fn argument_count_failure(
    name: &str,
    too_few: bool,
    detail: String,
    clause: (usize, usize),
) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = clause;
    let refusal = if is_fixed_operand_form(name) {
        super::QUERY_NOT_COMPILED_MESSAGE.to_string()
    } else {
        let label = if too_few {
            TOO_FEW_ARGUMENTS_LABEL
        } else {
            TOO_MANY_ARGUMENTS_LABEL
        };
        format!(
            "{label} ([{start_char_offset},{}])",
            end_char_offset.saturating_sub(1)
        )
    };
    QueryCompileFailure {
        message: detail,
        refusal: Some(refusal),
        start_char_offset,
        end_char_offset,
    }
}

/// The fixed text a call given FEWER arguments than its function takes is refused with, the
/// span of the clause at fault following it. It states which way the call is wrong and
/// nothing else: neither the name the call used nor how many arguments either side counted.
const TOO_FEW_ARGUMENTS_LABEL: &str = "Too Few Arguments";

/// The same for a call given MORE of them than its function takes.
const TOO_MANY_ARGUMENTS_LABEL: &str = "Too Many Arguments";

/// The same for a call written over an operand whose type its function does not compute over
/// ([`operand_type_failure`]). It states which way the call is wrong and nothing else: neither the
/// name the call used nor which of its operands carried the other type.
const TYPE_MISMATCH_LABEL: &str = "Type Mismatch";

/// The functions the query grammar admits only in a FORM of its own, rather than as one more
/// call it resolves by name, lowercased the way a call's name is matched:
///
/// * the arithmetic functions written over ONE operand, which stand where that arithmetic
///   expression stands — the group the query-syntax documentation lists under arithmetic
///   operations. The two arithmetic functions written over a LIST of operands (`greatest`,
///   `least`) are deliberately absent: a list is what a CALL is written with, so the compiler
///   resolves those two by name and reports the count a call of one was given (recorded: a call
///   to one of them given no operand at all is refused with that count rather than with the
///   undiagnosed sentence);
/// * the non-aggregation `stats` functions, which stand only among the items of a `stats`
///   command, over the group that command folds ([`aggregate_call_failure`]).
///
/// A call to one of these with operands that form does not write is no expression the compiler
/// can read, so it is refused as a query that does not compile rather than with a count
/// ([`argument_count_failure`]) — but only where the form writes a DEFINITE number of operands,
/// which is what [`is_fixed_operand_form`] decides.
const GRAMMAR_FORM_FUNCTIONS: [&str; 11] = [
    // Arithmetic. The two written over a LIST of operands (`greatest`, `least`) stand here with
    // the rest of the group, and are read as calls all the same because that list is part of
    // their form ([`is_fixed_operand_form`]).
    "abs",
    "ceil",
    "floor",
    "greatest",
    "least",
    "log",
    "sqrt",
    // The non-aggregation `stats` functions.
    "earliest",
    "latest",
    "sortsfirst",
    "sortslast",
];

/// Whether the grammar reads `name` ONLY in a form written over a definite number of operands,
/// matched however the call cased it — one of [`GRAMMAR_FORM_FUNCTIONS`] whose signature has an
/// upper count ([`FUNCTION_ARITIES`]).
///
/// A grammar-form function written over a LIST of operands instead — a signature with no upper
/// count, which takes any number of them from the one it needs upwards — is read as a CALL all
/// the same: the operand list is what that form writes, so the brackets and what stands between
/// them parse, and the only thing left to judge is how many operands were written, which the
/// compiler reports as a count ([`argument_count_failure`]). A fixed form has no such list to
/// read, so a call outside the count it writes is no expression at all.
fn is_fixed_operand_form(name: &str) -> bool {
    let lowercased = name.to_lowercase();
    GRAMMAR_FORM_FUNCTIONS.contains(&lowercased.as_str())
        && function_arity(&lowercased).is_some_and(|arity| arity.most.is_some())
}

/// The first call in `arguments` to a function that computes over a GROUP, as the failure the
/// query is refused with — `None` for a stage calling none.
///
/// An aggregation function, and the non-aggregation `stats` functions beside it, compute over
/// the group a `stats` command folds: there is no group in hand anywhere else in a pipeline, so
/// a call to one in any other command is an expression the compiler cannot build. Such a query
/// PARSES — the text is the call it is written as — so the refusal states the rule the query
/// broke, the offending command and where that command stands, which is how this service states
/// the same rule for the other surface that can write one (a SQL statement filtering its groups
/// on an aggregate function expression, [`crate::state::insights::sql`]).
///
/// `squeezed` is the offending command as that sentence names it — the command word and what it
/// acts on, with the blanks between them taken out — and `clause` is the command's span.
pub(super) fn aggregate_call_failure(
    command: &str,
    arguments: &str,
    squeezed: &str,
    clause: (usize, usize),
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = masked_literals(command, arguments).chars().collect();
    if !calls(&characters)
        .iter()
        .any(|call| AggregateFunction::parse(&call.name.to_lowercase()).is_some())
    {
        return None;
    }
    let (start_char_offset, end_char_offset) = clause;
    let rule = format!(
        "{}{squeezed}",
        crate::state::insights::sql::NO_AGGREGATE_IN_FILTER_PREFIX
    );
    Some(QueryCompileFailure {
        refusal: Some(format!(
            "{rule} ([{start_char_offset},{}])",
            end_char_offset.saturating_sub(1)
        )),
        message: rule,
        start_char_offset,
        end_char_offset,
    })
}

/// The failure a `stats` command that both RANKS a field's values and groups its records is
/// refused with — `None` for a command that does one or neither.
///
/// The aggregate that answers a field's most frequent values RANKS the values of the field it is
/// computed over, which groups the records by that field; a `by` clause groups them again, so a
/// command writing both asks for one grouping and another, which is not an aggregation the
/// language compiles. Such a query PARSES — the aggregate is the call it is written as and the
/// clause is the clause it is written as — so the diagnostic states the rule the command broke
/// AND the pipeline that answers the same question instead ([`GROUPED_RANKING_PREFIX`]), then
/// names the FUNCTION the query may not write there and the span the offending ITEM occupies —
/// the call and the clause naming the column it is reported under ([`item_end`]) — the way this
/// service's diagnostics about a function name state one ([`UNKNOWN_FUNCTION_PREFIX`]).
///
/// `arguments_offset` is where the command's arguments start in the query, so the span is the
/// offending call's own place in it.
pub(super) fn grouped_ranking_failure(
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = masked_literals(command, arguments).chars().collect();
    let ranking = calls(&characters).into_iter().find(|call| {
        AggregateFunction::parse(&call.name.to_lowercase())
            .is_some_and(AggregateFunction::is_top_ranked)
    })?;
    if !groups_its_records(&characters) {
        return None;
    }
    let (start_char_offset, end_char_offset) = (
        arguments_offset + ranking.at,
        arguments_offset + item_end(&characters, ranking.end),
    );
    let rule = format!("{GROUPED_RANKING_PREFIX}{}", ranking.name);
    Some(QueryCompileFailure {
        refusal: Some(format!(
            "{rule} ([{start_char_offset},{}])",
            end_char_offset.saturating_sub(1)
        )),
        message: rule,
        start_char_offset,
        end_char_offset,
    })
}

/// The text such a refusal opens with, the offending function's name following it: WHICH rule the
/// call broke, and the pipeline a caller writes instead to get the same answer — the ranking
/// spelled out as a count grouped by both fields, ordered and cut to the count the ranking named.
/// Fixed text, the placeholders of that remediation pipeline included, since it is a FORM and not
/// a rewriting of the submitted query; the only variable parts of the whole sentence are the name
/// the call used and the span the item it opens occupies.
const GROUPED_RANKING_PREFIX: &str =
    "topk does not support group-by. Use: stats count(*) as cnt by <field>, <group_field> | sort \
     cnt desc | head <k>: ";

/// One PAST the last character of the `stats` ITEM whose call ends at `call_end`: the call
/// together with the `as <alias>` clause that NAMES the column the item is reported under, where
/// the command wrote one.
///
/// An item of a `stats` command is the computation and the name the command reports it under, so
/// the clause a diagnostic points at is both: a span over the call alone would leave the alias
/// that names it outside the offending text. An item written without an alias is the call alone,
/// there being nothing else of it to point at; an alias written between backticks — how this
/// language writes a name carrying characters a bare word cannot — is that whole delimited name.
fn item_end(characters: &[char], call_end: usize) -> usize {
    let past_blanks = |from: usize| {
        let mut at = from;
        while at < characters.len() && characters[at].is_whitespace() {
            at += 1;
        }
        at
    };
    let past_word = |from: usize| {
        let mut at = from;
        while at < characters.len() && is_word_character(characters[at]) {
            at += 1;
        }
        at
    };
    let keyword_at = past_blanks(call_end);
    let keyword_ends = past_word(keyword_at);
    let keyword: String = characters[keyword_at..keyword_ends].iter().collect();
    if !keyword.eq_ignore_ascii_case(super::AS) {
        return call_end;
    }
    let alias_at = past_blanks(keyword_ends);
    if characters.get(alias_at) == Some(&DELIMITED_NAME_QUOTE) {
        return characters
            .iter()
            .enumerate()
            .skip(alias_at + 1)
            .find(|(_, character)| **character == DELIMITED_NAME_QUOTE)
            .map_or(characters.len(), |(at, _)| at + 1);
    }
    let alias_ends = past_word(alias_at);
    if alias_ends == alias_at {
        // An `as` with no name after it names nothing, so the item is the call alone.
        call_end
    } else {
        alias_ends
    }
}

/// The character this query language writes a name carrying characters a bare word cannot
/// between.
const DELIMITED_NAME_QUOTE: char = '`';

/// Whether a `stats` command's arguments carry the clause that GROUPS its records: the keyword
/// that opens it ([`GROUPING_CLAUSE_KEYWORD`]), written as a word of its own outside every call's
/// brackets — a word inside a call's arguments belongs to that call.
fn groups_its_records(characters: &[char]) -> bool {
    words(characters).into_iter().any(|word| {
        word.text.eq_ignore_ascii_case(GROUPING_CLAUSE_KEYWORD)
            && bracket_depth_at(characters, word.at) == 0
    })
}

/// How many brackets stand OPEN before `at`, counting from the start of the arguments: the depth
/// the text at that offset sits at, which is zero for text the command itself wrote.
fn bracket_depth_at(characters: &[char], at: usize) -> usize {
    characters[..at.min(characters.len())]
        .iter()
        .fold(0usize, |depth, character| match character {
            '(' | '[' => depth.saturating_add(1),
            ')' | ']' => depth.saturating_sub(1),
            _ => depth,
        })
}

/// The PERIOD a call was given — its LAST argument, as the query wrote it — or `None` for a
/// call to a function that takes none and for one that was given no argument at all (which the
/// argument count above judges).
///
/// Two kinds of call take a span of time: the TRUNCATIONS, which take it beside the timestamp
/// they truncate (`datefloor(a, p)`, `dateceil(a, p)`), and the GROUPINGS, which bucket an
/// instant by it — written with the span alone (`bin(5m)`) or with the field it is taken over
/// beside it (`bin(fieldName, 5m)`). Either way the span is the call's LAST argument, read as a
/// TOP-LEVEL one ([`argument_spans`]) so a call whose other argument is itself a call of several
/// arguments reads its own period and not part of that call's.
fn period_argument(characters: &[char], call: &Call) -> Option<Argument> {
    let named = |catalogue: &[&str]| {
        catalogue
            .iter()
            .any(|function| call.name.eq_ignore_ascii_case(function))
    };
    let groups_by_it = named(&GROUPING_FUNCTIONS);
    if !groups_by_it && !named(&TRUNCATION_FUNCTIONS) {
        return None;
    }
    let mut arguments = argument_spans(characters, call);
    // A truncation's period is the argument BESIDE the timestamp, so a call that wrote only the
    // timestamp wrote no period and is short of an argument instead ([`FUNCTION_ARITIES`]).
    if arguments.len() < 2 && !groups_by_it {
        return None;
    }
    arguments.pop()
}

/// Whether `text` is written as a PERIOD: a number AND, written against it, the unit that
/// number counts.
///
/// A period is "a number and a unit" — the form the query syntax writes every period in
/// (`bin(5m)`, `datefloor(@timestamp, 1h)`) — so a bare number names no span: which unit it
/// counts is exactly what it does not say. The unit is part of the same word as the number, so
/// text that separates the two writes no period either. The units are the ones one reading of a
/// period admits ([`crate::state::insights::expression::period`]), so a period the compiler
/// accepts is one the run buckets by.
fn is_written_as_a_period(text: &str) -> bool {
    let trimmed = text.trim();
    let unit =
        trimmed.trim_start_matches(|character: char| character.is_ascii_digit() || character == '.');
    !unit.is_empty()
        && !unit.starts_with(|character: char| character.is_whitespace())
        && crate::state::insights::expression::period(trimmed).is_some()
}

/// The functions that truncate a timestamp to a PERIOD, lowercased the way a call's name is
/// matched.
const TRUNCATION_FUNCTIONS: [&str; 2] = ["datefloor", "dateceil"];

/// The compiler's account of a PERIOD counting more of its unit than a period written in that
/// unit counts, or `None` for a period inside its unit's cap.
///
/// A period is a number and the unit that number counts, and each unit counts a span INSIDE the
/// next larger one a period is written in: a thousand milliseconds are a second, sixty seconds a
/// minute, sixty minutes an hour, twenty-four hours a day and seven days a week. The greatest a
/// unit counts is therefore the count the next unit stands for ([`PERIOD_UNIT_CAPS`]), and a
/// number past it names a span that unit does not count — a duration the next unit up expresses.
/// Weeks are the largest unit a period is written in a FIXED span of
/// ([`crate::state::insights::expression::period`]), so a count of them is bounded by the span a
/// period may name and by nothing smaller.
fn period_past_its_unit_cap(text: &str) -> Option<PeriodOverItsCap> {
    let trimmed = text.trim();
    let digits: String = trimmed
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let count = digits.parse::<f64>().ok()?;
    let unit = trimmed[digits.len()..].trim().to_string();
    let (at, cap) = PERIOD_UNIT_CAPS
        .iter()
        .enumerate()
        .find(|(_, (spellings, _, _))| {
            spellings
                .iter()
                .any(|spelling| unit.eq_ignore_ascii_case(spelling))
        })
        .map(|(at, (_, cap, _))| (at, *cap))?;
    (count > f64::from(cap)).then(|| PeriodOverItsCap {
        unit,
        cap,
        counted: period_in_the_unit_that_counts_it(count, at),
    })
}

/// A period's unit as the call wrote it, the greatest count that unit counts, and the SAME span
/// written in the unit that does count it where that unit counts a WHOLE number of it
/// ([`period_in_the_unit_that_counts_it`]).
struct PeriodOverItsCap {
    unit: String,
    cap: u32,
    counted: Option<String>,
}

/// The span `count` of the unit at `at` names, written as the PERIOD a larger unit writes it as —
/// the count divided by what that unit counts, in the next unit up, and on up until the count is
/// one that unit counts — and `None` where no larger unit counts a WHOLE number of that span.
///
/// The greatest count a unit counts IS what the next unit up stands for ([`PERIOD_UNIT_CAPS`]:
/// a thousand milliseconds are a second, sixty seconds a minute), so dividing by it converts the
/// span into that unit without changing the span. A span that comes out WHOLE there is a period
/// the language writes — the very period the caller may write instead — while one that does not is
/// a span no period of a larger unit names, so there is no such period to state and the diagnostic
/// closes with the guidance sentence instead ([`period_cap_failure`]). A converted period is
/// therefore never a rounded or a fractional one.
fn period_in_the_unit_that_counts_it(count: f64, at: usize) -> Option<String> {
    let mut count = count;
    let mut index = at;
    let mut unit = PERIOD_UNIT_CAPS
        .get(at)
        .and_then(|(spellings, _, _)| spellings.first().copied())
        .unwrap_or_default();
    while let Some((_, cap, larger)) = PERIOD_UNIT_CAPS.get(index) {
        if count <= f64::from(*cap) {
            break;
        }
        count /= f64::from(*cap);
        unit = larger;
        index += 1;
    }
    (count.fract() == 0.0).then(|| {
        format!(
            "{}{unit}",
            crate::state::insights::expression::render_number(count)
        )
    })
}

/// The greatest count each unit of a period counts, with the spellings that unit is written in and
/// the unit that count stands for one of — the same spellings one reading of a period admits
/// ([`crate::state::insights::expression::period`]), so a period the compiler accepts is one
/// the run buckets by, and the larger unit is the one a span past the cap is written in.
const PERIOD_UNIT_CAPS: [(&[&str], u32, &str); 5] = [
    (&["ms"], 1_000, "s"),
    (&["s", "sec", "secs", "second", "seconds"], 60, "m"),
    (&["m", "min", "mins", "minute", "minutes"], 60, "h"),
    (&["h", "hr", "hrs", "hour", "hours"], 24, "d"),
    (&["d", "day", "days"], 7, "w"),
];

/// The failure a call whose period counts more of its unit than that unit counts is refused with.
///
/// Such a query PARSES — the period is the span it is written as — so the diagnostic is the
/// COMPILE FAILURE of the bucketing rather than a symbol the parser stopped on, in the form this
/// service states one in ([`super::COMPILE_ERROR_PREFIX`]): WHAT failed to compile, then the rule
/// it broke. What failed to compile is the BUCKETING the period is read by, which the compiler
/// names with the operands the call wrote (`inside`), and the rule names the unit as the call
/// wrote it and the greatest count that unit counts. It closes with the remedy, which is the
/// bucketing of the SAME span in the unit that counts it where that unit counts a WHOLE number of
/// it ([`period_in_the_unit_that_counts_it`]) — so the advice names a period the compiler accepts
/// (recorded: a bucketing of ten thousand milliseconds is refused with the ten-second bucketing as
/// the period to write instead) — and, for a span no larger unit counts a whole number of, the
/// guidance sentence this diagnostic closes with instead ([`PERIOD_UNIT_ADVICE`], recorded: a
/// truncation by sixty-one seconds), since there is no period of a larger unit to name and a
/// fractional one is no period at all.
///
/// The location is the period itself, the text at fault.
fn period_cap_failure(
    over: &PeriodOverItsCap,
    inside: &str,
    span: (usize, usize),
) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = span;
    let remedy = match &over.counted {
        Some(counted) => format!(
            "{PERIOD_UNIT_ADVICE_OPENS}{BUCKETING_CALL}({counted}){PERIOD_UNIT_ADVICE_CLOSES}"
        ),
        None => PERIOD_UNIT_ADVICE.to_string(),
    };
    let rule = format!(
        "Invalid {BUCKETING_CALL}({}): value exceeds the maximum for {} ({}). {remedy}",
        system_field_sigils(inside),
        over.unit,
        over.cap
    );
    QueryCompileFailure {
        refusal: Some(format!("{}{rule}", super::COMPILE_ERROR_PREFIX)),
        message: rule,
        start_char_offset,
        end_char_offset,
    }
}

/// How the compiler names the bucketing a period is read by, whichever call wrote the period: a
/// truncation buckets the timestamp it truncates by the same span, so the compile failure of the
/// period names that one bucketing.
const BUCKETING_CALL: &str = "bin";

/// What such a refusal states after the rule where a larger unit DOES count a whole number of the
/// span: the bucketing of the same span in that unit — the text before that bucketing and the text
/// after it.
const PERIOD_UNIT_ADVICE_OPENS: &str = "Use ";

/// See [`PERIOD_UNIT_ADVICE_OPENS`].
const PERIOD_UNIT_ADVICE_CLOSES: &str = " instead.";

/// What it states instead where no larger unit counts a whole number of the span: the guidance to
/// express the duration in a unit large enough to count it. Fixed text — it names neither a period
/// nor a unit — so no count derived from the one the call wrote stands in this diagnostic.
const PERIOD_UNIT_ADVICE: &str = "Use a larger time unit to express this duration.";

/// `text` with the sigil a SYSTEM field reference opens with written as the compiler writes it in
/// a diagnostic that echoes the operands a call was given.
fn system_field_sigils(text: &str) -> String {
    text.replace('@', SYSTEM_FIELD_SIGIL)
}

/// The character the compiler writes that sigil as there.
const SYSTEM_FIELD_SIGIL: &str = "\u{fdef}";

/// The text standing INSIDE `call`'s brackets as the query WROTE it — the operands a diagnostic
/// about the call echoes.
fn inside_text(written: &[char], call: &Call) -> String {
    let from = call.arguments_at.min(written.len());
    let until = call.end.saturating_sub(1).min(written.len()).max(from);
    written[from..until].iter().collect()
}

/// How many arguments one function of the language is written over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Arity {
    /// The FEWEST its signature requires — the arguments written before any optional one.
    least: usize,
    /// The MOST it admits, or `None` for a signature written over any number of operands.
    most: Option<usize>,
}

impl Arity {
    /// The compiler's account of how a call given `given` arguments fails this signature, or
    /// `None` for a count the signature admits.
    ///
    /// It names the function and the count its signature is written over, which is what the
    /// modelled compile-error detail carries; the refusal's own sentence states none of it
    /// ([`undiagnosed_call_failure`]).
    fn unmet_by(&self, name: &str, given: usize) -> Option<String> {
        let exactly = |count: usize| format!("The function {name} takes {count} argument(s).");
        if given < self.least {
            return Some(if self.most == Some(self.least) {
                exactly(self.least)
            } else {
                format!(
                    "The function {name} takes at least {} argument(s).",
                    self.least
                )
            });
        }
        let most = self.most?;
        if given <= most {
            return None;
        }
        Some(if most == self.least {
            exactly(most)
        } else {
            format!("The function {name} takes at most {most} argument(s).")
        })
    }
}

/// The number of arguments each function of the language is written over: the fewest its
/// signature requires and the most it admits ([`Arity`]), lowercased the way a call's name is
/// matched.
///
/// Source for each entry: the operations-and-functions list of the CloudWatch Logs Insights
/// query syntax `StartQuery` refers to, which writes every function's signature —
/// `ispresent(fieldName)`, `unmask(fieldName)`, `jsonParse(logField)`, `earliest(fieldName)`
/// and the three selections beside it, `replace(string1, string2, string3)`,
/// `datefloor(a, p)` and `dateceil(a, p)`, `fromMillis(fieldName)` and `toMillis(fieldName)`,
/// `isIpInSubnet(fieldName, string)` and the two version-specific spellings beside it. A
/// signature whose last argument is OPTIONAL admits either count — `substr(string1, number1[,
/// number2])` takes the string and the start index and may take a length, a trim may take the
/// characters to remove beside the string, and `strcontains(string1, string2)` admits a third
/// operand beside the two it needs (recorded: a call of three compiles and a call of four is
/// refused) — and one written over a LIST of operands (`coalesce`, `concat`, `greatest`,
/// `least`) admits any number from the one it needs upwards.
///
/// The AGGREGATION functions are here too, each over the values its signature names:
/// `count()` counts the records of the group and is the one written over none — its argument,
/// where it has one, may be the `*` that stands for the record itself — `count_distinct`,
/// `sum`, `avg`, `min`, `max` and `stddev` are each written over ONE field, and a percentile is
/// written over the field AND the rank it answers at (`pct(fieldName, value)`). Each synonym
/// the documentation gives is written over the same operands as the spelling beside it.
///
/// A function the documentation writes no signature for is written over the operands its work
/// needs, as the function it stands beside is: `variance` over the one field whose spread it
/// computes, `jsonStringify` over the one value it writes back as JSON, and `regexReplace` over
/// the subject, the pattern and the replacement the way `replace(string1, string2, string3)`
/// is written over its three.
///
/// A GROUPING function buckets an instant by a span of time, written with the span alone
/// (`bin(5m)`) or with the field the span is taken over beside it.
const FUNCTION_ARITIES: [(&str, usize, Option<usize>); 60] = [
    // Aggregation.
    ("count", 0, Some(1)),
    ("count_distinct", 1, Some(1)),
    ("countdistinct", 1, Some(1)),
    ("distinct_count", 1, Some(1)),
    ("dc", 1, Some(1)),
    ("sum", 1, Some(1)),
    ("avg", 1, Some(1)),
    ("average", 1, Some(1)),
    ("mean", 1, Some(1)),
    ("min", 1, Some(1)),
    ("max", 1, Some(1)),
    ("stddev", 1, Some(1)),
    ("variance", 1, Some(1)),
    ("pct", 2, Some(2)),
    ("percentile", 2, Some(2)),
    // The aggregates that answer a LIST of the group's values: the values themselves over the
    // one field they are collected from, and the most frequent of them over that field and how
    // many of them the call answers.
    ("values", 1, Some(1)),
    ("topk", 1, Some(2)),
    // Grouping.
    ("bin", 1, Some(2)),
    ("span", 1, Some(2)),
    // General.
    ("ispresent", 1, Some(1)),
    ("coalesce", 1, None),
    ("unmask", 1, Some(1)),
    (JSON_PARSE, 1, Some(1)),
    (JSON_STRINGIFY, 1, Some(1)),
    // Non-aggregation `stats` functions.
    ("earliest", 1, Some(1)),
    ("latest", 1, Some(1)),
    ("sortsfirst", 1, Some(1)),
    ("sortslast", 1, Some(1)),
    // Strings.
    ("isempty", 1, Some(1)),
    ("isblank", 1, Some(1)),
    ("strlen", 1, Some(1)),
    ("strcontains", 2, Some(3)),
    ("lower", 1, Some(1)),
    ("tolower", 1, Some(1)),
    ("upper", 1, Some(1)),
    ("toupper", 1, Some(1)),
    ("concat", 1, None),
    ("replace", 3, Some(3)),
    (REGEX_REPLACE, 3, Some(3)),
    ("substr", 2, Some(3)),
    ("trim", 1, Some(2)),
    ("ltrim", 1, Some(2)),
    ("rtrim", 1, Some(2)),
    // Arithmetic.
    ("abs", 1, Some(1)),
    ("ceil", 1, Some(1)),
    ("floor", 1, Some(1)),
    ("sqrt", 1, Some(1)),
    ("log", 1, Some(1)),
    ("greatest", 1, None),
    ("least", 1, None),
    // Datetime.
    ("datefloor", 2, Some(2)),
    ("dateceil", 2, Some(2)),
    ("frommillis", 1, Some(1)),
    ("tomillis", 1, Some(1)),
    // IP addresses.
    ("isvalidip", 1, Some(1)),
    ("isvalidipv4", 1, Some(1)),
    ("isvalidipv6", 1, Some(1)),
    ("isipinsubnet", 2, Some(2)),
    ("isipv4insubnet", 2, Some(2)),
    ("isipv6insubnet", 2, Some(2)),
];

/// The entry [`FUNCTION_ARITIES`] holds for `name`, matched however the call cased it.
fn function_arity(name: &str) -> Option<Arity> {
    let lowercased = name.to_lowercase();
    FUNCTION_ARITIES
        .iter()
        .find(|(function, _, _)| *function == lowercased)
        .map(|(_, least, most)| Arity {
            least: *least,
            most: *most,
        })
}

/// `arguments` with every LITERAL in it blanked out, so a scan over the result reads only
/// text the query means as an expression.
///
/// Two kinds of literal carry text of the caller's own: a quoted string — the glob a `parse`
/// command extracts with, a value a `filter` compares against — and the regular expression a
/// `parse` or `filter` command matches with, which is read where that command's own check
/// reads it ([`super::regex_literal`]). Blanking keeps every offset, so a failure found after
/// one still points at the query's own characters.
pub(super) fn masked_literals(command: &str, arguments: &str) -> String {
    let mut masked: Vec<char> = arguments.chars().collect();
    let mut index = 0usize;
    while index < masked.len() {
        let quote = masked[index];
        if quote != '\'' && quote != '"' {
            index += 1;
            continue;
        }
        masked[index] = ' ';
        let mut at = index + 1;
        while at < masked.len() {
            let inside = masked[at];
            masked[at] = ' ';
            at += 1;
            // A quote the string escapes is part of it rather than its end.
            if inside == '\\' {
                if at < masked.len() {
                    masked[at] = ' ';
                    at += 1;
                }
                continue;
            }
            if inside == quote {
                break;
            }
        }
        index = at;
    }
    if command == super::PARSE || command == super::FILTER {
        let text: String = masked.iter().collect();
        for literal in super::command_regex_literals(command, &text, 0) {
            let slashes = if literal.closed { 2 } else { 1 };
            let end = literal
                .offset
                .saturating_add(literal.pattern.chars().count() + slashes)
                .min(masked.len());
            for blanked in masked.iter_mut().take(end).skip(literal.offset) {
                *blanked = ' ';
            }
        }
    }
    masked.iter().collect()
}

/// Whether `character` can open the name of a function.
fn is_name_start(character: char) -> bool {
    character.is_alphabetic() || character == '_'
}

/// Whether `character` can stand inside one.
fn is_name_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

#[cfg(test)]
mod tests {
    use super::{
        aggregate_call_failure, argument_spans, calls, function_call_failure, is_named_function,
        masked_literals, ArgumentCountClause, NAMED_FUNCTIONS, TOO_FEW_ARGUMENTS_LABEL,
        TOO_MANY_ARGUMENTS_LABEL,
    };
    use crate::state::insights::expression::{GROUPING_FUNCTIONS, SCALAR_FUNCTIONS};

    /// Every function this emulator EVALUATES compiles: the compiler may not refuse a call the
    /// execution would have computed, whatever the catalogue lists.
    #[test]
    fn every_function_the_execution_evaluates_compiles() {
        let evaluated = SCALAR_FUNCTIONS
            .iter()
            .chain(GROUPING_FUNCTIONS.iter())
            // The aggregate spellings `AggregateFunction::parse` reads.
            .chain(
                [
                    "count",
                    "count_distinct",
                    "distinct_count",
                    "dc",
                    "sum",
                    "avg",
                    "average",
                    "mean",
                    "min",
                    "max",
                    "stddev",
                    "variance",
                ]
                .iter(),
            );
        for name in evaluated {
            assert!(
                is_named_function(name),
                "case {name:?}: a function the execution evaluates must compile"
            );
        }
        for name in NAMED_FUNCTIONS {
            assert_eq!(
                name,
                name.to_lowercase(),
                "case {name:?}: the catalogue is lowercased, so a call is matched case-insensitively"
            );
        }
    }

    /// A call is read out of the expression text alone: a name inside a quoted glob or inside
    /// the regular expression a command matches with is the caller's own text.
    #[test]
    fn a_name_inside_a_literal_is_not_a_call() {
        // (case, command, arguments, whether a call to something unknown is found)
        let cases: [(&str, &str, &str, bool); 9] = [
            ("a glob naming no function", "parse", r#" @message "frobnicate(*)" as x"#, false),
            (
                "a regular expression with a group",
                "parse",
                r" @message /frobnicate(?<x>\d+)/",
                false,
            ),
            (
                "a regular expression in a filter",
                "filter",
                " @message like /frobnicate(a|b)/",
                false,
            ),
            ("a known call beside a literal", "filter", r#" svc = "a(b)" and ispresent(lat)"#, false),
            ("an unknown call", "stats", " bogusfn(ms) as z", true),
            ("a known call", "stats", " count(*) as n by bin(1m)", false),
            // A call of the language short of an argument its signature requires is a failure
            // too, whether the argument was left out or written as something the signature does
            // not admit.
            (
                "a date truncation with no period",
                "fields",
                " datefloor(@timestamp) as floored",
                true,
            ),
            (
                "a date truncation whose period is no span of time",
                "fields",
                " datefloor(@timestamp, 1x) as floored",
                true,
            ),
            (
                "a date truncation with its period",
                "fields",
                " datefloor(@timestamp, 1h) as floored",
                false,
            ),
        ];
        for (case, command, arguments, expected) in cases {
            let found = function_call_failure(
                command,
                arguments,
                0,
                ArgumentCountClause::Command((0, arguments.len())),
            );
            assert_eq!(
                found.is_some(),
                expected,
                "case {case:?}: expected unknown-call {expected}, got {found:?}"
            );
        }
        // Blanking keeps the length, so every offset a later failure reports still points at
        // the query's own characters.
        let arguments = r#" @message "svc=*" as svc"#;
        let masked = masked_literals("parse", arguments);
        assert_eq!(
            masked.chars().count(),
            arguments.chars().count(),
            "masking a literal keeps the arguments' length, got {masked:?}"
        );
    }

    /// How many arguments a call was given is read off the commas at the call's OWN bracket
    /// depth, so a nested call's own list is not counted into the call that carries it.
    #[test]
    fn a_calls_arguments_are_counted_at_its_own_bracket_depth() {
        // (case, the arguments text, how many arguments the FIRST call was given)
        let cases: [(&str, &str, usize); 6] = [
            ("no arguments at all", " jsonParse()", 0),
            ("nothing but blank space", " jsonParse(  )", 0),
            ("one field", " jsonParse(@message)", 1),
            ("two fields", " jsonParse(@message, 2)", 2),
            ("one nested call of two arguments", " jsonParse(concat(a, b))", 1),
            ("a nested call beside a field", " jsonParse(concat(a, b), c)", 2),
        ];
        for (case, arguments, expected) in cases {
            let characters: Vec<char> = arguments.chars().collect();
            let found = calls(&characters);
            let call = found
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: the text carries a call"));
            let counted = argument_spans(&characters, call).len();
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} argument(s), got {counted}"
            );
        }
    }

    /// RULE: a call outside the argument count its signature is written over is a failure, and
    /// WHICH sentence that failure states follows from how the compiler reads the call — the
    /// count and the command's span for a function it reads as a call, and the fixed
    /// undiagnosed sentence for one the grammar writes in a FIXED operand form of its own.
    ///
    /// The rows span both directions of the count, a signature with a fixed number of operands,
    /// one whose last operand is optional, one written over a list, and both classes of
    /// function — including a form of the grammar's own that is written over a list, which is
    /// read as a call for that reason.
    #[test]
    fn a_calls_argument_count_is_judged_against_its_signature() {
        // (case, command, arguments, the sentence the failure states — `None` for a count the
        // signature admits)
        let cases: [(&str, &str, &str, Option<&str>); 19] = [
            ("a one-operand call given its operand", "fields", " isempty(v)", None),
            (
                "the same call given two",
                "fields",
                " isempty(v, w)",
                Some("Too Many Arguments ([0,14])"),
            ),
            (
                "the same call given none",
                "fields",
                " isempty()",
                Some("Too Few Arguments ([0,10])"),
            ),
            ("a two-operand call given both", "fields", " strcontains(v, 'a')", None),
            (
                // Its signature admits a third operand beside the two it needs.
                "the same call given three",
                "fields",
                " strcontains(v, 'a', 1)",
                None,
            ),
            (
                "the same call given four",
                "fields",
                " strcontains(v, 'a', 1, 2)",
                Some("Too Many Arguments ([0,26])"),
            ),
            (
                "the same call given one",
                "fields",
                " strcontains(v)",
                Some("Too Few Arguments ([0,15])"),
            ),
            ("an optional last operand left out", "fields", " substr(v, 0)", None),
            ("the same operand written", "fields", " substr(v, 0, 2)", None),
            (
                "one argument past it",
                "fields",
                " substr(v, 0, 2, 3)",
                Some("Too Many Arguments ([0,19])"),
            ),
            ("a list of operands", "fields", " coalesce(a, b, c, d)", None),
            (
                // An ARITHMETIC function: the grammar writes it as an arithmetic expression, so
                // a call whose operands that form does not admit is no expression at all.
                "an arithmetic call given no operand",
                "fields",
                " abs()",
                Some("Query cannot be compiled"),
            ),
            (
                "an arithmetic call given two operands",
                "fields",
                " abs(a, b)",
                Some("Query cannot be compiled"),
            ),
            (
                "a stats selection given no field",
                "stats",
                " earliest() as e",
                Some("Query cannot be compiled"),
            ),
            (
                // An arithmetic function written over a LIST of operands: the list is part of
                // its form, so the call is read as a call and its count is reported as one.
                "a list-form arithmetic call given no operand",
                "fields",
                " greatest()",
                Some("Too Few Arguments ([0,11])"),
            ),
            (
                "the other list-form arithmetic call given no operand",
                "fields",
                " least()",
                Some("Too Few Arguments ([0,8])"),
            ),
            (
                "the same call given a list of operands",
                "fields",
                " greatest(a, b, c)",
                None,
            ),
            (
                // A PERIOD that is no span of time leaves the call short of an argument it is
                // defined over, which is the same fault stated at the same clause: the command.
                "a truncation whose period is no span of time",
                "fields",
                " datefloor(@timestamp, 1x)",
                Some("Too Few Arguments ([0,26])"),
            ),
            (
                "the same call given a period",
                "fields",
                " datefloor(@timestamp, 1h)",
                None,
            ),
        ];
        for (case, command, arguments, expected) in cases {
            // The clause the refusal points at is the whole command; these rows state the
            // arguments alone, so the clause spans the text in hand.
            let clause = (0, arguments.chars().count() + 1);
            let found =
                function_call_failure(command, arguments, 0, ArgumentCountClause::Command(clause));
            let said = found.as_ref().and_then(|failure| failure.refusal.clone());
            assert_eq!(
                said.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: a refusal about the OPERANDS a call was given is placed at the clause whose
    /// operands the compiler counted — from the offending CALL's own name through the end of the
    /// EXPRESSION it stands in, its `as <alias>` clause included, where each expression of the
    /// clause is counted on its own, and the span of the whole clause where the command acts on
    /// ONE operand clause.
    ///
    /// The rows span which way the operands are wrong (too few, too many, and a period that
    /// names no span of time), where the offending call stands (the aggregation, the grouping
    /// clause, aliased and unaliased, and nested inside another call), and both placements over
    /// the same text.
    #[test]
    fn an_operand_count_failure_is_placed_at_the_clause_whose_operands_were_counted() {
        // (case, the arguments text, the call the span opens at, the expression it closes on,
        // the label the refusal states)
        let cases: [(&str, &str, &str, &str, &str); 7] = [
            (
                "a bucket whose period names no unit",
                " count(*) as n by bin(5)",
                "bin(5)",
                "bin(5)",
                TOO_FEW_ARGUMENTS_LABEL,
            ),
            (
                "an aliased bucket whose period names no unit",
                " count(*) as n by bin(5) as slot",
                "bin(5)",
                "bin(5) as slot",
                TOO_FEW_ARGUMENTS_LABEL,
            ),
            (
                "a bucket whose period is separated from its unit",
                " count(*) as n by bin(5 m)",
                "bin(5 m)",
                "bin(5 m)",
                TOO_FEW_ARGUMENTS_LABEL,
            ),
            (
                "an aggregation given no field",
                " sum() as total by bin(1m)",
                "sum()",
                "sum() as total",
                TOO_FEW_ARGUMENTS_LABEL,
            ),
            (
                "a nested call given one argument too many",
                " sum(ispresent(v, note)) as n",
                "ispresent(v, note)",
                "sum(ispresent(v, note)) as n",
                TOO_MANY_ARGUMENTS_LABEL,
            ),
            (
                // The offending expression is one ITEM of the list, so the span closes where
                // that item ends and not at the end of the whole clause.
                "an aggregation given no field beside another the signature admits",
                " sum() as total, count(*) as n",
                "sum()",
                "sum() as total",
                TOO_FEW_ARGUMENTS_LABEL,
            ),
            (
                "a bucketing call given one argument too many",
                " count(*) as n by bin(a, b, 1m)",
                "bin(a, b, 1m)",
                "bin(a, b, 1m)",
                TOO_MANY_ARGUMENTS_LABEL,
            ),
        ];
        for (case, arguments, clause, expression, label) in cases {
            let byte = arguments
                .find(clause)
                .unwrap_or_else(|| panic!("case {case:?}: the row's text carries {clause:?}"));
            let first = arguments[..byte].chars().count();
            let closes = arguments
                .find(expression)
                .unwrap_or_else(|| panic!("case {case:?}: the row's text carries {expression:?}"));
            let last = arguments[..closes].chars().count() + expression.chars().count() - 1;
            let at_the_call = format!("{label} ([{first},{last}])");
            let found =
                function_call_failure("stats", arguments, 0, ArgumentCountClause::OffendingCall);
            let said = found.as_ref().and_then(|failure| failure.refusal.clone());
            assert_eq!(
                said.as_deref(),
                Some(at_the_call.as_str()),
                "case {case:?}: expected {at_the_call:?}, got {found:?}"
            );
            // The same text counted in ONE operand clause is placed at that clause instead; the
            // rows state the arguments alone, so the clause spans the text in hand.
            let whole = (0, arguments.chars().count() + 1);
            let placed =
                function_call_failure("fields", arguments, 0, ArgumentCountClause::Command(whole));
            let at_the_clause = format!("{label} ([0,{}])", arguments.chars().count());
            let stated = placed.as_ref().and_then(|failure| failure.refusal.clone());
            assert_eq!(
                stated.as_deref(),
                Some(at_the_clause.as_str()),
                "case {case:?}: expected {at_the_clause:?}, got {placed:?}"
            );
        }
    }

    /// RULE: a function that computes over a GROUP may be called only in a `stats` command, the
    /// one command of a pipeline that folds one.
    ///
    /// The rows span which function is called — an aggregation, a selection by event time, a
    /// selection by sort order — and a scalar call, which is no aggregate and stands anywhere.
    #[test]
    fn an_aggregate_call_is_a_failure_of_the_command_that_writes_it() {
        // (case, arguments, whether the command may not write such a call)
        let cases: [(&str, &str, bool); 6] = [
            ("a total", " sum(amt) as t", true),
            ("a count of the records", " count(*) as n", true),
            ("a selection by event time", " latest(amt) as newest", true),
            ("a selection by sort order", " sortsFirst(v) as first", true),
            ("a distinct count under another spelling", " dc(v) as n", true),
            ("a scalar call, which aggregates nothing", " lower(v) as l", false),
        ];
        for (case, arguments, expected) in cases {
            let clause = (0, arguments.chars().count() + 1);
            let found = aggregate_call_failure("fields", arguments, "fieldssum", clause);
            assert_eq!(
                found.is_some(),
                expected,
                "case {case:?}: expected a failure {expected}, got {found:?}"
            );
        }
    }
}
