// SPDX-License-Identifier: CC0-1.0

//! How a document a walk REPORTS is encoded.
//!
//! One concern, held in one file: a JSON document has many encodings, and two of them
//! differ in more than the whitespace between their tokens. A number is parsed into a
//! binary double, so an integer with more digits than a double holds — an id, an
//! amount, a counter past 2^53 — comes back from a parsed copy in that double's own
//! shortest form rather than with the digits it was written with, which no client can
//! detect from the response.
//!
//! So a document this service was GIVEN AS TEXT is reported in that text rather than
//! in a re-encoding of a parsed copy, and only a document the definition BUILT is
//! reported in the encoding the walk produced it in. Two kinds of text are given:
//!
//! * the execution INPUT, which is a caller's own bytes — reported byte for byte,
//!   their whitespace and member order included, so a payload a caller hashes, signs
//!   or diffs against what it sent comes back unchanged;
//! * every DATA document written inside the DEFINITION — a `Pass` state's `Result`,
//!   a literal member of a payload template, an item of a `Map`'s `Items` — reported
//!   with the insignificant whitespace between its tokens dropped and nothing else
//!   about it changed ([`::service_common::json_document::minified`], this
//!   workspace's one statement of that rule), so its member order and every number
//!   literal it carries are the ones the definition wrote. A member that CONFIGURES a
//!   state rather than being data it puts out ([`DATA_MEMBERS`]) is not remembered at
//!   all.
//!
//! A document a function PARSED out of a string (`States.StringToJson`) was given as text
//! too, even though the document the walk builds around it was not: the digits each of
//! its numbers was written with are remembered on their own and put back wherever a
//! reported document carries that value ([`ParsedNumbers`]).
//!
//! A document the walk BUILT is written by [`json_text`], this module's own encoder
//! rather than this process's JSON writer: the figures in it are written in the form the
//! service writes a number in ([`super::number_text`]), which is not what a `serde_json`
//! re-encoding spells for a double outside the plain decimal band. That is also what
//! decides whether a GIVEN document is remembered at all — text this encoder would answer
//! byte for byte is not held, because writing the value answers those same bytes.

use super::*;

use serde_json::value::RawValue;

/// The members of a state whose value is a DATA document — one a state can carry
/// through, or whose literal members become part of one.
///
/// Every other member CONFIGURES the state rather than being data it puts out: a
/// timeout, a backoff rate, a comment, a `Choice` comparator's operand. Their text is
/// not remembered, because substituting it for a document a LATER state computed to
/// the same value would report a literal that state never wrote.
const DATA_MEMBERS: &[&str] = &[
    "Arguments",
    "Items",
    "ItemSelector",
    "Output",
    "Parameters",
    "Result",
    "ResultSelector",
];

/// The members a state nests another state list under: a `Map`'s processor, in either
/// spelling, and a `Parallel`'s ARRAY of branches.
const NESTED_MEMBERS: &[&str] = &["ItemProcessor", "Iterator", "Branches"];

/// The most documents one walk remembers the text of.
///
/// Emulator bound, NOT an AWS quota: the definition is a caller's, bounded only at the
/// modelled 1 MiB, and every document nested inside one is a document of its own, so
/// the number of them is bounded here. A walk past this reports the documents it did
/// not remember in the encoding it produced them in, exactly as it reports a document
/// the definition built.
pub(super) const MAX_SUPPLIED_DOCUMENTS: usize = 512;

/// The most bytes of definition text one walk SCANS looking for them.
///
/// Emulator bound, for the same reason, and on the work rather than on what is kept: a
/// document nested inside another is scanned with it, so the cost is the product of the
/// definition's size and how deeply it nests rather than its size alone, and most nodes
/// are scanned without being kept. This keeps that product inside a small multiple of
/// one definition's own modelled ceiling.
pub(super) const MAX_SUPPLIED_SCAN_BYTES: usize = 4_194_304;

/// The documents a walk was GIVEN as text, each with the bytes it is REPORTED in.
///
/// Keyed by the CANONICAL encoding of the document — what `serde_json` answers for the
/// parsed value — so answering for one document is a single lookup however many the
/// definition writes. A document whose canonical encoding IS the text it is reported
/// in is not held at all: re-encoding it answers the same bytes, so there is nothing
/// to put back.
///
/// Two documents of one definition can share a canonical encoding and differ in the
/// text they were written as — two numbers no double tells apart, two member orders —
/// and then neither may be put back, because reporting one's text for the other would
/// answer a literal that state never wrote. Such a key is POISONED: the entry is
/// dropped and the document is reported as the walk produced it. The caller's own input
/// is remembered last and OVERRIDES whatever the definition wrote for the same value:
/// those bytes are the ones the caller sent.
#[derive(Clone, Debug, Default)]
pub(super) struct Supplied {
    texts: BTreeMap<String, String>,
    /// The canonical encodings two documents were written as differently, which are
    /// reported as the walk produced them.
    poisoned: BTreeSet<String>,
    /// How many bytes of definition text have been scanned, against
    /// [`MAX_SUPPLIED_SCAN_BYTES`].
    scanned: usize,
}

impl Supplied {
    /// Remember `text` as the bytes a CALLER supplied the document in, which is what
    /// that document is reported in.
    ///
    /// The caller's bytes are authoritative, so this REPLACES whatever a definition
    /// document of the same value left behind — including the absence of an entry,
    /// where the caller's own bytes are already the canonical encoding.
    ///
    /// Bounded by [`MAX_SUPPLIED_DOCUMENTS`], exactly as every other path that remembers a
    /// document is: this is reached once per document the walk is GIVEN, so what one
    /// definition can ask to be remembered is capped rather than left to grow with the
    /// documents a run meets. An entry the map ALREADY holds is replaced whatever the count
    /// is — the caller's bytes stay authoritative for a document already remembered — and
    /// only a NEW one is refused once the bound is reached.
    pub(super) fn supplied(&mut self, text: &str) {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let canonical = value.to_string();
        self.poisoned.remove(&canonical);
        let held = self.texts.remove(&canonical).is_some();
        if json_text(&value) == text || (!held && self.texts.len() >= MAX_SUPPLIED_DOCUMENTS) {
            return;
        }
        self.texts.insert(canonical, text.to_string());
    }

    /// Remember that the run a call reached answered NO BYTES AT ALL, so the document that
    /// answer holds — the null document — is reported as the nothing it answered.
    ///
    /// The answer's bytes are authoritative for the same reason a caller's are
    /// ([`Supplied::supplied`]): they are a document this walk was GIVEN rather than one it
    /// built, and a `Task` state whose `Resource` names a Lambda function reports the run's
    /// own answer. So this REPLACES whatever a definition document of the same value left
    /// behind.
    ///
    /// Bounded by [`MAX_SUPPLIED_DOCUMENTS`], exactly as the definition's own documents
    /// are: a walk makes one call per `Task` state it enters, so without a bound a
    /// definition that loops could grow this without end. An entry the map ALREADY holds is
    /// replaced whatever the count is, and only a NEW one is refused at the bound.
    pub(super) fn answered_nothing(&mut self, value: &Value) {
        let canonical = value.to_string();
        self.poisoned.remove(&canonical);
        let held = self.texts.remove(&canonical).is_some();
        if canonical.is_empty() || (!held && self.texts.len() >= MAX_SUPPLIED_DOCUMENTS) {
            return;
        }
        self.texts.insert(canonical, String::new());
    }

    /// Remember every DATA document the DEFINITION writes, state by state: the
    /// [`DATA_MEMBERS`] of each state it declares, and of every state nested inside
    /// one of them ([`NESTED_MEMBERS`]).
    ///
    /// The walk is STRUCTURAL rather than over every node, so a member that configures
    /// a state is never mistaken for a document a state puts out.
    pub(super) fn definition(&mut self, text: &str, depth: usize) {
        if depth > MAX_DEFINITION_DEPTH || self.scanned >= MAX_SUPPLIED_SCAN_BYTES {
            return;
        }
        // The scan is charged HERE as well as in [`Supplied::written`]: a definition
        // whose states declare no data member at all still costs one parse of every
        // nested state list, so the allowance has to cover this descent too.
        self.scanned = self.scanned.saturating_add(text.len());
        let Ok(document) = serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(text) else {
            return;
        };
        let Some(states) = document.get("States") else {
            return;
        };
        let Ok(states) = serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(states.get())
        else {
            return;
        };
        for state in states.values() {
            let Ok(members) = serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(state.get())
            else {
                continue;
            };
            for (member, value) in &members {
                if DATA_MEMBERS.contains(&member.as_str()) {
                    self.written(value.get(), 0);
                } else if NESTED_MEMBERS.contains(&member.as_str()) {
                    match serde_json::from_str::<Vec<Box<RawValue>>>(value.get()) {
                        // `Branches` is an array of state lists.
                        Ok(branches) => {
                            for branch in &branches {
                                self.definition(branch.get(), depth + 1);
                            }
                        }
                        // A `Map`'s processor is one.
                        Err(_) => self.definition(value.get(), depth + 1),
                    }
                }
            }
        }
    }

    /// Remember one data document — itself, and recursively each member of an object
    /// and each item of an array it carries — as the definition writes it.
    ///
    /// Bounded by [`MAX_SUPPLIED_DOCUMENTS`], [`MAX_SUPPLIED_SCAN_BYTES`] and
    /// [`MAX_DEFINITION_DEPTH`]: the text is a caller's definition and one of its
    /// documents can be a subtree of another, so neither how many are remembered, how
    /// much text is scanned for them, nor how deeply the descent goes is left to the
    /// definition.
    fn written(&mut self, text: &str, depth: usize) {
        if depth > MAX_DEFINITION_DEPTH
            || self.texts.len() >= MAX_SUPPLIED_DOCUMENTS
            || self.scanned >= MAX_SUPPLIED_SCAN_BYTES
        {
            return;
        }
        self.scanned = self.scanned.saturating_add(text.len());
        self.remember(text, &::service_common::json_document::minified(text));
        let opening = text.trim_start().chars().next();
        match opening {
            Some('{') => {
                if let Ok(members) = serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(text)
                {
                    for member in members.values() {
                        self.written(member.get(), depth + 1);
                    }
                }
            }
            Some('[') => {
                if let Ok(items) = serde_json::from_str::<Vec<Box<RawValue>>>(text) {
                    for item in &items {
                        self.written(item.get(), depth + 1);
                    }
                }
            }
            _ => {}
        }
    }

    /// Hold `reported` as the encoding of the document `text` holds, where that is not
    /// already the encoding a re-serialization answers and no other document of this
    /// definition was written as different text for the same value.
    fn remember(&mut self, text: &str, reported: &str) {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let canonical = value.to_string();
        if json_text(&value) == reported || self.poisoned.contains(&canonical) {
            return;
        }
        match self.texts.get(&canonical) {
            // Written twice, as the same text: one document, held once.
            Some(held) if held == reported => {}
            // Written twice, as DIFFERENT text: neither may be put back.
            Some(_) => {
                self.texts.remove(&canonical);
                self.poisoned.insert(canonical);
            }
            None => {
                self.texts.insert(canonical, reported.to_string());
            }
        }
    }

    /// `value` as this service REPORTS it: the bytes it was GIVEN in where this walk
    /// was given it, and the encoding the walk produced it in otherwise.
    ///
    /// A document the walk BUILT is written as this service writes one ([`json_text`]):
    /// the figures in it in the form the service writes a number in
    /// ([`super::number_text`]), and a number the walk parsed out of text with that
    /// number's own digits ([`ParsedNumbers`]) — the value was given to the walk as text
    /// too, even though the document around it was not.
    pub(super) fn echo(&self, value: &Value) -> String {
        let canonical = value.to_string();
        match self.texts.get(&canonical) {
            Some(reported) => reported.clone(),
            None => json_text(value),
        }
    }
}

/// `value` as this service REPORTS it ([`Supplied::echo`]).
///
/// The ONE implementation of that rule, so every document this module reports follows
/// it: a payload a caller hashes, signs or diffs against what it sent comes back byte
/// for byte, a document the definition WROTE keeps its member order and its number
/// literals, and a document the definition BUILT is reported as built.
pub(super) fn echoed_payload(value: &Value, supplied: &Supplied) -> String {
    supplied.echo(value)
}

/// The DIGITS the numbers of a document this walk PARSED OUT OF TEXT were written with,
/// keyed by the encoding a re-serialization of the parsed value answers.
///
/// A number parsed out of text is a number this service was GIVEN rather than one a
/// definition computed, and the module header's rule holds for it exactly as it does for
/// a document given whole: an integer past a double's 53 bits comes back with the digits
/// it was written with. The text is not a document of the definition, though — it is the
/// string `States.StringToJson` was handed — so the value is remembered on its own, and
/// is put back wherever a document the walk reports carries it
/// ([`written_with_literals`]).
///
/// Only a literal the parse did not already encode as written is held: where the encoding
/// of the parsed value denotes the same number as the digits written ([`same_number`]),
/// nothing was lost and the value is reported as this process encodes it — `1e2` as
/// `100.0`, `1.50` as `1.5` — and a literal written as a WHOLE number is reported as one
/// ([`reported_literal`]). A value two literals were written as differently is POISONED,
/// for the reason [`Supplied`] poisons such a key: reporting one literal's digits for the
/// other would answer a figure nothing wrote.
///
/// The key is the ENCODING of the value, as [`Supplied`]'s is, so a number the definition
/// itself computed to a value a remembered literal was also written as is reported with
/// that literal's digits. That is the same collision [`Supplied`] carries for a whole
/// document, and it is held to the same bound: only a literal whose digits the encoding
/// does not already answer is remembered at all, so the digits put back are a reading of
/// the same number either way.
#[derive(Debug, Default)]
struct ParsedNumbers {
    literals: BTreeMap<String, String>,
    poisoned: BTreeSet<String>,
}

impl ParsedNumbers {
    /// How many values this walk has answered for: the literals it may put back, and the
    /// values it may not ([`ParsedNumbers::remember`]).
    fn answered_for(&self) -> usize {
        self.literals.len().saturating_add(self.poisoned.len())
    }

    /// Hold the text the number whose canonical encoding is `canonical` is reported with,
    /// for a literal that is reported with one at all ([`reported_literal`]).
    fn remember(&mut self, canonical: String, literal: &str) {
        if self.poisoned.contains(&canonical) {
            return;
        }
        let Some(reported) = reported_literal(literal, &canonical) else {
            // Nothing to put back, and the literal is a written form of that value: no
            // other literal's digits may be reported for it either.
            self.literals.remove(&canonical);
            self.poisoned.insert(canonical);
            return;
        };
        match self.literals.get(&canonical) {
            // Written twice, as the same digits: one literal, held once.
            Some(held) if *held == reported => {}
            // Written twice, as DIFFERENT digits: neither may be put back.
            Some(_) => {
                self.literals.remove(&canonical);
                self.poisoned.insert(canonical);
            }
            None => {
                self.literals.insert(canonical, reported);
            }
        }
    }
}

/// The text a number written as `literal` is REPORTED with, where the encoding of the
/// parsed value (`canonical`) is not already it; `None` where nothing is put back.
///
/// Two rules, each about what the parse did to the digits:
///
/// * a literal the parse could not keep — an integer past a double's 53 bits, a fraction
///   of more digits than one holds — is reported with the digits it was WRITTEN with,
///   which is the whole point of remembering it;
/// * a literal the parse kept has nothing to put back, EXCEPT where it was written as a
///   whole number and this process encodes that number with a point or an exponent: a
///   whole number is reported as one, so `-0` is reported as the zero it is and an
///   integer a double still holds exactly keeps its digits rather than coming back in
///   exponent form.
fn reported_literal(literal: &str, canonical: &str) -> Option<String> {
    if literal == canonical {
        return None;
    }
    if !same_number(literal, canonical) {
        return Some(literal.to_string());
    }
    let whole_literal = !literal.contains(['.', 'e', 'E']);
    let whole_canonical = !canonical.contains(['.', 'e', 'E']);
    if !whole_literal || whole_canonical {
        return None;
    }
    let (_, digits, _) = normalized_number(literal)?;
    // A zero carries no sign, so the one whole literal this process encodes with a point
    // is reported as the zero it denotes rather than as the text it was written with.
    Some(match digits.is_empty() {
        true => "0".to_string(),
        false => literal.to_string(),
    })
}

/// Whether two JSON number literals denote the SAME number, whatever each was written as:
/// a sign on a zero, leading and trailing zeros, a decimal point and an exponent are how
/// a number is written rather than which number it is.
///
/// Read to tell a literal the parse KEPT from one it could not ([`ParsedNumbers`]). Text
/// neither reading can be made of is treated as the same number, so nothing is put back
/// for it.
fn same_number(left: &str, right: &str) -> bool {
    match (normalized_number(left), normalized_number(right)) {
        (Some(left), Some(right)) => left == right,
        _ => true,
    }
}

/// The parts of a JSON number literal that decide WHICH number it is: whether it is
/// negative, its significant digits, and where the decimal point sits in front of them —
/// the value being `0.<digits> × 10^<point>`. `None` for text that is no number literal.
///
/// A zero carries no sign and no point, so `-0`, `0` and `0.000` are one reading.
fn normalized_number(text: &str) -> Option<(bool, String, i64)> {
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (mantissa, exponent) = match rest.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i64>().ok()?),
        None => (rest, 0),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (mantissa, ""),
    };
    if mantissa.is_empty() || !whole.bytes().chain(fraction.bytes()).all(|at| at.is_ascii_digit()) {
        return None;
    }
    let digits = format!("{whole}{fraction}");
    // The point sits after the whole part, moved by the exponent and by every leading
    // zero dropped from the digits; trailing zeros sit behind the point and decide
    // nothing.
    let significant = digits.trim_start_matches('0');
    let point = exponent
        .checked_add(i64::try_from(whole.len()).ok()?)?
        .checked_sub(i64::try_from(digits.len() - significant.len()).ok()?)?;
    let significant = significant.trim_end_matches('0');
    match significant.is_empty() {
        true => Some((false, String::new(), 0)),
        false => Some((negative, significant.to_string(), point)),
    }
}

thread_local! {
    /// The numbers the walk running on THIS thread parsed out of text, installed for as
    /// long as that walk lasts ([`GivenDocuments`]).
    static PARSED: ::std::cell::RefCell<ParsedNumbers> =
        ::std::cell::RefCell::new(ParsedNumbers::default());
}

/// Remember the digits every number literal of the JSON document `text` was written
/// with, as the figures a document carrying one of those values is reported with
/// ([`ParsedNumbers`]).
///
/// The descent is over the document's own structure, read by the maintained JSON reader
/// one level at a time ([`RawValue`]), so a literal is seen exactly where the parsed
/// value holds a number. It is bounded as every other walk over caller text here is: by
/// [`MAX_DEFINITION_DEPTH`], and by [`MAX_SUPPLIED_DOCUMENTS`] values answered for
/// ([`ParsedNumbers::answered_for`]) however many numbers the text carries, the text
/// itself being bounded by what one state's document may carry.
pub(super) fn remember_number_literals(text: &str) {
    PARSED.with(|parsed| remembered_literals(text, 0, &mut parsed.borrow_mut()));
}

/// [`remember_number_literals`], carrying how deeply the document it is reading nests.
fn remembered_literals(text: &str, depth: usize, parsed: &mut ParsedNumbers) {
    if depth > MAX_DEFINITION_DEPTH || parsed.answered_for() >= MAX_SUPPLIED_DOCUMENTS {
        return;
    }
    let text = text.trim();
    match text.chars().next() {
        Some('{') => {
            if let Ok(members) = serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(text) {
                for member in members.values() {
                    remembered_literals(member.get(), depth + 1, parsed);
                }
            }
        }
        Some('[') => {
            if let Ok(items) = serde_json::from_str::<Vec<Box<RawValue>>>(text) {
                for item in &items {
                    remembered_literals(item.get(), depth + 1, parsed);
                }
            }
        }
        _ => {
            let Ok(number @ Value::Number(_)) = serde_json::from_str::<Value>(text) else {
                return;
            };
            parsed.remember(number.to_string(), text);
        }
    }
}

/// `value` as this service WRITES a document: its members in the order the value carries
/// them, every figure in the form the service writes a number in
/// ([`super::number_text`]), and a number this walk parsed out of text with the digits it
/// was written with ([`ParsedNumbers`]).
///
/// The ONE encoder of a document this service puts out, so a document a caller READS and
/// one an intrinsic function writes into a string ([`super::apply_intrinsic`]'s
/// `States.JsonToString`) are written the same way.
pub(super) fn json_text(value: &Value) -> String {
    PARSED.with(|parsed| written_with_literals(value, &parsed.borrow()))
}

/// [`json_text`], carrying the numbers this walk parsed out of text.
///
/// The walk is the document's own, and a document reaching it was parsed by the
/// maintained JSON reader, so its nesting is bounded by that reader's own recursion
/// limit.
fn written_with_literals(value: &Value, parsed: &ParsedNumbers) -> String {
    match value {
        Value::Number(number) => {
            let canonical = value.to_string();
            match parsed.literals.get(&canonical) {
                Some(literal) => literal.clone(),
                None => number_text(number),
            }
        }
        Value::Array(items) => {
            let mut text = String::from("[");
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    text.push(',');
                }
                text.push_str(&written_with_literals(item, parsed));
            }
            text.push(']');
            text
        }
        Value::Object(members) => {
            let mut text = String::from("{");
            for (at, (name, held)) in members.iter().enumerate() {
                if at > 0 {
                    text.push(',');
                }
                text.push_str(&Value::String(name.clone()).to_string());
                text.push(':');
                text.push_str(&written_with_literals(held, parsed));
            }
            text.push('}');
            text
        }
        scalar => scalar.to_string(),
    }
}

thread_local! {
    /// The documents the walk running on THIS thread was given as text.
    ///
    /// Empty on a thread no walk installed any on, where every document is reported in
    /// the encoding it was produced in: the same primitives also validate a definition
    /// at create time, which was given no execution data at all.
    static GIVEN: ::std::cell::RefCell<Supplied> =
        ::std::cell::RefCell::new(Supplied::default());
}

/// The documents ONE walk was given as text, installed on the thread that walk runs on
/// for as long as it lasts — exactly as the work it may do is ([`WorkAllowance`]).
///
/// It is AMBIENT for the same reason: a diagnosis about a document — a path that
/// selected nothing in it, a reference path that could not be applied to it — QUOTES
/// that document, and those diagnoses are worded by the plain functions the walk
/// reaches through several layers (a payload template's member, an intrinsic's
/// argument, a `ResultPath`'s own assignment) rather than by the walk itself. The
/// documents in force when it was installed are restored when it is dropped, on the
/// error paths and while unwinding as much as at the end of a walk, so a blocking
/// thread that carries one walk after another quotes each walk's own.
#[derive(Debug)]
pub(super) struct GivenDocuments {
    /// What was installed for the walk this one interrupted.
    restored: Supplied,
    /// And the numbers that walk had parsed out of text, which are this walk's to parse
    /// again ([`ParsedNumbers`]): a walk reports the digits ITS own text was written
    /// with, so a thread that carries one walk after another never reports a figure the
    /// walk before it read.
    restored_numbers: ParsedNumbers,
}

impl GivenDocuments {
    /// Install `supplied` as the documents the walk about to run on this thread was
    /// given.
    ///
    /// The DIGITS the numbers of those documents were written with are installed with
    /// them ([`ParsedNumbers`]): a figure inside a document this walk was GIVEN as text is
    /// a figure this service was given the spelling of, so it is reported with that
    /// spelling wherever a document the walk BUILT carries it — the same reading a number
    /// parsed out of a string gets, which is how a whole number written `-0` is reported
    /// as the zero it denotes while a double written `-0.0` keeps its sign.
    pub(super) fn of(supplied: &Supplied) -> Self {
        let installed = Self {
            restored: GIVEN.with(|given| given.replace(supplied.clone())),
            restored_numbers: PARSED.with(|parsed| parsed.take()),
        };
        for text in supplied.texts.values() {
            remember_number_literals(text);
        }
        installed
    }
}

impl Drop for GivenDocuments {
    fn drop(&mut self) {
        let restored = std::mem::take(&mut self.restored);
        GIVEN.with(|given| given.replace(restored));
        let restored = std::mem::take(&mut self.restored_numbers);
        PARSED.with(|parsed| parsed.replace(restored));
    }
}

/// `value` as the walk running on this thread reports it: the bytes it was GIVEN in
/// where that walk was given it, and the encoding the walk produced it in otherwise
/// ([`echoed_payload`]).
///
/// What a diagnosis QUOTES a document in, for the diagnoses worded where the walk's own
/// record of them is not in scope ([`GivenDocuments`]).
pub(super) fn reported_document(value: &Value) -> String {
    GIVEN.with(|given| given.borrow().echo(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a run that answered NO BYTES AT ALL produced the null document, and a walk
    /// that was answered by one reports that document as the nothing it answered rather
    /// than as the four characters this process writes a null in
    /// ([`Supplied::answered_nothing`]) — exactly as the execution's own input is reported
    /// in the caller's own bytes.
    #[test]
    fn a_run_that_answered_nothing_reports_the_nothing_it_answered() {
        let mut supplied = Supplied::default();
        supplied.answered_nothing(&Value::Null);
        let reported = supplied.echo(&Value::Null);
        assert_eq!(
            reported, "",
            "expected the null document to be reported as the nothing the run answered, got \
             {reported:?}"
        );
        // And nothing else the walk carries is reported as that: the entry is the one
        // document the answer held.
        for document in [
            Value::String(String::new()),
            ::serde_json::json!({ "echo": 7 }),
            ::serde_json::json!([1, 2, 3]),
        ] {
            let reported = supplied.echo(&document);
            assert_eq!(
                reported,
                document.to_string(),
                "expected {document} to be reported as the walk produced it, got {reported:?}"
            );
        }
    }

    /// And a document NOTHING answered is reported in the encoding the walk produced it in,
    /// which is what every document a definition BUILDS is reported in — one row per shape
    /// of document the walk carries.
    #[test]
    fn a_document_no_answer_carried_is_reported_as_it_was_produced() {
        let supplied = Supplied::default();
        for document in [
            Value::Null,
            Value::String(String::new()),
            ::serde_json::json!({ "echo": 7 }),
            ::serde_json::json!([1, 2, 3]),
        ] {
            let reported = supplied.echo(&document);
            assert_eq!(
                reported,
                document.to_string(),
                "expected {document} to be reported as the walk produced it, got {reported:?}"
            );
        }
    }

    /// RULE: two number literals denote the same number when they differ only in HOW the
    /// number is written — the sign of a zero, leading and trailing zeros, where the
    /// decimal point sits, an exponent — and different numbers otherwise, which is what
    /// tells a literal the parse KEPT from one it could not ([`same_number`]).
    ///
    /// The rows differ along which part of the writing differs (sign, zeros, point,
    /// exponent, case of the exponent mark), along the magnitude (zero, small, past a
    /// double's 53 bits), and along the sign.
    #[test]
    fn two_literals_of_one_number_are_told_from_two_numbers() {
        // (case, one literal, the other, whether they denote the same number)
        let cases: &[(&str, &str, &str, bool)] = &[
            ("a signed zero and a zero", "-0", "0", true),
            ("a zero written with a point", "0.000", "0", true),
            ("a trailing zero in the fraction", "1.50", "1.5", true),
            ("an exponent and the digits it spells", "1e2", "100", true),
            ("a capital exponent mark", "1E2", "1e2", true),
            ("a negative exponent", "15e-1", "1.5", true),
            ("a leading zero", "0.5", ".5", true),
            ("two different numbers", "1", "2", false),
            ("a sign that is not on a zero", "-1", "1", false),
            (
                "a wide integer and the double it rounds to",
                "123456789012345678901234567890",
                "1.2345678901234568e29",
                false,
            ),
            (
                "the first integer past a double's 53 bits and the one below",
                "9007199254740993",
                "9007199254740992",
                false,
            ),
            ("text that is no number at all", "nine", "9", true),
        ];
        for (case, left, right, same) in cases {
            let answered = same_number(left, right);
            assert_eq!(
                answered, *same,
                "case {case:?}: expected same_number({left:?}, {right:?}) to be {same}, got \
                 {answered}"
            );
        }
    }

    /// RULE: a number a walk parsed out of text is reported with the digits it was written
    /// with wherever a document carries it, and a number the parse KEPT is reported as this
    /// process encodes it ([`ParsedNumbers`]).
    #[test]
    fn a_number_parsed_out_of_text_is_reported_with_the_digits_it_was_written_with() {
        /// Far past what a double holds: the digits an id or an amount can carry.
        const THIRTY_DIGITS: &str = "123456789012345678901234567890";

        let _given = GivenDocuments::of(&Supplied::default());
        remember_number_literals(&format!("{{\"id\":{THIRTY_DIGITS},\"signed\":-0,\"n\":2}}"));
        let supplied = Supplied::default();
        let parsed: Value = serde_json::from_str(&format!(
            "{{\"id\":{THIRTY_DIGITS},\"signed\":-0,\"n\":2}}"
        ))
        .expect("the document parses");
        // One row per place the value can sit: the document itself, a document built
        // around it, and an array of them.
        let cases: &[(&str, Value, String)] = &[
            (
                "the document the digits were parsed out of",
                parsed.clone(),
                format!("{{\"id\":{THIRTY_DIGITS},\"signed\":0,\"n\":2}}"),
            ),
            (
                "a document built around one of its numbers",
                ::serde_json::json!({ "out": parsed.get("id").cloned().unwrap_or(Value::Null) }),
                format!("{{\"out\":{THIRTY_DIGITS}}}"),
            ),
            (
                "an array built around it",
                ::serde_json::json!([parsed.get("id").cloned().unwrap_or(Value::Null), 2]),
                format!("[{THIRTY_DIGITS},2]"),
            ),
            (
                "a document carrying none of them",
                ::serde_json::json!({ "other": "text" }),
                "{\"other\":\"text\"}".to_string(),
            ),
        ];
        for (case, document, expected) in cases {
            let reported = supplied.echo(document);
            assert_eq!(
                &reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
