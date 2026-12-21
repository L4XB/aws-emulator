// SPDX-License-Identifier: CC0-1.0

//! What a slot of the built-in `AMAZON.Number` type holds for a number said in
//! WORDS, in the locale the conversation is held in.
//!
//! RULE: `AMAZON.Number` "converts words or numbers into digits", and the words
//! that spell a number out are the words of the LANGUAGE the turn's `localeId`
//! names — so a reply spelling a number out in the locale's own language fills
//! the slot with the digits it spells (`sessionState.intent.slots.<name>.value`
//! carrying "the value that Amazon Lex V2 determines for the slot" in
//! `interpretedValue`) and, that being the intent's only required slot, leaves
//! the intent `ReadyForFulfillment`. Another language's words for a number are
//! no number here, so the slot stays unfilled and the dialog goes on asking,
//! while DIGITS name the same number in every locale.
//!
//! The rows span what the rule generalises over: the LANGUAGE the locale names
//! (English, Spanish, German, Portuguese), the region beside it, the form the
//! answer arrives in (a unit word, a ten, digits, words naming no number at all,
//! and another language's word for a number), and the place in the dialog it
//! arrives at — every conversation here first has a reply holding no number
//! refused and the slot elicited again, which is the turn the answer follows.
//!
//! Every bot is AUTHORED through the Lex Models V2 control plane mounted beside
//! the runtime — `CreateBot`, `CreateBotLocale`, `CreateIntent`, `CreateSlot`,
//! `UpdateIntent`, `BuildBotLocale` — and every turn is a `RecognizeText` over
//! the wire, with the conversation read back through `GetSession`, so what is
//! asserted is the value the turn STORED.

use serde_json::{json, Value};

use crate::harness::{Bot, Emulator, TEST_ALIAS};

/// The intent every conversation here is about, and the slot it elicits.
const INTENT: &str = "OrderParcels";
/// See [`INTENT`].
const SLOT: &str = "Parcels";
/// The built-in slot type the slot references, as
/// `BuiltInOrCustomSlotTypeId` admits one.
const AMAZON_NUMBER: &str = "AMAZON.Number";

/// `ReadyForFulfillment`: "the bot has elicited all the slot values for the
/// intent and is ready for the caller to fulfill it" (`Intent$state`).
const READY_FOR_FULFILLMENT: &str = "ReadyForFulfillment";
/// `InProgress`: the dialog is still eliciting slot values (`Intent$state`).
const IN_PROGRESS: &str = "InProgress";

/// One locale a bot is built for, with the utterances its language says.
struct Locale {
    /// The `localeId` the conversation is held in.
    locale_id: &'static str,
    /// The intent's sample utterances: one naming no amount, and one naming the
    /// slot in the position its value is said in.
    utterances: [&'static str; 2],
    /// The prompt the slot asks with, in that language.
    prompt: &'static str,
    /// A reply holding no number at all, which the slot must refuse.
    without_a_number: &'static str,
    /// The answers that DO name a number, each with the digits due: the whole
    /// utterance as a user says it, and the digits the slot must then hold.
    spelled: &'static [(&'static str, &'static str)],
    /// An answer spelling the number out in ANOTHER language, which is no number
    /// in this locale.
    foreign: &'static str,
}

/// The locales the rows are driven in: two languages whose regions differ from
/// the language's own (`es_US`, `pt_BR`), German, and English.
const LOCALES: [Locale; 4] = [
    Locale {
        locale_id: "en_US",
        utterances: ["send some parcels", "send {Parcels} parcels"],
        prompt: "How many parcels?",
        without_a_number: "blue",
        spelled: &[
            ("send nine parcels", "9"),
            ("send thirty parcels", "30"),
            ("send 9 parcels", "9"),
        ],
        foreign: "send nueve parcels",
    },
    Locale {
        locale_id: "es_US",
        utterances: ["enviar unos paquetes", "enviar {Parcels} paquetes"],
        prompt: "\u{bf}Cu\u{e1}ntos paquetes?",
        without_a_number: "azul",
        spelled: &[
            ("enviar nueve paquetes", "9"),
            ("enviar treinta paquetes", "30"),
            ("enviar 9 paquetes", "9"),
        ],
        foreign: "enviar nine paquetes",
    },
    Locale {
        locale_id: "de_DE",
        utterances: ["pakete verschicken", "{Parcels} pakete verschicken"],
        prompt: "Wie viele Pakete?",
        without_a_number: "blau",
        spelled: &[
            ("neun pakete verschicken", "9"),
            ("dreissig pakete verschicken", "30"),
            ("9 pakete verschicken", "9"),
        ],
        foreign: "nine pakete verschicken",
    },
    Locale {
        locale_id: "pt_BR",
        utterances: ["enviar alguns pacotes", "enviar {Parcels} pacotes"],
        prompt: "Quantos pacotes?",
        without_a_number: "azul",
        spelled: &[
            ("enviar nove pacotes", "9"),
            ("enviar trinta pacotes", "30"),
            ("enviar 9 pacotes", "9"),
        ],
        foreign: "enviar neun pacotes",
    },
];

/// Author one bot whose [`INTENT`] has one `Required` slot of
/// [`AMAZON_NUMBER`], in `locale`, and build that locale.
async fn built_bot(emulator: &Emulator, name: &str, locale: &Locale) -> Bot {
    let locale_id = locale.locale_id;
    let bot_id = emulator.create_bot(name).await;
    emulator.create_locale(&bot_id, locale_id).await;

    let intents = format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{locale_id}/intents");
    let sample_utterances: Vec<Value> = locale
        .utterances
        .iter()
        .map(|utterance| json!({ "utterance": utterance }))
        .collect();
    let authored = json!({
        "intentName": INTENT,
        "sampleUtterances": sample_utterances,
    });
    let created = emulator
        .send_control_plane("PUT", &intents, Some(authored.clone()))
        .await;
    assert_eq!(
        created.status,
        200,
        "CreateIntent in {locale_id}: expected 200, got {} {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let intent_id = created
        .json()
        .get("intentId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateIntent in {locale_id} reports the intentId it minted"))
        .to_string();

    let slot = emulator
        .send_control_plane(
            "PUT",
            &format!("{intents}/{intent_id}/slots"),
            Some(json!({
                "slotName": SLOT,
                "slotTypeId": AMAZON_NUMBER,
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": {
                        "messageGroups": [{
                            "message": {"plainTextMessage": {"value": locale.prompt}},
                        }],
                        "maxRetries": 4,
                    },
                },
            })),
        )
        .await;
    assert_eq!(
        slot.status,
        200,
        "CreateSlot in {locale_id}: expected 200, got {} {:?}",
        slot.status,
        String::from_utf8_lossy(&slot.body)
    );
    let slot_id = slot
        .json()
        .get("slotId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateSlot in {locale_id} reports the slotId it minted"))
        .to_string();

    // Every slot of an intent has to be ordered by its `slotPriorities` for the
    // locale to build, and ordering them replaces the intent, so everything the
    // create authored goes with the priority.
    let mut update = authored;
    update["slotPriorities"] = json!([{"priority": 1, "slotId": slot_id}]);
    let updated = emulator
        .send_control_plane("PUT", &format!("{intents}/{intent_id}"), Some(update))
        .await;
    assert_eq!(
        updated.status,
        200,
        "UpdateIntent in {locale_id}: expected 200, got {} {:?}",
        updated.status,
        String::from_utf8_lossy(&updated.body)
    );

    emulator.build_locale(&bot_id, locale_id).await;
    Bot {
        bot_id,
        alias_id: TEST_ALIAS.to_string(),
        locales: vec![locale_id.to_string()],
    }
}

/// One `RecognizeText` turn of a conversation, answered as the dialog state it
/// left behind.
async fn say(emulator: &Emulator, bot: &Bot, locale_id: &str, session: &str, text: &str) -> Value {
    let path = format!("{}/text", bot.session_path_in(locale_id, session));
    let reply = emulator
        .send("POST", &path, Some(json!({ "text": text })))
        .await;
    assert_eq!(
        reply.status,
        200,
        "RecognizeText {text:?} in {locale_id}: expected 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json()
}

/// The conversation as `GetSession` reports it, which is what the turn STORED.
async fn read_session(emulator: &Emulator, bot: &Bot, locale_id: &str, session: &str) -> Value {
    let reply = emulator
        .send("GET", &bot.session_path_in(locale_id, session), None)
        .await;
    assert_eq!(
        reply.status,
        200,
        "GetSession in {locale_id}: expected 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json()
}

/// The slot's `interpretedValue` in a reported dialog state, or `None` for a
/// slot holding no value at all — "if a slot has not been filled, the value is
/// null" (`Intent$slots`).
fn interpreted(state: &Value) -> Option<String> {
    state
        .pointer(&format!("/intent/slots/{SLOT}/value/interpretedValue"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The state the reported dialog leaves the intent in (`Intent$state`).
fn intent_state(state: &Value) -> Option<String> {
    state
        .pointer("/intent/state")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Open the intent and have one reply holding NO number refused, leaving the
/// slot elicited again — the turn every answer below follows.
async fn elicited_twice(emulator: &Emulator, bot: &Bot, locale: &Locale, session: &str) {
    let locale_id = locale.locale_id;
    let opened = say(emulator, bot, locale_id, session, locale.utterances[0]).await;
    assert_eq!(
        opened.pointer("/sessionState/dialogAction/slotToElicit"),
        Some(&json!(SLOT)),
        "case {locale_id}: the opening turn must elicit the slot, got {opened}"
    );

    let refused = say(
        emulator,
        bot,
        locale_id,
        session,
        locale.without_a_number,
    )
    .await;
    let state = refused
        .get("sessionState")
        .unwrap_or_else(|| panic!("case {locale_id}: a turn reports its sessionState"));
    assert_eq!(
        (interpreted(state), intent_state(state).as_deref()),
        (None, Some(IN_PROGRESS)),
        "case {locale_id}: {:?} holds no number, so the slot stays unfilled and the dialog \
         goes on asking, got {refused}",
        locale.without_a_number
    );
    assert_eq!(
        refused.pointer("/sessionState/dialogAction/slotToElicit"),
        Some(&json!(SLOT)),
        "case {locale_id}: the refused reply must leave the slot elicited again, got {refused}"
    );
}

/// RULE: after a reply holding no number was refused and the slot elicited
/// again, a reply that spells the number out IN THE LOCALE'S OWN LANGUAGE fills
/// the slot with the digits it spells and leaves the intent
/// `ReadyForFulfillment`; digits do the same in every locale.
#[tokio::test]
async fn a_number_spelled_out_in_the_locales_language_fills_the_slot() {
    let emulator = Emulator::new();
    for (index, locale) in LOCALES.iter().enumerate() {
        let locale_id = locale.locale_id;
        let bot = built_bot(&emulator, &format!("NumberBot{index}"), locale).await;

        for (turn, (said, digits)) in locale.spelled.iter().enumerate() {
            // A fresh conversation per answer, each opened and re-elicited the
            // way the dialog reaches the answer.
            let session = format!("number-{index}-{turn}");
            elicited_twice(&emulator, &bot, locale, &session).await;

            let answered = say(&emulator, &bot, locale_id, &session, said).await;
            let state = answered
                .get("sessionState")
                .unwrap_or_else(|| panic!("case {locale_id} {said:?}: a turn reports its state"));
            assert_eq!(
                interpreted(state).as_deref(),
                Some(*digits),
                "case {locale_id} {said:?}: expected the slot to carry interpretedValue \
                 {digits:?}, got {answered}"
            );
            assert_eq!(
                intent_state(state).as_deref(),
                Some(READY_FOR_FULFILLMENT),
                "case {locale_id} {said:?}: the intent's only required slot is filled, so the \
                 intent is ready for its caller to fulfil, got {answered}"
            );

            // What the turn STORED, not one rendering of it.
            let stored = read_session(&emulator, &bot, locale_id, &session).await;
            let stored_state = stored
                .get("sessionState")
                .unwrap_or_else(|| panic!("case {locale_id} {said:?}: GetSession reports a state"));
            assert_eq!(
                (
                    interpreted(stored_state).as_deref(),
                    intent_state(stored_state).as_deref()
                ),
                (Some(*digits), Some(READY_FOR_FULFILLMENT)),
                "case {locale_id} {said:?}: the conversation holds what the turn resolved, \
                 got {stored}"
            );
        }
    }
}

/// RULE, the other half: the words of ANOTHER language are no number in this
/// locale, so such a reply fills nothing and the dialog goes on asking — the
/// lexicon is the locale's own and never falls back to one language's words.
#[tokio::test]
async fn another_languages_words_name_no_number_in_this_locale() {
    let emulator = Emulator::new();
    for (index, locale) in LOCALES.iter().enumerate() {
        let locale_id = locale.locale_id;
        let bot = built_bot(&emulator, &format!("ForeignBot{index}"), locale).await;
        let session = format!("foreign-{index}");
        elicited_twice(&emulator, &bot, locale, &session).await;

        let answered = say(&emulator, &bot, locale_id, &session, locale.foreign).await;
        let state = answered
            .get("sessionState")
            .unwrap_or_else(|| panic!("case {locale_id}: a turn reports its sessionState"));
        assert_eq!(
            (interpreted(state), intent_state(state).as_deref()),
            (None, Some(IN_PROGRESS)),
            "case {locale_id}: {:?} spells its number in another language, which is no number \
             here, so the slot stays unfilled, got {answered}",
            locale.foreign
        );
    }
}
