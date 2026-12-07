// SPDX-License-Identifier: CC0-1.0

//! The BOUNDS of an intent's confirmation question, and what each branch of the
//! answered question carries — driven end to end over HTTP against a bot the
//! control plane built, with no Lambda anywhere in the flow.
//!
//! The rule, one level above the reported case:
//!
//! > Once nothing is left to elicit for the intent a turn is on, an intent that
//! > authors an active `intentConfirmationSetting` is CONFIRMED before it is
//! > fulfilled: the turn ends on `sessionState.dialogAction.type`
//! > `ConfirmIntent` — "asking the user if the intent is complete and ready to
//! > be fulfilled. This is a yes/no question" (`DialogAction$type`) — and sends
//! > that setting's `promptSpecification`, rendered with the values the
//! > conversation holds for the `{SlotName}` references the author wrote. The
//! > next turn's words answer it (`Intent$confirmationState`: "indicates whether
//! > the intent has been `Confirmed`, `Denied`, or `None` if the confirmation
//! > stage has not yet been reached"): a yes records `Confirmed` and lets the
//! > dialog close, a no records `Denied`, leaves the intent `Failed` and sends
//! > the `declinationResponse`, and words that answer neither leave the question
//! > standing — but only while the prompt's own `maxRetries` ("the maximum
//! > number of times the bot tries to elicit a response from the user using this
//! > prompt", range 0..5) allows another ask, after which the setting's
//! > `failureResponse` is the bot's last word and the intent is `Failed` with
//! > its confirmation stage still unanswered. Only the FULFILLED branch
//! > activates the intent's output contexts, "activated when an intent is
//! > fulfilled" (`OutputContext`). Whichever branch the dialog took, the slots it
//! > collected stay on it and are what `GetSession` reads back.
//!
//! What the suites either side of this one cover: the yes/no vocabulary and the
//! two terminal states of a one-slot intent are `intent_confirmation.rs`, and a
//! SLOT prompt's own retries are `slot_prompt_retries.rs`. The tables here span
//! what neither drives — how many times the CONFIRMATION question may be asked
//! (both ends of the modelled `maxRetries` range, with and without a response
//! authored for the failure), an intent with no slots at all and one with
//! several (so the step is reached with nothing to elicit and with more than one
//! value to render), and the contexts each branch does or does not activate.

use serde_json::{json, Value};

use crate::harness::{Emulator, DRAFT, TEST_ALIAS};
use crate::recognize_text_nlu::messages;

/// The locale every bot here is built in, and the confidence threshold its
/// utterances are matched at.
const LOCALE: &str = "en_US";

/// The intent every fixture declares.
const INTENT: &str = "BookStay";

/// The members of `ConfirmationState` the dialog records
/// (`smithy_query(query="shape",shape="ConfirmationState")`: Confirmed, Denied,
/// None).
const CONFIRMED: &str = "Confirmed";
const DENIED: &str = "Denied";
const UNREACHED: &str = "None";

/// The members of `IntentState` these dialogs reach
/// (`smithy_query(query="shape",shape="IntentState")`: Failed, Fulfilled,
/// InProgress, ReadyForFulfillment, Waiting, FulfillmentInProgress).
const FAILED: &str = "Failed";
const FULFILLED: &str = "Fulfilled";
const IN_PROGRESS: &str = "InProgress";

/// The members of `DialogActionType` these turns end on
/// (`smithy_query(query="shape",shape="DialogActionType")`: Close, ConfirmIntent,
/// Delegate, ElicitIntent, ElicitSlot, None).
const CLOSE: &str = "Close";
const CONFIRM_INTENT: &str = "ConfirmIntent";
const ELICIT_SLOT: &str = "ElicitSlot";

/// The response the setting authors for the question that failed, and the
/// declination and closing responses each fixture closes on.
const FAILURE: &str = "Sorry, I could not confirm that.";
const DECLINATION: &str = "Fine, nothing was booked.";
const CLOSING: &str = "Your stay is booked.";

/// Utterances that answer the confirmation question with neither a yes nor a no,
/// so the question stands while its retries last. None of them is a value of any
/// fixture's slot type or a sample utterance of its intent.
const UNREADABLE: [&str; 4] = ["what do you mean", "tell me more", "hmm", "maybe later"];

/// One slot of a fixture intent: its name, the values its own slot type
/// declares, and the prompt authored for eliciting it.
#[derive(Debug, Clone, Copy)]
struct SlotSpec {
    name: &'static str,
    values: &'static [&'static str],
    prompt: &'static str,
}

/// What a fixture bot AUTHORS for its one intent.
#[derive(Debug, Clone, Copy)]
struct BotSpec {
    /// The intent's sample utterances, which may name its slots in braces.
    utterances: &'static [&'static str],
    /// The slots it declares, in the priority order they are authored with.
    slots: &'static [SlotSpec],
    /// Its `intentConfirmationSetting.promptSpecification` message, and that
    /// prompt's `maxRetries`.
    prompt: &'static str,
    max_retries: i64,
    /// Its `declinationResponse` and `failureResponse` messages, where authored.
    declination: Option<&'static str>,
    failure: Option<&'static str>,
    /// Its `intentClosingSetting.closingResponse` message, where authored.
    closing: Option<&'static str>,
    /// The name of the one `outputContext` it declares, where it declares one.
    output_context: Option<&'static str>,
}

/// A response specification carrying one plain-text message.
fn response(message: &str) -> Value {
    json!({"messageGroups": [{"message": {"plainTextMessage": {"value": message}}}]})
}

/// Author `spec` as a bot with one built locale, and answer the `botId` the
/// control plane minted.
async fn fixture(emulator: &Emulator, name: &str, spec: &BotSpec) -> String {
    let bot_id = emulator.create_bot(name).await;
    emulator.create_locale(&bot_id, LOCALE).await;
    let prefix = format!("/bots/{bot_id}/botversions/{DRAFT}/botlocales/{LOCALE}");

    // One closed value list per slot, resolved by `TopResolution`, so only a
    // value the type declares fills the slot.
    let mut slot_type_ids = Vec::new();
    for slot in spec.slots {
        let values: Vec<Value> = slot
            .values
            .iter()
            .map(|value| json!({"sampleValue": {"value": value}}))
            .collect();
        let created = emulator
            .send_control_plane(
                "PUT",
                &format!("{prefix}/slottypes"),
                Some(json!({
                    "slotTypeName": format!("{}Values", slot.name),
                    "valueSelectionSetting": {"resolutionStrategy": "TopResolution"},
                    "slotTypeValues": values,
                })),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "fixture {name}: CreateSlotType must answer 200, got {} {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        slot_type_ids.push(
            created
                .json()
                .get("slotTypeId")
                .and_then(Value::as_str)
                .expect("CreateSlotType reports the slotTypeId it minted")
                .to_string(),
        );
    }

    let mut setting = json!({
        "active": true,
        "promptSpecification": {
            "messageGroups": [{"message": {"plainTextMessage": {"value": spec.prompt}}}],
            "maxRetries": spec.max_retries,
        },
    });
    if let Some(declination) = spec.declination {
        setting["declinationResponse"] = response(declination);
    }
    if let Some(failure) = spec.failure {
        setting["failureResponse"] = response(failure);
    }
    let utterances: Vec<Value> = spec
        .utterances
        .iter()
        .map(|utterance| json!({"utterance": utterance}))
        .collect();
    let mut intent_body = json!({
        "intentName": INTENT,
        "sampleUtterances": utterances,
        "intentConfirmationSetting": setting,
    });
    if let Some(closing) = spec.closing {
        intent_body["intentClosingSetting"] = json!({"closingResponse": response(closing)});
    }
    if let Some(context) = spec.output_context {
        // The budgets are inside the modelled ranges
        // (`OutputContext$timeToLiveInSeconds` 5..86400, `$turnsToLive` 1..20).
        intent_body["outputContexts"] =
            json!([{"name": context, "timeToLiveInSeconds": 300, "turnsToLive": 5}]);
    }

    let intent = emulator
        .send_control_plane("PUT", &format!("{prefix}/intents"), Some(intent_body.clone()))
        .await;
    assert_eq!(
        intent.status,
        200,
        "fixture {name}: CreateIntent must answer 200, got {} {:?}",
        intent.status,
        String::from_utf8_lossy(&intent.body)
    );
    let intent_id = intent
        .json()
        .get("intentId")
        .and_then(Value::as_str)
        .expect("CreateIntent reports the intentId it minted")
        .to_string();

    let mut priorities = Vec::new();
    for (index, (slot, slot_type_id)) in spec.slots.iter().zip(&slot_type_ids).enumerate() {
        let created = emulator
            .send_control_plane(
                "PUT",
                &format!("{prefix}/intents/{intent_id}/slots"),
                Some(json!({
                    "slotName": slot.name,
                    "slotTypeId": slot_type_id,
                    "valueElicitationSetting": {
                        "slotConstraint": "Required",
                        "promptSpecification": {
                            "messageGroups": [{
                                "message": {"plainTextMessage": {"value": slot.prompt}},
                            }],
                            "maxRetries": 2,
                        },
                    },
                })),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "fixture {name}: CreateSlot {} must answer 200, got {} {:?}",
            slot.name,
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let slot_id = created
            .json()
            .get("slotId")
            .and_then(Value::as_str)
            .expect("CreateSlot reports the slotId it minted")
            .to_string();
        priorities.push(json!({"priority": index + 1, "slotId": slot_id}));
    }

    // Every slot of an intent has to be ordered by its `slotPriorities` for the
    // locale to build, and ordering them replaces the intent.
    if !priorities.is_empty() {
        let mut update = intent_body;
        update["slotPriorities"] = Value::Array(priorities);
        let updated = emulator
            .send_control_plane("PUT", &format!("{prefix}/intents/{intent_id}"), Some(update))
            .await;
        assert_eq!(
            updated.status,
            200,
            "fixture {name}: UpdateIntent must answer 200, got {} {:?}",
            updated.status,
            String::from_utf8_lossy(&updated.body)
        );
    }

    emulator.build_locale(&bot_id, LOCALE).await;
    bot_id
}

/// The session URI of `session_id` against that bot's test alias.
fn session_path(bot_id: &str, session_id: &str) -> String {
    format!("/bots/{bot_id}/botAliases/{TEST_ALIAS}/botLocales/{LOCALE}/sessions/{session_id}")
}

/// One `RecognizeText` turn, asserted served.
async fn say(emulator: &Emulator, path: &str, case: &str, text: &str) -> Value {
    let reply = emulator
        .send("POST", &format!("{path}/text"), Some(json!({"text": text})))
        .await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: RecognizeText {text:?} must answer 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json()
}

/// One `GetSession`, asserted served.
async fn read(emulator: &Emulator, path: &str, case: &str) -> Value {
    let reply = emulator.send("GET", path, None).await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: GetSession must answer 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json()
}

/// The dialog a reply reports: the dialog action's type, and the active intent's
/// name, state and confirmation state.
fn dialog(reply: &Value) -> (String, String, String, String) {
    let text = |pointer: &str| {
        reply
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    (
        text("/sessionState/dialogAction/type"),
        text("/sessionState/intent/name"),
        text("/sessionState/intent/state"),
        text("/sessionState/intent/confirmationState"),
    )
}

/// The `interpretedValue` the reported dialog holds for `slot`.
fn slot_value(reply: &Value, slot: &str) -> Option<String> {
    reply
        .pointer(&format!(
            "/sessionState/intent/slots/{slot}/value/interpretedValue"
        ))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The names of the contexts a reply reports as active.
fn active_contexts(reply: &Value) -> Vec<String> {
    reply
        .pointer("/sessionState/activeContexts")
        .and_then(Value::as_array)
        .map(|contexts| {
            contexts
                .iter()
                .filter_map(|context| {
                    context
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An authored message as the dialog renders it: the fixed text the author wrote,
/// with each `{SlotName}` reference filled by the value the session holds.
fn rendered(template: &str, filled: &[(&str, &str)]) -> String {
    let mut text = template.to_string();
    for (slot, value) in filled {
        text = text.replace(&format!("{{{slot}}}"), value);
    }
    text
}

/// The fixture the retry table runs on: one required slot the opening utterance
/// fills, so every turn after the first is about the question alone.
const ROOM_KIND: SlotSpec = SlotSpec {
    name: "RoomKind",
    values: &["single", "double", "suite"],
    prompt: "What kind of room?",
};

/// The confirmation prompt the retry table asserts, which names that slot.
const ROOM_PROMPT: &str = "Shall I book a {RoomKind} room?";

/// RULE: the confirmation question is asked once plus the retries its own
/// `maxRetries` allows, and the ask that is answered with neither a yes nor a no
/// after that ends the dialog `Failed` with the setting's `failureResponse` and
/// its confirmation stage still unanswered.
#[tokio::test]
async fn the_confirmation_question_is_asked_only_as_many_times_as_its_retries_allow() {
    // (case, the prompt's maxRetries, the response authored for the failure).
    // The retry counts span both ends of the modelled range
    // (`smithy_query(query="shape",shape="PromptMaxRetries")`: 0..5) and a value
    // inside it, each with and without a response for the question that failed.
    let rows: [(&str, i64, Option<&str>); 4] = [
        (
            "no retry at all, and nothing authored for the failure",
            0,
            None,
        ),
        ("no retry at all, with a failure response", 0, Some(FAILURE)),
        ("one retry, with a failure response", 1, Some(FAILURE)),
        (
            "the most retries the prompt may ask for, with a failure response",
            5,
            Some(FAILURE),
        ),
    ];

    for (index, (case, max_retries, failure)) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let spec = BotSpec {
            utterances: &["book a {RoomKind} room", "book a room"],
            slots: &[ROOM_KIND],
            prompt: ROOM_PROMPT,
            max_retries: *max_retries,
            declination: Some(DECLINATION),
            failure: *failure,
            closing: Some(CLOSING),
            output_context: None,
        };
        let bot_id = fixture(&emulator, &format!("RetryBot{index}"), &spec).await;
        let path = session_path(&bot_id, &format!("retries-{index}"));
        let question = rendered(ROOM_PROMPT, &[("RoomKind", "suite")]);

        // The first ask, and then one re-ask per retry the prompt allows: each
        // of them answered with words the question cannot be read out of, so
        // what moves the dialog on is the bound and nothing else.
        let retries = usize::try_from(*max_retries).expect("a row's retries are not negative");
        let asks_allowed = retries + 1;
        let mut turn = say(&emulator, &path, case, "book a suite room").await;
        for ask in 1..=asks_allowed {
            assert_eq!(
                dialog(&turn),
                (
                    CONFIRM_INTENT.to_string(),
                    INTENT.to_string(),
                    IN_PROGRESS.to_string(),
                    UNREACHED.to_string()
                ),
                "case {case:?}: ask {ask} of {asks_allowed} must still be the question, got {turn}"
            );
            assert_eq!(
                messages(&turn),
                vec![question.clone()],
                "case {case:?}: ask {ask} sends the rendered question, got {turn}"
            );
            turn = say(
                &emulator,
                &path,
                case,
                UNREADABLE[(ask - 1) % UNREADABLE.len()],
            )
            .await;
        }

        // The ask the bound did not allow: the dialog ends on what the setting
        // authored for the question that failed, with the stage unanswered and
        // the slot the dialog collected still on the intent.
        let owed_messages = failure
            .map(|text| vec![text.to_string()])
            .unwrap_or_default();
        assert_eq!(
            dialog(&turn),
            (
                CLOSE.to_string(),
                INTENT.to_string(),
                FAILED.to_string(),
                UNREACHED.to_string()
            ),
            "case {case:?}: the answer past {asks_allowed} ask(s) must fail the dialog, got {turn}"
        );
        assert_eq!(
            messages(&turn),
            owed_messages,
            "case {case:?}: the failed question says {owed_messages:?}, got {turn}"
        );
        assert_eq!(
            slot_value(&turn, ROOM_KIND.name).as_deref(),
            Some("suite"),
            "case {case:?}: the failed dialog keeps the slot it collected, got {turn}"
        );

        // ROUND TRIP: the stored session is what the turn left.
        let stored = read(&emulator, &path, case).await;
        assert_eq!(
            dialog(&stored),
            dialog(&turn),
            "case {case:?}: GetSession must report the dialog the turn left, got {stored}"
        );
        assert_eq!(
            slot_value(&stored, ROOM_KIND.name).as_deref(),
            Some("suite"),
            "case {case:?}: GetSession must report the slot the dialog holds, got {stored}"
        );
    }
}

/// RULE: the confirmation step is reached once nothing is left to elicit — which
/// for an intent that declares no slot at all is the turn that matched it.
#[tokio::test]
async fn an_intent_with_no_slots_is_confirmed_before_it_is_fulfilled() {
    // (case, the answer to the question, the step it reaches, the state it
    //  leaves, the confirmation it records, the messages it sends)
    let rows: [(&str, &str, &str, &str, Vec<String>); 2] = [
        (
            "a yes on a slotless intent",
            "yes",
            FULFILLED,
            CONFIRMED,
            vec![CLOSING.to_string()],
        ),
        (
            "a no on a slotless intent",
            "no",
            FAILED,
            DENIED,
            vec![DECLINATION.to_string()],
        ),
    ];

    let emulator = Emulator::new();
    let question = "Shall I book the stay?";
    let spec = BotSpec {
        utterances: &["book the stay"],
        slots: &[],
        prompt: question,
        max_retries: 1,
        declination: Some(DECLINATION),
        failure: Some(FAILURE),
        closing: Some(CLOSING),
        output_context: None,
    };
    let bot_id = fixture(&emulator, "SlotlessBot", &spec).await;

    for (index, (case, answer, state, confirmation, played)) in rows.iter().enumerate() {
        let path = session_path(&bot_id, &format!("slotless-{index}"));

        let asked = say(&emulator, &path, case, "book the stay").await;
        assert_eq!(
            dialog(&asked),
            (
                CONFIRM_INTENT.to_string(),
                INTENT.to_string(),
                IN_PROGRESS.to_string(),
                UNREACHED.to_string()
            ),
            "case {case:?}: an intent with nothing to elicit is confirmed first, got {asked}"
        );
        assert_eq!(
            messages(&asked),
            vec![question.to_string()],
            "case {case:?}: the question is the prompt the author wrote, got {asked}"
        );
        assert_eq!(
            asked
                .pointer("/sessionState/intent/slots")
                .and_then(Value::as_object)
                .map(serde_json::Map::len),
            Some(0),
            "case {case:?}: an intent that declares no slot reports an empty map, got {asked}"
        );

        let answered = say(&emulator, &path, case, answer).await;
        assert_eq!(
            dialog(&answered),
            (
                CLOSE.to_string(),
                INTENT.to_string(),
                state.to_string(),
                confirmation.to_string()
            ),
            "case {case:?}: expected {CLOSE}/{state}/{confirmation}, got {answered}"
        );
        assert_eq!(
            &messages(&answered),
            played,
            "case {case:?}: expected the messages {played:?}, got {answered}"
        );

        let stored = read(&emulator, &path, case).await;
        assert_eq!(
            dialog(&stored),
            dialog(&answered),
            "case {case:?}: GetSession must report the dialog the turn left, got {stored}"
        );
    }
}

/// The two slots of the rendering fixture, and the messages that refer to both.
const STAY_SLOTS: [SlotSpec; 2] = [
    SlotSpec {
        name: "RoomKind",
        values: &["single", "double", "suite"],
        prompt: "What kind of room?",
    },
    SlotSpec {
        name: "Meal",
        values: &["breakfast", "dinner"],
        prompt: "Which meal?",
    },
];

/// See [`STAY_SLOTS`]: every one of the three messages the two branches send
/// refers to a slot the conversation fills.
const STAY_PROMPT: &str = "Shall I book a {RoomKind} room with {Meal}?";
const STAY_DECLINATION: &str = "No {RoomKind} room with {Meal} then.";
const STAY_CLOSING: &str = "Your {RoomKind} room with {Meal} is booked.";

/// RULE: a message the confirmation stage sends carries the values the
/// conversation holds for every `{SlotName}` reference its author wrote, however
/// many slots the intent filled and whichever turn filled them.
#[tokio::test]
async fn every_slot_the_dialog_filled_is_rendered_into_the_confirmation_messages() {
    // (case, the opening utterance, the room value, the meal value, the answer
    //  to the meal's prompt where the opening utterance left it open)
    let rows: [(&str, &str, &str, &str, Option<&str>); 3] = [
        (
            "both slots filled by the one utterance",
            "book a suite room with breakfast",
            "suite",
            "breakfast",
            None,
        ),
        (
            "another pair of values, filled by the one utterance",
            "book a double room with dinner",
            "double",
            "dinner",
            None,
        ),
        (
            "the second slot elicited over a turn of its own",
            "book a single room",
            "single",
            "dinner",
            Some("dinner"),
        ),
    ];

    let emulator = Emulator::new();
    let spec = BotSpec {
        utterances: &[
            "book a {RoomKind} room with {Meal}",
            "book a {RoomKind} room",
        ],
        slots: &STAY_SLOTS,
        prompt: STAY_PROMPT,
        max_retries: 1,
        declination: Some(STAY_DECLINATION),
        failure: Some(FAILURE),
        closing: Some(STAY_CLOSING),
        output_context: None,
    };
    let bot_id = fixture(&emulator, "RenderingBot", &spec).await;

    for (index, (case, said, room, meal, elicited)) in rows.iter().enumerate() {
        let filled = [("RoomKind", *room), ("Meal", *meal)];
        for (answer, owed_state, owed_confirmation, owed_last) in [
            ("no", FAILED, DENIED, rendered(STAY_DECLINATION, &filled)),
            ("yes", FULFILLED, CONFIRMED, rendered(STAY_CLOSING, &filled)),
        ] {
            let path = session_path(&bot_id, &format!("rendered-{index}-{answer}"));
            let mut turn = say(&emulator, &path, case, said).await;
            if let Some(said_next) = elicited {
                assert_eq!(
                    dialog(&turn).0,
                    ELICIT_SLOT,
                    "case {case:?}: a slot the utterance left open is elicited, got {turn}"
                );
                turn = say(&emulator, &path, case, said_next).await;
            }

            assert_eq!(
                dialog(&turn),
                (
                    CONFIRM_INTENT.to_string(),
                    INTENT.to_string(),
                    IN_PROGRESS.to_string(),
                    UNREACHED.to_string()
                ),
                "case {case:?}: both slots filled, so the question is due, got {turn}"
            );
            assert_eq!(
                messages(&turn),
                vec![rendered(STAY_PROMPT, &filled)],
                "case {case:?}: the question carries both slot values, got {turn}"
            );

            let answered = say(&emulator, &path, case, answer).await;
            assert_eq!(
                dialog(&answered),
                (
                    CLOSE.to_string(),
                    INTENT.to_string(),
                    owed_state.to_string(),
                    owed_confirmation.to_string()
                ),
                "case {case:?}: answering {answer:?} must leave \
                 {CLOSE}/{owed_state}/{owed_confirmation}, got {answered}"
            );
            assert_eq!(
                messages(&answered),
                vec![owed_last.clone()],
                "case {case:?}: answering {answer:?} must send {owed_last:?}, got {answered}"
            );
            for (slot, value) in filled {
                assert_eq!(
                    slot_value(&answered, slot).as_deref(),
                    Some(value),
                    "case {case:?}: the answered dialog keeps {slot}, got {answered}"
                );
            }

            let stored = read(&emulator, &path, case).await;
            assert_eq!(
                dialog(&stored),
                dialog(&answered),
                "case {case:?}: GetSession must report the dialog the turn left, got {stored}"
            );
            for (slot, value) in filled {
                assert_eq!(
                    slot_value(&stored, slot).as_deref(),
                    Some(value),
                    "case {case:?}: GetSession must report {slot}, got {stored}"
                );
            }
        }
    }
}

/// RULE: an output context is "activated when an intent is fulfilled"
/// (`OutputContext`), so the branch the confirmation question takes decides
/// whether the intent's contexts become active: the confirmed intent is
/// fulfilled and activates them, and the declined one failed and activates
/// nothing.
#[tokio::test]
async fn only_the_confirmed_branch_activates_the_intent_s_output_contexts() {
    /// The context the fixture intent declares.
    const STAY_BOOKED: &str = "stayBooked";

    // (case, the answer, the state it leaves, the contexts it must report)
    let rows: [(&str, &str, &str, Vec<String>); 2] = [
        ("the declined intent, which failed", "no", FAILED, Vec::new()),
        (
            "the confirmed twin, which the bot fulfilled",
            "yes",
            FULFILLED,
            vec![STAY_BOOKED.to_string()],
        ),
    ];

    let emulator = Emulator::new();
    let spec = BotSpec {
        utterances: &["book a {RoomKind} room"],
        slots: &[ROOM_KIND],
        prompt: ROOM_PROMPT,
        max_retries: 1,
        declination: Some(DECLINATION),
        failure: Some(FAILURE),
        closing: Some(CLOSING),
        output_context: Some(STAY_BOOKED),
    };
    let bot_id = fixture(&emulator, "ContextBot", &spec).await;

    for (index, (case, answer, state, owed_contexts)) in rows.iter().enumerate() {
        let path = session_path(&bot_id, &format!("context-{index}"));

        let asked = say(&emulator, &path, case, "book a suite room").await;
        assert_eq!(
            dialog(&asked).0,
            CONFIRM_INTENT,
            "case {case:?}: the filled intent is confirmed first, got {asked}"
        );
        assert_eq!(
            active_contexts(&asked),
            Vec::<String>::new(),
            "case {case:?}: an intent still being confirmed has fulfilled nothing, got {asked}"
        );

        let answered = say(&emulator, &path, case, answer).await;
        assert_eq!(
            dialog(&answered).2,
            *state,
            "case {case:?}: answering {answer:?} must leave the intent {state}, got {answered}"
        );
        assert_eq!(
            &active_contexts(&answered),
            owed_contexts,
            "case {case:?}: expected the active contexts {owed_contexts:?}, got {answered}"
        );

        let stored = read(&emulator, &path, case).await;
        assert_eq!(
            &active_contexts(&stored),
            owed_contexts,
            "case {case:?}: GetSession must report the same contexts, got {stored}"
        );
    }
}
