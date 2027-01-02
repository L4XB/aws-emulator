// SPDX-License-Identifier: CC0-1.0

//! The functions of the language's library whose binding in this engine does not
//! compute what the language defines, SHADOWED by one that does.
//!
//! [`super::library`] supplies the functions this engine does not bind at all. This
//! module is for the other half of the same problem: a function the engine DOES bind
//! and that answers something else — a numeric cast that cannot read a hexadecimal
//! string, a fold whose reducer is handed the wrong position, a string comparison that
//! orders the astral planes differently from the language's own, a substring that ends
//! the evaluation instead of answering the documented edge, a call the language refuses
//! on its signature that is quietly answered with nothing.
//!
//! ## Why they are bound in the LANGUAGE and not on the engine's extension seam
//!
//! For the reason [`super::clock`] binds the clock functions there: the engine binds its
//! own native functions when an evaluation STARTS, after everything a caller registered
//! ([`::jsonata_rs::JsonAta::register_function`]), so a registration under one of its own
//! names is replaced by it and never reached. What IS left is the language's own binding
//! form — a BLOCK binds a name in a frame of its own, and a name bound there shadows the
//! binding around it for the rest of the block — so the expression is evaluated as the
//! body of a block that binds each of these names to the replacement
//! ([`binding_block`]). Nothing of the caller's text is inspected, matched or rewritten:
//! it is the body of the block, evaluated exactly as written, and the expression a
//! diagnosis quotes stays the one the caller wrote.
//!
//! The replacements themselves are registered under names of this crate's own, which the
//! block reads once and then leaves bound to nothing, so the caller's expression sees
//! only the language's names.
//!
//! The VARIABLES a calling service bound are in the same block for the same reason: the
//! engine's own binding of a native function replaces a variable under that name as
//! readily as it replaces a registered function, and a variable and a function share one
//! namespace in this language — so a variable is carried in under a name of this crate's
//! own and read into the caller's own name by the block ([`bound_variable`]), where it
//! shadows whatever the library binds that name to, exactly as the language's own
//! `$<name> := <value>` does.
//!
//! Each replacement reads its call against the function's SIGNATURE ([`super::signature`])
//! and computes from the arguments it is handed, as the language defines that function.
//! None opens a host surface the engine does not already open, and each walk over a value
//! a caller handed in carries the same explicit budget every walk in this seam does
//! ([`super::library::MAX_WALKED_VALUES`]).

use std::time::SystemTime;

use ::jsonata_rs::{ArrayFlags, Error, FunctionContext, JsonAta, Result, Value};

use super::library::{answered, applied, argument, sequence, truthy, walked, MAX_WALKED_VALUES};
use super::patterns::PATTERN_FUNCTIONS;
use super::signature::{
    validated, written, Param, ANY, ARRAY, BOOLEAN, FUNCTION, JSON, NUMBER,
    NUMBER_STRING_OR_BOOLEAN, OBJECT, STRING,
};

/// Bind every replacement this module supplies on `parsed`, before it is evaluated.
///
/// The names are this crate's own; [`binding_block`] is what puts each replacement under
/// the name the LANGUAGE calls it by.
pub(super) fn bind(parsed: &JsonAta<'_>) {
    parsed.register_function(BOUND_NUMBER, 1, number);
    parsed.register_function(BOUND_ROUND, 2, round);
    parsed.register_function(BOUND_SORT, 2, sort);
    parsed.register_function(BOUND_REDUCE, 3, reduce);
    parsed.register_function(BOUND_UPPERCASE, 1, uppercase);
    parsed.register_function(BOUND_STRING, 2, string_of);
    parsed.register_function(BOUND_SUBSTRING, 3, substring);
    parsed.register_function(BOUND_DISTINCT, 1, distinct);
    parsed.register_function(BOUND_MERGE, 1, merge);
    parsed.register_function(BOUND_KEYS, 1, keys);
    // The three that apply a caller's own function per member, each one argument past the
    // parameters its signature declares for the reason the two below are.
    parsed.register_function(BOUND_EACH, 3, each);
    parsed.register_function(BOUND_FILTER, 3, filter);
    parsed.register_function(BOUND_SINGLE, 3, single);
    // One MORE argument than the signature declares a parameter for, because the engine
    // refuses a call past the arity a function is registered with before the function
    // itself reads it: a call handing one argument too many is refused HERE, at the
    // position the language's own reading of the signature names ([`validated`]).
    parsed.register_function(BOUND_COUNT, 2, count);
    parsed.register_function(BOUND_EXISTS, 2, exists);
    // Each READING of a call in front of a binding this module does not replace, and the
    // call itself: the function's own name, the function, and the arguments the wrapper
    // hands it ([`WRAPPED`]).
    parsed.register_function(BOUND_GUARD, 2 + GUARDED_ARITY, guard);
    parsed.register_function(BOUND_PATTERN, 2 + GUARDED_ARITY, super::patterns::call);
    parsed.register_function(BOUND_TO_MILLIS, 2 + GUARDED_ARITY, to_millis);
    parsed.register_function(BOUND_FORMATTED, 2 + GUARDED_ARITY, formatted);
}

/// `text` evaluated with every name below bound to the replacement for it, with the
/// variables `variables` names bound to the values the calling service handed in, and —
/// where the calling service supplied the instant its own clock stands at — with the
/// language's two clock functions bound to that instant ([`super::clock`]).
///
/// The body is `text` unchanged, so what the block answers is what the expression
/// answers. Each of this crate's own names is read ONCE, into the language's name for
/// it, and then bound to nothing: a name no binding is reached through is the
/// `undefined` every unbound name is, so the caller's expression reads exactly the
/// language's own library.
///
/// `provided` adds the one name the CALLING SERVICE's own library replaces on top of that
/// ([`super::provided`]), and nothing else: a service whose API documents none reads the
/// engine's own binding of it.
///
/// Its own nesting is a fixed handful of levels — the statements are a sequence, and the
/// deepest of them is the wrapper's inner function — so what the thread's stack is sized
/// against stays the ceilings a caller's own text was held to.
pub(super) fn binding_block(
    text: &str,
    clock: Option<SystemTime>,
    provided: bool,
    variables: &[&str],
) -> String {
    let mut block = String::from("(");
    for (language, bound) in SHADOWED {
        block.push_str(&format!("${language} := ${bound}; "));
    }
    // A binding this module does not replace, with the READING of the call in front of
    // it: the engine's own function stays, and the reading is what reaches it. Both the
    // function and the reading are handed to the wrapper as ARGUMENTS, so the wrapper's
    // own frame holds them and the names below are left bound to nothing like every
    // other name this block reads. The wrapper itself is ONE call, because the block is
    // parsed and evaluated again for every expression this seam evaluates.
    block.push_str(&format!(
        "${WRAPPER} := function($native, $named, $reading){{ function($a,$b,$c,$d){{ \
         $reading($named,$native,$a,$b,$c,$d) }} }}; "
    ));
    for (language, reading) in wrapped(provided) {
        block.push_str(&format!(
            "${language} := ${WRAPPER}(${language}, \"{language}\", ${reading}); "
        ));
    }
    // And the two the calling service's own clock answers, bound AFTER those readings so
    // the instant it supplied is what they read ([`super::clock`]).
    if let Some(clock) = clock {
        block.push_str(&super::clock::bindings(clock, WRAPPER, BOUND_GUARD));
    }
    for (_, bound) in SHADOWED {
        block.push_str(&format!("${bound} := ${UNBOUND}; "));
    }
    for reading in READINGS {
        block.push_str(&format!("${reading} := ${UNBOUND}; "));
    }
    block.push_str(&format!("${WRAPPER} := ${UNBOUND}; "));
    // And the VARIABLES the calling service bound, LAST: a variable and a function of the
    // library share one namespace in this language, and a name bound in a frame shadows
    // the binding around it for the rest of the block — so a caller that bound a variable
    // under the name of a function reads its own value, which is what the language's own
    // `$<name> := <value>` does and what every binding below the body of this block is
    // for. Each is read out of the name this crate carried it in under and then left
    // bound to nothing, exactly as the replacements above are.
    for name in variables {
        if let Some(carried) = bound_variable(name) {
            block.push_str(&format!("${name} := ${carried}; "));
        }
    }
    for name in variables {
        if let Some(carried) = bound_variable(name) {
            block.push_str(&format!("${carried} := ${UNBOUND}; "));
        }
    }
    block.push_str(text);
    block.push(')');
    block
}

/// The name this crate hands the engine the caller's variable `name` under, or `None` for
/// a name whose value [`binding_block`] does not read into the language's own namespace.
///
/// A variable is bound BEFORE an evaluation starts and the engine binds its own native
/// functions when one does, replacing whatever stands under one of their names — a
/// variable as readily as a registered function — so a variable is carried in under a
/// name of this crate's own and read into the caller's own name by the block, which binds
/// it in a frame the engine's own bindings do not reach.
///
/// `None` is answered for two kinds of name, neither of which an expression reads a value
/// of its own by: a name that is no name of the language at all (its references are
/// written `$<name>`, over letters, digits and underscores, beginning with a letter or an
/// underscore), and one under the prefix this crate's own bindings are named with
/// ([`RESERVED_PREFIX`]), which [`binding_block`] writes its own bindings under and leaves
/// bound to nothing. Such a variable is handed to the engine under its own name, exactly
/// as it was before this reading was written.
pub(super) fn bound_variable(name: &str) -> Option<String> {
    let mut characters = name.chars();
    let starts = characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
    let nameable = starts
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
        && !name.starts_with(RESERVED_PREFIX);
    nameable.then(|| format!("{BOUND_VARIABLE}{name}"))
}

/// Each function this module replaces: the name the LANGUAGE calls it by, and the name
/// this crate binds the replacement under.
const SHADOWED: &[(&str, &str)] = &[
    ("number", BOUND_NUMBER),
    ("round", BOUND_ROUND),
    ("sort", BOUND_SORT),
    ("reduce", BOUND_REDUCE),
    ("uppercase", BOUND_UPPERCASE),
    ("string", BOUND_STRING),
    ("substring", BOUND_SUBSTRING),
    ("count", BOUND_COUNT),
    ("exists", BOUND_EXISTS),
    ("distinct", BOUND_DISTINCT),
    ("merge", BOUND_MERGE),
    ("keys", BOUND_KEYS),
    (EACH_NAME, BOUND_EACH),
    (FILTER_NAME, BOUND_FILTER),
    (SINGLE_NAME, BOUND_SINGLE),
];

/// Each function whose binding in this engine is reached THROUGH a reading of the call in
/// front of it: the name the language calls it by, and the reading.
///
/// The engine's own function stays — a call the reading hands on must compute exactly what
/// it computed before — and what the reading adds is one of two things. For every one of
/// them it is the language's own reading of the CALL against the function's signature
/// ([`guard`]), because a call the signature does not admit is refused at the position the
/// language names, which for a function whose first parameter may be taken from the
/// expression's context item is a position the engine's own per-argument check does not
/// reach. For the functions a call may hand a REGULAR EXPRESSION, and for the three that
/// read or write an instant by a PICTURE, the reading also COMPUTES the calls this engine
/// does not compute as the language defines them ([`super::patterns`], [`to_millis`],
/// [`formatted`]), handing on every other call unchanged.
///
/// A name this list carries TWICE is bound to each of its readings in turn, so the one
/// written later stands in FRONT of the one written earlier and hands the call on to it.
///
/// `provided` adds the one of them the calling service's own library replaces.
fn wrapped(provided: bool) -> Vec<(&'static str, &'static str)> {
    let mut wrapped: Vec<(&str, &str)> = PATTERN_FUNCTIONS
        .iter()
        .map(|(language, _)| (*language, BOUND_PATTERN))
        .collect();
    wrapped.push((TO_MILLIS_NAME, BOUND_TO_MILLIS));
    wrapped.push((NOW_NAME, BOUND_GUARD));
    wrapped.push((MILLIS_NAME, BOUND_GUARD));
    wrapped.push((NOT_NAME, BOUND_GUARD));
    // The two that WRITE an instant by a picture, LAST: a name this list carries twice is
    // bound to the second reading in front of the first, so `$now` is read against its
    // signature ([`guard`]) and then written by its picture ([`formatted`]).
    for (name, _) in FORMATTED {
        wrapped.push((*name, BOUND_FORMATTED));
    }
    if provided {
        wrapped.extend(super::provided::wrapped().iter().copied());
    }
    wrapped
}

/// Each function the reading [`guard`] reads a call to against: the name the language
/// calls it by, and the signature it declares.
///
/// Only the ones whose reading is that generic one are here; a reading that computes a
/// call of its own carries the signature beside what it computes.
const GUARDED: &[(&str, &[Param])] = &[
    (NOW_NAME, NOW_SIGNATURE),
    (MILLIS_NAME, MILLIS_SIGNATURE),
    (NOT_NAME, NOT_SIGNATURE),
];

/// Every reading [`binding_block`] may write, which it leaves bound to nothing once each
/// has been read into the name the language calls its function by.
const READINGS: &[&str] = &[
    BOUND_GUARD,
    BOUND_PATTERN,
    BOUND_TO_MILLIS,
    BOUND_FORMATTED,
    super::provided::BOUND_RANDOM,
];

/// How many arguments the wrapper [`binding_block`] writes hands a guarded function,
/// which is the most any signature read through one declares parameters for.
const GUARDED_ARITY: usize = 4;

/// The names this crate binds the replacements under, which [`binding_block`] leaves
/// bound to nothing once it has read each of them.
///
/// Short, because the block carrying them is PARSED again for every expression this seam
/// evaluates and nothing a caller writes reads them.
const BOUND_NUMBER: &str = "rbNum";
const BOUND_ROUND: &str = "rbRnd";
const BOUND_SORT: &str = "rbSrt";
const BOUND_REDUCE: &str = "rbRdc";
const BOUND_UPPERCASE: &str = "rbUpr";
const BOUND_STRING: &str = "rbStr";
const BOUND_SUBSTRING: &str = "rbSub";
const BOUND_COUNT: &str = "rbCnt";
const BOUND_EXISTS: &str = "rbExs";
const BOUND_DISTINCT: &str = "rbDst";
const BOUND_MERGE: &str = "rbMrg";
const BOUND_KEYS: &str = "rbKys";
const BOUND_EACH: &str = "rbEch";
const BOUND_FILTER: &str = "rbFlt";
const BOUND_SINGLE: &str = "rbSgl";
const BOUND_GUARD: &str = "rbRead";
const BOUND_PATTERN: &str = "rbPat";
const BOUND_TO_MILLIS: &str = "rbMls";
const BOUND_FORMATTED: &str = "rbFmt";

/// The name the block binds the wrapper it writes under, which it also leaves bound to
/// nothing.
const WRAPPER: &str = "rbWrap";

/// The prefix the names of every binding this crate carries into the engine begin with,
/// and which therefore names nothing of the caller's ([`bound_variable`]).
const RESERVED_PREFIX: &str = "rb";

/// The prefix the name a caller's VARIABLE is carried in under begins with, under
/// [`RESERVED_PREFIX`], so that no two variables and no binding of this crate's own are
/// carried in under one name.
const BOUND_VARIABLE: &str = "rbVar";

/// The name [`binding_block`] reads nothing through, which is what it leaves each of the
/// names above bound to.
const UNBOUND: &str = "rbNone";

/// `$number(arg)`: "Casts the arg parameter to a number using the following casting
/// rules: Numbers are unchanged; Strings that contain a sequence of characters that
/// represent a legal JSON number are converted to that number; Hexadecimal numbers start
/// with 0x; Boolean true casts to 1, Boolean false casts to 0; All other values cause an
/// error to be thrown."
fn number<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(NUMBER_NAME, NUMBER_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() || value.is_number() {
        return Ok(value);
    }
    if value.is_bool() {
        let cast = match value.as_bool() {
            true => 1.0,
            false => 0.0,
        };
        return Ok(Value::number(context.arena, cast));
    }
    match cast_to_number(value.as_str().as_ref()) {
        Some(cast) => Ok(Value::number(context.arena, cast)),
        None => Err(Error::D3030NonNumericCast(
            context.char_index,
            value.serialize(false),
        )),
    }
}

/// The number `text` spells, or `None` for a text that spells none.
///
/// Two kinds of notation: the DECIMAL form the language validates a numeric string with
/// — an optional minus, digits, an optional fraction, an optional exponent — and the radix
/// forms it reads a number in ("Hexadecimal numbers start with 0x"). A radix form is read
/// by the language's own INTEGER parse, which detects the hexadecimal opening and no
/// other — so a hexadecimal form is the figure its digits spell, and an octal or a binary
/// form is read as the leading zero it begins with, the opening letter ending the parse. A
/// text neither form covers is no number the language reads: a missing integer part, a
/// sign in front of a radix form, a digit of another script.
///
/// The decimal form is scanned here rather than handed to a JSON reader because it is NOT
/// the JSON grammar: JSON writes no leading zero and the language's own validation admits
/// one.
fn cast_to_number(text: &str) -> Option<f64> {
    for notation in RADIX_NOTATIONS {
        let Some(digits) = text
            .strip_prefix(notation.opening)
            .or_else(|| text.strip_prefix(&notation.opening.to_uppercase()))
        else {
            continue;
        };
        if digits.is_empty()
            || !digits
                .chars()
                .all(|digit| digit.is_digit(notation.radix))
        {
            return None;
        }
        return match notation.read {
            true => u128::from_str_radix(digits, notation.radix)
                .ok()
                .map(|read| read as f64),
            false => Some(0.0),
        };
    }
    decimal_number(text)?;
    text.parse::<f64>().ok().filter(|read| read.is_finite())
}

/// One radix notation the language reads a number in: the opening it is written with, the
/// radix its digits are read in, and whether the language's integer parse reads those
/// digits at all.
struct Radix {
    opening: &'static str,
    radix: u32,
    read: bool,
}

/// The radix notations the language reads a number in.
const RADIX_NOTATIONS: &[Radix] = &[
    Radix {
        opening: "0x",
        radix: 16,
        read: true,
    },
    Radix {
        opening: "0o",
        radix: 8,
        read: false,
    },
    Radix {
        opening: "0b",
        radix: 2,
        read: false,
    },
];

/// Whether `text` is a number in the DECIMAL form the language validates a numeric string
/// with: an optional minus, an integer part of at least one digit, an optional fraction of
/// at least one digit, and an optional exponent.
fn decimal_number(text: &str) -> Option<()> {
    let digits = text.as_bytes();
    let mut at = 0;
    if digits.get(at) == Some(&b'-') {
        at += 1;
    }
    let from = at;
    while digits.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    if at == from {
        return None;
    }
    if digits.get(at) == Some(&b'.') {
        at += 1;
        let from = at;
        while digits.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if at == from {
            return None;
        }
    }
    if matches!(digits.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(digits.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        let from = at;
        while digits.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if at == from {
            return None;
        }
    }
    (at == digits.len()).then_some(())
}

/// `$round(number [, precision])`: "Returns the value of the number parameter rounded to
/// the number of decimal places specified by the optional precision parameter. […] This
/// function uses the 'Round half to even' strategy."
fn round<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(ROUND_NAME, ROUND_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(value);
    }
    let places = handed
        .get(1)
        .filter(|places| places.is_number())
        .map_or(0.0, |places| places.as_f64());
    Ok(Value::number(
        context.arena,
        rounded(value.as_f64(), places),
    ))
}

/// `value` rounded to `places` decimal places, half to even.
///
/// The rounding itself is to the NEAREST whole number, with a value exactly between two
/// of them taken upwards; a value that was exactly between them and came to an odd
/// number is then taken to the even one, which is what "round half to even" states.
///
/// A precision past what the figure carries decides the answer on its own, so it is
/// answered rather than computed with: a double holds no digit that far out, so rounding
/// to more places than it carries leaves the figure as it is, and rounding to a multiple
/// larger than any finite figure leaves nothing of it.
pub(super) fn rounded(value: f64, places: f64) -> f64 {
    let scale = match places == 0.0 {
        true => 1.0,
        false => 10.0_f64.powf(places),
    };
    if !scale.is_finite() {
        return value;
    }
    if scale == 0.0 {
        return 0.0;
    }
    let scaled = value * scale;
    let mut whole = (scaled + 0.5).floor();
    if (scaled - whole).abs() == 0.5 && whole % 2.0 != 0.0 {
        whole -= 1.0;
    }
    whole / scale
}

/// `$sort(array [, function])`: "Returns an array containing all the values in the array
/// parameter, but sorted into order. […] If a comparator function is supplied, then it
/// must be a function that takes two parameters […] and that returns true if the first
/// parameter should be placed after the second parameter in the desired sort order."
///
/// The order is STABLE — two members the comparison does not separate stay in the order
/// the array holds them — which is what the language's own merge of the two halves
/// gives.
fn sort<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(SORT_NAME, SORT_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(value);
    }
    // "If the array contains a single value, then that value is returned": an array of
    // one value and an empty array are their own sorted order, and so is a value that is
    // not an array at all.
    if !value.is_array() || value.len() <= 1 {
        return Ok(value);
    }
    let comparator = handed.get(1).copied().filter(|given| given.is_function());
    let members: Vec<&'a Value<'a>> = value.members().collect();
    let mut left = MAX_WALKED_VALUES;
    let ordered = merged(&context, comparator, members, &mut left)?;
    let sorted = Value::array(context.arena, ArrayFlags::empty());
    for member in ordered {
        sorted.push(member);
    }
    Ok(sorted)
}

/// `members` in order, by merging the two halves of them: one pass per level, with the
/// member from the left half taken whenever the comparison does not place it after the
/// one from the right, which is what makes the order stable.
///
/// Iterative over the runs rather than recursive: the array is a caller's and may hold
/// as many members as the arena admits, which this thread's stack does not bound.
fn merged<'a>(
    context: &FunctionContext<'a, '_>,
    comparator: Option<&'a Value<'a>>,
    members: Vec<&'a Value<'a>>,
    left: &mut usize,
) -> Result<Vec<&'a Value<'a>>> {
    let mut ordered = members;
    let mut run = 1;
    while run < ordered.len() {
        let mut merged: Vec<&'a Value<'a>> = Vec::with_capacity(ordered.len());
        let mut from = 0;
        while from < ordered.len() {
            let middle = (from + run).min(ordered.len());
            let to = (from + 2 * run).min(ordered.len());
            let (mut first, mut second) = (from, middle);
            while first < middle || second < to {
                walked(left)?;
                let take_first = match (first < middle, second < to) {
                    (true, false) => true,
                    (false, _) => false,
                    // The member from the right half is taken only when the left one is
                    // placed AFTER it, so an undecided pair keeps its order.
                    (true, true) => !after(
                        context,
                        comparator,
                        ordered[first],
                        ordered[second],
                        left,
                    )?,
                };
                match take_first {
                    true => {
                        merged.push(ordered[first]);
                        first += 1;
                    }
                    false => {
                        merged.push(ordered[second]);
                        second += 1;
                    }
                }
            }
            from = to;
        }
        ordered = merged;
        run *= 2;
    }
    Ok(ordered)
}

/// Whether `first` is placed AFTER `second`: what the supplied comparator answers, or
/// the language's own comparison of two values of the same kind.
///
/// The default comparison is over numbers and over strings, and a string is compared the
/// way the language compares one: by the UTF-16 code units it is written in, so a
/// character outside the basic plane — written as a surrogate pair — orders by the first
/// of those units rather than by its own code point.
///
/// A pair that comparison does not order — two values of different kinds, or a value of a
/// kind it orders none of — is a sort the call has to supply a comparator for, which is
/// what the language refuses the single-argument form with rather than answering an order
/// it did not decide ([`super::worded`], for a code the engine's error type has no
/// variant of).
///
/// `left` is the budget the WHOLE sort walks under ([`merged`]), threaded through to the
/// reading of what a supplied comparator answered: one comparison is as liable to answer a
/// value that is expensive to walk as any other value a caller hands in, and the number of
/// comparisons is bounded by that same budget — so the reading is charged to it rather
/// than given one of its own, and the value visits of one call stay bounded by it.
fn after<'a>(
    context: &FunctionContext<'a, '_>,
    comparator: Option<&'a Value<'a>>,
    first: &'a Value<'a>,
    second: &'a Value<'a>,
    left: &mut usize,
) -> Result<bool> {
    if let Some(comparator) = comparator {
        let decided = answered(context, comparator, &[first, second], left)?;
        return truthy(decided, left);
    }
    if first.is_number() && second.is_number() {
        return Ok(first.as_f64() > second.as_f64());
    }
    if first.is_string() && second.is_string() {
        return Ok(utf16_units(first.as_str().as_ref()) > utf16_units(second.as_str().as_ref()));
    }
    super::worded(UNORDERED.to_string());
    Err(Error::T0410ArgumentNotValid(
        context.char_index,
        1,
        SORT_NAME.to_string(),
    ))
}

/// What the language refuses a single-argument sort over values it does not order with.
///
/// RECORDED text, including the TWO spaces between the sentence that states the forms the
/// single-argument sort takes and the one that names the way out of it: the spacing is
/// fixed text of the message, which a client matching it reads as written.
const UNORDERED: &str = "D3070: The single argument form of the sort function can only be \
                        applied to an array of strings or an array of numbers.  Use the \
                        second argument to specify a comparison function";

/// `text` as the UTF-16 code units it is written in, which is the sequence the language
/// compares two strings by.
fn utf16_units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `$reduce(array, function [, init])`: "Returns an aggregated value derived from
/// applying the function parameter successively to each value in array in combination
/// with the result of the previous application of the function. […] The function must
/// accept at least two arguments, and behaves like an infix operator between each value
/// within the array. The signature of this supplied function must be of the form:
/// `myfunc($accumulator, $value[, $index[, $array]])`."
///
/// The POSITION the reducer is handed is the position in the array of the value being
/// folded in. A fold given no initial value starts from the array's first value, so the
/// first position the reducer sees is the second of the array; a fold given one starts
/// from it, so the first position is the array's own first.
fn reduce<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(REDUCE_NAME, REDUCE_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(value);
    }
    let reducer = argument(&handed, 1);
    // "The function must accept at least two arguments": a fold applies its function as an
    // infix operator between an accumulator and a value, so a function with no place for
    // one of the two computes no fold at all — which the language refuses the call for
    // rather than folding with the argument it has ([`super::worded`], for a code the
    // engine's error type has no variant of).
    if reducer.arity() < REDUCER_ARGUMENTS {
        super::worded(SHORT_REDUCER.to_string());
        return Err(Error::T0410ArgumentNotValid(
            context.char_index,
            REDUCER_ARGUMENT,
            REDUCE_NAME.to_string(),
        ));
    }
    let initial = handed.get(2).copied().unwrap_or_else(Value::undefined);
    let members: Vec<&'a Value<'a>> = match value.is_array() {
        true => value.members().collect(),
        false => vec![value],
    };
    let (mut folded, from) = match initial.is_undefined() {
        true => match members.first() {
            Some(first) => (*first, 1),
            // No values and no initial value: there is nothing for the fold to answer.
            None => return Ok(Value::undefined()),
        },
        false => (initial, 0),
    };
    let mut left = MAX_WALKED_VALUES;
    for (position, member) in members.iter().enumerate().skip(from) {
        walked(&mut left)?;
        let mut applied: Vec<&'a Value<'a>> = vec![folded, member];
        // As many arguments as the reducer takes, which is how the language applies a
        // function it hands an accumulator, a value and that value's position to.
        if reducer.arity() >= 3 {
            applied.push(Value::number(context.arena, position as f64));
        }
        if reducer.arity() >= 4 {
            applied.push(value);
        }
        folded = answered(&context, reducer, &applied, &mut left)?;
    }
    Ok(folded)
}

/// The fewest arguments the function a fold is given may take: the accumulator and the
/// value being folded into it.
const REDUCER_ARGUMENTS: usize = 2;

/// Which argument of `$reduce` that function is: "$reduce(array, function [, init])".
const REDUCER_ARGUMENT: usize = 2;

/// What the language refuses a fold whose function takes fewer arguments than it applies
/// with.
const SHORT_REDUCER: &str = "D3050: The second argument of reduce function must be a \
                            function with at least two arguments";

/// `$merge(array)`: "Merges an array of objects into a single object containing all the
/// key/value pairs from each of the objects in the input array. If an input object
/// contains the same key as another input object, the value from the latter object will
/// prevail."
///
/// The parameter is an array of OBJECTS, and the language reads a call handing a single
/// object as the one-member array of it — so a merge of one object is that object's own
/// pairs, while a value of any other kind, and an array holding one, is a call the
/// parameter's own type does not admit and is refused under the language's account of an
/// argument that is not the array of values a parameter takes.
fn merge<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(MERGE_NAME, MERGE_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(Value::undefined());
    }
    let parts: Vec<&'a Value<'a>> = match value.is_array() {
        true => value.members().collect(),
        false => vec![value],
    };
    let mut left = MAX_WALKED_VALUES;
    let merged = Value::object(context.arena);
    for part in parts {
        walked(&mut left)?;
        if !part.is_object() {
            return Err(Error::T0412ArgumentMustBeArrayOfType(
                context.char_index,
                MERGED_ARGUMENT,
                MERGE_NAME.to_string(),
                OBJECT_NAME.to_string(),
            ));
        }
        // "the value from the latter object will prevail": the pairs are taken in the
        // order the array holds its objects, each overwriting a key an earlier one wrote.
        for (name, member) in ordered_members(part) {
            walked(&mut left)?;
            merged.insert(name, member);
        }
    }
    Ok(merged)
}

/// Which argument of `$merge` the array of objects is.
const MERGED_ARGUMENT: usize = 1;

/// The kind of value `$merge`'s array holds, as the language names one.
const OBJECT_NAME: &str = "object";

/// `$keys(object)`: "Returns an array containing the keys in the object. If the argument
/// is an array of objects, then the array returned contains a de-duplicated list of all
/// the keys in all of the objects."
///
/// An ARRAY is read as that list of objects whatever else it holds: the keys of each
/// member are gathered, and a member that carries none — a string, a number, a boolean,
/// an empty object — contributes none rather than ending the reading, so a heterogeneous
/// array answers the keys the objects among its members carry. A value that is no object
/// and no array carries no keys either, and a reading that gathered none produces NOTHING,
/// which is what the language answers rather than an empty array.
///
/// The keys come out in the order they were first seen — the members of each object in the
/// order the document it was read from writes them ([`ordered_members`]) — and a key two of
/// them carry is answered once.
fn keys<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(KEYS_NAME, KEYS_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    let mut left = MAX_WALKED_VALUES;
    let mut names: Vec<&'a str> = Vec::new();
    // Which names have already been gathered, as a SET: a key is answered once, and the
    // names are a caller's own, so asking whether one was seen may not cost a scan of the
    // ones before it — the same reading `distinct` is written against.
    let mut seen: ::std::collections::HashSet<&'a str> = ::std::collections::HashSet::new();
    // ITERATIVE over an explicit queue, as every walk of this seam over a caller's value
    // is: an array may hold arrays, and the engine's values form a DAG, so the walk is
    // charged for every value it queues as well as for every one it visits.
    let mut pending: ::std::collections::VecDeque<&'a Value<'a>> =
        ::std::collections::VecDeque::new();
    pending.push_back(value);
    while let Some(value) = pending.pop_front() {
        walked(&mut left)?;
        if value.is_array() {
            for member in value.members().collect::<Vec<_>>().into_iter().rev() {
                walked(&mut left)?;
                pending.push_front(member);
            }
            continue;
        }
        if value.is_object() {
            for (name, _) in ordered_members(value) {
                walked(&mut left)?;
                if seen.insert(name) {
                    names.push(name);
                }
            }
        }
    }
    if names.is_empty() {
        return Ok(Value::undefined());
    }
    let gathered = Value::array(context.arena, ArrayFlags::SEQUENCE);
    for name in names {
        gathered.push(Value::string(context.arena, name));
    }
    Ok(gathered)
}

/// `$uppercase(str)`: "Returns a string with all the characters of str converted to
/// uppercase."
///
/// A STRING, as the signature declares: a value of another kind is a call the signature
/// does not admit rather than one answered with nothing.
fn uppercase<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(UPPERCASE_NAME, UPPERCASE_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(value);
    }
    let raised = value.as_str().to_uppercase();
    Ok(Value::string(context.arena, &raised))
}

/// `$string(arg [, prettify])`: "Casts the arg parameter to a string […] If prettify is
/// true, then 'prettified' JSON is produced. i.e. One line per field and lines will be
/// indented based on the field depth."
///
/// The indentation is TWO spaces per level, which is the one the language's own
/// serialization writes.
///
/// BOTH forms write one object's members in the order the document carries them
/// ([`serialized`]), because they are two renderings of the same JSON text: the cast is
/// how a workflow turns structured data into a payload another call is made with, so a
/// caller that compares, signs or hashes that text reads the document it handed in.
fn string_of<'a>(
    context: FunctionContext<'a, '_>,
    args: &[&'a Value<'a>],
) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(STRING_NAME, STRING_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(value);
    }
    // "Strings are unchanged": the cast of a string is the string itself rather than the
    // JSON text of it.
    if value.is_string() {
        return Ok(value);
    }
    let prettify = handed
        .get(1)
        .is_some_and(|prettify| prettify.is_bool() && prettify.as_bool());
    let mut left = MAX_WALKED_VALUES;
    let mut bytes = MAX_WRITTEN_BYTES;
    let text = serialized(value, prettify, 0, &mut left, &mut bytes)?;
    Ok(Value::string(context.arena, &text))
}

/// The DOCUMENT `value` is: the value an expression produced, as the calling service
/// reads it ([`super::contained`]), with the member order the document that value came
/// from writes ([`serialized`]), beside the bytes the JSON text of it is written with.
///
/// Built from the ENGINE's value rather than read back out of the JSON text of it,
/// because a reader renders a number by a reading of its own: the one this crate reads
/// JSON with lands up to one representable step away from the double a decimal of
/// seventeen significant digits names, so a figure the language computed would come back
/// as the number beside it. The text and the document are two renderings of one value,
/// and the document is the one the caller's next step computes from. The byte count is
/// what the walk charged itself, so the value is charged as the text it writes without
/// that text being built.
///
/// `allowance` is the most bytes of TEXT the document may be written as, which is the
/// ceiling the CALLER stated and has already measured this value against
/// ([`super::fits`], whose charge is at least this walk's for every kind of value), so
/// the walk is bounded without a ceiling of this module's own pre-empting the quota the
/// calling service enforces. It bounds how many of the engine's values the walk visits
/// too: every value costs at least one byte of that text.
pub(super) fn json_document<'a>(value: &'a Value<'a>, allowance: usize) -> Document {
    let mut left = allowance;
    let mut bytes = allowance;
    match document(value, 0, &mut left, &mut bytes) {
        Ok(Some(built)) => Document::Built(built, allowance.saturating_sub(bytes)),
        Ok(None) => Document::NotJson,
        Err(_) => Document::TooLarge,
    }
}

/// What [`json_document`] answers.
///
/// The two refusals are kept apart because the caller reports them in different modelled
/// terms: a value JSON has no form for is a value the expression should not have produced,
/// and a value the walk will not follow to the end is one too large for this seam to answer
/// with.
pub(super) enum Document {
    /// The document, and the bytes its JSON text is written with.
    Built(::serde_json::Value, usize),
    /// A value JSON writes nothing for: a function, a regular expression, or a figure it
    /// has no number for.
    NotJson,
    /// A value this walk will not follow: it writes more text than the caller's own
    /// allowance admits, visits more values than that many bytes carry, or nests past what
    /// this seam evaluates over.
    TooLarge,
}

/// One value of that document, with `depth` levels of it already open, or `None` where the
/// value is one JSON writes nothing for.
///
/// The walk carries the budgets [`serialized`] carries, for the same reasons: `left`
/// bounds how many of the engine's values it visits, `depth` bounds the recursion, and
/// `bytes` bounds the text the document would be written as, which is built on the global
/// heap where the arena's own allocation limit does not reach.
fn document<'a>(
    value: &'a Value<'a>,
    depth: usize,
    left: &mut usize,
    bytes: &mut usize,
) -> Result<Option<::serde_json::Value>> {
    walked(left)?;
    if depth > super::MAX_EVALUATION_DEPTH {
        return Err(Error::U1001StackOverflow);
    }
    if value.is_array() {
        charge(bytes, 2)?;
        let mut members = Vec::with_capacity(value.len());
        for member in value.members() {
            // The comma in front of every member but the first, charged for each.
            charge(bytes, 1)?;
            let Some(member) = document(member, depth + 1, left, bytes)? else {
                return Ok(None);
            };
            members.push(member);
        }
        return Ok(Some(::serde_json::Value::Array(members)));
    }
    if value.is_object() {
        charge(bytes, 2)?;
        let mut members = ::serde_json::Map::new();
        for (name, member) in ordered_members(value) {
            // The name in its quotes, the colon after it and the comma in front of it.
            charge(bytes, name.len() + 4)?;
            let Some(member) = document(member, depth + 1, left, bytes)? else {
                return Ok(None);
            };
            members.insert(name.to_string(), member);
        }
        return Ok(Some(::serde_json::Value::Object(members)));
    }
    if value.is_number() {
        let figure = value.as_f64();
        // A figure the language writes no decimal for — an infinity, which its arithmetic
        // refuses on its own — is no JSON number either.
        let Some(written) = number_text(figure) else {
            return Ok(None);
        };
        charge(bytes, written.len())?;
        return Ok(Some(number_document(figure, &written)));
    }
    if value.is_string() {
        let text = value.as_str();
        charge(bytes, text.len() + 2)?;
        return Ok(Some(::serde_json::Value::String(text.to_string())));
    }
    if value.is_bool() {
        charge(bytes, 5)?;
        return Ok(Some(::serde_json::Value::Bool(value.as_bool())));
    }
    if value.is_null() {
        charge(bytes, 4)?;
        return Ok(Some(::serde_json::Value::Null));
    }
    // A function, a regular expression: a value of the language that JSON writes nothing
    // for.
    Ok(None)
}

/// The JSON number `figure` is, as the text [`number_text`] wrote for it (`written`)
/// reads back: the WHOLE number a figure within an integer's range spells, and the double
/// itself otherwise — the one the language computed, rather than a reading of the decimal
/// naming it.
fn number_document(figure: f64, written: &str) -> ::serde_json::Value {
    if let Ok(whole) = written.parse::<u64>() {
        return ::serde_json::Value::from(whole);
    }
    if let Ok(whole) = written.parse::<i64>() {
        return ::serde_json::Value::from(whole);
    }
    ::serde_json::Number::from_f64(figure)
        .map_or(::serde_json::Value::Null, ::serde_json::Value::Number)
}

/// The JSON text of `value`: `prettified` writes one line per member and indents it by
/// its depth, of which `depth` levels are already open, and the compact form writes the
/// same text with no separator whitespace at all.
///
/// Every value that is not a document of its own is written by [`scalar_text`], so a
/// string and a literal read exactly as the engine writes them and a number reads as the
/// LANGUAGE writes one. That is also why the layout is written here rather than by a JSON
/// serializer: a round trip through one would re-render the document's strings and
/// literals out of readings of its own.
///
/// A document's members are written in the order the document the value was read from
/// writes them ([`super::member_order`]): the engine's own object is a hash map, which
/// retains neither that order nor the order it was built in and answers two different
/// orders for two reads of ONE document, so the order comes from the document this seam
/// was handed. An object no document of this evaluation carries the names of — one an
/// expression's own constructor built — is written by name, which is the one
/// deterministic order left for it.
///
/// `left` bounds how many values the walk visits, as every walk over a caller's value in
/// this seam is bounded, and `depth` bounds the recursion. `bytes` bounds the TEXT it
/// writes, because that text is built on the GLOBAL heap where the arena's own allocation
/// limit does not reach: the engine's values form a DAG, so one value aliased into many
/// places is written once per place while costing the arena a pointer per place, and the
/// product of the values a walk visits and the text each is written as is one a caller
/// chooses. Every fragment the result is made of is charged once, so what the budget bounds
/// is the length of that result.
fn serialized<'a>(
    value: &'a Value<'a>,
    prettify: bool,
    depth: usize,
    left: &mut usize,
    bytes: &mut usize,
) -> Result<String> {
    walked(left)?;
    if depth > super::MAX_EVALUATION_DEPTH {
        return Err(Error::U1001StackOverflow);
    }
    // What one level of the layout is: the prettified form opens a line per member and
    // indents it, and the compact form writes no separator whitespace at all.
    let (opened, closed, between, after_name) = match prettify {
        true => (INDENT.repeat(depth + 1), INDENT.repeat(depth), ",\n", ": "),
        false => (String::new(), String::new(), ",", ":"),
    };
    let line = match prettify {
        true => "\n",
        false => "",
    };
    if value.is_array() {
        charge(bytes, 2)?;
        if value.is_empty() {
            return Ok("[]".to_string());
        }
        let mut written: Vec<String> = Vec::with_capacity(value.len());
        for member in value.members() {
            charge(bytes, opened.len() + between.len() + line.len())?;
            written.push(format!(
                "{opened}{}",
                serialized(member, prettify, depth + 1, left, bytes)?
            ));
        }
        charge(bytes, closed.len() + line.len())?;
        return Ok(format!("[{line}{}{line}{closed}]", written.join(between)));
    }
    if value.is_object() {
        charge(bytes, 2)?;
        let members = ordered_members(value);
        if members.is_empty() {
            return Ok("{}".to_string());
        }
        let mut written: Vec<String> = Vec::with_capacity(members.len());
        for (name, member) in members {
            let named = ::serde_json::Value::String(name.to_string()).to_string();
            charge(
                bytes,
                opened.len() + named.len() + after_name.len() + between.len() + line.len(),
            )?;
            written.push(format!(
                "{opened}{named}{after_name}{}",
                serialized(member, prettify, depth + 1, left, bytes)?
            ));
        }
        charge(bytes, closed.len() + line.len())?;
        return Ok(format!("{{{line}{}{line}{closed}}}", written.join(between)));
    }
    let written = scalar_text(value);
    charge(bytes, written.len())?;
    Ok(written)
}

/// The JSON text of one value that is no document of its own: a NUMBER as the language
/// writes one ([`number_text`]), and every other kind as the engine's own serialization
/// writes it.
fn scalar_text<'a>(value: &'a Value<'a>) -> String {
    if value.is_number() {
        if let Some(written) = number_text(value.as_f64()) {
            return written;
        }
    }
    value.serialize(false)
}

/// `number` as the LANGUAGE writes it, or `None` for a figure it writes no decimal for.
///
/// The language holds every number as a binary64 double and writes one as the SHORTEST
/// decimal that reads back as exactly that double — the rendering its own runtime gives a
/// number — so a figure whose nearest double needs seventeen significant digits is
/// written with all seventeen rather than rounded to a fixed width. This engine writes a
/// fixed fourteen fractional digits instead, which turns a computed figure into a
/// DIFFERENT number: the square root of two comes back as a double that is not the square
/// root of two, and two figures that differ only past that width come back equal.
///
/// The notation is the language's own: the plain decimal form while the decimal point
/// sits within [`MOST_WHOLE_DIGITS`] of the figure's leading digit and at most
/// [`MOST_LEADING_ZEROS`] zeros stand in front of the digits, and the exponential form
/// outside that, written with the sign of the exponent and no leading zero in it.
fn number_text(number: f64) -> Option<String> {
    if !number.is_finite() {
        return None;
    }
    if number == 0.0 {
        return Some("0".to_string());
    }
    // The shortest digits that read back as this double, with the power of ten the
    // leading one stands at: the exponential rendering writes exactly those digits.
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific.split_once('e')?;
    let digits: String = mantissa.chars().filter(|written| *written != '.').collect();
    let count = i32::try_from(digits.len()).ok()?;
    // Where the decimal point sits among those digits: the figure is the digits read as a
    // whole number, times ten to the `point - count`.
    let point = exponent.parse::<i32>().ok()?.checked_add(1)?;
    let written = if (1..=MOST_WHOLE_DIGITS).contains(&point) {
        match count <= point {
            // The point past the last digit: the digits, then the zeros up to it.
            true => format!("{digits}{}", "0".repeat((point - count) as usize)),
            // The point among them: the digits split at it, which is a position inside
            // them because this arm is the one where `point` is below `count`.
            false => {
                let at = point as usize;
                format!("{}.{}", &digits[..at], &digits[at..])
            }
        }
    } else if (-MOST_LEADING_ZEROS..=0).contains(&point) {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let power = point - 1;
        // One digit stands in front of the point; the rest follow it, where there are any.
        let figure = match count {
            1 => digits.clone(),
            _ => format!("{}.{}", &digits[..1], &digits[1..]),
        };
        match power < 0 {
            true => format!("{figure}e-{}", power.unsigned_abs()),
            false => format!("{figure}e+{power}"),
        }
    };
    Some(match number.is_sign_negative() {
        true => format!("-{written}"),
        false => written,
    })
}

/// The most digits the plain decimal form of a number carries in front of its decimal
/// point before the language writes that number in the exponential form instead.
const MOST_WHOLE_DIGITS: i32 = 21;

/// The most zeros that form carries between its decimal point and the number's first
/// significant digit, for the same reason.
const MOST_LEADING_ZEROS: i32 = 5;

/// Charge `written` bytes to a reading's budget, or report the reading as writing more text
/// than one of them builds.
///
/// The refusal is the engine's own structural-bound failure, the one every other budget of
/// this seam reports an over-ceiling walk with, so a caller reads one answer for a value too
/// large to write however the evaluation reached that size.
fn charge(bytes: &mut usize, written: usize) -> Result<()> {
    match bytes.checked_sub(written) {
        Some(left) => {
            *bytes = left;
            Ok(())
        }
        None => Err(Error::U1001StackOverflow),
    }
}

/// The members of the object `value`, in the order the document it was read from writes
/// them.
///
/// By NAME where no document of this evaluation carries exactly those names in one order
/// ([`super::member_order`]), and by name among any members such an order leaves out, so
/// the order is total however much of it the documents decided.
pub(super) fn ordered_members<'a>(value: &'a Value<'a>) -> Vec<(&'a str, &'a Value<'a>)> {
    let mut members: Vec<(&str, &Value<'_>)> = value
        .entries()
        .map(|(name, member)| (name.as_str(), *member))
        .collect();
    members.sort_by_key(|(name, _)| *name);
    let names: Vec<&str> = members.iter().map(|(name, _)| *name).collect();
    if let Some(places) = super::member_order::places(&names) {
        let mut placed: Vec<(usize, (&str, &Value<'_>))> =
            places.into_iter().zip(members).collect();
        placed.sort_by_key(|(place, _)| *place);
        return placed.into_iter().map(|(_, member)| member).collect();
    }
    members
}

/// What one level of a prettified document is indented by.
const INDENT: &str = "  ";

/// `$substring(str, start [, length])`: "Returns a string containing the characters in
/// the first parameter str starting at position start (zero-offset). […] If length is
/// specified, then the substring will contain maximum length characters. If start is
/// negative then it indicates the number of characters from the end of str."
///
/// The characters are the string's own CHARACTERS rather than the units it is encoded
/// in, so a start or a length counts a character outside the basic plane once. A start
/// past the end of the string selects no characters, which is the empty string, and so
/// does a length that is not positive.
fn substring<'a>(
    context: FunctionContext<'a, '_>,
    args: &[&'a Value<'a>],
) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(SUBSTRING_NAME, SUBSTRING_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(value);
    }
    let text = value.as_str();
    let characters: Vec<char> = text.chars().collect();
    let length = characters.len() as f64;
    let start = handed
        .get(1)
        .filter(|start| start.is_number())
        .map_or(0.0, |start| start.as_f64().trunc());
    let from = match start < 0.0 {
        true => (length + start).max(0.0),
        false => start.min(length),
    } as usize;
    let taken = handed.get(2).filter(|taken| taken.is_number());
    let to = match taken {
        Some(taken) => match taken.as_f64().trunc() {
            // "If length is not specified, then the substring will contain all the
            // characters to the end" — a length that selects nothing selects nothing.
            counted if counted <= 0.0 => from,
            counted => ((from as f64) + counted).min(length) as usize,
        },
        None => characters.len(),
    };
    let selected: String = characters.get(from..to).unwrap_or_default().iter().collect();
    Ok(Value::string(context.arena, &selected))
}

/// `$count(array)`: "Returns the number of items in the array parameter. If the array
/// parameter is not an array, but rather a value of another JSON type, then the
/// parameter is treated as a singleton array containing that value."
///
/// It is replaced for its SIGNATURE alone: the count itself is the one the language
/// states, and what the engine answers differently is the position a call handing an
/// argument the signature declares no parameter for is refused at ([`validated`]).
fn count<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(COUNT_NAME, COUNT_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    let counted = if value.is_undefined() {
        0
    } else if value.is_array() {
        value.len()
    } else {
        1
    };
    Ok(Value::number(context.arena, counted as f64))
}

/// `$exists(arg)`: "Returns boolean true if the arg expression evaluates to a value, or
/// false if the expression does not match anything."
///
/// Replaced for its signature, exactly as [`count`] is.
fn exists<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(EXISTS_NAME, EXISTS_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    Ok(Value::bool(!argument(&handed, 0).is_undefined()))
}

/// `$each(object, function)`: "Returns an array containing the values returned by the
/// function when applied to each key/value pair in the object. The function parameter
/// will get invoked with 2 arguments: `function(value, name)`."
///
/// The answers come out as a SEQUENCE, which is what the language answers a mapping over
/// a collection with: an object of ONE pair is the value its function produced rather
/// than a one-member array, and an object of NO pairs is no value at all. A pair the
/// function produced nothing for takes no place in it, exactly as the language leaves one
/// out.
///
/// The pairs are read in the order the document the object came from writes them
/// ([`ordered_members`]), for the reason a spread is: the engine's own object retains no
/// order at all.
///
/// It is replaced because the binding in this engine hands on the DEFERRAL the engine
/// answers a tail call with rather than the value that call produces, so a mapping whose
/// own function ends in a call comes back as a sequence of FUNCTIONS — a value no document
/// of the language carries, which a field is then reported as unable to hold. Every
/// application here is forced ([`answered`]), as it is everywhere this seam applies a
/// caller's own function.
fn each<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(EACH_NAME, EACH_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    let mapping = argument(&handed, 1);
    if value.is_undefined() {
        return Ok(Value::undefined());
    }
    let mut left = MAX_WALKED_VALUES;
    let mapped = Value::array(context.arena, ArrayFlags::SEQUENCE);
    for (key, member) in ordered_members(value) {
        walked(&mut left)?;
        let named = Value::string(context.arena, key);
        let handed = applied(mapping, member, named, value);
        let answer = answered(&context, mapping, &handed, &mut left)?;
        if !answer.is_undefined() {
            mapped.push(answer);
        }
    }
    Ok(mapped)
}

/// `$filter(array, function)`: "Returns an array containing only the values in the array
/// parameter that satisfy the function predicate (i.e. function that returns a boolean
/// value). The function that is supplied as the second parameter must have the following
/// signature: `function(value [, index [, array]])`."
///
/// Replaced for the reason [`each`] is: the predicate's own answer is forced, so a
/// predicate whose body ends in a CALL decides the member rather than being read as the
/// function the deferral is. The kept members come out as a sequence, as the language
/// answers a selection with.
fn filter<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(FILTER_NAME, FILTER_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    let predicate = argument(&handed, 1);
    if value.is_undefined() {
        return Ok(Value::undefined());
    }
    let mut left = MAX_WALKED_VALUES;
    let kept = Value::array(context.arena, ArrayFlags::SEQUENCE);
    for (index, member) in sequence(value).enumerate() {
        walked(&mut left)?;
        let at = Value::number(context.arena, index as f64);
        let handed = applied(predicate, member, at, value);
        if truthy(answered(&context, predicate, &handed, &mut left)?, &mut left)? {
            kept.push(member);
        }
    }
    Ok(kept)
}

/// `$single(array [, function])`: "Returns the one and only one value in the array
/// parameter that satisfy the function predicate (i.e. function that returns a boolean
/// value). Throws an exception if the number of matching values is not exactly one."
///
/// Replaced for the reason [`each`] is, and the two refusals are the language's own,
/// worded where the reading makes them ([`super::worded`]): a selection that matched
/// NOTHING and one that matched more than one value are each a failure of the call rather
/// than a value, and the second is raised AT the second match, so nothing beyond it is
/// applied. A call that names no predicate selects every member, which is what the
/// language's optional parameter leaves it doing.
fn single<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(SINGLE_NAME, SINGLE_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    let predicate = argument(&handed, 1);
    if value.is_undefined() {
        return Ok(Value::undefined());
    }
    let mut left = MAX_WALKED_VALUES;
    let mut selected: Option<&'a Value<'a>> = None;
    for (index, member) in sequence(value).enumerate() {
        walked(&mut left)?;
        let matched = match predicate.is_undefined() {
            true => true,
            false => {
                let at = Value::number(context.arena, index as f64);
                let handed = applied(predicate, member, at, value);
                truthy(answered(&context, predicate, &handed, &mut left)?, &mut left)?
            }
        };
        if !matched {
            continue;
        }
        if selected.is_some() {
            super::worded(MANY_MATCHES.to_string());
            return Err(Error::D3138Error(String::new()));
        }
        selected = Some(member);
    }
    match selected {
        Some(selected) => Ok(selected),
        None => {
            super::worded(NO_MATCH.to_string());
            Err(Error::D3139Error(String::new()))
        }
    }
}

/// How the language words a selection of exactly one value that selected none, and one
/// that selected more than one.
const NO_MATCH: &str = "D3139: The $single() function expected exactly 1 matching result.  \
                        Instead it matched 0.";
const MANY_MATCHES: &str = "D3138: The $single() function expected exactly 1 matching result.  \
                            Instead it matched more.";

/// The READING of a call against the signature of a function this module does not
/// replace, and then that function: its own name, the function itself, and the arguments
/// the wrapper [`binding_block`] writes handed it.
///
/// It computes nothing of its own — the engine's own binding does that, called from here
/// — so what it may do is refuse the call the signature does not admit ([`validated`]),
/// and answer nothing for the call the reading found no value for.
///
/// The wrapper is a function of a FIXED number of parameters, so it hands on a value that
/// is not there for every parameter the call wrote nothing for. Those trailing absences
/// are not arguments of the call: they are dropped before the reading, which makes the
/// reading the one the language makes of the call as the caller wrote it. The function is
/// then called with the arguments that reading ALIGNED to its parameters, so a parameter
/// the call left to the expression's context item is handed that item rather than the
/// argument written after it.
fn guard<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let named = argument(args, 0);
    let native = argument(args, 1);
    if !named.is_string() || !native.is_function() {
        return Ok(Value::undefined());
    }
    let name = named.as_str();
    let Some((_, params)) = GUARDED
        .iter()
        .find(|(guarded, _)| *guarded == name.as_ref())
    else {
        return Ok(Value::undefined());
    };
    let handed = written(args.get(2..).unwrap_or_default());
    let Some(read) = validated(name.as_ref(), params, &context, handed)? else {
        return Ok(Value::undefined());
    };
    // A parameter the reading matched with nothing and the signature takes no context
    // item for is no argument of the call either, so it is dropped again before the call
    // is made: the function reads how many arguments it was handed.
    context.evaluate_function(native, written(&read))
}

/// `$distinct(array)`: "Returns an array containing all the values from the array
/// parameter, but with any duplicates removed. Values are tested for deep equality as if
/// by using the equality operator."
///
/// A value that is not an array is its own distinct, which is what the language answers for
/// one: there is nothing beside it to be equal to.
///
/// It is replaced because the binding in this engine compares every member against the ones
/// BEFORE it, so its one interpreter step is quadratic in a member count no ceiling of the
/// evaluation bounds — and a native function is one step, which the engine's clock cannot
/// interrupt. The reading here visits each member ONCE instead, by the text that member
/// would be written as ([`canonical`]), which is the same equality: two values are deeply
/// equal exactly when they are written the same way, with the members of an object written
/// in a fixed order so that two objects differing only in the order their pairs were
/// written in are one value. No type is coerced to another — a number and the string
/// spelling it are written differently — which is the equality the operator makes.
fn distinct<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(DISTINCT_NAME, DISTINCT_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if !value.is_array() {
        return Ok(value);
    }
    let mut left = MAX_WALKED_VALUES;
    // What the readings below build on the GLOBAL heap, where the arena's allocation limit
    // does not reach: the text of each member, and the texts the set retains for as long as
    // the call runs. Both are charged to one budget, so the BYTES a caller's members cost is
    // bounded as well as how many values the walk visits.
    let mut bytes = MAX_WRITTEN_BYTES;
    let mut seen: ::std::collections::HashSet<String> = ::std::collections::HashSet::new();
    let kept = Value::array(context.arena, ArrayFlags::empty());
    for member in value.members() {
        walked(&mut left)?;
        if seen.insert(canonical(member, &mut left, &mut bytes)?) {
            kept.push(member);
        }
    }
    Ok(kept)
}

/// The most bytes the text ONE of these readings writes may take.
///
/// The walks that write TEXT rather than only visiting values — the canonical text
/// `$distinct` compares members by, and the JSON text `$string` and this seam's own reading
/// of a produced value build ([`serialized`]) — build it on the global heap: the count of
/// values a walk visits ([`MAX_WALKED_VALUES`]) bounds how many values it reads and this
/// bounds how large the text they are written as may grow, which is the product a caller
/// chooses. Stated as the bytes of the largest document this seam evaluates over, as the
/// other global-heap ceiling of this seam is ([`super::patterns`]).
const MAX_WRITTEN_BYTES: usize = super::MAX_INPUT_BYTES;

/// The TEXT `value` is written as, with the members of every object it carries written in
/// one fixed order.
///
/// What makes it an equality: the engine writes each kind of value one way, and the one
/// reading of a value that is not fixed by the engine is the order an object's pairs come
/// out of its hash map in — which is no part of the value — so the pairs are written by
/// NAME here. A value no document of this evaluation carries is written the same way as the
/// equal value a document does carry, since neither reading consults the order a document
/// was written in.
///
/// The walk is ITERATIVE, over an explicit stack, and every step it PUSHES onto that
/// stack is charged to `left` before it is pushed: the engine's values form a DAG, so a
/// value aliased into many places costs the arena one pointer per place and multiplies
/// what a walk over it visits — and a walk charged only for the step it takes would hold a
/// stack as wide as the product of those places before refusing any of them, on the global
/// heap. Charging the push is what the other walk of this seam over a caller's value does
/// ([`truthy`]), and every step pushed is a step taken, so one walk still visits what that
/// budget carries. Every BYTE it writes is charged to `bytes` where the text is built or
/// pushed, for the same reason: the text is on the global heap, where the arena's own
/// allocation limit does not reach.
fn canonical<'a>(value: &'a Value<'a>, left: &mut usize, bytes: &mut usize) -> Result<String> {
    /// One step of the walk: a value to write, or text to write as it stands.
    enum Step<'v> {
        Value(&'v Value<'v>),
        Text(String),
    }

    let mut written = String::new();
    walked(left)?;
    let mut pending: Vec<Step<'a>> = vec![Step::Value(value)];
    while let Some(step) = pending.pop() {
        let value = match step {
            // Charged where it was pushed, so writing it costs nothing further.
            Step::Text(text) => {
                written.push_str(&text);
                continue;
            }
            Step::Value(value) => value,
        };
        if value.is_array() {
            charge(bytes, 1)?;
            written.push('[');
            charge(bytes, 1)?;
            walked(left)?;
            pending.push(Step::Text("]".to_string()));
            // Collected so that the members are pushed in the order the walk writes
            // them, and charged as they are collected: the collection is as wide as the
            // array, which is a caller's own fan-out.
            let mut members: Vec<&'a Value<'a>> = Vec::new();
            for member in value.members() {
                walked(left)?;
                members.push(member);
            }
            for (at, member) in members.into_iter().enumerate().rev() {
                pending.push(Step::Value(member));
                if at > 0 {
                    charge(bytes, 1)?;
                    walked(left)?;
                    pending.push(Step::Text(",".to_string()));
                }
            }
            continue;
        }
        if value.is_object() {
            let mut members: Vec<(&str, &Value<'_>)> = Vec::new();
            for (name, member) in value.entries() {
                walked(left)?;
                members.push((name.as_str(), *member));
            }
            members.sort_by_key(|(name, _)| *name);
            charge(bytes, 1)?;
            written.push('{');
            charge(bytes, 1)?;
            walked(left)?;
            pending.push(Step::Text("}".to_string()));
            for (at, (name, member)) in members.into_iter().enumerate().rev() {
                pending.push(Step::Value(member));
                // The name is the caller's own text, so it is written as the JSON string
                // it is rather than relied on to carry no separator of its own.
                let text = format!(
                    "{}{}:",
                    match at {
                        0 => "",
                        _ => ",",
                    },
                    ::serde_json::Value::String(name.to_string())
                );
                charge(bytes, text.len())?;
                walked(left)?;
                pending.push(Step::Text(text));
            }
            continue;
        }
        let serialized = scalar_text(value);
        charge(bytes, serialized.len())?;
        written.push_str(&serialized);
    }
    Ok(written)
}

/// `$toMillis(timestamp [, picture])`: "Convert a timestamp string to the number of
/// milliseconds since the Unix Epoch (1 January, 1970 UTC) as a number. If picture is not
/// specified, then the format of the timestamp is assumed to be ISO 8601. […] If the
/// picture string is specified, then the format is assumed to be described by this
/// picture string."
///
/// The reading this adds is the PICTURE: the engine's own binding reads the ISO 8601 form
/// and answers nothing at all for a timestamp written any other way, whatever picture the
/// call gives, so a call that gives one is read here ([`super::instant_picture`]) and a
/// call that gives none is handed on to that binding unchanged.
fn to_millis<'a>(
    context: FunctionContext<'a, '_>,
    args: &[&'a Value<'a>],
) -> Result<&'a Value<'a>> {
    let named = argument(args, 0);
    let native = argument(args, 1);
    if !named.is_string() || !native.is_function() {
        return Ok(Value::undefined());
    }
    let handed = written(args.get(2..).unwrap_or_default());
    let Some(read) = validated(TO_MILLIS_NAME, TO_MILLIS_SIGNATURE, &context, handed)? else {
        return Ok(Value::undefined());
    };
    let timestamp = argument(&read, 0);
    let picture = argument(&read, 1);
    if timestamp.is_undefined() {
        return Ok(Value::undefined());
    }
    if picture.is_undefined() {
        return context.evaluate_function(native, written(&read));
    }
    let read = super::instant_picture::epoch_millis(
        timestamp.as_str().as_ref(),
        picture.as_str().as_ref(),
    );
    match read {
        Some(millis) => Ok(Value::number(context.arena, millis as f64)),
        // A timestamp the picture does not describe is one the function reads no instant
        // from, which is the answer the language gives for it: a field whose expression is
        // such a call is reported as one that returned nothing.
        None => Ok(Value::undefined()),
    }
}

/// Each function of the language that WRITES an instant by a picture: the name the
/// language calls it by, and which argument of a call to it holds that picture
/// ([`formatted`]).
const FORMATTED: &[(&str, usize)] = &[(FROM_MILLIS_NAME, 1), (NOW_NAME, 0)];

/// Whether `value` is the text that carries no character at all.
fn blank_text(value: &Value<'_>) -> bool {
    if !value.is_string() {
        return false;
    }
    let held = value.as_str();
    let text: &str = held.as_ref();
    text.is_empty()
}

/// `$fromMillis(number [, picture [, timezone]])`: "Convert the number representing
/// milliseconds since the Unix Epoch (1 January, 1970 UTC) to a formatted string
/// representation of the timestamp as specified by the picture string. If the optional
/// picture parameter is omitted, then the timestamp is formatted in the ISO 8601 format."
/// `$now([picture [, timezone]])` writes the instant it samples by the same notation.
///
/// The reading this adds is the picture that names NOTHING: a picture is literal text
/// carrying a marker per component of the instant it names, and the instant is written as
/// that text with every marker replaced by the component it marks — so a picture carrying no
/// marker is written as the literal text it is, and the picture that carries no text at all
/// is written as no text. The bindings in this engine answer the ISO 8601 form they answer a
/// call GIVING NO picture for instead, which is a whole instant where the call asked for no
/// character of one.
///
/// Every other call is the engine's own and is answered exactly as it computed it. The call
/// is MADE first, so a call the signature does not admit is refused at the position the
/// language names ([`guard`], which `$now` is read through BEFORE this reading) and an
/// instant that is not there is the nothing those bindings answer for it — what this reading
/// decides is only the TEXT, and only for the picture above.
fn formatted<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let named = argument(args, 0);
    let native = argument(args, 1);
    if !named.is_string() || !native.is_function() {
        return Ok(Value::undefined());
    }
    let named = named.as_str();
    let name: &str = named.as_ref();
    let Some((_, at)) = FORMATTED.iter().find(|(known, _)| *known == name) else {
        return Ok(Value::undefined());
    };
    let handed = written(args.get(2..).unwrap_or_default());
    let written_instant = context.evaluate_function(native, handed)?;
    let blank = handed.get(*at).is_some_and(|picture| blank_text(picture));
    match blank && !written_instant.is_undefined() {
        true => Ok(Value::string(context.arena, "")),
        false => Ok(written_instant),
    }
}

/// The names the LANGUAGE calls each replaced function by, which is the name its
/// refusals name ([`validated`]).
const NUMBER_NAME: &str = "number";
const ROUND_NAME: &str = "round";
const SORT_NAME: &str = "sort";
const REDUCE_NAME: &str = "reduce";
const UPPERCASE_NAME: &str = "uppercase";
const STRING_NAME: &str = "string";
const SUBSTRING_NAME: &str = "substring";
const COUNT_NAME: &str = "count";
const EXISTS_NAME: &str = "exists";
const DISTINCT_NAME: &str = "distinct";
const MERGE_NAME: &str = "merge";
const KEYS_NAME: &str = "keys";
const EACH_NAME: &str = "each";
const FILTER_NAME: &str = "filter";
const SINGLE_NAME: &str = "single";
const NOT_NAME: &str = "not";
const TO_MILLIS_NAME: &str = "toMillis";
const FROM_MILLIS_NAME: &str = "fromMillis";
pub(super) const NOW_NAME: &str = "now";
pub(super) const MILLIS_NAME: &str = "millis";

/// The signature of each replaced function, as the language declares it.
///
/// A first parameter the language lets an expression leave to its context item is
/// declared optional here, which is what the language's own reading of such a signature
/// does with it.
const NUMBER_SIGNATURE: &[Param] = &[Param::from_context(NUMBER_STRING_OR_BOOLEAN)];
const ROUND_SIGNATURE: &[Param] = &[Param::from_context(NUMBER), Param::optional(NUMBER)];
const SORT_SIGNATURE: &[Param] = &[Param::required(ARRAY), Param::optional(FUNCTION)];
const REDUCE_SIGNATURE: &[Param] = &[
    Param::required(ARRAY),
    Param::required(FUNCTION),
    Param::optional(JSON),
];
const UPPERCASE_SIGNATURE: &[Param] = &[Param::from_context(STRING)];
const STRING_SIGNATURE: &[Param] = &[Param::from_context(ANY), Param::optional(BOOLEAN)];
const SUBSTRING_SIGNATURE: &[Param] = &[
    Param::from_context(STRING),
    Param::required(NUMBER),
    Param::optional(NUMBER),
];
const COUNT_SIGNATURE: &[Param] = &[Param::required(ARRAY)];
const EXISTS_SIGNATURE: &[Param] = &[Param::required(ANY)];
const DISTINCT_SIGNATURE: &[Param] = &[Param::required(ARRAY)];
/// `$merge(array)`: the array of objects, which the language reads a single object as
/// one of — the members it may hold are held to being objects by the function itself,
/// since the kinds alone do not say what an array carries.
const MERGE_SIGNATURE: &[Param] = &[Param::required(ARRAY)];
/// `$keys(object)`: a parameter of any kind, which an expression may leave to its context
/// item.
const KEYS_SIGNATURE: &[Param] = &[Param::from_context(ANY)];

/// `$each(object, function)`: the object, which an expression may leave to its context
/// item, and the function applied to each of its pairs.
const EACH_SIGNATURE: &[Param] = &[Param::from_context(OBJECT), Param::required(FUNCTION)];

/// `$filter(array, function)` and `$single(array [, function])`: the collection, and the
/// predicate — which `$single` takes as optional, selecting every member where a call
/// names none.
const FILTER_SIGNATURE: &[Param] = &[Param::required(ARRAY), Param::required(FUNCTION)];
const SINGLE_SIGNATURE: &[Param] = &[Param::required(ARRAY), Param::optional(FUNCTION)];

/// `$not(arg)`: "Returns Boolean NOT on the argument" — ONE parameter, of any kind, which
/// an expression may leave to its context item. It is read through [`guard`] alone: the
/// negation itself is the engine's own, and what the engine answers differently is a call
/// handing the one parameter more arguments than it has, which the language refuses at the
/// position after it.
const NOT_SIGNATURE: &[Param] = &[Param::from_context(ANY)];

/// `$toMillis(timestamp [, picture])`: the timestamp, and the picture its format is
/// described by.
const TO_MILLIS_SIGNATURE: &[Param] = &[Param::required(STRING), Param::optional(STRING)];

/// `$now([picture [, timezone]])`: the picture the instant is formatted with, and the
/// timezone it is formatted in — the language takes both as strings and a call may give
/// neither.
const NOW_SIGNATURE: &[Param] = &[Param::optional(STRING), Param::optional(STRING)];

/// `$millis()`: "Returns the number of milliseconds since the Unix Epoch" — a function of
/// NO arguments, so a call handing one is refused at the position the language's reading of
/// the empty signature stops at.
const MILLIS_SIGNATURE: &[Param] = &[];

#[cfg(test)]
mod tests {
    use super::*;

    /// A numeric cast reads the notations the language reads a number in, and no other.
    ///
    /// Rows vary along the notation and along what is wrong with a text that spells no
    /// number: a figure JSON does not write, a digit of another script,
    /// no digits at all.
    #[test]
    fn a_numeric_cast_reads_json_and_radix_notation() {
        // (case, the text, the number it spells)
        let cases: [(&str, &str, Option<f64>); 15] = [
            ("a whole number", "17", Some(17.0)),
            ("a negative whole number", "-17", Some(-17.0)),
            ("a negative zero", "-0", Some(0.0)),
            ("a fraction", "1.25", Some(1.25)),
            ("an exponent", "1e3", Some(1000.0)),
            ("a hexadecimal form", "0x12", Some(18.0)),
            ("an upper-case hexadecimal form", "0XFF", Some(255.0)),
            ("an octal form", "0o17", Some(0.0)),
            ("a binary form", "0b101", Some(0.0)),
            ("a digit no radix admits", "0b123", None),
            ("a signed hexadecimal form", "-0x12", None),
            ("a leading zero", "012", Some(12.0)),
            ("no integer part", ".5", None),
            ("a digit of another script", "\u{0661}", None),
            ("no digits at all", "", None),
        ];
        for (case, text, expected) in cases {
            let read = cast_to_number(text);
            // A negative zero and a zero are the same number, so the comparison is on
            // the figure rather than on its bits.
            let same = match (read, expected) {
                (Some(read), Some(expected)) => read == expected,
                (None, None) => true,
                _ => false,
            };
            assert!(
                same,
                "case {case:?}: expected {expected:?}, got {read:?} for {text:?}"
            );
        }
    }

    /// Rounding is to the nearest whole number at the precision asked for, with a value
    /// exactly between two of them taken to the even one.
    ///
    /// Rows vary along the sign, whether the value sits exactly between two whole
    /// numbers, and the precision asked for.
    #[test]
    fn rounding_takes_a_value_between_two_whole_numbers_to_the_even_one() {
        // (case, the value, the precision, the figure)
        let cases: [(&str, f64, f64, f64); 10] = [
            ("zero", 0.0, 0.0, 0.0),
            ("a half up to an even number", 3.5, 0.0, 4.0),
            ("a half down to an even number", 2.5, 0.0, 2.0),
            ("a negative half to an even number", -2.5, 0.0, -2.0),
            ("a quarter below a half", 1.25, 0.0, 1.0),
            ("a small fraction", 0.004, 0.0, 0.0),
            ("two decimal places", 1.2345, 2.0, 1.23),
            ("a negative precision", 1234.0, -2.0, 1200.0),
            // A precision past what the figure carries decides the answer on its own.
            ("more places than a double carries", 1.25, 400.0, 1.25),
            ("a multiple larger than any figure", 1.25, -400.0, 0.0),
        ];
        for (case, value, places, expected) in cases {
            let figure = rounded(value, places);
            assert!(
                (figure - expected).abs() < 1e-9,
                "case {case:?}: expected {expected}, got {figure}"
            );
        }
    }

    /// A string is compared by the UTF-16 code units it is written in, so a character
    /// outside the basic plane orders by the first of its two units.
    #[test]
    fn strings_are_compared_by_their_utf16_code_units() {
        let mut words = [
            "\u{1F600}", "\u{FF5A}", "A", "z", "\u{E9}", "ab", "a", "Z",
        ];
        words.sort_by_key(|word| utf16_units(word));
        assert_eq!(
            words,
            [
                "A",
                "Z",
                "a",
                "ab",
                "z",
                "\u{E9}",
                "\u{1F600}",
                "\u{FF5A}"
            ],
            "expected the surrogate pair to order before the full-width letter, got \
             {words:?}"
        );
    }

    /// RULE: `$distinct` keeps the FIRST occurrence of each value, comparing values as the
    /// equality operator does — deeply, and with no type coerced to another — and answers a
    /// value that is not an array unchanged.
    ///
    /// The rows span what deep equality decides: numbers and the strings spelling them,
    /// objects differing only in the order their pairs are written in, nested arrays, the
    /// literals, and the arguments that are no array at all.
    #[test]
    fn distinct_keeps_the_first_of_each_deeply_equal_value() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Option<::serde_json::Value>); 12] = [
            ("repeated numbers", "$distinct([1, 1, 2])", Some(::serde_json::json!([1, 2]))),
            (
                "a number and the string spelling it, which are not equal",
                "$distinct([1, '1'])",
                Some(::serde_json::json!([1, "1"])),
            ),
            (
                "a number and the boolean no coercion makes of it",
                "$distinct([1, true])",
                Some(::serde_json::json!([1, true])),
            ),
            (
                "the first occurrence kept where a later one repeats it",
                "$distinct(['b', 'a', 'b'])",
                Some(::serde_json::json!(["b", "a"])),
            ),
            (
                "objects that are deeply equal",
                "$distinct([{'a': 1}, {'a': 1}])",
                Some(::serde_json::json!([{ "a": 1 }])),
            ),
            (
                "objects whose pairs are written in two orders",
                "$distinct([{'a': 1, 'b': 2}, {'b': 2, 'a': 1}])",
                Some(::serde_json::json!([{ "a": 1, "b": 2 }])),
            ),
            (
                "objects that differ in one member",
                "$distinct([{'a': 1}, {'a': 2}])",
                Some(::serde_json::json!([{ "a": 1 }, { "a": 2 }])),
            ),
            (
                "nested arrays that are deeply equal",
                "$distinct([[1, [2]], [1, [2]], [1, [3]]])",
                Some(::serde_json::json!([[1, [2]], [1, [3]]])),
            ),
            (
                "the literals, which are each their own value",
                "$distinct([null, null, true, false, true])",
                Some(::serde_json::json!([null, true, false])),
            ),
            ("no members at all", "$distinct([])", Some(::serde_json::json!([]))),
            ("a string, which is no array", "$distinct('banana')", Some(::serde_json::json!("banana"))),
            ("a number, which is no array", "$distinct(7)", Some(::serde_json::json!(7))),
        ];
        let input = ::serde_json::json!({});
        for (case, text, expected) in rows {
            let produced = super::super::harness::over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: `$toMillis` reads a timestamp by the PICTURE the call gives, and the ISO 8601
    /// form where it gives none.
    #[test]
    fn to_millis_reads_a_timestamp_by_its_picture() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Option<::serde_json::Value>); 5] = [
            (
                "a picture the timestamp is written by",
                "$toMillis('13/04/2020', '[D01]/[M01]/[Y0001]')",
                Some(::serde_json::json!(1_586_736_000_000_i64)),
            ),
            (
                "a picture naming a time of day as well",
                "$toMillis('2020-04-13 06:30', '[Y0001]-[M01]-[D01] [H01]:[m01]')",
                Some(::serde_json::json!(1_586_759_400_000_i64)),
            ),
            (
                "the ISO form a call giving no picture reads",
                "$toMillis('2020-04-13T00:00:00.000Z')",
                Some(::serde_json::json!(1_586_736_000_000_i64)),
            ),
            (
                "a timestamp the picture does not describe",
                "$toMillis('13-04-2020', '[D01]/[M01]/[Y0001]')",
                None,
            ),
            ("a timestamp that is not there", "$toMillis(x.y, '[Y0001]')", None),
        ];
        let input = ::serde_json::json!({});
        for (case, text, expected) in rows {
            let produced = super::super::harness::over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: an instant is WRITTEN as the literal text of the picture the call gives, with
    /// every component marker that text carries replaced by the component it marks — so a
    /// picture carrying no marker is that text itself, and a picture carrying no text at all
    /// is written as no text; only a call giving NO picture is written in the ISO 8601 form.
    ///
    /// The rows span what a picture carries: no text at all, literal text and no marker,
    /// markers and no literal text, markers between literal text written outside ASCII, a
    /// marker for a component coarser than the instant carries, a marker for the zone it is
    /// written in, and the call that gives no picture. Each is read over an instant fixed by
    /// the call, and over the one the clock stands at, which is the same formatting
    /// ([`super::clock`]).
    #[test]
    fn an_instant_is_written_as_the_literal_text_of_its_picture() {
        // The instant every fixed row writes: 2020-04-13T00:00:00.000Z, and one carrying a
        // time of day with a millisecond fraction, 2020-04-13T06:30:00.820Z.
        const MIDNIGHT: i64 = 1_586_736_000_000;
        const AFTERNOON: i64 = 1_586_759_400_820;
        // (case, the expression, the value it produces)
        let rows: [(&str, String, Option<::serde_json::Value>); 12] = [
            (
                "a picture carrying no text at all",
                format!("$fromMillis({MIDNIGHT}, '')"),
                Some(::serde_json::json!("")),
            ),
            (
                "a picture carrying no text, written in a zone of its own",
                format!("$fromMillis({MIDNIGHT}, '', '-0500')"),
                Some(::serde_json::json!("")),
            ),
            (
                "a picture carrying literal text and no marker",
                format!("$fromMillis({MIDNIGHT}, '\u{2014}')"),
                Some(::serde_json::json!("\u{2014}")),
            ),
            (
                "a picture whose markers name the date",
                format!("$fromMillis({MIDNIGHT}, '[Y0001]-[M01]-[D01]')"),
                Some(::serde_json::json!("2020-04-13")),
            ),
            (
                "a picture whose literal text is written outside ASCII",
                format!("$fromMillis({MIDNIGHT}, '[Y0001]\u{5E74}[M01]\u{6708}[D01]\u{65E5}')"),
                Some(::serde_json::json!("2020\u{5E74}04\u{6708}13\u{65E5}")),
            ),
            (
                "a picture naming the seconds and not the milliseconds",
                format!("$fromMillis({AFTERNOON}, '[Y0001]-[M01]-[D01]T[H01]:[m01]:[s01]Z')"),
                Some(::serde_json::json!("2020-04-13T06:30:00Z")),
            ),
            (
                "a picture naming the zone the instant is written in",
                format!("$fromMillis({MIDNIGHT}, '[Z01:01]', '-0500')"),
                Some(::serde_json::json!("-05:00")),
            ),
            (
                "a call giving no picture at all, which is the ISO 8601 form",
                format!("$fromMillis({MIDNIGHT})"),
                Some(::serde_json::json!("2020-04-13T00:00:00.000Z")),
            ),
            (
                "an instant that is not there, by a picture carrying no text",
                "$fromMillis(x.y, '')".to_string(),
                None,
            ),
            (
                "the instant the clock stands at, by a picture carrying no text",
                "$now('')".to_string(),
                Some(::serde_json::json!("")),
            ),
            (
                "the same, written in a zone of its own",
                "$now('', '-0500')".to_string(),
                Some(::serde_json::json!("")),
            ),
            (
                // The picture names the date of the instant the clock stands at, which is
                // the date the unwritten form of that same instant opens with — compared
                // inside the expression, so the row stands at whatever instant it is read.
                "the instant the clock stands at, by a picture naming its date",
                "$now('[Y0001]-[M01]-[D01]') = $substring($now(), 0, 10)".to_string(),
                Some(::serde_json::json!(true)),
            ),
        ];
        let input = ::serde_json::json!({});
        for (case, text, expected) in &rows {
            let produced = super::super::harness::over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }

        // And the calls the signature does not admit, which are refused as they are
        // refused for every other picture: what the reading above decides is the TEXT.
        for (case, text) in [
            (
                "a zone that is no string",
                format!("$fromMillis({MIDNIGHT}, '', 5)"),
            ),
            ("an instant that is no number", "$fromMillis('x', '')".to_string()),
        ] {
            let produced = super::super::harness::over(&text, &input);
            assert!(
                matches!(produced, Err(super::super::Refused::Threw(_))),
                "case {case:?}: expected {text:?} to be refused, got {produced:?}"
            );
        }
    }

    /// RULE: a function of the library that APPLIES a caller's own function answers the
    /// value that function COMPUTED — this engine defers an application whose body ends in
    /// a call, and the deferral is a function rather than the value, so every one of them
    /// is forced before it is read.
    ///
    /// Rows span the functions that apply a caller's function, and each is driven by a
    /// function whose body ENDS IN A CALL (the shape this engine defers) beside one that
    /// does not, so what the row shows is the application and not the body.
    #[test]
    fn a_function_applied_per_member_answers_the_value_it_computed() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Option<::serde_json::Value>); 12] = [
            (
                "a mapping over the pairs of an object, ending in a call",
                "$each({'a': 1, 'b': 'x'}, function($v) { $type($v) })",
                Some(::serde_json::json!(["number", "string"])),
            ),
            (
                "the same mapping, ending in no call",
                "$each({'a': 1, 'b': 2}, function($v) { $v })",
                Some(::serde_json::json!([1, 2])),
            ),
            (
                "a selection over an array, ending in a call",
                "$filter([1, 2, 3], function($v) { $boolean($v > 1) })",
                Some(::serde_json::json!([2, 3])),
            ),
            (
                "the same selection, ending in no call",
                "$filter([1, 2, 3], function($v) { $v > 1 })",
                Some(::serde_json::json!([2, 3])),
            ),
            (
                "a selection of exactly one value, ending in a call",
                "$single([1, 2, 3], function($v) { $boolean($v = 2) })",
                Some(::serde_json::json!(2)),
            ),
            (
                "the same selection, ending in no call",
                "$single([1, 2, 3], function($v) { $v = 2 })",
                Some(::serde_json::json!(2)),
            ),
            (
                "a sift over the pairs of an object, ending in a call",
                "$sift({'a': 1, 'b': 'x'}, function($v) { $boolean($type($v) = 'number') })",
                Some(::serde_json::json!({ "a": 1 })),
            ),
            (
                "a mapping over an array, ending in a call",
                "$map([1, 2], function($v) { $string($v) })",
                Some(::serde_json::json!(["1", "2"])),
            ),
            (
                "a fold over an array, ending in a call",
                "$reduce([1, 2, 3], function($a, $b) { $sum([$a, $b]) })",
                Some(::serde_json::json!(6)),
            ),
            (
                "an order over an array, ending in a call",
                "$sort([3, 1, 2], function($a, $b) { $boolean($a > $b) })",
                Some(::serde_json::json!([1, 2, 3])),
            ),
            (
                "a selection whose predicate is handed the index as well",
                "$filter([1, 2, 3], function($v, $i) { $boolean($i = 1) })",
                Some(::serde_json::json!(2)),
            ),
            (
                "a selection whose predicate is handed the array as well",
                "$filter([1, 2, 3], function($v, $i, $a) { $boolean($v = $count($a)) })",
                Some(::serde_json::json!(3)),
            ),
        ];
        let input = ::serde_json::json!({});
        for (case, text, expected) in rows {
            let produced = super::super::harness::over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: `$each` applies its function once per pair of the object, in the one order
    /// this seam reads an object's pairs in ([`ordered_members`]), and answers the SEQUENCE
    /// of what those applications produced — so one pair comes back as the single value, no
    /// pair at all as no value, and a pair the function produced nothing for takes no place
    /// in it.
    ///
    /// Rows vary along how many pairs the object holds, how many of the three arguments
    /// the function declares parameters for, and whether every application produced a
    /// value.
    #[test]
    fn each_maps_every_pair_of_an_object() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Option<::serde_json::Value>); 8] = [
            (
                "a function of the value alone",
                "$each({'a': 1, 'b': 2, 'c': 3}, function($v) { $v * 2 })",
                Some(::serde_json::json!([2, 4, 6])),
            ),
            (
                "a function of the value and the key",
                "$each({'a': 1, 'b': 2}, function($v, $k) { $k & '=' & $string($v) })",
                Some(::serde_json::json!(["a=1", "b=2"])),
            ),
            (
                "a function of the value, the key and the object",
                "$each({'a': 1, 'b': 2}, function($v, $k, $o) { $count($keys($o)) })",
                Some(::serde_json::json!([2, 2])),
            ),
            (
                "one pair, which is the single value rather than a one-member array",
                "$each({'only': 'x'}, function($v) { $type($v) })",
                Some(::serde_json::json!("string")),
            ),
            (
                "no pair at all, which is no value at all",
                "$each({}, function($v) { $type($v) })",
                None,
            ),
            (
                "a pair the function produced nothing for, which takes no place",
                "$each({'a': 1, 'b': 2}, function($v) { $v = 1 ? $v })",
                Some(::serde_json::json!(1)),
            ),
            (
                "an object that is not there, which is no value at all",
                "$each(x.y, function($v) { $v })",
                None,
            ),
            (
                "pairs an expression's own constructor built, read in one fixed order",
                "$each({'z': 1, 'a': 2}, function($v, $k) { $k })",
                Some(::serde_json::json!(["a", "z"])),
            ),
        ];
        let input = ::serde_json::json!({});
        for (case, text, expected) in rows {
            let produced = super::super::harness::over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: a call handing MORE arguments than the function's signature declares
    /// parameters for is refused in the language's own terms, naming the position after
    /// the last parameter the reading reached — the extra argument is not ignored.
    ///
    /// Rows vary along how many parameters the signature declares, so the position each
    /// refusal names differs, and the call each signature DOES admit is shown beside them.
    #[test]
    fn a_call_handing_an_argument_too_many_is_refused() {
        // (case, the expression, the account the refusal carries)
        let refused: [(&str, &str, &str); 5] = [
            (
                "a negation, which takes one argument",
                "$not(true, true)",
                "T0410: Argument 2 of function \"not\" does not match function signature",
            ),
            (
                "the clock, which takes none",
                "$millis(1)",
                "T0410: Argument 1 of function \"millis\" does not match function signature",
            ),
            (
                "a mapping over an object, which takes two",
                "$each({'a': 1}, function($v) { $v }, 1)",
                "T0410: Argument 3 of function \"each\" does not match function signature",
            ),
            (
                "a selection over an array, which takes two",
                "$filter([1], function($v) { true }, 1)",
                "T0410: Argument 3 of function \"filter\" does not match function signature",
            ),
            (
                "a selection of exactly one value, which takes two",
                "$single([1], function($v) { true }, 1)",
                "T0410: Argument 3 of function \"single\" does not match function signature",
            ),
        ];
        let input = ::serde_json::json!({});
        for (case, text, account) in refused {
            let produced = super::super::harness::over(text, &input);
            let reported = match &produced {
                Err(super::super::Refused::Threw(thrown)) => thrown.clone(),
                other => format!("{other:?}"),
            };
            assert_eq!(
                reported, account,
                "case {case:?}: expected {account:?} from {text:?}, got {produced:?}"
            );
        }
        for (case, text, expected) in [
            ("a negation of one argument", "$not(true)", ::serde_json::json!(false)),
            (
                "a mapping of two arguments",
                "$each({'a': 1}, function($v) { $v })",
                ::serde_json::json!(1),
            ),
            (
                "a selection of two arguments",
                "$filter([1, 2], function($v) { $v = 2 })",
                ::serde_json::json!(2),
            ),
            (
                "a selection of exactly one value, of one argument",
                "$single([1])",
                ::serde_json::json!(1),
            ),
        ] {
            let produced = super::super::harness::over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&Some(expected.clone())),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }
}
