// SPDX-License-Identifier: CC0-1.0

//! What a BUILT-IN slot type makes of the words a user said.
//!
//! A slot's type decides what the words in its position MEAN. For a type the bot
//! declares, the meaning is the vocabulary the bot author wrote
//! ([`super::bot_model::ModelSlotType`]); for one Amazon Lex supplies — the
//! `AMAZON.*` references the control plane's `BuiltInOrCustomSlotTypeId` admits —
//! the meaning is Amazon's own, and the bot holds no vocabulary for it at all.
//!
//! Two kinds of built-in type, which is the whole of the rule here:
//!
//! * a type whose values have a NORMALIZED form — a time, a number — converts
//!   what was said into that form, and the candidate readings of what was said
//!   are `resolvedValues`, "a list of values that Amazon Lex V2 determines are
//!   possible resolutions for the user input. The first value matches the
//!   `interpretedValue`". `Value$interpretedValue` is "the value that Amazon Lex
//!   V2 DETERMINES for the slot", so a reading the words SETTLE carries it and an
//!   AMBIGUOUS one — words the type reads several ways — determines no value at
//!   all: the type "returns the possible resolutions" and nothing is reported as
//!   the one it determined, which is the whole difference between the two. Words
//!   that are no value of that type are no value at all, so the slot stays
//!   unfilled and the dialog goes on asking;
//! * a type whose values ARE the words — a name, a city, free-form input — leaves
//!   them standing, which is [`interpret`] answering `None` for it: there is
//!   nothing to convert, so the words the user said are the value.
//!
//! The conversions themselves are the ones the built-in types document:
//! `AMAZON.Time` "converts words that represent times into time values" and
//! reports a single reading as ISO-8601 `hh:mm` while "if the utterance is
//! ambiguous … Amazon Lex returns the possible resolutions" (its own example
//! lists the morning reading before the afternoon one), and `AMAZON.Number`
//! "converts words or numbers into digits", so the spelled-out word and the
//! digits are one value.
//!
//! A number SPELLED OUT is spelled in the language the conversation is held in,
//! so every reading below is made against the turn's own `localeId` rather than
//! against one language's words: the words that name a number are read with the
//! parser for the language that locale names ([`spelled`]), while digits — which
//! name the same number in every locale — are read the same way everywhere.

use ::chrono::NaiveTime;
use ::text2num::{text2digits, Language};

/// The reference a slot carries for `AMAZON.Time`.
const AMAZON_TIME: &str = "AMAZON.Time";

/// The reference a slot carries for `AMAZON.Number`.
const AMAZON_NUMBER: &str = "AMAZON.Number";

/// The most characters of answer one built-in reading looks at.
///
/// The words come from a caller, and every reading below is linear in them; the
/// bound is well past any time or number a user says, so a longer answer is no
/// value of a normalizing built-in type rather than work this service does.
const MAX_SAID_CHARS: usize = 64;

/// What a built-in slot type made of what was said: the value Amazon Lex V2
/// determined for the slot, and the candidate readings it determined it from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interpretation {
    /// `Value$interpretedValue`, which is `resolved`'s FIRST entry where the
    /// words name ONE reading: "the first value matches the `interpretedValue`"
    /// (`Value$resolvedValues`). `None` where they name SEVERAL — the type then
    /// "returns the possible resolutions" and has determined no value for the
    /// slot, so the member is absent rather than carrying one of the candidates.
    pub interpreted: Option<String>,
    /// `Value$resolvedValues`: every reading the words can name, the interpreted
    /// one first where one was determined.
    pub resolved: Vec<String>,
}

impl Interpretation {
    /// One reading, which is both the interpreted value and the whole of the
    /// resolutions.
    fn single(value: impl Into<String>) -> Self {
        let value = value.into();
        Self {
            interpreted: Some(value.clone()),
            resolved: vec![value],
        }
    }

    /// The candidate readings of what was said, in the order the type ranks them:
    /// all of them are the resolutions. ONE candidate is the reading the words
    /// settle, and so the value Amazon Lex V2 determined; SEVERAL leave it
    /// undetermined — the type "returns the possible resolutions" for words it
    /// reads more than one way, and no one of them is the value it determined. No
    /// reading at all is no value of the type ([`interpret`] answering `None`).
    fn ranked(values: Vec<String>) -> Option<Self> {
        let [only] = values.as_slice() else {
            values.first()?;
            return Some(Self {
                interpreted: None,
                resolved: values,
            });
        };
        Some(Self::single(only.clone()))
    }
}

/// What the built-in slot type `slot_type_id` makes of `said` in the locale the
/// turn is held in.
///
/// `locale_id` is the conversation's own `localeId`, which is what decides the
/// LANGUAGE a number or an hour said in words is read in ([`spelled`]).
///
/// `Some` for a type that NORMALIZES its values, carrying the reading it made;
/// `None` for one whose values are the words themselves, for an id that is no
/// built-in reference at all, and for words that are no value of a normalizing
/// type — the three cases the caller tells apart by also knowing whether the type
/// normalizes ([`normalizes`]).
pub fn interpret(slot_type_id: &str, locale_id: &str, said: &str) -> Option<Interpretation> {
    let said = said.trim();
    if said.chars().count() > MAX_SAID_CHARS {
        return None;
    }
    match built_in(slot_type_id)? {
        BuiltIn::Time => time(locale_id, said),
        BuiltIn::Number => number(locale_id, said),
    }
}

/// Does `slot_type_id` name a built-in slot type whose values have a normalized
/// form, so that words it cannot convert are no value of it?
pub fn normalizes(slot_type_id: &str) -> bool {
    built_in(slot_type_id).is_some()
}

/// The built-in types a reading is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BuiltIn {
    Time,
    Number,
}

/// Which of them `slot_type_id` names, compared without regard to case as a
/// reference to one type is.
fn built_in(slot_type_id: &str) -> Option<BuiltIn> {
    let slot_type_id = slot_type_id.trim();
    if slot_type_id.eq_ignore_ascii_case(AMAZON_TIME) {
        return Some(BuiltIn::Time);
    }
    if slot_type_id.eq_ignore_ascii_case(AMAZON_NUMBER) {
        return Some(BuiltIn::Number);
    }
    None
}

/// The ISO-8601 `hh:mm` layout a time is reported in.
const TIME_OF_DAY: &str = "%H:%M";

/// The layout a said clock reading is read with once its meridiem is separated
/// from it: `chrono`'s `%I` is the hour on the clock face and `%p` the meridiem,
/// which is what turns `12 am` into the first minute of the day and `12 pm` into
/// midday.
const CLOCK_FACE: &str = "%I:%M %p";

/// The words that name a half of the day, so a reading carrying one names exactly
/// one time.
const MERIDIEMS: [&str; 2] = ["am", "pm"];

/// The ways a clock reading names an hour ON THE CLOCK FACE, in the spellings a
/// user writes: "ten o'clock" is the hour exactly, said as a word rather than as
/// digits, and says nothing about which half of the day it is in — so such a
/// reading is one of the ambiguous ones.
const OCLOCK: [&str; 3] = ["o'clock", "o clock", "oclock"];

/// The words that name one time of day on their own, with the time each names.
///
/// `AMAZON.Time` "converts words that represent times into time values": midday
/// and midnight are the two times English names with a word rather than with a
/// clock reading, and each names exactly one.
const NAMED_TIMES: [(&str, &str); 2] = [("noon", "12:00"), ("midnight", "00:00")];

/// The time RANGES `AMAZON.Time` resolves to a code rather than to a clock
/// reading, with the code each resolves to.
///
/// The type's own documentation: "if the user's utterance resolves to a time
/// range, Amazon Lex V2 returns one of the following values" — `MO` for the
/// morning, `AF` for the afternoon, `EV` for the evening and `NI` for the night.
/// A range names a span of the day rather than one time in it, so the value is
/// the code for that span and there is nothing on the clock to report.
/// (Catalogue source: the `AMAZON.Time` built-in slot type reference.)
const TIME_RANGES: [(&str, &str); 4] = [
    ("morning", "MO"),
    ("afternoon", "AF"),
    ("evening", "EV"),
    ("night", "NI"),
];

/// The words a said range carries around the one that names it — "in the
/// morning", "this afternoon" — which say nothing about WHICH range it is. An
/// answer that names anything else beside the range word is read as the clock
/// reading it is not, so it is no value of the type: what a range resolves to is
/// published, which words may surround it is not.
const RANGE_FILLERS: [&str; 7] = ["in", "at", "on", "for", "during", "the", "this"];

/// What `AMAZON.Time` makes of `said`.
///
/// A reading that names a RANGE of the day is the code for that range
/// ([`time_range`]). One that names its half of the day — a meridiem, or one of
/// [`NAMED_TIMES`] — is the one time it names, and so the value determined for
/// the slot. A clock reading that does not is ambiguous wherever the clock face
/// allows two times, and then both are the resolutions it answers with — the
/// morning one first, as the type's own example lists them — and the type has
/// determined no value for the slot, which is exactly the case
/// [`Interpretation::ranked`] leaves `interpretedValue` absent for.
///
/// The reading itself is read as a user says a time: the hour and the minutes in
/// digits or as the English words for them, with the `o'clock` that names an hour
/// on the clock face taken off it ([`clock_reading`]) — "converts words that
/// represent times into time values" is a conversion of the WORDS, so "ten
/// o'clock" and "10" name the one hour.
fn time(locale_id: &str, said: &str) -> Option<Interpretation> {
    let said = said.to_lowercase();
    let said = said.trim();
    if let Some(code) = time_range(said) {
        return Some(Interpretation::single(code));
    }
    for (word, named) in NAMED_TIMES {
        if said == word {
            return Some(Interpretation::single(named));
        }
    }
    // The half of the day the answer names, where it names one; what is left of
    // it is the clock reading.
    let (said, meridiem) = match meridiem_of(said) {
        Some((clock, meridiem)) => (clock, Some(meridiem)),
        None => (said, None),
    };
    let (hour, minute) = clock_reading(locale_id, said)?;
    if minute > 59 {
        return None;
    }
    if let Some(meridiem) = meridiem {
        // The hour alone names the hour exactly ("10 AM" is ten o'clock), so the
        // reading is completed to the layout a clock face is read in.
        let at = NaiveTime::parse_from_str(&format!("{hour}:{minute:02} {meridiem}"), CLOCK_FACE)
            .ok()?;
        return Some(Interpretation::single(at.format(TIME_OF_DAY).to_string()));
    }
    if hour > 23 {
        return None;
    }
    let readings = if hour == 0 || hour > 12 {
        // Only one time of day is written that way.
        vec![reading(hour, minute)]
    } else {
        // Both halves of the day are, so both are possible resolutions.
        vec![reading(hour % 12, minute), reading(hour % 12 + 12, minute)]
    };
    Interpretation::ranked(readings)
}

/// The hour and the minutes `said` names, or `None` when it names no clock
/// reading at all.
///
/// A reading is `h:mm` or an hour on its own, each part written as digits or as
/// the English words for that number ([`clock_number`]), and the hour may be
/// followed by the `o'clock` that names an hour on the clock face.
fn clock_reading(locale_id: &str, said: &str) -> Option<(u32, u32)> {
    let said = without_oclock(said);
    match said.split_once(':') {
        Some((hour, minute)) => Some((
            clock_number(locale_id, hour)?,
            clock_number(locale_id, minute)?,
        )),
        None => Some((clock_number(locale_id, said)?, 0)),
    }
}

/// `said` with the word naming an hour on the clock face taken off it, or `said`
/// itself where it carries none.
fn without_oclock(said: &str) -> &str {
    for spelling in OCLOCK {
        if let Some(clock) = said.strip_suffix(spelling).map(str::trim) {
            if !clock.is_empty() {
                return clock;
            }
        }
    }
    said.trim()
}

/// One part of a clock reading as the number it names: the digits a user wrote,
/// or the words for that number in the language the conversation is held in
/// ([`spelled`]) — the same reading `AMAZON.Number` makes of a number said in
/// words, since a time said in words names its hour the same way.
fn clock_number(locale_id: &str, part: &str) -> Option<u32> {
    let part = part.trim();
    if let Ok(digits) = part.parse::<u32>() {
        return Some(digits);
    }
    spelled(locale_id, part)?.parse::<u32>().ok()
}

/// The code [`TIME_RANGES`] gives the range `said` names, or `None` when it names
/// none.
///
/// The range is named by ONE word, around which an answer carries only words that
/// say nothing about which range it is ([`RANGE_FILLERS`]): so "morning", "in the
/// morning" and "this morning" are the one range, while an answer naming anything
/// else beside it is not a range on its own.
fn time_range(said: &str) -> Option<&'static str> {
    let words: Vec<&str> = said
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty() && !RANGE_FILLERS.iter().any(|filler| filler == word))
        .collect();
    let [named] = words.as_slice() else {
        return None;
    };
    TIME_RANGES
        .iter()
        .find(|(word, _)| word == named)
        .map(|(_, code)| *code)
}

/// The clock reading and the meridiem `said` carries, or `None` when it names no
/// half of the day.
fn meridiem_of(said: &str) -> Option<(&str, &'static str)> {
    MERIDIEMS.into_iter().find_map(|meridiem| {
        said.strip_suffix(meridiem)
            .map(str::trim)
            .filter(|clock| !clock.is_empty())
            .map(|clock| (clock, meridiem))
    })
}

/// One time of day in the ISO-8601 layout a time slot reports.
fn reading(hour: u32, minute: u32) -> String {
    format!("{hour:02}:{minute:02}")
}

/// What `AMAZON.Number` makes of `said`: the digits, whether the user wrote them
/// or said the words for them in the language the conversation is held in.
///
/// "Converts words or numbers into digits", so the words and the digits name one
/// value of the type — and the words are the ones the locale's own language
/// spells that number with ([`spelled`]).
fn number(locale_id: &str, said: &str) -> Option<Interpretation> {
    let said = said.to_lowercase();
    let said = said.trim();
    if let Some(digits) = digits(said) {
        return Some(Interpretation::single(digits));
    }
    // The words named a number, reported in the same canonical form the digits a
    // user writes are.
    digits(&spelled(locale_id, said)?).map(Interpretation::single)
}

/// `said` read as digits, in the canonical form of the value it names — so a
/// number written with a sign, a leading zero or a trailing fractional zero is
/// the one number it is.
fn digits(said: &str) -> Option<String> {
    if let Ok(whole) = said.parse::<i64>() {
        return Some(whole.to_string());
    }
    let fraction = said.parse::<f64>().ok()?;
    fraction.is_finite().then(|| fraction.to_string())
}

/// `said` read as the words that spell a number out IN THE LANGUAGE the locale
/// names, answered as the digits they spell; `None` when they spell no number in
/// it, and for a locale whose language has no reading here ([`language`]).
///
/// The grammar of a spelled-out number is the language's own — English composes a
/// tens word with a unit word, German joins the unit to the ten in one word,
/// Spanish and Portuguese join them with a conjunction, French names the eighties
/// in twenties — so the words are read by the parser for that language rather
/// than by a grammar written here.
fn spelled(locale_id: &str, said: &str) -> Option<String> {
    let language = language(locale_id)?;
    text2digits(said, &language).ok()
}

/// The language whose number words a locale's conversations are held in, or
/// `None` for a locale whose language has no reading here.
///
/// A `LocaleId` names a language and a region (`de_DE`, `es_US`, `es_419`), and
/// the words that spell a number out belong to the LANGUAGE: every region of one
/// language spells a number the same way, so the reading is keyed by the part
/// before the region rather than by the locale id as a whole.
///
/// (Catalogue source: the locales the control plane accepts, whose languages are
/// `lexmodels::state::SUPPORTED_LOCALES`.) A locale whose language the parser
/// does not carry spells no number out here — it never reads another language's
/// words for one — and digits still name a number in it, as they do in every
/// locale.
fn language(locale_id: &str) -> Option<Language> {
    let code = locale_id.split(['_', '-']).next()?.to_ascii_lowercase();
    Some(match code.as_str() {
        "en" => Language::english(),
        "es" => Language::spanish(),
        "de" => Language::german(),
        "fr" => Language::french(),
        "it" => Language::italian(),
        "nl" => Language::dutch(),
        // The parser's own spelling of the Portuguese reading.
        "pt" => Language::portugese(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    //! What each normalizing built-in type makes of what was said, over a table
    //! spanning the written forms it accepts and the ones it does not, and the
    //! locales a turn is held in; the end-to-end slot the readings fill is driven
    //! in the crate's `tests/all/built_in_slot_values.rs` and
    //! `tests/all/built_in_number_locales.rs` suites.

    use super::*;
    use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2 as lexmodels;

    /// The locale the readings that are not about the locale are made in.
    const EN_US: &str = "en_US";

    #[test]
    fn a_time_reads_as_the_times_the_words_can_name() {
        // (case, what was said, the resolutions due; a reading the words settle
        // is the one resolution and the value determined, and an ambiguous one
        // determines none)
        let rows: [(&str, &str, &[&str]); 25] = [
            ("an afternoon time with its meridiem", "3:30 pm", &["15:30"]),
            ("an hour with its meridiem", "10 AM", &["10:00"]),
            ("a meridiem written without a space", "7:45pm", &["19:45"]),
            ("midnight by its meridiem", "12 am", &["00:00"]),
            ("midday by its meridiem", "12 pm", &["12:00"]),
            ("the word for midday", "noon", &["12:00"]),
            ("the word for midnight", "Midnight", &["00:00"]),
            // The time RANGES: a span of the day resolves to its own code, not
            // to a clock reading.
            ("the morning range as the one word for it", "morning", &["MO"]),
            ("the morning range as a user says it", "in the morning", &["MO"]),
            ("the afternoon range", "this afternoon", &["AF"]),
            ("the evening range", "in the evening", &["EV"]),
            ("the night range", "at night", &["NI"]),
            ("a range named in another case", "In The Morning", &["MO"]),
            // Words naming something else beside the range word: no reading of
            // this type at all.
            ("words that name no time", "gravel", &[]),
            ("an hour the clock face reads two ways", "7", &["07:00", "19:00"]),
            // A reading said in WORDS: the hour named by its own word, and the
            // `o'clock` that names an hour on the clock face. Neither says which
            // half of the day it is, so both readings stand.
            (
                "an hour with the word for the clock face",
                "10 o'clock",
                &["10:00", "22:00"],
            ),
            (
                "an hour named by its word with the clock face",
                "ten o'clock",
                &["10:00", "22:00"],
            ),
            (
                "the clock face written without the apostrophe",
                "8 oclock",
                &["08:00", "20:00"],
            ),
            ("an hour named by its word alone", "eleven", &["11:00", "23:00"]),
            (
                "an hour named by its word with its meridiem",
                "ten o'clock pm",
                &["22:00"],
            ),
            ("the word for the clock face on its own", "o'clock", &[]),
            (
                "a clock reading the face reads two ways",
                "7:30",
                &["07:30", "19:30"],
            ),
            ("a reading only the afternoon has", "15:30", &["15:30"]),
            ("the last minute of the day", "23:59", &["23:59"]),
            ("an hour past the clock", "25:00", &[]),
        ];
        for (case, said, due) in rows {
            let got = interpret(AMAZON_TIME, EN_US, said);
            if due.is_empty() {
                assert!(
                    got.is_none(),
                    "case {case:?}: {said:?} is no time, so it must resolve to nothing, got {got:?}"
                );
                continue;
            }
            let got = got.unwrap_or_else(|| {
                panic!("case {case:?}: {said:?} must read as {due:?}, got nothing")
            });
            let resolved: Vec<&str> = got.resolved.iter().map(String::as_str).collect();
            // The value Amazon Lex V2 determined is the one reading the words
            // SETTLE on; words the clock face reads two ways settle none, so the
            // candidates stand alone.
            let interpreted = match due {
                [only] => Some(*only),
                _ => None,
            };
            assert_eq!(
                (got.interpreted.as_deref(), resolved.as_slice()),
                (interpreted, due),
                "case {case:?}: expected the resolutions {due:?} with {interpreted:?} as the \
                 determined value, got {:?} / {resolved:?}",
                got.interpreted
            );
        }
    }

    /// RULE as an INVARIANT, over every written form the readings above accept:
    /// a reading a normalizing built-in type makes carries the value it
    /// determined for the slot exactly where the words name ONE resolution —
    /// "the first value matches the `interpretedValue`" (`Value$resolvedValues`),
    /// and that one value is the whole list — and determines none where they name
    /// several, the type answering with "the possible resolutions" and no reading
    /// among them that it settled on. A determined value is never empty: the
    /// member targets a `NonEmptyString`.
    #[test]
    fn a_reading_determines_a_value_exactly_when_the_words_name_one() {
        // (the type a slot references, what was said): one answer per form — a
        // clock reading with and without a meridiem, a time named by a word, a
        // range, an hour the face reads two ways, and a number in digits and in
        // words — so the invariant is asserted on the ambiguous readings as well
        // as the settled ones.
        let rows: [(&str, &str); 12] = [
            (AMAZON_TIME, "3:30 pm"),
            (AMAZON_TIME, "10 AM"),
            (AMAZON_TIME, "7:45pm"),
            (AMAZON_TIME, "noon"),
            (AMAZON_TIME, "Midnight"),
            (AMAZON_TIME, "in the morning"),
            (AMAZON_TIME, "At Night"),
            (AMAZON_TIME, "7"),
            (AMAZON_TIME, "ten o'clock"),
            (AMAZON_TIME, "23:59"),
            (AMAZON_NUMBER, "twenty one"),
            (AMAZON_NUMBER, "2.5"),
        ];
        for (slot_type_id, said) in rows {
            let got = interpret(slot_type_id, EN_US, said).unwrap_or_else(|| {
                panic!("case {said:?} of {slot_type_id}: the type reads these words, got nothing")
            });
            let settled = got.resolved.len() == 1;
            assert_eq!(
                got.interpreted.is_some(),
                settled,
                "case {said:?} of {slot_type_id}: a value is determined exactly where the \
                 words name one resolution, got {got:?}"
            );
            if let Some(interpreted) = got.interpreted.as_deref() {
                assert_eq!(
                    Some(interpreted),
                    got.resolved.first().map(String::as_str),
                    "case {said:?} of {slot_type_id}: the determined value is the first of \
                     the resolutions, got {got:?}"
                );
                assert!(
                    !interpreted.is_empty(),
                    "case {said:?} of {slot_type_id}: the determined value targets a \
                     NonEmptyString, got {got:?}"
                );
            }
        }
    }

    #[test]
    fn a_number_reads_as_the_digits_it_names() {
        // (case, what was said, the digits due or "" for no value at all)
        let rows: [(&str, &str, &str); 10] = [
            ("digits", "3", "3"),
            ("a signed number", "-12", "-12"),
            ("a number with a leading zero", "007", "7"),
            ("a fraction", "2.5", "2.5"),
            ("the word for a unit", "three", "3"),
            ("the word for a teen", "seventeen", "17"),
            ("the word for a ten", "Forty", "40"),
            ("a composed word", "twenty one", "21"),
            ("a hyphenated composed word", "ninety-nine", "99"),
            ("words that name no number", "gravel", ""),
        ];
        for (case, said, due) in rows {
            let got = interpret(AMAZON_NUMBER, EN_US, said);
            if due.is_empty() {
                assert!(
                    got.is_none(),
                    "case {case:?}: {said:?} is no number, so it must resolve to nothing, \
                     got {got:?}"
                );
                continue;
            }
            assert_eq!(
                got,
                Some(Interpretation::single(due)),
                "case {case:?}: expected {said:?} to read as {due:?}"
            );
        }
    }

    /// RULE: a number SPELLED OUT is spelled in the language the turn's locale
    /// names, so `AMAZON.Number` reads the words of THAT language into digits —
    /// every region of one language the same way — and reads no other language's
    /// words for a number at all; digits name the same number in every locale.
    #[test]
    fn a_spelled_number_reads_in_the_language_its_locale_names() {
        // (case, the localeId of the turn, what was said, the digits due or ""
        // for no value of the type at all).
        //
        // The rows span what the rule generalises over: the LANGUAGE the locale
        // names (each of the ones read here), the REGION beside it (two of one
        // language, so the reading is the language's and not the locale id's),
        // the grammar a language spells a composed number with (a unit joined to
        // a ten, a conjunction between them, a hyphenated chain, the twenties
        // French counts the eighties in), the spelling of a letter a keyboard
        // writes with two, the words of ANOTHER language, and digits — in a
        // locale whose language spells numbers here and in one whose does not.
        let rows: [(&str, &str, &str, &str); 24] = [
            ("English, the region the recording used", EN_US, "nine", "9"),
            ("English in another region", "en_GB", "thirty", "30"),
            ("English, a composed number", "en_AU", "twenty one", "21"),
            ("Spanish, a unit", "es_US", "nueve", "9"),
            ("Spanish, a ten", "es_US", "treinta", "30"),
            ("Spanish in another region", "es_ES", "nueve", "9"),
            ("Spanish, the ten and unit joined by a conjunction", "es_419", "treinta y uno", "31"),
            ("German, a unit", "de_DE", "neun", "9"),
            ("German, a ten spelled with ss", "de_DE", "dreissig", "30"),
            ("German, that ten in its own orthography", "de_DE", "drei\u{df}ig", "30"),
            ("German in another region, unit joined to the ten", "de_AT", "einundzwanzig", "21"),
            ("French, a unit", "fr_FR", "neuf", "9"),
            ("French, the eighties counted in twenties", "fr_FR", "quatre-vingt-dix-neuf", "99"),
            ("French in another region", "fr_CA", "trente", "30"),
            ("Italian, a unit", "it_IT", "nove", "9"),
            ("Italian, a composed number in one word", "it_IT", "ventuno", "21"),
            ("Dutch, a unit", "nl_NL", "negen", "9"),
            ("Portuguese, a unit", "pt_BR", "nove", "9"),
            ("Portuguese in another region", "pt_PT", "trinta", "30"),
            // The words of ANOTHER language are no number in this locale: the
            // lexicon is the locale's own, never a fallback to English.
            ("the English word in a German locale", "de_DE", "nine", ""),
            ("the Spanish word in an English locale", EN_US, "nueve", ""),
            ("the German word in a Spanish locale", "es_US", "neun", ""),
            // A locale whose language has no spelled reading here still reads
            // digits, and still reads no other language's words.
            ("digits in a locale with no spelled reading", "ja_JP", "9", "9"),
            ("the English word in that locale", "ja_JP", "nine", ""),
        ];
        for (case, locale_id, said, due) in rows {
            let got = interpret(AMAZON_NUMBER, locale_id, said);
            if due.is_empty() {
                assert!(
                    got.is_none(),
                    "case {case:?}: {said:?} names no number in {locale_id}, so it must \
                     resolve to nothing, got {got:?}"
                );
                continue;
            }
            assert_eq!(
                got,
                Some(Interpretation::single(due)),
                "case {case:?}: expected {said:?} in {locale_id} to read as {due:?}, \
                 got {got:?}"
            );
        }
    }

    /// RULE as an INVARIANT over the whole catalogue of locales a bot can be
    /// built for (`lexmodels::state::SUPPORTED_LOCALES`): digits name a number in
    /// EVERY one of them, since a numeral is the same number whatever language
    /// surrounds it, and the words of a language are only ever read in the
    /// locales of that language.
    #[test]
    fn every_locale_reads_digits_and_only_its_own_words() {
        for (locale_id, _) in lexmodels::state::SUPPORTED_LOCALES {
            assert_eq!(
                interpret(AMAZON_NUMBER, locale_id, "42"),
                Some(Interpretation::single("42")),
                "case {locale_id:?}: digits name a number in every locale"
            );
            // "nine" is English, "neun" German and "nueve" Spanish: each reads
            // in the locales of its own language and in no others.
            let english = locale_id.starts_with("en");
            let german = locale_id.starts_with("de");
            let spanish = locale_id.starts_with("es");
            for (word, language, due) in [
                ("nine", "English", english),
                ("neun", "German", german),
                ("nueve", "Spanish", spanish),
            ] {
                let got = interpret(AMAZON_NUMBER, locale_id, word);
                assert_eq!(
                    got == Some(Interpretation::single("9")),
                    due,
                    "case {locale_id:?}: the {language} word {word:?} reads as a number \
                     exactly in the locales of its own language, got {got:?}"
                );
            }
        }
    }

    #[test]
    fn a_type_whose_values_are_the_words_normalizes_nothing() {
        // The built-in types whose values ARE what the user said, plus a custom
        // slot type's id: none of them has a reading of its own, so the words
        // stand.
        let rows = [
            "AMAZON.AlphaNumeric",
            "AMAZON.FreeFormInput",
            "AMAZON.City",
            "AMAZON.FirstName",
            "PizzaSizes",
        ];
        for slot_type_id in rows {
            assert!(
                !normalizes(slot_type_id) && interpret(slot_type_id, EN_US, "3:30 pm").is_none(),
                "case {slot_type_id:?}: the words a slot of this type captures are its \
                 value, so nothing normalizes them"
            );
        }
    }

    #[test]
    fn a_reference_is_named_without_regard_to_case() {
        for spelling in ["AMAZON.Time", "amazon.time", "AMAZON.TIME"] {
            assert_eq!(
                interpret(spelling, EN_US, "3:30 pm"),
                Some(Interpretation::single("15:30")),
                "case {spelling:?}: a reference to one built-in type names that type"
            );
        }
    }

    #[test]
    fn an_answer_longer_than_the_bound_is_no_value() {
        let said = "7".repeat(MAX_SAID_CHARS + 1);
        assert!(
            interpret(AMAZON_NUMBER, EN_US, &said).is_none(),
            "an answer past the bound is no value of a normalizing type, got a reading"
        );
    }
}
