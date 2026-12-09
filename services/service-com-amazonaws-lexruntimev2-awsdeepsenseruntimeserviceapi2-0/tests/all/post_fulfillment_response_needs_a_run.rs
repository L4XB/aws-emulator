// SPDX-License-Identifier: CC0-1.0

//! What an intent's `postFulfillmentStatusSpecification` is allowed to say on a
//! turn that invoked NO fulfilment function.
//!
//! The rule, one level above the reported case:
//!
//! > Every branch of an intent's `postFulfillmentStatusSpecification` belongs to a
//! > RUN of that intent's fulfilment Lambda function: the specification "provides
//! > settings for messages sent to the user for after the Lambda fulfillment
//! > function completes"
//! > (`smithy_query(query="shape",shape="FulfillmentCodeHookSettings,PostFulfillmentStatusSpecification")`
//! > on the control plane's model), and its branches are selected for a hook that
//! > "completes successfully", one that "throws an exception or returns with the
//! > `State` field of the `Intent` object set to `Failed`", and one that "times
//! > out". A turn that invoked no such function — the hook's `enabled` is false, or
//! > its `active` is, where "when `active` is false, the code hook doesn't run" —
//! > completes no run, so it selects no branch and plays nothing of that
//! > specification, whatever state the dialog itself ended the turn in. Only what
//! > the intent authored elsewhere (its closing response) still plays.
//!
//! The rows span what the rule generalises over: WHICH flag turned the hook off
//! (`enabled`, `active`, no hook authored at all), WHICH branches the intent
//! authored (success, failure, timeout, several at once), and the state the dialog
//! ended the turn in (`ReadyForFulfillment` against the `Fulfilled` an intent with
//! a closing response of its own reaches).
//!
//! The other half of the rule — a fulfilment function that DID run selecting the
//! branch its run reached — needs AWS Lambda mounted beside this service, and is
//! driven in `core/router/tests/all/lexv2_runtime_dialog_steps.rs`.

use serde_json::{json, Value};

use crate::harness::Emulator;
use crate::recognize_text_nlu::{at, build, control, id, messages, Bot, LOCALE, ROLE_ARN, THRESHOLD};

/// The states of the modelled `IntentState` enum these turns reach.
const READY_FOR_FULFILLMENT: &str = "ReadyForFulfillment";
/// See [`READY_FOR_FULFILLMENT`].
const FULFILLED: &str = "Fulfilled";

/// The plain text each branch of the specification is authored with, so a turn
/// that played one names which branch leaked.
const ON_SUCCESS: &str = "We have your request.";
/// See [`ON_SUCCESS`].
const ON_FAILURE: &str = "We could not take your request.";
/// See [`ON_SUCCESS`].
const ON_TIMEOUT: &str = "We are still working on your request.";

/// The closing response of the one intent that authors one — its
/// `intentClosingSetting`, which is not part of the fulfilment's specification and
/// so plays whether a function ran or not.
const CLOSING: &str = "That is everything, then.";

/// One `ResponseSpecification` carrying a single plain-text message group.
fn response(text: &str) -> Value {
    json!({"messageGroups": [{"message": {"plainTextMessage": {"value": text}}}]})
}

/// One intent of the fixture: the name, the utterance that matches it, the
/// `fulfillmentCodeHook` it authors (or none at all), and whether it authors a
/// closing response of its own.
struct Authored {
    /// What makes this row different from the others, named in every assertion.
    case: &'static str,
    name: &'static str,
    utterance: &'static str,
    fulfillment_code_hook: Option<Value>,
    closing: bool,
}

/// Every intent the fixture declares, one per row of the table.
fn authored_intents() -> Vec<Authored> {
    vec![
        Authored {
            // The reported shape: a hook the author staged with `active` false,
            // with a success response authored on it.
            case: "a hook whose active flag is false, authoring a success response",
            name: "DustShelves",
            utterance: "dust the shelves",
            fulfillment_code_hook: Some(json!({
                "enabled": true,
                "active": false,
                "postFulfillmentStatusSpecification": {"successResponse": response(ON_SUCCESS)},
            })),
            closing: false,
        },
        Authored {
            // The other flag, and every branch authored at once.
            case: "a hook the intent does not enable, authoring every branch",
            name: "SweepPorch",
            utterance: "sweep the porch",
            fulfillment_code_hook: Some(json!({
                "enabled": false,
                "postFulfillmentStatusSpecification": {
                    "successResponse": response(ON_SUCCESS),
                    "failureResponse": response(ON_FAILURE),
                    "timeoutResponse": response(ON_TIMEOUT),
                },
            })),
            closing: false,
        },
        Authored {
            // Only the branch for a run that failed, on a hook that ran nothing:
            // a fulfilment nobody performed did not fail either.
            case: "a hook whose active flag is false, authoring only a failure response",
            name: "WaterPlants",
            utterance: "water the plants",
            fulfillment_code_hook: Some(json!({
                "enabled": true,
                "active": false,
                "postFulfillmentStatusSpecification": {"failureResponse": response(ON_FAILURE)},
            })),
            closing: false,
        },
        Authored {
            // Only the branch for a run that timed out, which no invocation
            // reached because none was made.
            case: "a hook the intent does not enable, authoring only a timeout response",
            name: "WashWindows",
            utterance: "wash the windows",
            fulfillment_code_hook: Some(json!({
                "enabled": false,
                "postFulfillmentStatusSpecification": {"timeoutResponse": response(ON_TIMEOUT)},
            })),
            closing: false,
        },
        Authored {
            // The same staged hook on an intent the BOT completes itself: the
            // dialog ends `Fulfilled`, and the only thing it says is the closing
            // response the intent authored outside the fulfilment's specification.
            case: "a staged hook on an intent with a closing response of its own",
            name: "MowLawn",
            utterance: "mow the lawn",
            fulfillment_code_hook: Some(json!({
                "enabled": true,
                "active": false,
                "postFulfillmentStatusSpecification": {
                    "successResponse": response(ON_SUCCESS),
                    "failureResponse": response(ON_FAILURE),
                },
            })),
            closing: true,
        },
        Authored {
            // The baseline: an intent that authors no fulfilment hook at all has
            // no such specification to play from.
            case: "an intent that authors no fulfilment hook at all",
            name: "RakeLeaves",
            utterance: "rake the leaves",
            fulfillment_code_hook: None,
            closing: false,
        },
    ]
}

/// Author a bot declaring [`authored_intents`] in one built `en_US` locale,
/// addressed through the alias Amazon Lex keeps for testing it — an alias that
/// names no function, which is what an intent whose hook runs nothing needs none
/// of.
async fn fixture(emulator: &Emulator) -> Bot {
    let created = control(
        emulator,
        "PUT",
        "/bots",
        json!({
            "botName": "StagedHookBot",
            "roleArn": ROLE_ARN,
            "dataPrivacy": {"childDirected": false},
            "idleSessionTTLInSeconds": 300,
            "botType": "Bot",
        }),
        202,
        "CreateBot",
    )
    .await;
    let bot_id = id(&created, "botId");

    control(
        emulator,
        "PUT",
        &format!("/bots/{bot_id}/botversions/DRAFT/botlocales"),
        json!({"localeId": LOCALE, "nluIntentConfidenceThreshold": THRESHOLD}),
        202,
        "CreateBotLocale",
    )
    .await;

    let intents = format!("/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}/intents");
    for intent in authored_intents() {
        let mut body = json!({
            "intentName": intent.name,
            "sampleUtterances": [{"utterance": intent.utterance}],
        });
        if let Some(hook) = intent.fulfillment_code_hook {
            body["fulfillmentCodeHook"] = hook;
        }
        if intent.closing {
            body["intentClosingSetting"] = json!({"closingResponse": response(CLOSING)});
        }
        control(
            emulator,
            "PUT",
            &intents,
            body,
            200,
            &format!("CreateIntent {}", intent.name),
        )
        .await;
    }

    let aliases = control(
        emulator,
        "POST",
        &format!("/bots/{bot_id}/botaliases"),
        json!({}),
        200,
        "ListBotAliases",
    )
    .await;
    let summary = aliases
        .get("botAliasSummaries")
        .and_then(Value::as_array)
        .and_then(|summaries| summaries.first())
        .cloned()
        .unwrap_or_else(|| panic!("the bot must have the test alias, got {aliases:?}"));

    build(emulator, &bot_id).await;

    Bot {
        bot_id,
        bot_alias_id: id(&summary, "botAliasId"),
        locale_id: LOCALE.to_string(),
    }
}

/// RULE: no branch of `postFulfillmentStatusSpecification` plays on a turn that
/// invoked no fulfilment function, and the intent's own closing response still
/// does.
#[tokio::test]
async fn a_hook_that_never_ran_plays_none_of_its_post_fulfilment_responses() {
    let emulator = Emulator::new();
    let bot = fixture(&emulator).await;

    for intent in authored_intents() {
        // The state the dialog ends the turn in, and everything the turn may say:
        // the intent's own closing response where it authored one, and nothing at
        // all otherwise — never a branch of a specification no run selected.
        let (state, said): (&str, Vec<&str>) = if intent.closing {
            (FULFILLED, vec![CLOSING])
        } else {
            (READY_FOR_FULFILLMENT, Vec::new())
        };
        let case = intent.case;
        let path = format!("{}/text", bot.session(&format!("staged-{}", intent.name)));
        let reply = emulator
            .send("POST", &path, Some(json!({"text": intent.utterance})))
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected the turn to be served, got {} {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let turn = reply.json();
        assert_eq!(
            (
                at(&turn, "/sessionState/intent/name").as_deref(),
                at(&turn, "/sessionState/intent/state").as_deref(),
            ),
            (Some(intent.name), Some(state)),
            "case {case:?}: the dialog the turn reports, got {turn:?}"
        );
        let actual = messages(&turn);
        let owed: Vec<String> = said.iter().map(|text| (*text).to_string()).collect();
        assert_eq!(
            actual, owed,
            "case {case:?}: expected the turn to say {said:?}, got {actual:?}"
        );
    }
}
