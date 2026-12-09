// SPDX-License-Identifier: CC0-1.0

//! What a built-in `AMAZON.Time` slot hands the FULFILMENT code hook, across the
//! three services that own the halves of one turn: the Lex Models V2 control plane
//! holds the bot whose intent declares the slot and the alias that names a
//! function, Lambda holds and runs that function, and the Lex Runtime V2 data
//! plane interprets the answer, reaches fulfilment and applies the reply.
//!
//! RULE: a slot of a built-in type that NORMALIZES its values holds the reading
//! that type makes of what was said — `Value$interpretedValue` is "the value that
//! Amazon Lex V2 determines for the slot", carried where the words name ONE reading
//! and absent where they name several, with the candidate readings in
//! `Value$resolvedValues` ("a list of values that Amazon Lex V2 determines are
//! possible resolutions for the user input. The first value matches the
//! interpretedValue") and the words themselves in `originalValue` — and for
//! `AMAZON.Time` an answer naming a RANGE of the day rather than one time in it is
//! normalized to the code the type publishes for that range. An answer the type
//! can read FILLS the slot, so a dialog with nothing left to elicit goes on to its
//! fulfilment pass and the function the addressed alias names is invoked with the
//! slot value object the turn determined; an answer the type cannot read fills
//! nothing, so the slot is still being elicited and no fulfilment pass is reached
//! at all.
//!
//! Only these three services together can show it: the reading and the dialog step
//! are the runtime's, the function's run is Lambda's, and the slot's type and the
//! alias that names the function belong to records the control plane holds. The
//! reading itself is pinned as a unit in the runtime crate
//! (`services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0`,
//! the `state::built_in_slot_types` tests and the `built_in_time_ranges` suite).
//!
//! The rows span what the rule generalises over: which range was named (each of the
//! four the type publishes, so the suite is not about one of them), how it was said
//! (the range word alone, with the words a user carries around it, and in another
//! case), a clock reading that names one time rather than a range — which still
//! reaches the same fulfilment — an hour whose clock face reads two ways, which fills
//! the slot with both candidates and the first of them as the value determined, and
//! words that are no value of the type at all.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lex_signing_name_routing::{dispatch, Answer, ROLE_ARN};

/// The working copy the locale is authored in (`CreateIntent`'s `botVersion` label
/// is `@pattern(^DRAFT$)`).
const DRAFT: &str = "DRAFT";

/// The locale the bot is built in, and the one the alias carries settings for.
const LOCALE: &str = "en_US";

/// The intent every conversation here is about, and the utterance that opens it.
const INTENT: &str = "BookDelivery";
/// See [`INTENT`].
const UTTERANCE: &str = "book a delivery";

/// The one `Required` slot of [`INTENT`], of the built-in type Amazon Lex supplies
/// for a time.
const SLOT: &str = "deliveryTime";
/// See [`SLOT`].
const SLOT_TYPE: &str = "AMAZON.Time";
/// The prompt authored on the slot.
const PROMPT: &str = "When should it arrive?";

/// The version of the request-response the alias asks the function to be invoked
/// with (`LambdaCodeHook$codeHookInterfaceVersion`, len 1..5).
const CODE_HOOK_INTERFACE_VERSION: &str = "1.0";

/// The `invocationSource` of the pass taken once the dialog is complete, which is
/// the pass the intent's `fulfillmentCodeHook` enables.
const FULFILMENT_SOURCE: &str = "FulfillmentCodeHook";

/// The session attribute the function writes the pass it was invoked for into.
const SOURCE_ATTRIBUTE: &str = "source";
/// The session attribute the function writes the slot object it was handed into.
const SLOT_ATTRIBUTE: &str = "slot";

/// How long a wait for something another service's CLOCK owes keeps looking, and
/// how often it looks again. Generous: every transition waited for here is due in
/// well under a second, and each loop ends as soon as the condition holds.
const BUDGET: Duration = Duration::from_secs(120);
/// See [`BUDGET`].
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The function the alias names.
///
/// It answers FROM THE EVENT: the pass it was invoked for and the slot object the
/// turn determined, each echoed into a session attribute, so what a row asserts is
/// what the function itself was handed. It concludes the intent, which is what a
/// fulfilment hook does ("the next action is to close the conversation with the
/// user", `DialogActionType`).
const HANDLER_SOURCE: &str = r#"
import json


def handler(event, context):
    intent = event["sessionState"]["intent"]
    slots = intent.get("slots") or {}
    return {
        "sessionState": {
            "dialogAction": {"type": "Close"},
            "intent": {"name": intent["name"], "state": "Fulfilled"},
            "sessionAttributes": {
                "source": event["invocationSource"],
                "slot": json.dumps(slots.get("deliveryTime"), sort_keys=True),
            },
        },
    }
"#;

/// One row: what was said for the slot, and the reading the type makes of it — the
/// interpreted value and the resolutions — or `None` for words that are no value of
/// the type.
///
/// [`NO_INTERPRETED_VALUE`] is the interpreted value of a reading Amazon Lex V2
/// determined no ONE value for: the slot is filled, and the member is absent.
struct Row {
    case: &'static str,
    said: &'static str,
    due: Option<(&'static str, &'static [&'static str])>,
}

/// What a row states for a filled slot whose value carries NO `interpretedValue`.
///
/// `Value$interpretedValue` is "the value that Amazon Lex V2 determines for the slot" and
/// `Value$resolvedValues` is the list of candidates whose "first value matches the
/// `interpretedValue`", so a reading with candidates at all has one. What a reading IS is
/// the runtime crate's own (`state::built_in_slot_types`, whose `built_in_time_words` suite
/// is the table for it), which this suite defers to; what it adds is that the value the turn
/// determined is what reaches the fulfilment hook. No row of this suite names this today:
/// it is here so a row whose reading carries no determined value can state that, rather
/// than asserting an empty member.
const NO_INTERPRETED_VALUE: &str = "";

/// The whole emulator over ONE engine, as `core/router/src/lib.rs` assembles it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The suite signs nothing: the `Authorization` header carries only the
    // credential scope, which is where a service reads the Region from.
    router.set_request_authentication(false);
    router
}

/// One Lex call that must be served, with the body it answered.
async fn lex_ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: &str,
    expected: u16,
) -> Value {
    let answer: Answer = dispatch(router, method, path, body).await;
    assert_eq!(
        answer.status, expected,
        "setup {case}: expected HTTP {expected}, got {} {:?}: {}",
        answer.status, answer.error_code, answer.raw_body
    );
    answer.body
}

/// A bot whose `en_US` locale declares [`INTENT`] with one required [`SLOT_TYPE`]
/// slot and its fulfilment handed to a function, built and published, with an alias
/// naming `lambda_arn` for the locale.
struct Fixture {
    bot_id: String,
    bot_alias_id: String,
}

impl Fixture {
    async fn create(router: &MultiServiceRouter, lambda_arn: &str) -> Self {
        let created = lex_ok(
            router,
            "CreateBot",
            "PUT",
            "/bots",
            &json!({
                "botName": "TimeSlotFulfilmentBot",
                "roleArn": ROLE_ARN,
                "dataPrivacy": {"childDirected": false},
                "idleSessionTTLInSeconds": 300,
            })
            .to_string(),
            202,
        )
        .await;
        let bot_id = created["botId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateBot must mint a botId, got {created}"))
            .to_string();

        let locales = format!("/bots/{bot_id}/botversions/{DRAFT}/botlocales");
        lex_ok(
            router,
            "CreateBotLocale",
            "PUT",
            &locales,
            &json!({"localeId": LOCALE, "nluIntentConfidenceThreshold": 0.4}).to_string(),
            202,
        )
        .await;

        // The intent hands its FULFILMENT to a function: "indicates whether a
        // Lambda function should be invoked to fulfill a specific intent"
        // (`FulfillmentCodeHookSettings$enabled`). Its dialog is the engine's own,
        // so the only pass a turn takes is the fulfilment one.
        let intents = format!("{locales}/{LOCALE}/intents");
        let authored = json!({
            "intentName": INTENT,
            "sampleUtterances": [{"utterance": UTTERANCE}],
            "fulfillmentCodeHook": {"enabled": true},
        });
        let intent = lex_ok(
            router,
            "CreateIntent",
            "PUT",
            &intents,
            &authored.to_string(),
            200,
        )
        .await;
        let intent_id = intent["intentId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateIntent must mint an intentId, got {intent}"))
            .to_string();

        let slot = lex_ok(
            router,
            "CreateSlot",
            "PUT",
            &format!("{intents}/{intent_id}/slots"),
            &json!({
                "slotName": SLOT,
                "slotTypeId": SLOT_TYPE,
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": {
                        "messageGroups": [
                            {"message": {"plainTextMessage": {"value": PROMPT}}},
                        ],
                        "maxRetries": 2,
                    },
                },
            })
            .to_string(),
            200,
        )
        .await;
        let slot_id = slot["slotId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateSlot must mint a slotId, got {slot}"))
            .to_string();

        let mut updated = authored.clone();
        updated["slotPriorities"] = json!([{"priority": 1, "slotId": slot_id}]);
        lex_ok(
            router,
            "UpdateIntent",
            "PUT",
            &format!("{intents}/{intent_id}"),
            &updated.to_string(),
            200,
        )
        .await;

        lex_ok(
            router,
            "BuildBotLocale",
            "POST",
            &format!("{locales}/{LOCALE}"),
            "",
            202,
        )
        .await;
        // The build's outcome is owed by the control plane's clock, so this LOOKS
        // until the locale reports the status a turn can be served against.
        let deadline = Instant::now() + BUDGET;
        let described = loop {
            let answer = dispatch(router, "GET", &format!("{locales}/{LOCALE}"), "").await;
            if answer.body["botLocaleStatus"].as_str() == Some("Built")
                || Instant::now() >= deadline
            {
                break answer.body;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        };
        assert_eq!(
            described["botLocaleStatus"].as_str(),
            Some("Built"),
            "setup: the locale must reach Built before a turn can be served, last saw \
             {described}"
        );

        let published = lex_ok(
            router,
            "CreateBotVersion",
            "PUT",
            &format!("/bots/{bot_id}/botversions"),
            &json!({
                "botVersionLocaleSpecification": {LOCALE: {"sourceBotVersion": DRAFT}},
            })
            .to_string(),
            202,
        )
        .await;
        let bot_version = published["botVersion"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("setup CreateBotVersion must assign a version, got {published}")
            })
            .to_string();

        let alias = lex_ok(
            router,
            "CreateBotAlias",
            "PUT",
            &format!("/bots/{bot_id}/botaliases"),
            &json!({
                "botAliasName": "live",
                "botVersion": bot_version,
                "botAliasLocaleSettings": {
                    LOCALE: {
                        "enabled": true,
                        "codeHookSpecification": {
                            "lambdaCodeHook": {
                                "lambdaARN": lambda_arn,
                                "codeHookInterfaceVersion": CODE_HOOK_INTERFACE_VERSION,
                            },
                        },
                    },
                },
            })
            .to_string(),
            202,
        )
        .await;
        let bot_alias_id = alias["botAliasId"]
            .as_str()
            .unwrap_or_else(|| panic!("setup CreateBotAlias must mint a botAliasId, got {alias}"))
            .to_string();

        Self {
            bot_id,
            bot_alias_id,
        }
    }

    /// The session URI one turn is addressed by.
    fn session_path(&self, session_id: &str) -> String {
        format!(
            "/bots/{}/botAliases/{}/botLocales/{LOCALE}/sessions/{session_id}",
            self.bot_id, self.bot_alias_id
        )
    }
}

/// One turn of the conversation `session_id`, which must be served.
async fn turn(
    router: &MultiServiceRouter,
    fixture: &Fixture,
    session_id: &str,
    case: &str,
    text: &str,
) -> Value {
    let answer = dispatch(
        router,
        "POST",
        &format!("{}/text", fixture.session_path(session_id)),
        &json!({"text": text}).to_string(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the turn must be served, got {} {:?}: {}",
        answer.status, answer.error_code, answer.raw_body
    );
    answer.body
}

/// RULE: an answer the slot's built-in type can read fills the slot with the
/// reading that type makes of it, so the dialog reaches its fulfilment pass and the
/// function is handed that slot value object; an answer the type cannot read fills
/// nothing and reaches no fulfilment pass.
#[tokio::test]
async fn a_time_answer_the_type_can_read_reaches_the_fulfilment_hook_with_its_reading() {
    // The range codes are the ones the `AMAZON.Time` built-in slot type reference
    // publishes: MO (morning), AF (afternoon), EV (evening), NI (night).
    let rows: [Row; 8] = [
        Row {
            case: "the morning range as the one word for it",
            said: "morning",
            due: Some(("MO", &["MO"])),
        },
        Row {
            case: "the morning range as a user says it",
            said: "in the morning",
            due: Some(("MO", &["MO"])),
        },
        Row {
            case: "the afternoon range",
            said: "this afternoon",
            due: Some(("AF", &["AF"])),
        },
        Row {
            case: "the evening range",
            said: "in the evening",
            due: Some(("EV", &["EV"])),
        },
        Row {
            case: "the night range, written in another case",
            said: "At Night",
            due: Some(("NI", &["NI"])),
        },
        Row {
            // A reading that names ONE time rather than a span: the slot holds the
            // clock reading, and the same fulfilment follows.
            case: "a clock reading with its meridiem",
            said: "3:30 pm",
            due: Some(("15:30", &["15:30"])),
        },
        Row {
            // Two readings of one clock face: both are candidates, and "the first value
            // matches the `interpretedValue`" (`Value$resolvedValues`), so that is the
            // value the turn determined and the fulfilment pass follows all the same.
            case: "an hour the clock face reads two ways",
            said: "7",
            due: Some(("07:00", &["07:00", "19:00"])),
        },
        Row {
            // No range the type publishes, and nothing on the clock either.
            case: "words that name no time",
            said: "gravel",
            due: None,
        },
    ];

    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-time-slot-fulfilment",
        HANDLER_SOURCE,
    )
    .await;
    let fixture = Fixture::create(&router, &function).await;

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let session = format!("time-slot-{index}");

        // The opening turn matches the intent and has a slot left to elicit, so no
        // fulfilment pass is reached yet.
        let opened = turn(&router, &fixture, &session, case, UTTERANCE).await;
        assert_eq!(
            (
                opened["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
                opened["sessionState"]["intent"]["state"].as_str(),
            ),
            (Some(SLOT), Some("InProgress")),
            "case {case:?}: the opening turn must elicit the slot with the intent still \
             in progress, got {opened}"
        );

        let answered = turn(&router, &fixture, &session, case, row.said).await;
        let attributes = &answered["sessionState"]["sessionAttributes"];

        let Some((interpreted, resolved)) = row.due else {
            assert_eq!(
                (
                    answered["sessionState"]["intent"]["state"].as_str(),
                    answered["sessionState"]["dialogAction"]["slotToElicit"].as_str(),
                    answered["sessionState"]["intent"]["slots"][SLOT].clone(),
                ),
                (Some("InProgress"), Some(SLOT), Value::Null),
                "case {case:?}: {:?} is no value of {SLOT_TYPE}, so the slot stays unfilled \
                 and the dialog goes on asking, got {answered}",
                row.said
            );
            assert!(
                attributes
                    .as_object()
                    .is_none_or(serde_json::Map::is_empty),
                "case {case:?}: a dialog still eliciting a slot reaches no fulfilment pass, \
                 so the function must not have run and left nothing on the session, got \
                 {answered}"
            );
            continue;
        };

        // The slot was filled, so the dialog had nothing left to elicit and took its
        // fulfilment pass: the function ran, and what it returned is the turn's.
        assert_eq!(
            (
                attributes[SOURCE_ATTRIBUTE].as_str(),
                answered["sessionState"]["intent"]["state"].as_str(),
                answered["sessionState"]["dialogAction"]["type"].as_str(),
            ),
            (Some(FULFILMENT_SOURCE), Some("Fulfilled"), Some("Close")),
            "case {case:?}: {:?} fills the slot, so the fulfilment hook must run and the \
             intent must reach the state it returned, got {answered}",
            row.said
        );

        // What the FUNCTION was handed: the slot value object the turn determined.
        let echoed = attributes[SLOT_ATTRIBUTE].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: the function must echo the slot it was handed, got {answered}")
        });
        let echoed: Value = serde_json::from_str(echoed).unwrap_or_else(|error| {
            panic!("case {case:?}: the echoed slot must be the JSON the hook wrote ({error}): {echoed}")
        });
        let handed = &echoed["value"];
        // The member is reported exactly where a value was determined: a reading the type
        // settled on carries it, and one it determined none of carries none at all.
        let due_interpreted = (interpreted != NO_INTERPRETED_VALUE).then_some(interpreted);
        assert_eq!(
            (
                handed["interpretedValue"].as_str(),
                handed["originalValue"].as_str(),
                handed["resolvedValues"].clone(),
            ),
            (due_interpreted, Some(row.said), json!(resolved)),
            "case {case:?}: the hook must be handed the reading {due_interpreted:?} beside \
             the words the user said, with the resolutions {resolved:?} interpreted value \
             first, got {echoed}"
        );

        // ROUND TRIP: the value is the conversation's, so the turn and a read of
        // the session report the same one.
        assert_eq!(
            answered["sessionState"]["intent"]["slots"][SLOT], echoed,
            "case {case:?}: the turn must report the slot the hook was handed, got {answered}"
        );
        let read = dispatch(&router, "GET", &fixture.session_path(&session), "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the session must read back, got {} {:?}: {}",
            read.status, read.error_code, read.raw_body
        );
        assert_eq!(
            read.body["sessionState"]["intent"]["slots"][SLOT], echoed,
            "case {case:?}: GetSession must report the value the turn stored, got {}",
            read.body
        );
    }
}
