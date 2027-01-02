// SPDX-License-Identifier: CC0-1.0

//! Bounded evaluation of a caller-written JSONata expression.
//!
//! Two of this emulator's services evaluate JSONata that arrives in a request: the
//! B2BI transformer's mapping template, and the Amazon States Language's own
//! JSONata-mode fields. The expression and the data it reads are both a caller's, so
//! what has to be stated once — here — is not how to call the engine but what CONFINES
//! it: an engine that evaluates caller-written text is an execution substrate, and the
//! ceilings below are what keep one request's expression from reaching the host.
//!
//! This is where a service whose API carries such an expression reaches the engine.
//! The Amazon States Language's JSONata mode does
//! (`services/service-com-amazonaws-sfn-awsstepfunctions/src/state/jsonata.rs`); the
//! B2BI mapping template still carries its own containment of the same engine, with
//! its own ceilings sized for the much larger document that operation maps, and
//! moving it onto this seam is work of its own rather than part of the change that
//! brought this module here.
//!
//! The engine is [`::jsonata_rs`], the maintained Rust implementation of the language,
//! pinned exactly: the parse shapes this module reads are that version's.
//!
//! ## What the engine gives us, and what this module enforces
//!
//! INHERITED from the engine's own fixed binding set: its functions compute over the
//! data they are handed — strings, numbers, arrays, objects, dates — and it exposes no
//! filesystem, process, socket, environment, module-import or `eval` function, so a
//! caller's expression has no primitive with which to reach outside this process. No
//! host surface is opened by evaluating one, and nothing here has to close one.
//!
//! SUPPLIED HERE, because that binding set is INCOMPLETE: a few of the functions the
//! language defines have no binding in this engine at all, so an expression calling one
//! throws instead of computing ([`library`]), and a few more are bound to something other
//! than what the language defines, so an expression calling one computes the wrong value
//! ([`shadowed`], [`patterns`]). Each is added on the engine's own extension seam or, where
//! the engine replaces a registration of its own name, through the language's own binding
//! form; each computes from the arguments it is handed exactly as the language defines that
//! function; and none opens a primitive the engine does not already open — the language's
//! `eval` is deliberately not among them. A calling service whose own API documents
//! functions BESIDE that library asks for them where it evaluates
//! ([`Expression::provided`], [`provided`]), so an expression reads the library its own
//! service documents and no other.
//!
//! ENFORCED HERE, because the engine does not bound them:
//!
//! * the EXPRESSION TEXT: at most [`MAX_EXPRESSION_BYTES`], carrying at most
//!   [`MAX_EXPRESSION_GROUPINGS`] openings of a bracket, brace or parenthesis —
//!   checked BEFORE the parse, which is recursive descent and therefore costs a frame
//!   per nested construct;
//! * the CONTEXT DOCUMENT the expression reads: at most [`MAX_INPUT_BYTES`], nesting
//!   at most [`MAX_EVALUATION_DEPTH`] levels, both checked before the engine is handed
//!   its text — the engine parses that text recursively too, so its depth is a frame
//!   count exactly as the expression's is. The ceiling is applied to a document this
//!   process has ALREADY parsed ([`Expression::input`] is a value, not text) and the
//!   depth check over it is ITERATIVE, so neither this module's own reading of a
//!   caller's document nor the one the caller already did can recurse at all;
//! * the STACK the engine's parses run on: the evaluation happens on a thread of its
//!   own with [`EVALUATION_STACK_BYTES`] reserved, sized for the frames BOTH of those
//!   ceilings admit, because a parser stack overflow ABORTS the process instead of
//!   unwinding into a refusal, so this bound may not depend on the cheap scan above
//!   having read a caller's text correctly;
//! * the WIDTH the one step whose cost the expression NAMES is sized by, read off the
//!   engine's own parse before anything is evaluated ([`unboundable_pad`]);
//! * the STEPS one match of a caller-written pattern may take ([`patterns`]), because
//!   the matcher behind this engine's own regular-expression value backtracks with no
//!   budget of its own;
//! * the DEPTH and the WALL CLOCK of the evaluation ([`MAX_EVALUATION_DEPTH`], the
//!   caller's own millisecond allowance), and the MEMORY its values take
//!   ([`MAX_EVALUATION_ARENA_BYTES`], installed on the arena so `bumpalo` refuses an
//!   over-ceiling layout before asking the system for it);
//! * the SIZE of the value it produced, decided on the engine's own value BEFORE the
//!   JSON text of it is built, because that text is allocated on the global heap where
//!   the arena's limit does not reach and a value aliased into many places is small in
//!   the arena and large as a document;
//! * how MANY evaluations may be alive in this process at once
//!   ([`MAX_LIVE_EVALUATIONS`]), so a flood of expression-bearing requests cannot
//!   consume the host's threads and cores.
//!
//! A refusal is a [`Refused`], which the calling service reports in its own modelled
//! terms. Nothing here panics on a caller's expression: the parse and the evaluation
//! run inside [`::std::panic::catch_unwind`], because the arena's refusal and the
//! engine's own `unreachable!()` on some malformed expressions are unwinding panics,
//! and a caller's expression must not be able to end the process.

use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

mod clock;
mod decimal_picture;
mod instant_picture;
mod integer_picture;
mod library;
mod member_order;
mod patterns;
mod provided;
mod shadowed;
mod signature;

pub use library::bind as bind_library;

/// The most bytes of expression TEXT this module evaluates.
///
/// Emulator bound: the text comes out of a document bounded only at the model's own
/// ceiling (a state machine definition is 1 MiB, a mapping template 350 KB), and it is
/// what the parse's cost and recursion are proportional to. An expression any service
/// here evaluates is a field of a definition, so it is short; this is far above every
/// one of them and is what [`EVALUATION_STACK_BYTES`] is sized against.
pub const MAX_EXPRESSION_BYTES: usize = 1024;

/// The most openings of a bracket, a brace or a parenthesis one expression may carry.
///
/// An EARLY, CHEAP refusal, not the safety bound: every nested construct costs the
/// recursive-descent parse a frame, and this refuses the ordinary deep-nesting case
/// before the parse touches the stack. It counts OPENINGS rather than depth, so no
/// reading of what is inside a string literal, a backtick-quoted name or a regular
/// expression is needed for the count to bound the depth — what makes the parse safe
/// whatever the text is, is the sized stack it runs on.
pub const MAX_EXPRESSION_GROUPINGS: usize = 128;

/// The most bytes of the CONTEXT DOCUMENT an expression reads.
///
/// Emulator bound: the engine parses the document's text as recursively as it parses
/// the expression, and holds the whole of it in its arena, so the document is bounded
/// in bytes as well as in nesting ([`MAX_EVALUATION_DEPTH`], checked iteratively over
/// the value the caller hands in). It is the ceiling a state's own document carries in
/// the Amazon States Language, which is the larger of this emulator's two consumers'
/// per-document ceilings.
pub const MAX_INPUT_BYTES: usize = 256 * 1024;

/// The most levels one evaluation recurses, handed to the engine's own depth box.
pub const MAX_EVALUATION_DEPTH: usize = 128;

/// The most bytes one evaluation allocates into its arena.
///
/// Installed with `set_allocation_limit`, so `bumpalo` compares every chunk it is
/// about to request against it and REFUSES before asking the system for the memory:
/// the clamp precedes the allocation. A refusal unwinds (it is `bumpalo`'s own panic,
/// not `std::alloc::handle_alloc_error`), so it frees the arena and becomes a
/// [`Refused`].
pub const MAX_EVALUATION_ARENA_BYTES: usize = 8 * 1024 * 1024;

/// The stack the evaluation thread is given.
///
/// Sized so that NOTHING the ceilings above admit can overflow it, with nothing about
/// a caller's text needing to be understood first — a parser stack overflow ABORTS the
/// process instead of unwinding into a refusal, so this bound may not depend on a scan
/// of caller-supplied text being accurate. The frames it has to hold are those of the
/// engine's two recursive parses and of the evaluation:
///
/// * the EXPRESSION parse, one frame per BYTE of [`MAX_EXPRESSION_BYTES`] in the worst
///   case — one frame costs this parser on the order of 16 KiB in the test profile, so
///   that is on the order of 16 MiB;
/// * the CONTEXT DOCUMENT parse, one frame per LEVEL it nests, bounded at
///   [`MAX_EVALUATION_DEPTH`] before the engine sees it — three orders of magnitude
///   fewer frames than the expression's worst case, however many BYTES the document
///   carries;
/// * the EVALUATION itself, at most [`MAX_EVALUATION_DEPTH`] frames.
///
/// This is a 2x margin over their sum. It is RESERVED address space, committed only as
/// a parse touches it, and at most [`MAX_LIVE_EVALUATIONS`] of these threads exist at
/// once.
const EVALUATION_STACK_BYTES: usize = 32 * 1024 * 1024;

/// The most evaluations alive in this process at once.
///
/// Each one holds a thread and a core for as long as it runs, so this is what keeps a
/// flood of expression-bearing requests from taking the host's threads: an evaluation
/// that cannot be admitted is refused rather than queued, because the caller is
/// already inside a request with a deadline of its own.
pub const MAX_LIVE_EVALUATIONS: usize = 32;

/// How many evaluation threads are alive right now, in this process.
static LIVE_EVALUATIONS: AtomicUsize = AtomicUsize::new(0);

/// The containment above needs unwinding panics: `catch_unwind` cannot intercept an
/// aborting panic, so a profile built with `panic = "abort"` would turn the arena's
/// refusal — and the engine's own `unreachable!()` on some malformed expressions —
/// into the death of the serving process instead of a refusal.
#[cfg(panic = "abort")]
compile_error!(
    "evaluating a caller's JSONata expression needs catch_unwind, so this crate requires \
     panic = \"unwind\" (the default)"
);

/// `$pad` is the one function whose single interpreter step this module bounds by
/// reading the expression's own parse: it builds its result on the GLOBAL heap, sized by
/// the WIDTH it is given rather than by any value it was given, so neither the arena's
/// limit nor the answer ceiling precedes it — but that width is read off the parse and
/// held to what the evaluation may build ([`unboundable_pad`]), which is a bound ahead of
/// the step, so a `$pad` whose width is inside it is evaluated and one whose width is
/// larger, or is not written in the expression at all, is refused.
///
/// EVERYTHING ELSE IS EVALUATED: the growth of every other function is charged to the
/// arena, which refuses an over-ceiling layout before asking the system for it, and
/// the ones that take a function call it once per member, which is a step the engine's
/// own clock can interrupt. The functions this module BINDS itself are outside that
/// argument — a native function is one step, and a walk inside one that allocates
/// nothing is charged to neither the arena nor the clock — so each of them carries a
/// node budget of its own, ahead of the step ([`library`]). The two whose one step this
/// engine leaves unbounded are REPLACED rather than refused, each by a binding that
/// carries its own budget: a MATCH of a caller-written pattern, which this engine's
/// backtracking matcher runs with no step budget at all, is made by a matcher given an
/// explicit one ([`patterns`]), and `$distinct`, whose binding here compares every member
/// against the ones before it, by a reading that visits each member once
/// ([`shadowed::distinct`]).
///
/// The decision is read off the ENGINE's own parse, never off the expression's text:
/// whether `$pad` is the function or part of a longer name is a question only the
/// engine's lexer can answer. Its `Debug` rendering escapes the quotes inside a string
/// literal, so an expression carrying this text in a literal is evaluated normally, while
/// a literal holding the quote-free opening and an expression whose own variable is NAMED
/// after the function are over-refused — the safe direction.
///
/// How one `$pad` CALL opens in that parse ([`unboundable_pad`]): the node a call is
/// written as, the member its function's name sits in, and that name TERMINATED by the
/// closing quote of the rendered string.
///
/// The quote is what makes this a WHOLE-name match: a call of a longer name that merely
/// begins with it (`$padded`, `$padx`, a binding a caller named after the function)
/// renders another byte before its own closing quote, so it is not matched here — and is
/// therefore not counted as a call this reading bounded ([`PAD_CALLEE_BOUNDARY`]).
const PAD_CALL: &str = r#"Function { name: "pad""#;

/// That terminator, asserted where the needle is written: the reading below counts a
/// match of [`PAD_CALL`] as one whole `$pad` call, which holds only while the needle ends
/// at the name's own boundary.
const PAD_CALLEE_BOUNDARY: u8 = b'"';
const _: () = assert!(PAD_CALL.as_bytes()[PAD_CALL.len() - 1] == PAD_CALLEE_BOUNDARY);

/// How the `$pad` BINDING itself is written in that parse, wherever the expression
/// reaches it: the callee of a call written `$pad(…)` is one, and so is a reference
/// that hands the function somewhere else.
const PAD_TERM: &str = r#"Var("pad")"#;

/// Where the arguments of a call follow its name in that parse.
const CALL_ARGUMENTS: &str = "args: [";

/// How each argument of a call opens, and the field its own kind is written in.
const ARGUMENT_KIND: &str = "kind: ";

/// How a NUMBER literal is written in that parse.
const NUMBER_LITERAL: &str = "Number(";

/// Which argument of `$pad` is the width it builds its result to: "$pad(str, width
/// [, char])".
const PAD_WIDTH_ARGUMENT: usize = 1;

/// The `$pad` this module cannot bound ahead of the step, as the refusal states it, or
/// `None` when every way the expression reaches `$pad` is a call whose own width is a
/// number no larger than `allowance`.
///
/// `$pad` is the one function whose single step allocates on the GLOBAL heap to a size
/// the expression names rather than to the size of a value it was handed, so the arena's
/// own limit does not precede it and the system allocator's refusal of a vast layout
/// ends the process rather than unwinding into a refusal. The width is therefore read
/// off the engine's parse BEFORE anything is evaluated and held to the bytes this
/// evaluation may build at all.
///
/// It FAILS CLOSED, in every direction the parse can be read: the only shape that is
/// evaluated is a call WRITTEN as `$pad(str, <number>, …)` whose number is inside the
/// allowance. A width the expression computes, a call whose rendering cannot be read to
/// the end, a call that does not write a width where this function reads one — a chained
/// or piped invocation — and a reference that reaches the binding WITHOUT calling it
/// there (binding it to a variable, handing it to a higher-order function) are each
/// refused, since none of them names a width this reading can bound.
///
/// Every reference to the binding is RESOLVED to the call it is the callee of, rather
/// than answered for by a count: a call writes the binding it invokes between its own
/// name and its arguments, so the callee of each call this scan bounded sits at a known
/// place in the rendering, and an appearance of the binding anywhere else is a `$pad`
/// whose width this reading never saw. Nothing is therefore cancelled out by an
/// appearance of the function's name that this scan read as something else.
fn unboundable_pad(rendered: &str, allowance: usize) -> Option<String> {
    let unreadable = || Some("a call this emulator cannot read the width of".to_string());
    // The span of each bounded call's own HEAD: from the end of its name to the start of
    // its arguments, which is where the call writes the binding it invokes.
    let mut callees: Vec<(usize, usize)> = Vec::new();
    for opened in unquoted_matches(rendered, PAD_CALL) {
        let head_from = opened + PAD_CALL.len();
        let rest = &rendered[head_from..];
        let Some(arguments) = rest.find(CALL_ARGUMENTS) else {
            return unreadable();
        };
        // The callee this call invokes, written exactly once in that head. A head this
        // reading cannot resolve to one appearance of the binding is a shape it does not
        // bound, so the expression is not evaluated for it.
        if unquoted_matches(&rest[..arguments], PAD_TERM).len() != 1 {
            return unreadable();
        }
        let Some(listed) = balanced(&rest[arguments + CALL_ARGUMENTS.len()..], b']') else {
            return unreadable();
        };
        match argument_kind(listed, PAD_WIDTH_ARGUMENT) {
            // A call that writes no width where this reading takes one — the width
            // piped in by a chain, or supplied by a partial application — names no
            // number to hold to the allowance.
            None => return Some("a call that writes its width elsewhere".to_string()),
            Some(kind) => match literal_number(kind) {
                Some(width) if width.abs() <= allowance as f64 => {
                    callees.push((head_from, head_from + arguments));
                }
                Some(width) => return Some(format!("a width of {width}")),
                None => return Some("a width it computes".to_string()),
            },
        }
    }
    // And every OTHER way the expression reaches the binding: an appearance that is not
    // the callee of one of the calls above is a `$pad` whose width this reading never
    // saw, so the expression is not evaluated for it.
    let unresolved = unquoted_matches(rendered, PAD_TERM)
        .into_iter()
        .any(|at| !callees.iter().any(|(from, to)| at >= *from && at < *to));
    match unresolved {
        true => Some("a reference this emulator cannot read a width for".to_string()),
        false => None,
    }
}

/// Where `needle` appears in `rendered` OUTSIDE a string literal the rendering quotes,
/// as the byte offsets those appearances begin at.
///
/// The rendering of a parse quotes every string the expression itself carries, escaping
/// the quotes inside it, so a caller's own literal can spell any text this module looks
/// for. Matching such a literal would COUNT it: a literal spelling a bounded call would
/// answer for a reference that is really there, which is the one direction this reading
/// must not fail in. So only an appearance the rendering wrote as structure is matched,
/// and everything a caller's data can spell is skipped.
///
/// `needle` must open with an ASCII byte, which every term this module looks for does:
/// that is what makes an offset it matches at a character boundary of `rendered`.
fn unquoted_matches(rendered: &str, needle: &str) -> Vec<usize> {
    let opens = match needle.as_bytes().first() {
        Some(byte) if byte.is_ascii() => *byte,
        _ => return Vec::new(),
    };
    let mut found = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    for (offset, byte) in rendered.as_bytes().iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            found_byte
                if !quoted
                    && *found_byte == opens
                    && rendered[offset..].starts_with(needle) =>
            {
                found.push(offset);
            }
            _ => {}
        }
    }
    found
}

/// The text up to the `closing` delimiter that balances the list or object `rendered`
/// opens, with the nesting inside it and the delimiters written inside a string
/// literal ignored, or `None` for a rendering that does not close.
fn balanced(rendered: &str, closing: u8) -> Option<&str> {
    let bytes = rendered.as_bytes();
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut escaped = false;
    for (offset, byte) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'[' | b'{' | b'(' => depth += 1,
            b']' | b'}' | b')' if depth > 0 => depth -= 1,
            found if *found == closing => return Some(&rendered[..offset]),
            _ => {}
        }
    }
    None
}

/// The `kind` of the argument at `index` of the rendered argument list `listed`: the
/// text from that argument's own `kind` field to the end of its rendering.
///
/// Each argument is one node, rendered as an object of its own, so the arguments are the
/// commas of the list at its OWN nesting level and each one's kind is the first `kind`
/// field inside it — the kinds of the nodes nested in it come after.
fn argument_kind(listed: &str, index: usize) -> Option<&str> {
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut at = 0_usize;
    let mut start = 0_usize;
    let bytes = listed.as_bytes();
    for (offset, byte) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'[' | b'{' | b'(' => depth += 1,
            b']' | b'}' | b')' if depth > 0 => depth -= 1,
            b',' if depth == 0 => {
                if at == index {
                    return kind_of(&listed[start..offset]);
                }
                at += 1;
                start = offset + 1;
            }
            _ => {}
        }
    }
    match at == index {
        true => kind_of(&listed[start..]),
        false => None,
    }
}

/// The text of one argument's own `kind` field, from that field to the end of the
/// argument's rendering.
fn kind_of(argument: &str) -> Option<&str> {
    let at = argument.find(ARGUMENT_KIND)?;
    Some(&argument[at + ARGUMENT_KIND.len()..])
}

/// The value of a NUMBER literal `kind`, or `None` for a kind that is not one.
fn literal_number(kind: &str) -> Option<f64> {
    let written = kind.strip_prefix(NUMBER_LITERAL)?;
    let end = written.find(')')?;
    written[..end].parse().ok()
}

/// Why an expression was not evaluated.
///
/// The classes are the ones a calling service reports differently: a value larger
/// than the allowance it was given, an expression the engine EVALUATED and that threw,
/// and everything else.
#[derive(Debug, Clone)]
pub enum Refused {
    /// The value the expression produced is larger than the allowance.
    TooLarge(String),
    /// The engine evaluated the expression and it THREW, carrying the engine's own
    /// account of the failure: the language's error code for it, and the message that
    /// code carries ([`thrown_account`]).
    ///
    /// It is held apart from [`Refused::NotEvaluated`] because it is the ONE class a
    /// calling service reports the expression's own failure from: everything else is a
    /// text this module refuses or a ceiling it holds an evaluation to, which is about
    /// the request rather than about what the expression computed.
    Threw(String),
    /// The expression was not evaluated: a text this module refuses, or a ceiling the
    /// evaluation reached.
    NotEvaluated(String),
    /// The engine evaluated the expression and it produced a value the language's JSON
    /// writes NOTHING for — a function, a regular expression, a figure no JSON number
    /// spells — so there is no document for the calling service to carry.
    ///
    /// It is held apart from the classes above because the expression itself neither
    /// failed nor outgrew anything: it produced a value of a type the field it is written
    /// in cannot hold, which is what the calling service reports of it.
    NotRepresentable(String),
}

/// One expression to evaluate.
#[derive(Debug, Clone, Copy)]
pub struct Expression<'a> {
    /// The expression itself, without whatever delimiters the calling service's own
    /// language wraps one in.
    pub text: &'a str,
    /// The document the expression reads as its context item (`$`), as a value this
    /// process holds rather than as text: its size and its nesting are checked here
    /// ([`MAX_INPUT_BYTES`], [`MAX_EVALUATION_DEPTH`]) before the engine is handed the
    /// text of it.
    pub input: &'a Value,
    /// The variables bound for it, each read under `$<name>` — whatever the language's
    /// own function library binds that name to, which a variable shadows as it does on
    /// the calling service ([`shadowed::bound_variable`]).
    pub variables: &'a [(&'a str, &'a Value)],
    /// The most milliseconds this evaluation may run for: the calling service's own,
    /// so an operation with a deadline can hand over what is left of it.
    pub allowed_ms: usize,
    /// The most bytes the value it produces may serialize to.
    pub allowance: usize,
    /// The instant the CALLING SERVICE's own clock stands at, for the functions of the
    /// language that SAMPLE the time (`$now`, `$millis`) to answer from.
    ///
    /// `None` keeps the engine's own bindings, which read this host's clock: a service
    /// whose clock IS this host's supplies none. One that simulates the spans its API
    /// documents — moving a run's clock forward by a wait instead of sleeping for it —
    /// supplies the instant that run stands at, so an expression of it measures the
    /// spans the run was charged ([`clock`]).
    pub clock: Option<::std::time::SystemTime>,
    /// Whether the functions the AMAZON STATES LANGUAGE's JSONata mode adds to the
    /// language's own library are bound for this expression ([`provided`]).
    ///
    /// They are not functions of JSONata: they are documented by the service whose API
    /// carries the expression, so only a caller whose own API documents them asks for
    /// them, and an expression of a service that documents none calls them as unbound
    /// names exactly as it does on that service.
    pub provided: bool,
}

/// Evaluate `expression`, and report the value it produced beside the bytes that value
/// serializes to.
///
/// `Ok(None)` is an expression that produced NOTHING — the language's own `undefined`
/// — which is not a document at all, so a field whose expression produces one carries
/// no value.
///
/// Every ceiling the module header lists is applied here, each before the work it
/// bounds: the text, the groupings, the live-evaluation count and the thread's stack
/// before the parse; the one step the parse itself bounds; the depth, the clock and the
/// arena during the evaluation; and the size of the value before its JSON text exists.
pub fn evaluate(expression: &Expression<'_>) -> Result<Option<(Value, usize)>, Refused> {
    if expression.text.len() > MAX_EXPRESSION_BYTES {
        return Err(Refused::NotEvaluated(format!(
            "an expression of {} bytes is longer than the {MAX_EXPRESSION_BYTES} this emulator \
             evaluates",
            expression.text.len()
        )));
    }
    let groupings = expression
        .text
        .bytes()
        .filter(|byte| matches!(byte, b'(' | b'[' | b'{'))
        .count();
    if groupings > MAX_EXPRESSION_GROUPINGS {
        return Err(Refused::NotEvaluated(format!(
            "an expression carrying {groupings} brackets nests more deeply than the \
             {MAX_EXPRESSION_GROUPINGS} levels this emulator evaluates"
        )));
    }
    // The CONTEXT DOCUMENT is a caller's too, and the engine parses its text as
    // recursively as it parses the expression, so both of its dimensions are bounded
    // before the engine is handed it: how deeply it nests, which is what that parse
    // costs frames for, and how many bytes it carries.
    let nesting = nesting(expression.input);
    if nesting > MAX_EVALUATION_DEPTH {
        return Err(Refused::NotEvaluated(format!(
            "the document an expression reads nests {nesting} levels, deeper than the \
             {MAX_EVALUATION_DEPTH} this emulator evaluates over"
        )));
    }
    let input = expression.input.to_string();
    if input.len() > MAX_INPUT_BYTES {
        return Err(Refused::NotEvaluated(format!(
            "the document an expression reads is {} bytes, more than the {MAX_INPUT_BYTES} this \
             emulator evaluates over",
            input.len()
        )));
    }
    // The parse is recursive descent over a caller's text, so it runs on a thread with
    // a stack sized for it, and the evaluation stays on that thread: ONE thread per
    // expression, counted against the live-evaluation ceiling.
    let _live = LiveEvaluation::start().ok_or_else(|| {
        Refused::NotEvaluated(format!(
            "more than the {MAX_LIVE_EVALUATIONS} expressions this emulator evaluates at once are \
             already being evaluated, so this one was not"
        ))
    })?;
    let answered = ::std::thread::scope(|scope| {
        let spawned = ::std::thread::Builder::new()
            .stack_size(EVALUATION_STACK_BYTES)
            .spawn_scoped(scope, || contained(expression, &input));
        match spawned {
            Ok(thread) => thread.join().map_err(|_| {
                Refused::NotEvaluated(
                    "evaluating the expression ended in a way this emulator could not report, so \
                     nothing was evaluated for it"
                        .to_string(),
                )
            }),
            // A host that will not give the thread its stack: the expression was not
            // evaluated, which is what the caller is told.
            Err(_) => Err(Refused::NotEvaluated(
                "this emulator could not start the thread an expression is evaluated on, so \
                 nothing was evaluated for it"
                    .to_string(),
            )),
        }
    })?;
    answered
}

/// Why `text` is not an expression of the language at all, or `None` when the engine
/// PARSES it.
///
/// The seam for a caller that has to answer for an expression BEFORE anything is
/// evaluated over it: a service whose API validates a submitted document reports an
/// expression that does not parse as a defect of that document, which is a different
/// answer from an expression that parsed and then failed over some data. Only the parse
/// runs here — no context document is read, no variable is bound and nothing is
/// evaluated — so an expression this answers `None` for is not thereby an expression
/// [`evaluate`] will produce a value for.
///
/// It is held to the same ceilings the parse inside [`evaluate`] is, each before the
/// work it bounds: the text's length and its groupings, the live-parse count, and the
/// sized thread the recursive-descent parse runs on. The answer is the engine's own
/// diagnostic sentence ([`parse_sentence`]).
pub fn parse_failure(text: &str) -> Option<String> {
    // The two ceilings this module puts ahead of a parse are the EMULATOR's, not the
    // language's: a text they stop say nothing about whether the language admits it, so
    // nothing is reported about such a text and the caller is told only what the parser
    // itself found. (What those ceilings do decide is that the expression is not
    // EVALUATED — [`evaluate`] refuses it there.)
    if text.len() > MAX_EXPRESSION_BYTES {
        return None;
    }
    let groupings = text
        .bytes()
        .filter(|byte| matches!(byte, b'(' | b'[' | b'{'))
        .count();
    if groupings > MAX_EXPRESSION_GROUPINGS {
        return None;
    }
    let _live = LiveEvaluation::start()?;
    ::std::thread::scope(|scope| {
        let spawned = ::std::thread::Builder::new()
            .stack_size(EVALUATION_STACK_BYTES)
            .spawn_scoped(scope, || parsed(text));
        match spawned {
            Ok(thread) => thread.join().unwrap_or(None),
            // A host that will not give the thread its stack shows nothing about the
            // expression, so nothing is reported about it.
            Err(_) => None,
        }
    })
}

/// The parse itself, on the thread [`parse_failure`] sized for it.
///
/// Inside [`::std::panic::catch_unwind`] for the reason the evaluation is: the arena's
/// refusal of an over-ceiling allocation and the engine's own `unreachable!()` on some
/// malformed expressions are unwinding panics, and a caller's expression must not be
/// able to end the process. A panic shows nothing about whether the LANGUAGE admits the
/// text — the arena's ceiling is this emulator's own — so nothing is reported for one.
fn parsed(text: &str) -> Option<String> {
    let answered = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
        let arena = ::bumpalo::Bump::new();
        arena.set_allocation_limit(Some(MAX_EVALUATION_ARENA_BYTES));
        ::jsonata_rs::JsonAta::new(text, &arena)
            .err()
            .map(|why| parse_sentence(&why))
    }));
    answered.unwrap_or(None)
}

/// The DIAGNOSTIC SENTENCE for an expression that does not parse, as the LANGUAGE words
/// one: the message alone, with the error code and the offset it stopped at dropped.
///
/// The engine renders a parse failure as `<code> @ <offset>: <message>`, where the code
/// classifies the failure and the offset is a position in the caller's own text. What a
/// calling service states about a field of a submitted document is the sentence: it
/// classifies the failure in its own vocabulary and locates it at its own pointer into
/// that document, so neither the engine's code nor its offset is carried.
///
/// ONE class is NORMALISED, for the reason [`thrown_account`] normalises the engine's
/// renderings of an evaluation's failures: a parse that stopped because the text ENDED
/// before the expression was complete is a class the language has a sentence of its own
/// for ([`ENDED_EARLY`]), while this engine words it as whichever token it was holding
/// when the text ran out — the end token used where an operand was due, or a closing
/// token it never reached. Both are the same thing to say to a caller: the expression
/// ends too early.
fn parse_sentence(why: &::jsonata_rs::Error) -> String {
    let rendered = why.to_string().replace('`', "\"");
    let message = match rendered.split_once(": ") {
        Some((_classified, message)) => message,
        None => rendered.as_str(),
    };
    if message.contains(END_TOKEN) || message.contains(RAN_OUT) {
        return ENDED_EARLY.to_string();
    }
    message.to_string()
}

/// How the language words the parse of an expression whose text ENDED before the
/// expression was complete.
const ENDED_EARLY: &str = "Unexpected end of expression";

/// The engine's two spellings of a parse that ran out of text: the end-of-input token it
/// was holding, and the clause it writes where it was waiting for a closing token.
const END_TOKEN: &str = "\"(end)\"";
const RAN_OUT: &str = "end of expression";

/// How deeply `value` nests, counted ITERATIVELY — over an explicit stack rather than
/// by recursion — so reading a caller's document is not itself bounded by this
/// thread's own stack.
fn nesting(value: &Value) -> usize {
    let mut deepest = 1;
    let mut pending: Vec<(&Value, usize)> = vec![(value, 1)];
    while let Some((value, level)) = pending.pop() {
        deepest = deepest.max(level);
        // Nothing deeper than the ceiling needs counting: the caller refuses at it, so
        // the walk stops as soon as it is passed.
        if level > MAX_EVALUATION_DEPTH {
            return level;
        }
        match value {
            Value::Array(items) => pending.extend(items.iter().map(|item| (item, level + 1))),
            Value::Object(members) => {
                pending.extend(members.values().map(|member| (member, level + 1)));
            }
            _ => {}
        }
    }
    deepest
}

/// The parse and the evaluation themselves, on the thread [`evaluate`] sized for them.
///
/// `input` is the TEXT of the context document, rendered from the value `evaluate`
/// bounded, so what the engine parses here is a document whose size and nesting are
/// already inside the ceilings this thread's stack was sized for.
///
/// Every failure is the caller's expression failing, so each is reported rather than
/// left to unwind: the whole of it runs inside [`::std::panic::catch_unwind`], since
/// the arena's refusal of an over-ceiling allocation and the engine's own
/// `unreachable!()` on some malformed expressions are panics.
fn contained(
    expression: &Expression<'_>,
    input: &str,
) -> Result<Option<(Value, usize)>, Refused> {
    let text = expression.text;
    // What the ENGINE is handed: the expression as the BODY of a block that binds the
    // names whose binding in this engine is not the language's — the functions it
    // computes something else for ([`shadowed`]), the VARIABLES the calling service bound
    // ([`shadowed::bound_variable`]) and, where the calling service supplied the instant
    // its own clock stands at, the language's two clock functions ([`clock`]) — which is
    // the only binding of those names the engine leaves standing.
    // The block adds a FIXED prefix and one closing bracket, whose size and nesting are
    // this module's own and not a caller's, so the ceilings already applied to the
    // caller's text still bound what is parsed here. Every diagnosis quotes the
    // expression the CALLER wrote.
    let names: Vec<&str> = expression.variables.iter().map(|(name, _)| *name).collect();
    let composed =
        shadowed::binding_block(text, expression.clock, expression.provided, &names);
    let handed = composed.as_str();
    // Nothing a previous evaluation on this thread worded is this evaluation's to report
    // ([`worded`]).
    let _forgotten = taken_wording();
    // The member ORDER the documents this expression reads write their objects in, which
    // the engine's own object does not retain: recorded before anything is evaluated, so
    // the JSON text a function of the language writes for such a document carries the
    // order that document was written in ([`member_order`]).
    let _orders = member_order::record(
        ::std::iter::once(expression.input)
            .chain(expression.variables.iter().map(|(_, value)| *value)),
    );
    let evaluated = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| {
        // The instant this evaluation may run until, which is also the one a MATCH of a
        // caller-written pattern is held to: the engine checks the clock between its own
        // steps, and a native function is one step, so the one place inside a step where a
        // caller's own text decides how much work is left reads it too ([`patterns`]).
        patterns::until(
            ::std::time::Instant::now()
                + ::std::time::Duration::from_millis(expression.allowed_ms as u64),
        );
        let arena = ::bumpalo::Bump::new();
        arena.set_allocation_limit(Some(MAX_EVALUATION_ARENA_BYTES));
        // The caller's text is parsed ON ITS OWN first, and refused where it is not ONE
        // expression of the language. It is handed to the engine as the BODY of the binding
        // block, and a text that CLOSED that block and resumed beside it would be parsed as
        // a well-formed whole while the part beside the block read the engine's own bindings
        // instead of the ones the block binds — leaving behind every replacement this seam
        // makes and the budget each of them charges its walks against. A text that parses on
        // its own cannot close the block: the bracket it would close with is unmatched in
        // the text itself. The parse is the one [`parse_failure`] performs, under the same
        // ceilings, on the same arena.
        ::jsonata_rs::JsonAta::new(text, &arena).map_err(|why| {
            Refused::NotEvaluated(format!("'{text}' is not a valid JSONata expression: {why}"))
        })?;
        let parsed = ::jsonata_rs::JsonAta::new(handed, &arena).map_err(|why| {
            Refused::NotEvaluated(format!("'{text}' is not a valid JSONata expression: {why}"))
        })?;
        // Read off the ENGINE's own parse, before anything is evaluated: the one step
        // whose cost is a WIDTH the expression names, held to what this evaluation may
        // build at all, since a step this emulator cannot bound cannot be interrupted
        // either.
        if let Some(width) = unboundable_pad(&format!("{:?}", parsed.ast()), expression.allowance) {
            return Err(Refused::NotEvaluated(format!(
                "'{text}' uses $pad with {width}, which this emulator cannot bound against the {} \
                 bytes this evaluation may build, so it was not evaluated",
                expression.allowance
            )));
        }
        for (name, value) in expression.variables {
            let bound = arena_value(&arena, value, MAX_EVALUATION_DEPTH)?;
            // Under the name the BLOCK reads the variable into the caller's own name
            // from, where that name is one an expression could read at all: a binding the
            // engine makes when an evaluation starts replaces anything registered under
            // one of its own names, and a variable is as liable to carry one of those
            // names as a function is ([`shadowed::bound_variable`]).
            match shadowed::bound_variable(name) {
                Some(carried) => parsed.assign_var(&carried, bound),
                None => parsed.assign_var(name, bound),
            }
        }
        // The functions of the language's library this engine leaves unbound, supplied
        // before anything is evaluated, so a caller's expression computes with the
        // library the language defines rather than throwing on a function that is not
        // there ([`library`]).
        library::bind(&parsed);
        // The functions the calling service's own API documents on top of that library,
        // where the caller asks for them ([`provided`]).
        if expression.provided {
            provided::bind(&parsed);
        }
        // And the replacements for the functions this engine binds to something other
        // than what the language defines, under the names this crate binds them by: the
        // block above is what puts each under the name the language calls it by
        // ([`shadowed`]).
        shadowed::bind(&parsed);
        let answer = parsed
            .evaluate_timeboxed(
                Some(input),
                Some(MAX_EVALUATION_DEPTH),
                Some(expression.allowed_ms),
            )
            .map_err(|why| evaluation_failure(text, &why, expression.allowed_ms))?;
        if answer.is_undefined() {
            return Ok(None);
        }
        // The size is decided on the ENGINE's value, before the JSON text of it is
        // built: that text is allocated on the global heap, which the arena's limit
        // does not govern, so a value aliased into many places would otherwise be
        // measured only once it already existed.
        let mut allowance = expression.allowance;
        if !fits(answer, &mut allowance, MAX_EVALUATION_DEPTH) {
            return Err(Refused::TooLarge(format!(
                "'{text}' produces more than the {} bytes left of what this may build",
                expression.allowance
            )));
        }
        let built = expression.allowance.saturating_sub(allowance);
        // The DOCUMENT the engine's value is, built from that value rather than read back
        // out of the JSON text of it ([`shadowed::json_document`]), with the member order
        // the documents this expression read carry: the engine's own object retains no
        // order at all, so a document an expression merely carried through would otherwise
        // come back with its members in a hash order — a different one for every
        // evaluation of the same expression over the same document.
        //
        // The value is charged as the TEXT a calling service writes it out as, which is
        // what the walk counted on the way through, and no text is built here: the one a
        // caller reads is the one that service writes. The walk is bounded by the
        // allowance the CALLER stated — the ceiling `fits` has just measured this value
        // against, and never less, so a ceiling of this seam's own cannot pre-empt the
        // quota the calling service enforces on the value it is answered with.
        match shadowed::json_document(answer, expression.allowance) {
            shadowed::Document::Built(mut value, written) => {
                one_zero(&mut value);
                Ok(Some((value, built.max(written))))
            }
            shadowed::Document::NotJson => Err(Refused::NotRepresentable(format!(
                "'{text}' produces a value that is not a JSON document"
            ))),
            // The walk this seam follows a produced value with is bounded, so a value it
            // will not follow to the end is one this emulator does not answer with rather
            // than one it answers unbounded.
            shadowed::Document::TooLarge => Err(Refused::TooLarge(format!(
                "'{text}' produces more than the {} bytes left of what this may build, or a \
                 document deeper than the {MAX_EVALUATION_DEPTH} levels this emulator \
                 evaluates",
                expression.allowance
            ))),
        }
    }));
    match evaluated {
        Ok(answered) => answered,
        Err(_) => Err(Refused::NotEvaluated(format!(
            "evaluating '{text}' asked for more than the {MAX_EVALUATION_ARENA_BYTES} bytes this \
             emulator evaluates one expression in, or could not be parsed at all"
        ))),
    }
}

/// One live evaluation thread, counted in [`LIVE_EVALUATIONS`] for as long as it runs.
#[derive(Debug)]
struct LiveEvaluation;

impl LiveEvaluation {
    /// Count one more live evaluation, or `None` when [`MAX_LIVE_EVALUATIONS`] already
    /// are.
    fn start() -> Option<Self> {
        let mut live = LIVE_EVALUATIONS.load(Ordering::Acquire);
        loop {
            if live >= MAX_LIVE_EVALUATIONS {
                return None;
            }
            match LIVE_EVALUATIONS.compare_exchange_weak(
                live,
                live + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(seen) => live = seen,
            }
        }
    }
}

impl Drop for LiveEvaluation {
    fn drop(&mut self) {
        LIVE_EVALUATIONS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// How one evaluation's own failure reads: the engine's account of it, with the two
/// ceilings it reports by name said in the terms the caller can act on.
fn evaluation_failure(text: &str, why: &::jsonata_rs::Error, allowed_ms: usize) -> Refused {
    match why {
        ::jsonata_rs::Error::U1001Timeout => Refused::NotEvaluated(format!(
            "'{text}' did not finish evaluating within the {allowed_ms} ms this emulator allowed \
             it"
        )),
        // An evaluation that recursed past what it may follow is the LANGUAGE's own
        // failure, not a ceiling of this emulator's to word for itself: the language
        // carries one account of an expression whose recursion does not terminate, and a
        // caller matching on it reads that sentence whether the recursion ran out of the
        // engine's depth box or of the structure one of these walks follows
        // ([`STACK_OVERFLOW`]). So it is reported as an expression that THREW, under the
        // field it is written in, exactly as every other failure of an evaluation is.
        ::jsonata_rs::Error::U1001StackOverflow => Refused::Threw(STACK_OVERFLOW.to_string()),
        thrown => Refused::Threw(thrown_account(thrown)),
    }
}

/// How the LANGUAGE words an evaluation that recursed deeper than it follows: one
/// sentence, naming what a caller can do about it, with nothing of the expression or of
/// any ceiling substituted into it.
const STACK_OVERFLOW: &str = "Stack overflow error: Check for non-terminating recursive \
                              function. Consider rewriting as tail-recursive";

/// The engine's own account of an expression that THREW, as the LANGUAGE states one:
/// the error CODE the failure carries, then the message for it, with every value and
/// token the message substitutes written as the JSON text of that value.
///
/// The language's own implementation substitutes each value into its message template
/// as JSON — a string and a token in double quotes, a number as JSON writes one — and
/// the error a caller matches on is that sentence. This engine renders the same
/// failures in Rust's own terms instead: the offset into the expression text at which
/// it stopped, a token in the backquotes this implementation writes it in or with no
/// quotes at all, and a number in the debug form of the double it is held as
/// (`10.0`). The account is therefore NORMALISED here, in the one place that reads the
/// engine's failures: the offset is dropped, every token is written in double quotes,
/// and every number is written as the language writes one ([`language_number`]). A
/// failure the engine words a NOTE of its own in front of the message is normalised the
/// same way, by dropping that note ([`engine_note`]): the language states a failure as
/// its code and the message of that code, so a note of the engine's about what its own
/// walk saw is no part of the account a caller matches on.
fn thrown_account(why: &::jsonata_rs::Error) -> String {
    // The account a replacement or a reading WORDED for itself, where the failure is one
    // the language carries under a code the engine's error type has no variant of: it is
    // taken first, because the error the refusal was carried out of says something else
    // ([`worded`]).
    if let Some(worded) = taken_wording() {
        return worded;
    }
    // The one failure whose message substitutes VALUES as well as a token, which the
    // engine renders with the token unquoted: it is built from the parts rather than
    // repaired from the sentence, so each part is written as the language writes it.
    if let ::jsonata_rs::Error::T2009BinaryOpMismatch(_, left, right, operator) = why {
        return format!(
            "T2009: The values {} and {} either side of operator {} must be of the same data \
             type",
            substituted(left),
            substituted(right),
            substituted(operator)
        );
    }
    // The two SIGNATURE failures, for the same reason: each substitutes the name of the
    // function called, which the language writes in double quotes and this engine writes
    // with none, and the second substitutes the kind of value the array must hold, which
    // the language names in the plural.
    if let ::jsonata_rs::Error::T0410ArgumentNotValid(_, argument, name) = why {
        return format!(
            "T0410: Argument {argument} of function {} does not match function signature",
            substituted(name)
        );
    }
    if let ::jsonata_rs::Error::T0412ArgumentMustBeArrayOfType(_, argument, name, kind) = why {
        return format!(
            "T0412: Argument {argument} of function {} must be an array of {}",
            substituted(name),
            substituted(&format!("{kind}s"))
        );
    }
    // The failures the engine renders with a NOTE OF ITS OWN written where it writes the
    // offset for every other one: the note is the engine's account of what its own walk
    // saw and no part of the message the language states for that code, so it is dropped
    // before the rendering is read ([`engine_note`]).
    let written = why.to_string();
    let written = match engine_note(why).and_then(|note| without_note(&written, note)) {
        Some(stated) => stated,
        None => written,
    };
    let rendered = language_numbers(&written.replace('`', "\""));
    match coded(&rendered) {
        Some((code, message)) => format!("{code}: {message}"),
        None => rendered,
    }
}

/// What the engine wrote between the CODE of a failure and the LANGUAGE's own message for
/// it, where what it wrote is a note of its own rather than the offset into the expression
/// text it writes for every other failure.
///
/// The language states a failure as its code and the message that code carries, and
/// nothing else: a code whose message is a template carries the values substituted into
/// it, and a code whose message is a TEXT — the one handed to the deliberate failures of
/// the language — carries that text. A note of the engine's about what its own walk saw
/// is neither, so a reader matching the language's catalogue is told the message alone.
///
/// `None` for every failure the engine renders in its usual form, whose offset the reading
/// of the rendering already drops ([`coded`]), and for one whose rest IS the message.
fn engine_note(why: &::jsonata_rs::Error) -> Option<&str> {
    match why {
        // The two failures of a selection of exactly one value: each carries the engine's
        // count of what its predicate matched, and the message of the code follows it.
        ::jsonata_rs::Error::D3138Error(note) | ::jsonata_rs::Error::D3139Error(note) => {
            Some(note)
        }
        _ => None,
    }
}

/// `rendered` with `note` and the separator the engine wrote after it dropped, leaving the
/// code and the language's own message in the form every other failure is rendered in.
///
/// `None` when the rendering does not carry the note where the engine writes one, so a
/// rendering this reading does not recognise is carried as the engine wrote it rather than
/// cut at a separator of the message's own.
fn without_note(rendered: &str, note: &str) -> Option<String> {
    let (code, rest) = rendered.split_once(ENGINE_SEPARATOR)?;
    let message = rest.strip_prefix(note)?.strip_prefix(": ")?;
    Some(format!("{code}{ENGINE_SEPARATOR}{message}"))
}

/// The error CODE and the MESSAGE of the engine's own rendering `rendered`, or `None` for
/// a rendering that opens with no code of the language at all.
///
/// The language states one of its failures as the code, a colon and the message for that
/// code; this engine writes the code, then a separator of its own, and then either the
/// offset into the expression text it stopped at followed by the message, or — for a
/// failure whose message is a TEXT rather than a template, which is what the language's
/// deliberate failures carry ("the message given to `$error`", "the message of a failed
/// assertion") — the message alone. Both are the one sentence, so both are read here and
/// written as the language writes it.
///
/// The message is taken WHOLE: it is a caller's own text as readily as a template of the
/// language's, so anything this reading looks for — a colon, a separator, a run of digits
/// — may be spelled inside it, and only an offset written where the rendering writes one
/// is dropped.
fn coded(rendered: &str) -> Option<(&str, &str)> {
    let (code, rest) = rendered.split_once(ENGINE_SEPARATOR)?;
    if !is_code(code) {
        return None;
    }
    let message = match rest.split_once(": ") {
        Some((offset, message))
            if !offset.is_empty() && offset.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            message
        }
        _ => rest,
    };
    Some((code, message))
}

/// Whether `written` is one of the language's own error codes: the letter naming the class
/// of failure, and four digits.
fn is_code(written: &str) -> bool {
    let mut characters = written.chars();
    written.len() == CODE_BYTES
        && characters
            .next()
            .is_some_and(|class| class.is_ascii_uppercase())
        && characters.all(|digit| digit.is_ascii_digit())
}

/// Whether the ACCOUNT of a thrown expression opens with one of the language's own error
/// codes ([`thrown_account`]).
///
/// The language states a failure it carries a code for as that code, a colon and the
/// message that code carries, and one it carries NO code for — a recursion that does not
/// terminate ([`STACK_OVERFLOW`]) among them — as the message alone. A calling service
/// that words the two differently asks this rather than reading the account's shape for
/// itself, since the message is a caller's own text as readily as a template of the
/// language's.
pub fn names_a_code(account: &str) -> bool {
    account
        .split_once(": ")
        .is_some_and(|(code, _)| is_code(code))
}

/// What this engine writes between the code of a failure and what follows it, where the
/// language writes a colon.
const ENGINE_SEPARATOR: &str = " @ ";

/// How the codes of the language are written: the letter naming the class of failure, and
/// four digits.
const CODE_BYTES: usize = 5;

/// The account a REPLACEMENT or a READING worded for a failure the language carries
/// under a code the engine's error type has no variant of — its own refusal of a
/// single-argument sort over values it does not order, among them.
///
/// It is carried on the thread the evaluation RUNS on, which is a thread of this
/// evaluation's own ([`evaluate`] spawns one per expression), so the account belongs to
/// the expression whose failure is being reported and to no other. The refusal itself is
/// carried out of the function as an error of the engine's, because that is the only
/// failure type its own calling convention takes; the account worded here is what the
/// caller is told ([`thrown_account`]).
pub(super) fn worded(account: String) {
    WORDED.with(|held| {
        held.replace(Some(account));
    });
}

/// The account [`worded`] left on this thread, taken rather than read so nothing of one
/// failure is reported for another.
fn taken_wording() -> Option<String> {
    WORDED.with(|held| held.borrow_mut().take())
}

thread_local! {
    /// The account [`worded`] holds for this evaluation.
    static WORDED: ::std::cell::RefCell<Option<String>> =
        const { ::std::cell::RefCell::new(None) };
}

/// `document` with every NEGATIVE ZERO in it written as the one zero the language has.
///
/// The engine holds every number as a double, which carries two zeros, and the language
/// writes one: a figure of zero is the whole number zero wherever it came from — a cast
/// of a text spelling it, a product that underflowed to it — so a document carrying the
/// other one is not a document the language would have written.
///
/// The walk is ITERATIVE, over an explicit stack, because the document is a caller's and
/// nests as deeply as the ceiling the value was already held to admits.
fn one_zero(document: &mut Value) {
    let mut pending: Vec<&mut Value> = vec![document];
    while let Some(value) = pending.pop() {
        if let Some(number) = value.as_f64() {
            if number == 0.0 && !value.is_u64() && !value.is_i64() {
                *value = Value::from(0_u64);
            }
            continue;
        }
        match value {
            Value::Array(members) => pending.extend(members.iter_mut()),
            Value::Object(members) => pending.extend(members.values_mut()),
            _ => {}
        }
    }
}

/// One value the language substitutes into a message, as the JSON text of it: a value
/// the engine already rendered as JSON (a quoted string, a number, a literal) with
/// its numbers written as the language writes them, and every other token — an
/// operator, a function name — in the double quotes JSON writes a string in.
fn substituted(value: &str) -> String {
    if ::serde_json::from_str::<Value>(value).is_ok() {
        return language_number(value).unwrap_or_else(|| value.to_string());
    }
    Value::String(value.to_string()).to_string()
}

/// `text` with every number OUTSIDE a quoted value in it written as the language
/// writes one.
///
/// A quoted value is a caller's own data — a string the expression read, which may
/// itself hold a figure and spaces — so the scan is over the spans BETWEEN the double
/// quotes the engine wrote the values in: a number inside one is left exactly as the
/// engine rendered it, however the text around it reads. The figures the normalisation
/// is about sit in the message's own words, which is where the engine substituted a
/// number of its own.
fn language_numbers(text: &str) -> String {
    text.split('"')
        .enumerate()
        .map(|(span, text)| match span % 2 {
            // Between the quotes: a value the message quotes, carried as rendered.
            1 => text.to_string(),
            _ => whole_numbers(text),
        })
        .collect::<Vec<_>>()
        .join("\"")
}

/// `span` with every number the engine substituted into it written as the language
/// writes one, WHEREVER the message's own template placed it.
///
/// A message of the language substitutes its values into a template of words and
/// punctuation, and a template names what it substitutes — `base=<base>,
/// exponent=<exponent>` — so a number sits as readily beside an equals sign or in front
/// of a comma as it does between two spaces. It is therefore read as the RUN of
/// characters a number is written with, and never as a whole word: what bounds the run
/// is a character that is no part of a number, and what keeps a figure written inside a
/// NAME from being read as one is the character in front of it ([`whole_number_at`]).
fn whole_numbers(span: &str) -> String {
    let mut written = String::with_capacity(span.len());
    let mut at = 0;
    while at < span.len() {
        if let Some((whole, after)) = whole_number_at(span, at) {
            written.push_str(&whole);
            at = after;
            continue;
        }
        match span.get(at..).and_then(|rest| rest.chars().next()) {
            Some(character) => {
                written.push(character);
                at += character.len_utf8();
            }
            // Unreachable while `at` is inside the text at a character boundary, which
            // every step above leaves it at: a text this reading cannot step through is
            // carried as it stands rather than cut.
            None => return span.to_string(),
        }
    }
    written
}

/// The WHOLE number the engine wrote at `at` of `span`, as the language writes it,
/// beside the offset just past what it was written as — or `None` where `span` carries
/// no such number there.
///
/// The engine holds every number as a double and renders a whole one with the
/// fractional part JSON does not write (`10.0`), which is the one difference between the
/// two renderings: a number with a fractional part of its own reads the same either way.
/// So what is read here is exactly that rendering — an optional sign, the digits, and the
/// engine's own `.0` — and only where it is a number at all: a run CONTINUING a name or
/// another figure (`v1.0`, `1.00`) is no number the engine substituted, and a figure too
/// large for a whole number to hold is carried as the engine wrote it rather than
/// rounded to one.
fn whole_number_at(span: &str, at: usize) -> Option<(String, usize)> {
    /// The fractional part the engine writes for a whole number, which the language
    /// writes none of.
    const WHOLE_FRACTION: &str = ".0";

    let bytes = span.as_bytes();
    // A run that CONTINUES a name, a figure or a dotted sequence is no number of its own.
    if at > 0 {
        let before = *bytes.get(at - 1)?;
        if before.is_ascii_alphanumeric() || before == b'_' || before == b'.' {
            return None;
        }
    }
    let digits_from = at + usize::from(bytes.get(at) == Some(&b'-'));
    let digits = bytes
        .get(digits_from..)?
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0 {
        return None;
    }
    let to = digits_from + digits;
    let rest = span.get(to..)?.strip_prefix(WHOLE_FRACTION)?;
    // And nothing of a figure beyond that fraction, which would make it the FRACTION of a
    // number rather than the part the language writes none of: a digit or a letter right
    // after it, and a dotted sequence carrying another figure (an address, a version).
    let beyond = rest.as_bytes();
    if beyond.first().is_some_and(|byte| byte.is_ascii_alphanumeric())
        || (beyond.first() == Some(&b'.')
            && beyond.get(1).is_some_and(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let whole = span.get(at..to)?.parse::<i64>().ok()?;
    Some((whole.to_string(), to + WHOLE_FRACTION.len()))
}

/// `word` as the language writes the NUMBER it is, or `None` when it is not one.
///
/// The engine holds every number as a double and renders a whole one with the
/// fractional part JSON does not write (`10.0`), which is the one difference between
/// the two renderings: a number with a fractional part reads the same either way.
fn language_number(word: &str) -> Option<String> {
    let whole = word.strip_suffix(".0")?;
    whole.parse::<i64>().ok().map(|number| number.to_string())
}

/// Whether the JSON text of `value` fits in what is left of `allowance`, spending it
/// as the walk goes.
///
/// The charge is what the COMPACT rendering writes — the quotes, the separators, the
/// digits of a number, the escapes of a string — so the allowance is spent the way the
/// document will be written and the text is never built when it would not fit. The
/// walk is bounded by the allowance it spends (every node costs at least one byte) and
/// refuses past `depth` levels rather than recursing further.
fn fits<'a>(value: &'a ::jsonata_rs::Value<'a>, allowance: &mut usize, depth: usize) -> bool {
    /// Spend `bytes` of the allowance.
    fn charge(allowance: &mut usize, bytes: usize) -> bool {
        match allowance.checked_sub(bytes) {
            Some(left) => {
                *allowance = left;
                true
            }
            None => false,
        }
    }

    /// What the serializer writes for `text`, quotes included: a byte it escapes with
    /// a `\` costs two, a control byte it writes as `\u00xx` costs six.
    fn quoted_len(text: &str) -> usize {
        2 + text
            .bytes()
            .map(|byte| match byte {
                b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 0x08 | 0x0c => 2,
                0x00..=0x1f => 6,
                _ => 1,
            })
            .sum::<usize>()
    }

    /// What the serializer writes for a number: its own digits, not the widest
    /// number's. A non-finite one is written as `null`.
    fn number_len(number: f64) -> usize {
        if !number.is_finite() {
            return 4;
        }
        let magnitude = number.abs();
        let sign = usize::from(number.is_sign_negative());
        if number.fract() == 0.0 && magnitude < 1e15 {
            let digits = if magnitude < 1.0 {
                1
            } else {
                magnitude.log10().floor() as usize + 1
            };
            return sign + digits;
        }
        // A fraction or an exponent: the widest the shortest-decimal rendering gets
        // (a leading zero, a point, five zeros and seventeen significant digits, which
        // is wider than either the exponential form or a whole number's digits).
        sign + 24
    }

    if depth == 0 {
        return false;
    }
    // The one value the serializer writes nothing for.
    if value.is_undefined() {
        return true;
    }
    if value.is_null() {
        return charge(allowance, 4);
    }
    if value.is_bool() {
        return charge(allowance, 5);
    }
    if value.is_number() {
        return charge(allowance, number_len(value.as_f64()));
    }
    if value.is_string() {
        return charge(allowance, quoted_len(&value.as_str()));
    }
    if value.is_array() {
        if !charge(allowance, 2) {
            return false;
        }
        for member in value.members() {
            // The comma before every member but the first, charged for each: one byte
            // either way.
            if !charge(allowance, 1) || !fits(member, allowance, depth - 1) {
                return false;
            }
        }
        return true;
    }
    if value.is_object() {
        if !charge(allowance, 2) {
            return false;
        }
        for (key, member) in value.entries() {
            if !charge(allowance, quoted_len(key) + 2) || !fits(member, allowance, depth - 1) {
                return false;
            }
        }
        return true;
    }
    // A function or a regular-expression value, which has no JSON rendering: charged a
    // fixed cost, since the serialization below is what reports it as no document.
    charge(allowance, 2)
}

/// `value` as the engine's own value, allocated in `arena`.
///
/// `depth` bounds the recursion: the document comes from a caller, and this walk is
/// recursive, so a document nested past it is refused rather than followed.
fn arena_value<'a>(
    arena: &'a ::bumpalo::Bump,
    value: &Value,
    depth: usize,
) -> Result<&'a ::jsonata_rs::Value<'a>, Refused> {
    let Some(depth) = depth.checked_sub(1) else {
        return Err(Refused::NotEvaluated(format!(
            "a value an expression reads nests deeper than the {MAX_EVALUATION_DEPTH} levels this \
             emulator evaluates"
        )));
    };
    Ok(match value {
        Value::Null => ::jsonata_rs::Value::null(arena),
        Value::Bool(yes) => ::jsonata_rs::Value::bool(*yes),
        // A JSON number the language reads is a number: JSONata's own numeric type is
        // the double every JSON number is read as.
        Value::Number(number) => {
            ::jsonata_rs::Value::number(arena, number.as_f64().unwrap_or(f64::NAN))
        }
        Value::String(text) => ::jsonata_rs::Value::string(arena, text),
        Value::Array(items) => {
            let array = ::jsonata_rs::Value::array(arena, ::jsonata_rs::ArrayFlags::empty());
            for item in items {
                array.push(arena_value(arena, item, depth)?);
            }
            array
        }
        Value::Object(members) => {
            let object = ::jsonata_rs::Value::object(arena);
            for (member, child) in members {
                object.insert(member, arena_value(arena, child, depth)?);
            }
            object
        }
    })
}

/// The seam driven as a calling service drives it, for the tests of the modules under it.
///
/// Every one of them asserts what a SERVICE's own expression computes rather than what one
/// function answers in isolation, so each drives [`evaluate`] with ceilings of the kind a
/// caller hands in — which is also what keeps one statement of those ceilings.
#[cfg(test)]
mod harness {
    use super::{evaluate, Expression, Refused, Value};

    /// One expression evaluated over `input`, reading the library the language defines.
    pub(super) fn over(text: &str, input: &Value) -> Result<Option<Value>, Refused> {
        evaluated(text, input, false, None)
    }

    /// The same, reading the functions a calling service's own API documents beside it.
    pub(super) fn provided(text: &str, input: &Value) -> Result<Option<Value>, Refused> {
        evaluated(text, input, true, None)
    }

    /// One evaluation, with the ceilings a caller of this seam hands in.
    fn evaluated(
        text: &str,
        input: &Value,
        provided: bool,
        clock: Option<::std::time::SystemTime>,
    ) -> Result<Option<Value>, Refused> {
        evaluate(&Expression {
            text,
            input,
            variables: &[],
            allowed_ms: 250,
            allowance: 4096,
            clock,
            provided,
        })
        .map(|produced| produced.map(|(value, _)| value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    /// One expression over `input`, with the ceilings this module's callers hand in.
    fn over(text: &str, input: &Value) -> Result<Option<(Value, usize)>, Refused> {
        evaluate(&Expression {
            text,
            input,
            variables: &[],
            allowed_ms: 250,
            allowance: 1024,
            clock: None,
            provided: false,
        })
    }

    /// The same expression, with the instant a calling service's own clock stands at.
    fn over_at(
        text: &str,
        input: &Value,
        clock: ::std::time::SystemTime,
    ) -> Result<Option<(Value, usize)>, Refused> {
        evaluate(&Expression {
            text,
            input,
            variables: &[],
            allowed_ms: 250,
            allowance: 1024,
            clock: Some(clock),
            provided: false,
        })
    }

    /// RULE: the text a caller wrote is evaluated as ONE expression of the language, and a
    /// text that is not one is refused rather than evaluated.
    ///
    /// It is handed to the engine as the BODY of the frame that binds this seam's
    /// replacements, so a text that closes that frame and resumes beside it would parse as a
    /// well-formed whole while the part beside the frame read the engine's own bindings and
    /// none of the budgets those replacements charge their walks against.
    ///
    /// Rows differ along how the text fails to be one expression: it closes a frame it never
    /// opened and resumes another, it closes one and ends, it opens one it never closes, it
    /// is an operator with no operands, and it ends before its own operand.
    #[test]
    fn a_text_that_is_not_one_expression_of_the_language_is_refused() {
        // (case, the text a caller wrote)
        let rows: [(&str, &str); 5] = [
            (
                "a text closing the frame and resuming beside it",
                "1) + ($distinct([1, 1, 2])",
            ),
            ("a text closing the frame and ending there", "1)"),
            ("a text opening a frame it never closes", "($x := 1; $x"),
            ("a text that is an operator with no operands", "+"),
            ("a text that ends before its own operand", "1 +"),
        ];
        let input = json!({});
        for (case, text) in rows {
            let answered = over(text, &input);
            assert!(
                matches!(answered, Err(Refused::NotEvaluated(_))),
                "case {case:?}: expected {text:?} to be refused as no single expression of the \
                 language, got {answered:?}"
            );
        }
    }

    /// RULE: a number an expression produces is the double the language computed, carried
    /// back as the SHORTEST decimal that reads as exactly that double and written in the
    /// language's own notation — never rounded to a fixed number of fractional digits,
    /// which would answer a different number.
    ///
    /// Rows differ along the magnitude and along the notation it earns: a figure needing
    /// every significant digit a double carries, a sum whose double is neither addend's
    /// figure, a whole number, the two widths at which the plain decimal form gives way to
    /// the exponential one, and a negative figure.
    #[test]
    fn a_number_is_carried_back_as_the_shortest_decimal_that_reads_as_its_double() {
        // (case, the expression, the double it produces, the text $string writes for it)
        let rows: [(&str, &str, f64, &str); 11] = [
            (
                "a root needing all seventeen significant digits",
                "$sqrt(2)",
                ::std::f64::consts::SQRT_2,
                "1.4142135623730951",
            ),
            (
                "a sum whose double is neither addend's figure",
                "0.1 + 0.2",
                0.300_000_000_000_000_04,
                "0.30000000000000004",
            ),
            ("a repeating quotient", "1/3", 1.0 / 3.0, "0.3333333333333333"),
            (
                "a reciprocal power",
                "$power(3, -2)",
                3_f64.powi(-2),
                "0.1111111111111111",
            ),
            ("a whole number", "$sqrt(16)", 4.0, "4"),
            (
                "a figure whose digits run past the decimal point",
                "$sqrt(2) * 10",
                14.142_135_623_730_951,
                "14.142135623730951",
            ),
            (
                "the widest whole number the plain form covers",
                "1e20",
                1e20,
                "100000000000000000000",
            ),
            ("one digit wider than that", "1e21", 1e21, "1e+21"),
            ("the smallest figure the plain form covers", "1e-6", 1e-6, "0.000001"),
            ("one zero smaller than that", "1e-7", 1e-7, "1e-7"),
            (
                "a negative root",
                "-$sqrt(2)",
                -::std::f64::consts::SQRT_2,
                "-1.4142135623730951",
            ),
        ];
        let input = json!({});
        for (case, expression, figure, written) in rows {
            let answered = over(expression, &input);
            let produced = answered
                .as_ref()
                .ok()
                .and_then(Clone::clone)
                .and_then(|(value, _)| value.as_f64());
            assert!(
                produced.is_some_and(|got| got == figure),
                "case {case:?}: expected {expression} to produce {figure:?}, got {answered:?}"
            );
            let cast = over(&format!("$string({expression})"), &input);
            assert_eq!(
                cast.as_ref().ok().and_then(Clone::clone).map(|(value, _)| value),
                Some(json!(written)),
                "case {case:?}: expected $string({expression}) to write {written:?}, got \
                 {cast:?}"
            );
        }
    }

    /// The two functions of the language that SAMPLE the time answer from the instant
    /// the calling service supplied, and from this host's clock when it supplies none.
    ///
    /// The rows differ along the instant handed in (the epoch, a calendar instant, one
    /// carrying a millisecond fraction) and along which of the two functions reads it.
    #[test]
    fn the_clock_functions_answer_from_the_instant_the_caller_supplied() {
        // (case, milliseconds since the epoch, how `$now()` renders that instant)
        let rows: [(&str, u64, &str); 4] = [
            ("the epoch itself", 0, "1970-01-01T00:00:00.000Z"),
            ("a whole second", 1_767_225_600_000, "2026-01-01T00:00:00.000Z"),
            (
                "an instant carrying a millisecond fraction",
                1_767_225_600_820,
                "2026-01-01T00:00:00.820Z",
            ),
            (
                "one five seconds later, the span a retry of it would wait",
                1_767_225_605_000,
                "2026-01-01T00:00:05.000Z",
            ),
        ];
        let input = json!({});
        for (case, millis, rendered) in rows {
            let clock = ::std::time::UNIX_EPOCH + ::std::time::Duration::from_millis(millis);
            let answered = over_at("$now()", &input, clock);
            assert_eq!(
                answered.as_ref().ok().and_then(Clone::clone).map(|(value, _)| value),
                Some(json!(rendered)),
                "case {case:?}: expected $now() to render the supplied instant as \
                 {rendered:?}, got {answered:?}"
            );
            let sampled = over_at("$millis()", &input, clock);
            assert_eq!(
                sampled.as_ref().ok().and_then(Clone::clone).map(|(value, _)| value),
                Some(json!(millis)),
                "case {case:?}: expected $millis() to report {millis}, got {sampled:?}"
            );
            let round_tripped = over_at("$toMillis($now())", &input, clock);
            assert_eq!(
                round_tripped
                    .as_ref()
                    .ok()
                    .and_then(Clone::clone)
                    .map(|(value, _)| value),
                Some(json!(millis)),
                "case {case:?}: expected the rendered instant to read back as {millis}, got \
                 {round_tripped:?}"
            );
        }

        // With no instant supplied the functions answer this host's clock, which is what
        // the engine's own bindings read: the figure is a real one rather than nothing.
        let host = over("$millis()", &input);
        let reported = host
            .as_ref()
            .ok()
            .and_then(Clone::clone)
            .and_then(|(value, _)| value.as_f64());
        assert!(
            reported.is_some_and(|millis| millis > 0.0),
            "case \"no instant supplied\": expected $millis() to report this host's clock, got \
             {host:?}"
        );
    }

    /// RULE: `$now` FORMATS the instant by the picture the call gives it, and `$millis`
    /// takes no arguments at all — a call handing one is refused, naming the function.
    ///
    /// The rows span the components a picture names and the forms it writes them in, the
    /// call that gives no picture, and the one that gives a picture of the wrong type.
    /// Every expected value is the instant supplied, written as the picture describes.
    #[test]
    fn the_clock_functions_are_read_as_the_language_declares_them() {
        // (case, the expression, what it answers for the instant below)
        let answered: [(&str, &str, &str); 6] = [
            ("the ISO form a call with no picture answers", "$now()", "2026-11-27T21:43:59.370Z"),
            ("a picture naming the date alone", "$now('[Y0001]-[M01]-[D01]')", "2026-11-27"),
            ("a picture naming the year alone", "$now('[Y0001]')", "2026"),
            (
                "a picture naming the date the other way round",
                "$now('[D01]/[M01]/[Y0001]')",
                "27/11/2026",
            ),
            (
                "a picture naming a time of day",
                "$now('[H01]:[m01]:[s01]')",
                "21:43:59",
            ),
            (
                // One instant is used for the whole expression, so the same picture read
                // twice in it reads one value.
                "the same picture read twice in one expression",
                "$now('[Y0001]-[M01]-[D01]') = $now('[Y0001]-[M01]-[D01]') ? 'one' : 'two'",
                "one",
            ),
        ];
        let input = json!({});
        let clock = ::std::time::UNIX_EPOCH + ::std::time::Duration::from_millis(1_795_815_839_370);
        for (case, text, expected) in answered {
            let produced = over_at(text, &input, clock);
            assert_eq!(
                produced
                    .as_ref()
                    .ok()
                    .and_then(Clone::clone)
                    .map(|(value, _)| value),
                Some(json!(expected)),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }

        // And the calls the two signatures do not admit, which are refused rather than
        // answered for.
        for (case, text) in [
            ("a picture that is no string", "$now(42)"),
            ("a timezone that is no string", "$now('[Y0001]', 42)"),
            ("an argument handed to $millis", "$millis(1)"),
            ("a value handed to $millis", "$millis('x')"),
        ] {
            let produced = over_at(text, &input, clock);
            assert!(
                matches!(produced, Err(Refused::Threw(_))),
                "case {case:?}: expected {text:?} to be refused, got {produced:?}"
            );
        }
    }

    /// The name of the class a refusal belongs to, for a test's own message.
    fn class(refused: &Refused) -> &'static str {
        match refused {
            Refused::TooLarge(_) => "TooLarge",
            Refused::Threw(_) => "Threw",
            Refused::NotEvaluated(_) => "NotEvaluated",
            Refused::NotRepresentable(_) => "NotRepresentable",
        }
    }

    /// An expression that does not PARSE is reported by the engine's own diagnostic
    /// sentence, and one that parses is reported as nothing — whether or not evaluating
    /// it over some document would succeed.
    ///
    /// Rows vary along what is wrong with the text (an operator with no right-hand
    /// side, an unclosed grouping, a text that is not the language at all) and, as the
    /// counter-cases, along expressions that parse but read terms nothing binds.
    #[test]
    fn an_expression_that_does_not_parse_is_reported_by_its_own_diagnostic() {
        // (case, the expression, the sentence it must be reported by)
        let unparsed: [(&str, &str, &str); 4] = [
            (
                "an operator with no right-hand side",
                "$states.input.value * ",
                "Unexpected end of expression",
            ),
            (
                "a grouping left open",
                "$sum([1,2",
                "Unexpected end of expression",
            ),
            (
                "a string literal left unterminated",
                "'abc",
                "String literal must be terminated by a matching quote",
            ),
            (
                "a name that is not the language",
                "1 2",
                "Syntax error \"2\"",
            ),
        ];
        for (case, text, sentence) in unparsed {
            let found = parse_failure(text);
            assert_eq!(
                found.as_deref(),
                Some(sentence),
                "case {case:?}: expected the diagnostic {sentence:?}, got {found:?}"
            );
        }

        // (case, an expression the engine parses)
        let parses: [(&str, &str); 4] = [
            ("arithmetic over the context item", "$states.input.value * 2"),
            ("a function call", "$sum([1,2,3])"),
            ("a term nothing binds here", "$states.errorOutput.Error"),
            // Parsing says nothing about what evaluating it comes to.
            ("an expression that throws when evaluated", "'text' + 1"),
        ];
        for (case, text) in parses {
            let found = parse_failure(text);
            assert!(
                found.is_none(),
                "case {case:?}: the engine parses this, got {found:?}"
            );
        }

        // A text one of THIS module's own ceilings stops short of the parse shows
        // nothing about whether the language admits it, so nothing is reported for it
        // — only [`evaluate`] refuses such a text, as its own table asserts.
        let beyond: [(&str, String); 2] = [
            (
                "a text longer than this parses",
                "1 + ".repeat(MAX_EXPRESSION_BYTES) + "1",
            ),
            (
                "a text carrying more brackets than this parses",
                format!("[{}]", "[".repeat(MAX_EXPRESSION_GROUPINGS)),
            ),
        ];
        for (case, text) in beyond {
            let found = parse_failure(&text);
            assert!(
                found.is_none(),
                "case {case:?}: this module's own ceiling is no verdict on the language, got \
                 {found:?}"
            );
        }
    }

    #[test]
    fn an_expression_is_evaluated_over_its_document_and_its_variables() {
        let input = json!({ "n": 20 });
        let total = json!(2);
        let answered = evaluate(&Expression {
            text: "$states.n + $extra",
            input: &input,
            variables: &[("states", &input), ("extra", &total)],
            allowed_ms: 250,
            allowance: 1024,
            clock: None,
            provided: false,
        })
        .expect("the expression is evaluated");
        let (value, bytes) = answered.expect("it produces a value");
        assert_eq!(value, json!(22), "the expression computes over both, got {value}");
        assert!(
            bytes >= 2,
            "the bytes reported are what the value serializes to, got {bytes}"
        );
    }

    #[test]
    fn an_expression_that_produces_nothing_produces_no_value() {
        let answered = over("$absent", &json!({ "present": 1 })).expect("it is evaluated");
        assert!(
            answered.is_none(),
            "a field an expression resolves nothing for carries no value, got {answered:?}"
        );
    }

    /// The other side of the `$pad` reading: a call written with a width inside the
    /// allowance IS evaluated, so the reading refuses what it cannot bound rather than
    /// everything that names the function.
    #[test]
    fn a_pad_call_whose_width_is_inside_the_allowance_is_evaluated() {
        let answered = over("$pad('x', 8)", &json!({})).expect("it is evaluated");
        assert_eq!(
            answered.map(|(value, _)| value),
            Some(json!("x       ")),
            "a bounded $pad builds its result"
        );
    }

    /// Every ceiling on what a caller may hand in, over a table that varies WHICH one
    /// the input reaches.
    #[test]
    fn every_ceiling_on_a_callers_expression_refuses_it() {
        // (case, the expression, the document it reads, the allowance, the class)
        let long = "1 + ".repeat(MAX_EXPRESSION_BYTES) + "1";
        let brackets = format!("[{}]", "[".repeat(MAX_EXPRESSION_GROUPINGS));
        let deep = {
            let mut document = json!(1);
            for _ in 0..=MAX_EVALUATION_DEPTH {
                document = Value::Array(vec![document]);
            }
            document
        };
        let wide = Value::String("x".repeat(MAX_INPUT_BYTES));
        let cases: Vec<(&str, &str, Value, usize, &str)> = vec![
            (
                "an expression longer than the text this evaluates",
                long.as_str(),
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                "an expression carrying more brackets than it nests levels",
                brackets.as_str(),
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                "a document nested deeper than this evaluates over",
                "$",
                deep,
                1024,
                "NotEvaluated",
            ),
            (
                "a document larger than this evaluates over",
                "$",
                wide,
                usize::MAX,
                "NotEvaluated",
            ),
            (
                // The two steps whose cost this engine's own binding leaves unbounded are
                // REPLACED rather than refused, so an expression using either is evaluated:
                // what is refused is a `$pad` whose width this reading cannot bound.
                "an expression carrying a $pad wider than the allowance it was given",
                "$pad('x', 2048)",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                "an expression whose $pad computes the width it builds to",
                "$pad('x', 4 * 2)",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                // The binding reached without being called there: the width this
                // reading never saw.
                "an expression that binds $pad to a variable and calls the binding",
                "( $p := $pad; $p('x', 1e12) )",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                "an expression that hands $pad to a higher-order function",
                "$map(['x'], $pad)",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                // The chain pipes the string in, so the width is not where this
                // reading takes one.
                "an expression that pipes a string into $pad",
                "'x' ~> $pad(1e12)",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                // One bounded call does not answer for the aliased one beside it.
                "an expression that calls $pad boundedly and also aliases it",
                "$pad('x', 8) & ( $p := $pad; $p('y', 1e12) )",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                // A call of a LONGER name that merely begins with the function's is not
                // a `$pad` call at all, so it answers for nothing: the aliased `$pad`
                // beside it is still a reference this reading never saw a width for.
                "an expression calling a pad-prefixed name beside an aliased $pad",
                "$padx('y', 2) & ( $p := $pad; $p('z', 1e12) )",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                // And two of them, so no number of such calls can answer for it either.
                "two pad-prefixed calls beside an aliased $pad",
                "$padx('y', 2) & $padded('y', 2) & ( $p := $pad; $p('z', 1e12) )",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                // A literal spelling this module's own reading of the parse is the
                // caller's DATA, so it answers for nothing.
                "an expression whose literal spells a bounded call beside an aliased $pad",
                "'Function { name: \"pad\", args: [kind: Number(1)]' & ( $p := $pad; $p('y', 1e12) )",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                "a value larger than the allowance it was given",
                "$join([1..100].('xxxxxxxx'), '')",
                json!({}),
                64,
                "TooLarge",
            ),
            (
                "an expression that is not the language at all",
                "1 +",
                json!({}),
                1024,
                "NotEvaluated",
            ),
            (
                "an expression the engine evaluates and that throws",
                "'text' + 1",
                json!({}),
                1024,
                "Threw",
            ),
        ];

        for (case, text, input, allowance, expected) in cases {
            let answered = evaluate(&Expression {
                text,
                input: &input,
                variables: &[],
                allowed_ms: 250,
                allowance,
                clock: None,
                provided: false,
            });
            let refused = answered
                .as_ref()
                .err()
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got {answered:?}"));
            assert_eq!(
                class(refused),
                expected,
                "case {case:?}: expected a {expected} refusal, got {refused:?}"
            );
        }
    }

    /// How deeply a document nests is counted without recursing, so the count itself
    /// cannot overflow this thread: a document past the ceiling answers a depth past
    /// it rather than walking the whole of it.
    #[test]
    fn the_nesting_of_a_document_is_counted_iteratively() {
        // (case, the document, the depth it nests)
        let cases: Vec<(&str, Value, usize)> = vec![
            ("a scalar", json!(1), 1),
            ("an empty object", json!({}), 1),
            ("one level of members", json!({ "a": 1, "b": 2 }), 2),
            ("an array of objects", json!([{ "a": 1 }]), 3),
            ("the deepest member decides", json!({ "a": 1, "b": { "c": [1] } }), 4),
        ];
        for (case, document, expected) in cases {
            assert_eq!(
                nesting(&document),
                expected,
                "case {case:?}: expected {expected} levels for {document}"
            );
        }
        let mut deep = json!(1);
        for _ in 0..(MAX_EVALUATION_DEPTH + 10) {
            deep = Value::Array(vec![deep]);
        }
        assert!(
            nesting(&deep) > MAX_EVALUATION_DEPTH,
            "a document past the ceiling is reported past it"
        );
    }

    /// An expression the engine evaluated and that THREW is accounted for as the
    /// language words such a failure: its error code, and the message that code
    /// carries with every value and token written as JSON text.
    ///
    /// Rows vary along the shape of the message the code carries — values and a token,
    /// a token alone, neither — and along the value types either side of the operator,
    /// so the number and the quoting rules are each pinned on more than one code.
    #[test]
    fn a_thrown_expression_is_accounted_for_as_the_language_words_it() {
        // (case, the expression, the account the language words)
        let cases: [(&str, &str, &str); 7] = [
            (
                "a whole number against a string",
                "'abc' > 10",
                "T2009: The values \"abc\" and 10 either side of operator \">\" must be of the \
                 same data type",
            ),
            (
                "the same values the other way round",
                "10 > 'abc'",
                "T2009: The values 10 and \"abc\" either side of operator \">\" must be of the \
                 same data type",
            ),
            (
                "a fractional number keeps its fraction",
                "'a' < 2.5",
                "T2009: The values \"a\" and 2.5 either side of operator \"<\" must be of the \
                 same data type",
            ),
            (
                "a negative whole number",
                "'a' >= -3",
                "T2009: The values \"a\" and -3 either side of operator \">=\" must be of the \
                 same data type",
            ),
            (
                "a quoted value holding a figure of its own",
                "'a 10.0 b' > 1",
                "T2009: The values \"a 10.0 b\" and 1 either side of operator \">\" must be of \
                 the same data type",
            ),
            (
                "a code whose message substitutes a token alone",
                "'text' + 1",
                "T2001: The left side of the \"+\" operator must evaluate to a number",
            ),
            (
                "a code whose message substitutes nothing",
                "$notafunction(1)",
                "T1006: Attempted to invoke a non-function",
            ),
        ];

        for (case, text, expected) in cases {
            let answered = over(text, &json!({}));
            let Some(Refused::Threw(account)) = answered.as_ref().err() else {
                panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
            };
            assert_eq!(
                account, expected,
                "case {case:?}: expected the account {expected:?}, got {account:?}"
            );
        }
    }

    /// RULE: a number the engine substituted into a message is written as the LANGUAGE
    /// writes one wherever the message's own template placed it — beside a word, after the
    /// name of the value, in front of the punctuation separating two of them — and never a
    /// figure that is part of something else.
    ///
    /// Rows vary along where in the text the number sits, along whether it is whole or
    /// carries a fraction of its own, and along what makes a run of digits no number the
    /// engine substituted.
    #[test]
    fn a_substituted_number_is_written_as_the_language_writes_one() {
        // (case, the text the engine rendered, the text the language words)
        let cases: [(&str, &str, &str); 11] = [
            ("a number between two spaces", "it matched 10.0 times", "it matched 10 times"),
            (
                "numbers a template names and separates",
                "base=-8.0, exponent=0.5",
                "base=-8, exponent=0.5",
            ),
            ("a number the text ends with", "it was given 1.0", "it was given 1"),
            ("a number in front of a full stop", "matched 2.0.", "matched 2."),
            ("a number inside brackets", "(at 3.0)", "(at 3)"),
            ("a fraction of its own, carried as rendered", "at 2.25 of it", "at 2.25 of it"),
            ("a whole number the language writes the same", "at 7 of it", "at 7 of it"),
            ("a figure that is part of a name", "the v1.0 reading", "the v1.0 reading"),
            (
                "a dotted sequence carrying another figure",
                "the address 127.0.0.1 answered",
                "the address 127.0.0.1 answered",
            ),
            (
                "a figure inside a quoted value, carried as rendered",
                "the value \"a 10.0 b\" is not a number",
                "the value \"a 10.0 b\" is not a number",
            ),
            (
                "a figure no whole number holds, carried as rendered",
                "it counted 99999999999999999999.0 of them",
                "it counted 99999999999999999999.0 of them",
            ),
        ];
        for (case, rendered, expected) in cases {
            let written = language_numbers(rendered);
            assert_eq!(
                written, expected,
                "case {case:?}: expected {expected:?} from {rendered:?}, got {written:?}"
            );
        }
    }

    /// And the same reading, through an expression whose own failure substitutes two
    /// numbers into the message of its code.
    ///
    /// Rows vary along whether each of the two is whole or carries a fraction, and along
    /// which way the figure left the range a JSON number holds.
    #[test]
    fn a_failure_substituting_numbers_writes_them_as_the_language_does() {
        // (case, the expression, the account the language words)
        let cases: [(&str, &str, &str); 3] = [
            (
                "a whole base and a fractional exponent",
                "$power(-8, 0.5)",
                "D3061: The power function has resulted in a value that cannot be represented \
                 as a JSON number: base=-8, exponent=0.5",
            ),
            (
                "two whole figures",
                "$power(10, 400)",
                "D3061: The power function has resulted in a value that cannot be represented \
                 as a JSON number: base=10, exponent=400",
            ),
            (
                "a fractional base and a whole exponent",
                "$power(1.5, 10000)",
                "D3061: The power function has resulted in a value that cannot be represented \
                 as a JSON number: base=1.5, exponent=10000",
            ),
        ];
        for (case, text, expected) in cases {
            let answered = over(text, &json!({}));
            let Some(Refused::Threw(account)) = answered.as_ref().err() else {
                panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
            };
            assert_eq!(
                account, expected,
                "case {case:?}: expected the account {expected:?}, got {account:?}"
            );
        }
    }

    /// RULE: an evaluation that recursed deeper than it may follow is reported as the
    /// expression having THROWN, under the LANGUAGE's own account of a recursion that does
    /// not terminate — not as a ceiling of this emulator's, worded for itself.
    ///
    /// Rows vary along how deep the recursion is driven, and a TAIL-recursive form of the
    /// same computation is shown beside them: it is the form the language's account asks a
    /// caller to rewrite into, so it must compute its value rather than overflow.
    #[test]
    fn a_recursion_that_does_not_terminate_is_accounted_for_as_the_language_words_it() {
        // (case, the expression)
        let overflowed: [(&str, &str); 3] = [
            (
                "a non-tail recursion over a hundred levels",
                "( $f := function($n) { $n = 0 ? 0 : 1 + $f($n - 1) }; $f(100) )",
            ),
            (
                "the same recursion over a thousand levels",
                "( $f := function($n) { $n = 0 ? 0 : 1 + $f($n - 1) }; $f(1000) )",
            ),
            (
                "a non-tail recursion building a string",
                "( $g := function($n) { $n = 0 ? '' : 'x' & $g($n - 1) }; $g(500) )",
            ),
        ];
        for (case, text) in overflowed {
            let answered = over(text, &json!({}));
            let Some(Refused::Threw(account)) = answered.as_ref().err() else {
                panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
            };
            assert_eq!(
                account, STACK_OVERFLOW,
                "case {case:?}: expected the account {STACK_OVERFLOW:?}, got {account:?}"
            );
        }
        for (case, text, expected) in [
            (
                "the tail-recursive form of the same count",
                "( $f := function($n, $c) { $n = 0 ? $c : $f($n - 1, $c + 1) }; $f(100, 0) )",
                json!(100),
            ),
            (
                "the same form driven deeper",
                "( $f := function($n, $c) { $n = 0 ? $c : $f($n - 1, $c + 1) }; $f(1000, 0) )",
                json!(1000),
            ),
        ] {
            let answered = over(text, &json!({}));
            let produced = answered.as_ref().ok().and_then(|value| value.as_ref());
            assert_eq!(
                produced.map(|(value, _)| value),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {answered:?}"
            );
        }
    }

    /// RULE: a failure the engine renders with a note of its OWN between the code and the
    /// language's message is accounted for as the code and that message alone — the note
    /// is the engine's reading of its own walk, not a sentence the language states — while
    /// a code whose rest IS the message keeps every word of it, the ones that read like a
    /// note included.
    ///
    /// Rows vary along the count a selection of exactly one value matched (none over a
    /// populated array, none over an empty one, two of many, every element), along the
    /// element type the predicate selects over, and along who worded the message: the two
    /// deliberate failures carry a caller's own text, which is kept whole even when it is
    /// spelled exactly as a note.
    #[test]
    fn a_failure_the_engine_notes_its_own_walk_in_is_accounted_for_as_the_language_states_it()
    {
        /// What the catalogue states for a selection that matched nothing.
        const NO_MATCH: &str = "D3139: The $single() function expected exactly 1 matching \
                                result.  Instead it matched 0.";
        /// What it states for one that matched more than once.
        const MANY_MATCHES: &str = "D3138: The $single() function expected exactly 1 matching \
                                    result.  Instead it matched more.";

        // (case, the expression, the account the language states)
        let rows: [(&str, &str, &str); 8] = [
            (
                "nothing matched over an array of objects",
                "$single($.lines, function($l) { $l.sku = 'zz-0' })",
                NO_MATCH,
            ),
            (
                "nothing matched over an array of numbers",
                "$single([1, 2, 3], function($n) { $n > 10 })",
                NO_MATCH,
            ),
            (
                "nothing matched over an empty array",
                "$single([], function($n) { true })",
                NO_MATCH,
            ),
            (
                "two of several matched",
                "$single($.lines, function($l) { $l.sku = 'ap-1' })",
                MANY_MATCHES,
            ),
            (
                "every element matched",
                "$single([1, 2, 3], function($n) { $n > 0 })",
                MANY_MATCHES,
            ),
            (
                "two strings matched",
                "$single(['a', 'b', 'a'], function($s) { $s = 'a' })",
                MANY_MATCHES,
            ),
            (
                "a deliberate failure keeps the text it was handed",
                "$error('No values matched the predicate.: mine to word')",
                "D3137: No values matched the predicate.: mine to word",
            ),
            (
                "a failed assertion keeps the text it was handed",
                "$assert(false, 'More than one value matched the predicate at index 1: mine')",
                "D3141: More than one value matched the predicate at index 1: mine",
            ),
        ];

        let input = json!({
            "sku": "bo-7",
            "lines": [
                { "sku": "ap-1", "qty": 2 },
                { "sku": "bo-7", "qty": 5 },
                { "sku": "ap-1", "qty": 9 },
            ],
        });
        for (case, text, expected) in rows {
            let answered = over(text, &input);
            let Some(Refused::Threw(account)) = answered.as_ref().err() else {
                panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
            };
            assert_eq!(
                account, expected,
                "case {case:?}: expected the account {expected:?}, got {account:?}"
            );
        }

        // The one match the same selection DOES answer is the element itself, so what the
        // rows above pin is the account of a failure and not a function that fails.
        let answered = over(
            "$single($.lines, function($l) { $l.sku = $.sku })",
            &input,
        );
        let Ok(Some((value, _))) = answered.as_ref() else {
            panic!("case \"exactly one matched\": expected the element, got {answered:?}");
        };
        assert_eq!(
            *value,
            json!({ "sku": "bo-7", "qty": 5 }),
            "case \"exactly one matched\": expected the one matching element, got {value:?}"
        );
    }

    /// The size of a value is charged the way its JSON text is written, so the text is
    /// never built for a value that would not fit.
    #[test]
    fn a_values_size_is_charged_the_way_its_text_is_written() {
        // (case, the expression, what it must cost at most, what it must cost at least)
        let cases: [(&str, &str, usize, usize); 4] = [
            ("a number", "7", 1, 1),
            ("a string with an escape", r#""a\"b""#, 6, 6),
            ("an array of three numbers", "[1,2,3]", 9, 5),
            ("an object of one member", r#"{ "a": 1 }"#, 10, 7),
        ];
        for (case, text, most, least) in cases {
            let answered = over(text, &json!({})).expect("it is evaluated");
            let (value, bytes) = answered.expect("it produces a value");
            let written = value.to_string().len();
            assert!(
                bytes >= written && bytes >= least && bytes <= most,
                "case {case:?}: expected a charge between {least} and {most} covering the \
                 {written} bytes of {value}, got {bytes}"
            );
        }
    }

    /// Every function whose binding in this engine is shadowed computes what the
    /// language defines for it ([`shadowed`]), and the names the shadowing binds the
    /// replacements under are left bound to nothing.
    ///
    /// Rows vary along the function and along the reading each one's own replacement is
    /// for: a notation, a position, an order, an edge of a range, a signature.
    #[test]
    fn the_shadowed_functions_compute_what_the_language_defines() {
        // (case, the expression, the value it produces)
        let cases: [(&str, &str, Value); 15] = [
            ("a hexadecimal cast", r#"$number("0x12")"#, json!(18)),
            ("a cast with a leading zero", r#"$number("012")"#, json!(12)),
            ("an octal cast", r#"$number("0o17")"#, json!(0)),
            ("a binary cast", r#"$number("0b101")"#, json!(0)),
            ("a negative zero cast", r#"$number("-0")"#, json!(0)),
            ("a half taken to the even number", "$round(2.5)", json!(2)),
            ("an empty array sorted", "$sort([])", json!([])),
            (
                "a sort over the astral planes",
                "$sort($.words)",
                json!(["A", "Z", "a", "ab", "z", "é", "😀", "ｚ"]),
            ),
            (
                "the position a fold hands its reducer",
                "$reduce([10, 20, 30], function($a, $b, $i) { $a + $i })",
                json!(13),
            ),
            (
                "a fold given an initial value",
                "$reduce([1, 2, 3], function($a, $b, $i) { $a + $i }, 0)",
                json!(3),
            ),
            (
                "a substring starting past the end",
                r#"$substring("word", 10)"#,
                json!(""),
            ),
            (
                "a substring over characters outside the basic plane",
                r#"$substring("😀中ßé", 1, 2)"#,
                json!("中ß"),
            ),
            (
                "a prettified document",
                "$string($.pair, true)",
                json!("{\n  \"one\": 1,\n  \"two\": [\n    2\n  ]\n}"),
            ),
            (
                "a name the shadowing bound a replacement under",
                "$exists($rbRnd)",
                json!(false),
            ),
            ("the count of an array", "$count([1, 2, 3])", json!(3)),
        ];
        let input = json!({
            "singleton": [3.5],
            "words": ["A", "Z", "a", "ab", "z", "é", "ｚ", "😀"],
            "pair": { "one": 1, "two": [2] },
        });
        for (case, text, expected) in cases {
            let answered = over(text, &input);
            let Ok(Some((value, _))) = answered.as_ref() else {
                panic!("case {case:?}: expected a value, got {answered:?}");
            };
            assert_eq!(
                value, &expected,
                "case {case:?}: expected {expected}, got {value}"
            );
        }
    }

    /// A call a function's signature does not admit is refused in the language's own
    /// terms: the code, the argument position the reading stopped at, the function's name
    /// in double quotes, and — where the parameter takes an array of one kind — that kind
    /// in the plural.
    ///
    /// Rows vary along the function, the code and which argument the position names.
    #[test]
    fn a_call_a_signature_does_not_admit_is_refused_in_the_languages_terms() {
        // (case, the expression, the account)
        let cases: [(&str, &str, &str); 9] = [
            (
                "a single-argument sort over values it does not order",
                r#"$sort([1, "a"])"#,
                "D3070: The single argument form of the sort function can only be applied to an \
                 array of strings or an array of numbers.  Use the second argument to specify a \
                 comparison function",
            ),
            (
                "an argument the signature declares no parameter for",
                "$count([1, 2], 2)",
                "T0410: Argument 2 of function \"count\" does not match function signature",
            ),
            (
                "a probe handed a second argument",
                "$exists(1, 2)",
                "T0410: Argument 2 of function \"exists\" does not match function signature",
            ),
            (
                "a string function handed a number",
                "$uppercase(7)",
                "T0410: Argument 1 of function \"uppercase\" does not match function signature",
            ),
            (
                "a numeric function handed a string",
                r#"$round("3.7")"#,
                "T0410: Argument 1 of function \"round\" does not match function signature",
            ),
            (
                "a comparator that is not a function",
                r#"$sort([3, 1], "nope")"#,
                "T0410: Argument 2 of function \"sort\" does not match function signature",
            ),
            (
                "a substring whose string parameter is read as left out",
                r#"$substring(7, 0, "two")"#,
                "T0410: Argument 3 of function \"substring\" does not match function signature",
            ),
            (
                "a cast of a value no notation spells",
                r#"$number("0b123")"#,
                "D3030: Unable to cast value to a number: \"0b123\"",
            ),
            (
                "an array of another kind",
                r#"$join([1, 2], "/")"#,
                "T0412: Argument 1 of function \"join\" must be an array of \"strings\"",
            ),
        ];
        for (case, text, expected) in cases {
            let answered = over(text, &json!({}));
            let Some(Refused::Threw(account)) = answered.as_ref().err() else {
                panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
            };
            assert_eq!(
                account, expected,
                "case {case:?}: expected the account {expected:?}, got {account:?}"
            );
        }
    }

    /// What one expression of a table below must come to: the value it produces — `None`
    /// for an expression that produces no value at all — or the account it is refused
    /// with.
    type Answered = Result<Option<&'static str>, &'static str>;

    /// A call that hands a shadowed function NO arguments at all is answered in the
    /// language's own terms rather than ending the evaluation: a parameter the signature
    /// says may be taken from the expression's context item takes it, and a call the
    /// context item is no value for produces no value — while a call the signature does
    /// not read at all is refused under the language's own code for that.
    ///
    /// Rows vary along the kinds the first parameter takes, which is what decides whether
    /// the context item — an object here — is a value for it, and along whether the
    /// signature reaches the context item at all.
    #[test]
    fn a_call_handing_no_arguments_is_read_against_the_context_item() {
        // (case, the expression, the value it produces — `None` for no value at all — or
        //  the account it is refused with)
        let cases: [(&str, &str, Answered); 7] = [
            ("a cast of the context item", "$number()", Ok(None)),
            ("a rounding of the context item", "$round()", Ok(None)),
            ("a raising of the context item", "$uppercase()", Ok(None)),
            (
                "a sort, whose parameter takes no context item",
                "$sort()",
                Err("T0410: Argument 1 of function \"sort\" does not match function signature"),
            ),
            (
                "a count, whose parameter takes no context item",
                "$count()",
                Err("T0410: Argument 1 of function \"count\" does not match function signature"),
            ),
            (
                // The offset is a parameter no context item supplies, so the signature
                // does not read the call at all and never reaches the context.
                "a selection, whose offset no call supplied",
                "$substring()",
                Err(
                    "T0410: Argument 1 of function \"substring\" does not match function \
                     signature",
                ),
            ),
            // The one parameter an object IS a value for: the cast to text of the
            // context item is the text of that document.
            (
                "a cast to text of the context item",
                "$string()",
                Ok(Some("{}")),
            ),
        ];
        for (case, text, expected) in cases {
            let answered = over(text, &json!({}));
            match expected {
                Ok(None) => {
                    let Ok(None) = answered.as_ref() else {
                        panic!("case {case:?}: expected no value at all, got {answered:?}");
                    };
                }
                Ok(Some(produced)) => {
                    let Ok(Some((value, _))) = answered.as_ref() else {
                        panic!("case {case:?}: expected a value, got {answered:?}");
                    };
                    assert_eq!(
                        value,
                        &json!(produced),
                        "case {case:?}: expected {produced:?}, got {value}"
                    );
                }
                Err(account) => {
                    let Some(Refused::Threw(worded)) = answered.as_ref().err() else {
                        panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
                    };
                    assert_eq!(
                        worded, account,
                        "case {case:?}: expected the account {account:?}, got {worded:?}"
                    );
                }
            }
        }

        // And a call written inside a step over a STRING takes that string, which is
        // what the context item is there.
        let raised = over("w.$uppercase()", &json!({ "w": "ab" }));
        let Ok(Some((value, _))) = raised.as_ref() else {
            panic!("expected the context item to be raised, got {raised:?}");
        };
        assert_eq!(
            value,
            &json!("AB"),
            "expected the context item raised, got {value}"
        );
    }

    /// And a reading in front of a binding this seam does not replace holds a call to the
    /// function's own signature, while a call that signature admits computes exactly what
    /// the engine computes for it.
    ///
    /// Rows vary along how many arguments the call writes, along whether the signature
    /// admits them and along whether the reading has a value for every parameter, which
    /// is what the reading generalises over.
    #[test]
    fn a_guarded_binding_reads_the_call_and_then_computes_it() {
        // (case, the expression, the value it produces — `None` for no value at all — or
        //  the account it is refused with)
        let cases: [(&str, &str, Answered); 6] = [
            (
                "every occurrence replaced",
                r#"$replace("abcabc", "b", "X")"#,
                Ok(Some("aXcaXc")),
            ),
            (
                "as many occurrences as the call allows",
                r#"$replace("abcabc", "b", "X", 1)"#,
                Ok(Some("aXcabc")),
            ),
            (
                // The reading admits the call only by taking the string from the
                // expression's context item, which is a document here — no value for a
                // parameter that takes a string, so the call has no subject and answers
                // nothing.
                "a replacement of a kind the signature does not take",
                r#"$replace("abc", "b", 3)"#,
                Ok(None),
            ),
            (
                // The same reading over a context item the parameter DOES take: the
                // replacement is made in that item.
                "a call whose subject the context item supplies",
                r#"w.$replace("b", "X")"#,
                Ok(Some("aXc")),
            ),
            (
                "a pattern the function itself refuses",
                r#"$replace("abc", "", "X")"#,
                Err("D3010: Second argument of replace function cannot be an empty string"),
            ),
            (
                "a count the function itself refuses",
                r#"$replace("abc", "b", "X", -1)"#,
                Err("D3011: Fourth argument of replace function must evaluate to a positive number"),
            ),
        ];
        for (case, text, expected) in cases {
            let answered = over(text, &json!({ "w": "abc" }));
            match expected {
                Ok(None) => {
                    let Ok(None) = answered.as_ref() else {
                        panic!("case {case:?}: expected no value at all, got {answered:?}");
                    };
                }
                Ok(Some(produced)) => {
                    let Ok(Some((value, _))) = answered.as_ref() else {
                        panic!("case {case:?}: expected a value, got {answered:?}");
                    };
                    assert_eq!(
                        value,
                        &json!(produced),
                        "case {case:?}: expected {produced:?}, got {value}"
                    );
                }
                Err(account) => {
                    let Some(Refused::Threw(worded)) = answered.as_ref().err() else {
                        panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
                    };
                    assert_eq!(
                        worded, account,
                        "case {case:?}: expected the account {account:?}, got {worded:?}"
                    );
                }
            }
        }
    }

    /// RULE: a variable the calling service bound is read under its OWN name, whatever
    /// the language's library binds that name to — a variable and a function share one
    /// namespace in this language, and the binding of a name shadows the one around it —
    /// so an expression that names a bound variable reads that value rather than a
    /// function of the library.
    ///
    /// The rows differ along what the rule generalises over: WHICH kind of binding the
    /// name would otherwise reach (a function the engine binds natively, one this seam
    /// replaces, one it reads the call in front of, one the calling service's own library
    /// adds, one the calling service's clock answers, and a name no function of the
    /// library carries at all), what SHAPE the bound value is (an empty array, an array,
    /// an object, a number, a string), and whether the expression reads the variable
    /// itself or hands it to a function.
    #[test]
    fn a_bound_variable_is_read_under_its_own_name() {
        /// One row: the case, the variable's name and value, the expression, and the
        /// document that expression produces over them.
        struct Row {
            case: &'static str,
            name: &'static str,
            value: Value,
            text: &'static str,
            produced: Value,
            /// Whether the functions the CALLING SERVICE's own library adds are bound,
            /// and whether that service supplied the instant its clock stands at.
            provided: bool,
            clock: bool,
        }
        let at = ::std::time::UNIX_EPOCH + ::std::time::Duration::from_secs(1_600_000_000);
        let rows = [
            Row {
                case: "a name no function of the library carries",
                name: "gathered",
                value: json!(["a"]),
                text: "$append($gathered, ['b'])",
                produced: json!(["a", "b"]),
                provided: false,
                clock: false,
            },
            Row {
                // The recorded class: an accumulator named for the library's own reader
                // of an object's keys, which starts out holding no members at all.
                case: "a name the engine binds a function to natively",
                name: "keys",
                value: json!([]),
                text: "$keys",
                produced: json!([]),
                provided: false,
                clock: false,
            },
            Row {
                case: "the same name handed to a function",
                name: "keys",
                value: json!([]),
                text: "$append($keys, ['line-01', 'line-02'])",
                produced: json!(["line-01", "line-02"]),
                provided: false,
                clock: false,
            },
            Row {
                case: "a name this seam replaces the function of",
                name: "count",
                value: json!(3),
                text: "$count + 1",
                produced: json!(4),
                provided: false,
                clock: false,
            },
            Row {
                case: "a name this seam reads the call in front of",
                name: "match",
                value: json!({ "found": "yes" }),
                text: "$match.found",
                produced: json!("yes"),
                provided: false,
                clock: false,
            },
            Row {
                case: "a name the calling service's own library adds",
                name: "random",
                value: json!(5),
                text: "$random * 2",
                produced: json!(10),
                provided: true,
                clock: false,
            },
            Row {
                case: "a name the calling service's clock answers",
                name: "now",
                value: json!("the span the run stands at"),
                text: "$now",
                produced: json!("the span the run stands at"),
                provided: false,
                clock: true,
            },
            Row {
                case: "a name this seam replaces, bound to an object",
                name: "string",
                value: json!({ "member": 1 }),
                text: "$string.member",
                produced: json!(1),
                provided: false,
                clock: false,
            },
        ];
        for row in &rows {
            let answered = evaluate(&Expression {
                text: row.text,
                input: &json!({}),
                variables: &[(row.name, &row.value)],
                allowed_ms: 250,
                allowance: 1024,
                clock: row.clock.then_some(at),
                provided: row.provided,
            });
            let Ok(Some((value, _))) = answered.as_ref() else {
                panic!(
                    "case {:?}: expected the expression {:?} to produce {}, got {answered:?}",
                    row.case, row.text, row.produced
                );
            };
            assert_eq!(
                value, &row.produced,
                "case {:?}: expected {} from {:?}, got {value}",
                row.case, row.produced, row.text
            );
        }

        // And a name NO variable carries still reaches the library's own function, so the
        // shadowing is the binding's and not a rewriting of the text.
        let library = [
            ("the library's own reader of an object's keys", "$count($keys($))", json!(2)),
            ("a function this seam replaces", "$count([1, 2])", json!(2)),
            ("a function this seam reads the call in front of", "$split('a,b', ',')", json!(["a", "b"])),
        ];
        for (case, text, produced) in library {
            let answered = evaluate(&Expression {
                text,
                input: &json!({ "member": 1, "other": 2 }),
                variables: &[("gathered", &json!([]))],
                allowed_ms: 250,
                allowance: 1024,
                clock: None,
                provided: false,
            });
            let Ok(Some((value, _))) = answered.as_ref() else {
                panic!("case {case:?}: expected {text:?} to produce {produced}, got {answered:?}");
            };
            assert_eq!(
                value, &produced,
                "case {case:?}: expected {produced} from {text:?}, got {value}"
            );
        }
    }

    /// A failure the language words with a MESSAGE rather than with a template of its own
    /// is reported as the language words every failure: the code, a colon and that
    /// message, whatever the message says.
    ///
    /// The engine writes its own separator between the code and what follows it, and for
    /// these failures writes no offset at all, so the reading has to word them from the
    /// parts rather than from the sentence's own punctuation. Rows vary along what the
    /// message is and who wrote it: a text a caller supplied, one that spells the
    /// punctuation this reading looks for, the language's own default for a call that
    /// supplied none, and — as the control — the two shapes the engine DOES write an
    /// offset in front of.
    #[test]
    fn a_failure_worded_with_a_message_is_reported_as_the_language_words_it() {
        // (case, the expression, the account the refusal carries)
        let cases: [(&str, &str, &str); 6] = [
            (
                "an assertion a caller worded",
                "$assert($.qty > 0, 'quantity must be positive')",
                "D3141: quantity must be positive",
            ),
            (
                "an assertion whose message spells a colon",
                "$assert($.qty > 0, 'quantity: must be positive')",
                "D3141: quantity: must be positive",
            ),
            (
                "an assertion the call worded nothing for",
                "$assert($.qty > 0)",
                "D3141: $assert() statement failed",
            ),
            (
                "a failure a caller raised deliberately",
                "$error('ledger totals disagree')",
                "D3137: ledger totals disagree",
            ),
            (
                // The control: a failure the engine writes the offset into the expression
                // text in front of, which is no part of the language's own sentence.
                "a cast of a text no notation spells",
                "$number('0b123')",
                "D3030: Unable to cast value to a number: \"0b123\"",
            ),
            (
                "a call the signature does not admit",
                "$uppercase(7)",
                "T0410: Argument 1 of function \"uppercase\" does not match function signature",
            ),
        ];
        let input = json!({ "qty": -1 });
        for (case, text, expected) in cases {
            let answered = over(text, &input);
            let Some(Refused::Threw(account)) = answered.as_ref().err() else {
                panic!("case {case:?}: expected a thrown refusal, got {answered:?}");
            };
            assert_eq!(
                account, expected,
                "case {case:?}: expected the account {expected:?}, got {account:?}"
            );
        }
    }

    /// The value an application of a CALLER's own function answers is the value that
    /// application computed, wherever this seam applies one.
    ///
    /// The engine defers an application whose body ends in a call of a function — handing
    /// back the application still to be made rather than the value — from the second
    /// application of one function onward, so a reading that took the answer as it stands
    /// would read a function where the expression computed a document. Rows vary along the
    /// function the application belongs to (a fold's reducer, a sort's comparator, a
    /// sift's predicate, a replacement), and each row's body IS such a call, with the same
    /// computation written as an operator as its control.
    #[test]
    fn an_application_of_a_callers_function_answers_what_it_computed() {
        // (case, the expression, the value it must produce)
        let cases: [(&str, &str, Value); 8] = [
            (
                "a fold whose reducer calls the library",
                "$reduce([{'k':'a','v':1}, {'k':'b','v':2}], function($acc, $p) \
                 { $merge([$acc, {$p.k: $p.v}]) }, {})",
                json!({ "a": 1, "b": 2 }),
            ),
            (
                "a fold whose reducer is an operator",
                "$reduce([1, 2, 3], function($acc, $n) { $acc + $n }, 0)",
                json!(6),
            ),
            (
                "a fold that carries a classification",
                "$reduce([1, 2, 3], function($acc, $n) { $type($acc) }, 'seed')",
                json!("string"),
            ),
            (
                "a sort whose comparator calls the library",
                "$sort([3, 1, 2, 5, 4], function($a, $b) { $boolean($a > $b) })",
                json!([1, 2, 3, 4, 5]),
            ),
            (
                "a sort whose comparator is an operator",
                "$sort([3, 1, 2, 5, 4], function($a, $b) { $a > $b })",
                json!([1, 2, 3, 4, 5]),
            ),
            (
                "a sift whose predicate calls the library",
                "$sift({'a': 1, 'b': 2, 'c': 3}, function($v) { $boolean($v > 1) })",
                json!({ "b": 2, "c": 3 }),
            ),
            (
                "a sift whose predicate is an operator",
                "$sift({'a': 1, 'b': 2, 'c': 3}, function($v) { $v > 1 })",
                json!({ "b": 2, "c": 3 }),
            ),
            (
                "a replacement that calls the library per occurrence",
                "$replace('abc', /[abc]/, function($m) { $uppercase($m.match) })",
                json!("ABC"),
            ),
        ];
        let input = json!({});
        for (case, text, expected) in cases {
            let answered = over(text, &input);
            let Ok(Some((value, _))) = answered.as_ref() else {
                panic!("case {case:?}: expected {expected} from {text:?}, got {answered:?}");
            };
            assert_eq!(
                value, &expected,
                "case {case:?}: expected {expected} from {text:?}, got {value}"
            );
        }
    }

    /// `$merge` reads an ARRAY OF OBJECTS — the single object a call hands it included,
    /// which the language reads as the one-member array of it — and a later object's value
    /// prevails over an earlier one's for a key they share. Every other shape is the
    /// argument not being the array of values the parameter takes.
    ///
    /// Rows vary along what the call hands it: objects that share a key and objects that
    /// do not, a single object, an empty array, no value at all, and the two shapes the
    /// parameter does not take — a value of another kind, and an array one of whose
    /// members is of another kind.
    #[test]
    fn merge_reads_an_array_of_objects_and_refuses_every_other_shape() {
        /// What one expression of the table comes to: the value it produces — `None` for
        /// one that produces no value at all — or the account it is refused with.
        type Produced = Result<Option<Value>, &'static str>;
        // (case, the expression, what it comes to)
        let cases: [(&str, &str, Produced); 8] = [
            (
                "objects with keys of their own",
                "$merge([{'a': 1}, {'b': 2}])",
                Ok(Some(json!({ "a": 1, "b": 2 }))),
            ),
            (
                "a key two of them carry, where the later object prevails",
                "$merge([{'a': 1, 'b': 1}, {'a': 2}])",
                Ok(Some(json!({ "a": 2, "b": 1 }))),
            ),
            (
                "a single object, read as the one-member array of it",
                "$merge({'a': 1})",
                Ok(Some(json!({ "a": 1 }))),
            ),
            (
                "an array holding an empty object",
                "$merge([{}, {'k': 1}])",
                Ok(Some(json!({ "k": 1 }))),
            ),
            ("no objects at all", "$merge([])", Ok(Some(json!({})))),
            ("a value that is not there", "$merge($absent)", Ok(None)),
            (
                "a value of another kind",
                "$merge('abc')",
                Err("T0412: Argument 1 of function \"merge\" must be an array of \"objects\""),
            ),
            (
                "an array one of whose members is of another kind",
                "$merge([{'a': 1}, 2])",
                Err("T0412: Argument 1 of function \"merge\" must be an array of \"objects\""),
            ),
        ];
        let input = json!({});
        for (case, text, expected) in cases {
            let answered = over(text, &input);
            match (&expected, &answered) {
                (Ok(Some(wanted)), Ok(Some((value, _)))) => assert_eq!(
                    value, wanted,
                    "case {case:?}: expected {wanted} from {text:?}, got {value}"
                ),
                (Ok(None), Ok(None)) => {}
                (Err(account), Err(Refused::Threw(thrown))) => assert_eq!(
                    thrown, account,
                    "case {case:?}: expected the account {account:?}, got {thrown:?}"
                ),
                _ => panic!("case {case:?}: expected {expected:?} from {text:?}, got {answered:?}"),
            }
        }
    }

    /// `$keys` gathers the key names of the OBJECTS a value holds: an object's own names,
    /// and for an array the names of every object among its members, each once and in the
    /// order they were first seen. A value that carries no names at all produces NOTHING.
    ///
    /// Rows vary along what the value is: one object, an array of objects, an array
    /// holding one object among values of other kinds, an array of none, a nested array, a
    /// value of a kind that carries no names, and a key two objects share.
    #[test]
    fn keys_gathers_the_names_the_objects_a_value_holds_carry() {
        // (case, the expression, what it comes to — `None` for nothing at all)
        let cases: [(&str, &str, Option<Value>); 7] = [
            (
                "an object's own names",
                "$keys($.pair)",
                Some(json!(["one", "two"])),
            ),
            (
                "an array of objects",
                "$keys([{'k': 1}, {'j': 2}])",
                Some(json!(["k", "j"])),
            ),
            (
                // One name is a sequence of one, which the language reads as that name.
                "an array holding one object among values of other kinds",
                "$keys(['a', {'k': 1}, 2])",
                Some(json!("k")),
            ),
            (
                "a name two of the objects carry, answered once",
                "$keys([{'k': 1}, {'j': 2}, {'k': 3}])",
                Some(json!(["k", "j"])),
            ),
            (
                "an array nested inside an array",
                "$keys([[{'k': 1}]])",
                Some(json!("k")),
            ),
            ("an array of values that carry no names", "$keys(['a', 2])", None),
            ("a value of a kind that carries none", "$keys(7)", None),
        ];
        let input = json!({ "pair": { "one": 1, "two": [2] } });
        for (case, text, expected) in cases {
            let answered = over(text, &input);
            match (&expected, &answered) {
                (Some(wanted), Ok(Some((value, _)))) => assert_eq!(
                    value, wanted,
                    "case {case:?}: expected {wanted} from {text:?}, got {value}"
                ),
                (None, Ok(None)) => {}
                _ => panic!("case {case:?}: expected {expected:?} from {text:?}, got {answered:?}"),
            }
        }
    }

    /// A call whose arguments the signature reads by taking its first parameter from the
    /// expression's CONTEXT ITEM is answered for that subject rather than refused, so the
    /// two failures the language documents for a separator of the wrong kind stay
    /// distinguishable: one produces NOTHING and the other is the signature's own refusal.
    ///
    /// Rows vary along the kind the separator is, which is what decides which reading the
    /// signature makes of the call: a string (the control, which splits), a number (which
    /// the trailing numeric parameter takes, leaving the subject to a context item that is
    /// no string), and an object (which no parameter of the signature takes).
    #[test]
    fn a_separator_of_another_kind_is_read_against_the_whole_signature() {
        /// What one expression of the table comes to: the value it produces — `None` for
        /// one that produces no value at all — or the account it is refused with.
        type Produced = Result<Option<Value>, &'static str>;
        // (case, the expression, what it comes to — `Ok(None)` for nothing at all)
        let cases: [(&str, &str, Produced); 4] = [
            (
                "a string separator",
                "$split('a,b', ',')",
                Ok(Some(json!(["a", "b"]))),
            ),
            ("a numeric separator", "$split('a,b', 2)", Ok(None)),
            (
                "an object separator",
                "$split('a,b', {})",
                Err("T0410: Argument 2 of function \"split\" does not match function signature"),
            ),
            (
                "a numeric separator beside a limit, which no parameter is left for",
                "$split('a,b', 2, 1)",
                Err("T0410: Argument 3 of function \"split\" does not match function signature"),
            ),
        ];
        let input = json!({});
        for (case, text, expected) in cases {
            let answered = over(text, &input);
            match (&expected, &answered) {
                (Ok(Some(wanted)), Ok(Some((value, _)))) => assert_eq!(
                    value, wanted,
                    "case {case:?}: expected {wanted} from {text:?}, got {value}"
                ),
                (Ok(None), Ok(None)) => {}
                (Err(account), Err(Refused::Threw(thrown))) => assert_eq!(
                    thrown, account,
                    "case {case:?}: expected the account {account:?}, got {thrown:?}"
                ),
                _ => panic!("case {case:?}: expected {expected:?} from {text:?}, got {answered:?}"),
            }
        }
    }

    /// The function a fold is given must take at least the two arguments a fold applies it
    /// with — the accumulator and the value — and a call handing one that takes fewer is
    /// refused rather than folded with the arguments it has.
    ///
    /// Rows vary along how many arguments that function takes, on either side of the two:
    /// none, one, the two it applies with, and the four the language's own signature for a
    /// reducer declares.
    #[test]
    fn a_fold_whose_function_takes_fewer_than_two_arguments_is_refused() {
        /// What the language refuses such a fold with.
        const REFUSED: &str = "D3050: The second argument of reduce function must be a function \
                               with at least two arguments";
        // (case, the expression, what it comes to)
        let cases: [(&str, &str, Result<Value, &str>); 4] = [
            (
                "a function of no arguments",
                "$reduce([1, 2, 3], function() { 1 })",
                Err(REFUSED),
            ),
            (
                "a function of one argument",
                "$reduce([1, 2, 3], function($acc) { $acc })",
                Err(REFUSED),
            ),
            (
                "the two arguments a fold applies with",
                "$reduce([1, 2, 3], function($acc, $n) { $acc + $n })",
                Ok(json!(6)),
            ),
            (
                "every argument the language's own reducer signature declares",
                "$reduce([1, 2, 3], function($acc, $n, $i, $all) { $acc + $i + $count($all) })",
                Ok(json!(10)),
            ),
        ];
        let input = json!({});
        for (case, text, expected) in cases {
            let answered = over(text, &input);
            match (&expected, &answered) {
                (Ok(wanted), Ok(Some((value, _)))) => assert_eq!(
                    value, wanted,
                    "case {case:?}: expected {wanted} from {text:?}, got {value}"
                ),
                (Err(account), Err(Refused::Threw(thrown))) => assert_eq!(
                    thrown, account,
                    "case {case:?}: expected the account {account:?}, got {thrown:?}"
                ),
                _ => panic!("case {case:?}: expected {expected:?} from {text:?}, got {answered:?}"),
            }
        }
    }
}
