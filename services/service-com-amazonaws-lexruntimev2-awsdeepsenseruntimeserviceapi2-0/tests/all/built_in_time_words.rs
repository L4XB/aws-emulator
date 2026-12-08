// SPDX-License-Identifier: CC0-1.0

//! What a slot of the built-in `AMAZON.Time` type holds for a clock reading said
//! in WORDS.
//!
//! RULE: `AMAZON.Time` "converts words that represent times into time values", so
//! a reading is read however a user says it — the hour in digits or as the English
//! word for it, with or without the `o'clock` that names an hour on the clock face
//! — and the candidate readings of what was said are `Value$resolvedValues` ("a
//! list of values that Amazon Lex V2 determines are possible resolutions for the
//! user input. The first value matches the `interpretedValue`").
//! `Value$interpretedValue` is "the value that Amazon Lex V2 determines for the
//! slot" and is modelled `@required`, so an hour that names its half of the day
//! carries the single time it names, while one that does not is read two ways by
//! the clock face: both readings are the resolutions, the morning one first, and
//! that first reading is the value reported for the slot. Words that are no reading
//! of the type fill nothing, so the dialog goes on asking.
//!
//! The rows span what the rule generalises over: how the hour was written (digits,
//! the English word for it), whether the words for the clock face are there and how
//! they are spelled, the case the answer was written in, whether a meridiem names
//! the half of the day, and the words for the clock face with no hour before them.
//!
//! Every bot is AUTHORED through the Lex Models V2 control plane mounted beside the
//! runtime, and every row answers a slot elicitation over `RecognizeText` and reads
//! the conversation back with `GetSession`, so what is asserted is the value the
//! turn STORED and not one rendering of it.

use serde_json::json;

use crate::built_in_slot_values::{built_bot, reports_interpreted_value, slot_value, SLOT};
use crate::harness::Emulator;
use crate::recognize_text_nlu::say;

/// The built-in type every row here names.
const AMAZON_TIME: &str = "AMAZON.Time";

/// The utterance that opens the intent the rows elicit the slot of
/// ([`crate::built_in_slot_values`] authors it).
const UTTERANCE: &str = "book a table";

/// One row: what was said for the slot, and the value the slot must then hold —
/// the interpreted value (the FIRST of the resolutions, which is the one that
/// member's documentation pairs with the head of the list) and the resolutions, or
/// `None` for words that are no reading of the type.
struct Row {
    case: &'static str,
    said: &'static str,
    due: Option<(&'static str, &'static [&'static str])>,
}

/// RULE: a clock reading said in words names the same time as one written in
/// digits, and an hour that names no half of the day carries both readings of it,
/// the first of them being the value determined for the slot.
#[tokio::test]
async fn a_time_said_in_words_reads_as_the_times_it_names() {
    let rows: [Row; 7] = [
        Row {
            case: "an hour in digits with the words for the clock face",
            said: "10 o'clock",
            due: Some(("10:00", &["10:00", "22:00"])),
        },
        Row {
            case: "an hour named by its own word",
            said: "ten o'clock",
            due: Some(("10:00", &["10:00", "22:00"])),
        },
        Row {
            case: "the same reading written in another case",
            said: "Ten O'Clock",
            due: Some(("10:00", &["10:00", "22:00"])),
        },
        Row {
            case: "the clock face written without the apostrophe",
            said: "8 oclock",
            due: Some(("08:00", &["08:00", "20:00"])),
        },
        Row {
            case: "an hour named by its word with no clock face after it",
            said: "eleven",
            due: Some(("11:00", &["11:00", "23:00"])),
        },
        Row {
            // The meridiem names the half of the day, so there is one reading and
            // it is the value Amazon Lex V2 determined.
            case: "a worded hour whose meridiem names its half of the day",
            said: "ten o'clock pm",
            due: Some(("22:00", &["22:00"])),
        },
        Row {
            case: "the words for the clock face with no hour before them",
            said: "o'clock",
            due: None,
        },
    ];

    let emulator = Emulator::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let bot = built_bot(&emulator, &format!("TimeWordsBot{index}"), AMAZON_TIME).await;
        let session = format!("time-words-{index}");

        let opened = say(&emulator, &bot, &session, UTTERANCE).await;
        assert_eq!(
            opened.pointer("/sessionState/dialogAction/slotToElicit"),
            Some(&json!(SLOT)),
            "case {case:?}: the opening turn must elicit the slot, got {opened}"
        );

        let answered = say(&emulator, &bot, &session, row.said).await;
        let state = answered
            .get("sessionState")
            .unwrap_or_else(|| panic!("case {case:?}: the turn must report a sessionState"));
        let got = slot_value(state);

        let Some((interpreted, resolved)) = row.due else {
            assert!(
                got.is_none(),
                "case {case:?}: {:?} is no reading of {AMAZON_TIME}, so the slot must stay \
                 unfilled, got {got:?}",
                row.said
            );
            assert_eq!(
                answered.pointer("/sessionState/dialogAction/slotToElicit"),
                Some(&json!(SLOT)),
                "case {case:?}: an answer that filled nothing leaves the slot being \
                 elicited, got {answered}"
            );
            continue;
        };

        let (got_interpreted, got_original, got_resolved) = got.clone().unwrap_or_else(|| {
            panic!("case {case:?}: {:?} must fill the slot, got {answered}", row.said)
        });
        assert_eq!(
            (got_interpreted.as_str(), got_original.as_str()),
            (interpreted, row.said),
            "case {case:?}: expected the normalized reading beside the words the user \
             said, got {got:?}"
        );
        // The member is `@required`, so every filled slot reports it, ambiguous
        // readings included: it is the head of the resolutions.
        assert!(
            reports_interpreted_value(state),
            "case {case:?}: a filled slot reports the value determined for it, got {answered}"
        );
        let got_resolved_refs: Vec<&str> = got_resolved.iter().map(String::as_str).collect();
        assert_eq!(
            got_resolved_refs.as_slice(),
            resolved,
            "case {case:?}: expected the resolutions {resolved:?} with the interpreted \
             value first, got {got_resolved:?}"
        );

        // ROUND TRIP: the value is the session's, so the conversation reads back
        // with it.
        let read = emulator.send("GET", &bot.session(&session), None).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the session must read back, got {} {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let stored = read.json();
        let stored_state = stored
            .get("sessionState")
            .unwrap_or_else(|| panic!("case {case:?}: GetSession must report a sessionState"));
        assert_eq!(
            slot_value(stored_state),
            got,
            "case {case:?}: GetSession must report the value the turn stored, got {stored}"
        );
    }
}
