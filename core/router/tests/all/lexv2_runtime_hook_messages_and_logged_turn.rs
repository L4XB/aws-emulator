// SPDX-License-Identifier: CC0-1.0

//! What a Lex V2 turn SAYS once its Lambda code hook has spoken, and what the
//! conversation log records of that turn — across the four services that own the
//! halves of it: the Lex Models V2 control plane holds the bot, its obfuscated
//! slot and the alias that names a function and a log destination, Lambda runs the
//! function, the Lex Runtime V2 data plane takes the turn, and CloudWatch Logs
//! holds the record.
//!
//! RULES:
//!
//! 1. The messages a code hook returns ARE the turn's: "a list of messages last
//!    sent to the user. The messages are ordered based on the order that you
//!    returned the messages from your Lambda function"
//!    (`RecognizeTextResponse$messages`). What the same reply does with
//!    `sessionState.sessionAttributes` — "map of key/value pairs representing
//!    session-specific context information" — is a statement about the SESSION, not
//!    about what the turn says, so a reply carrying one message answers with that
//!    one message whether it hands back a new map, no map at all, or the empty map.
//!    (The map itself follows its own rule, pinned beside it here: a map the reply
//!    carries IS the session's new one, and a reply carrying none leaves the stored
//!    one standing.)
//! 2. `PromptSpecification$maxRetries` is "the maximum number of times the bot
//!    tries to elicit a response from the user using this prompt": the budget
//!    bounds the asks the BOT makes with that prompt. A turn whose code hook
//!    answered with messages of its own sent those instead, so it spends none of
//!    that budget and a question the function keeps conducting never runs out of
//!    asks; a turn the BOT itself asks spends one, and a prompt that has been sent
//!    all it may ends the dialog it could not carry.
//! 3. A conversation log record describes the WHOLE turn, the messages the bot sent
//!    back included, and `obfuscationSetting` "determines whether Amazon Lex
//!    obscures slot values in conversation logs" — a SLOT VALUE, so the marked
//!    slot's value and the words the user said for it are masked in that copy while
//!    the text a code hook wrote is logged as it was sent.
//!
//! Only these services together can show either: the reply is a function's own run,
//! the obfuscation setting and the destination are the control plane's, the turn is
//! the runtime's, and what landed is CloudWatch Logs' own `GetLogEvents` answer.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_metric_stream_exports_to_s3::send;
use crate::lex_signing_name_routing::{dispatch, Answer, ROLE_ARN};

/// The working copy the locale is authored in.
const DRAFT: &str = "DRAFT";

/// The locale the bot is built in, and the one the alias carries settings for.
const LOCALE: &str = "en_US";

/// The intent every conversation here is about, and the utterance that opens it.
const INTENT: &str = "RedeemVoucher";
/// See [`INTENT`].
const UTTERANCE: &str = "redeem a voucher";

/// The one `Required` slot of [`INTENT`], which the bot marks for OBFUSCATION in
/// its conversation logs, with the type it elicits values of, the prompt authored
/// on it and the answer the conversation gives.
const SLOT: &str = "Voucher";
/// See [`SLOT`]: a built-in type that NORMALIZES its values, so an answer it
/// cannot read captures nothing and the bot is asked for the slot again.
const SLOT_TYPE: &str = "AMAZON.Number";
/// See [`SLOT`].
const PROMPT: &str = "Which voucher?";
/// The retries authored on that prompt (`PromptSpecification$maxRetries`), which
/// the bot may re-send it: deliberately TIGHT, so the third turn of a dialog is
/// past the budget and the rows below show whose asks it counts.
const MAX_RETRIES: i64 = 1;
/// See [`SLOT`].
const SECRET_ANSWER: &str = "4417";
/// An answer [`SLOT_TYPE`] reads as no value at all, so the turn that gives it
/// captures nothing.
const NO_VALUE_ANSWER: &str = "gravel";

/// The `obfuscationSettingType` that obscures a slot's value in the logs.
const DEFAULT_OBFUSCATION: &str = "DefaultObfuscation";

/// The request attribute each row steers the handler's DIALOG reply with, and the
/// three treatments of the session attributes the rows differ along.
const TREATMENT_ATTRIBUTE: &str = "attrs";
/// See [`TREATMENT_ATTRIBUTE`]: the reply hands back a map of its own.
const TREATMENT_REPLACE: &str = "replace";
/// See [`TREATMENT_ATTRIBUTE`]: the reply carries no map at all.
const TREATMENT_OMIT: &str = "omit";
/// See [`TREATMENT_ATTRIBUTE`]: the reply hands back the EMPTY map.
const TREATMENT_ERASE: &str = "erase";

/// The attribute the `replace` reply writes, which is then the whole of the
/// session's map.
const HOOK_ATTRIBUTE: &str = "seen";

/// The attribute the CALLER sends on the first turn, so the three treatments have a
/// stored map to replace, leave or empty.
const CALLER_ATTRIBUTE: &str = "ticket";
/// See [`CALLER_ATTRIBUTE`].
const CALLER_ATTRIBUTE_VALUE: &str = "t-7";

/// The one message the dialog hook returns on every turn of the first rule.
const HOOK_PROMPT: &str = "Say the voucher code again, please.";

/// The version of the request-response the alias asks the function to be invoked
/// with (`LambdaCodeHook$codeHookInterfaceVersion`, len 1..5).
const CODE_HOOK_INTERFACE_VERSION: &str = "1.0";

/// The locale's FALLBACK intent — "the intent used when it can't determine
/// another intent to invoke" — which is the intent a turn falls to once the dialog
/// it was conducting can no longer be carried.
const FALLBACK_INTENT: &str = "FallbackIntent";

/// The log group the alias is pointed at, and the stream-name prefix it configures.
const LOG_GROUP: &str = "/aws/lex/redeem-bot";
/// See [`LOG_GROUP`].
const LOG_PREFIX: &str = "redeem-logs";

/// How long a wait for something another service's CLOCK owes keeps looking, and
/// how often it looks again. Generous: every transition waited for here is due in
/// well under a second, and each loop ends as soon as the condition holds.
const BUDGET: Duration = Duration::from_secs(120);
/// See [`BUDGET`].
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The handler both rules run.
///
/// Its FULFILMENT pass echoes the slot value it was handed into the one message it
/// returns, which is how rule 2 reads what the function was given; its DIALOG pass
/// answers with one message and the session-attribute treatment the turn's own
/// request attribute asked for, and hands the step back to Amazon Lex V2 for a turn
/// that asked for no treatment at all.
const HANDLER_SOURCE: &str = r#"
def handler(event, context):
    state = event["sessionState"]
    intent = state["intent"]
    requested = event.get("requestAttributes") or {}
    if event["invocationSource"] == "FulfillmentCodeHook":
        entry = (intent.get("slots") or {}).get("Voucher") or {}
        said = (entry.get("value") or {}).get("interpretedValue") or "nothing"
        return {
            "sessionState": {
                "dialogAction": {"type": "Close"},
                "intent": {"name": intent["name"], "state": "Fulfilled"},
            },
            "messages": [
                {"contentType": "PlainText", "content": "Voucher " + said + " redeemed."}
            ],
        }
    treatment = requested.get("attrs")
    if treatment is None:
        return {
            "sessionState": {
                "dialogAction": {"type": "Delegate"},
                "intent": {"name": intent["name"]},
            },
        }
    reply = {
        "dialogAction": {"type": "ElicitSlot", "slotToElicit": "Voucher"},
        "intent": {"name": intent["name"], "state": "InProgress"},
    }
    if treatment == "replace":
        reply["sessionAttributes"] = {"seen": "1"}
    elif treatment == "erase":
        reply["sessionAttributes"] = {}
    return {
        "sessionState": reply,
        "messages": [
            {"contentType": "PlainText", "content": "Say the voucher code again, please."}
        ],
    }
"#;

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

/// One `awsJson1_1` operation of CloudWatch Logs, answering its status and parsed
/// body.
async fn logs(router: &MultiServiceRouter, target: &str, request: &Value) -> (u16, Value) {
    let (status, body) = send(
        router,
        "logs",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("Logs_20140328.{target}")),
        ],
        request.to_string().into_bytes(),
    )
    .await;
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create the log group the alias is pointed at and answer the ARN CloudWatch Logs
/// reports for it — the ARN a client would copy into the setting, read off that
/// service rather than written out here.
async fn created_log_group(router: &MultiServiceRouter) -> String {
    let (status, body) = logs(router, "CreateLogGroup", &json!({"logGroupName": LOG_GROUP})).await;
    assert_eq!(
        status, 200,
        "setup CreateLogGroup: expected HTTP 200, got {status} with {body}"
    );
    let (status, described) = logs(
        router,
        "DescribeLogGroups",
        &json!({"logGroupNamePrefix": LOG_GROUP}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup DescribeLogGroups: expected HTTP 200, got {status} with {described}"
    );
    let group = &described["logGroups"][0];
    group["logGroupArn"]
        .as_str()
        .or_else(|| group["arn"].as_str())
        .unwrap_or_else(|| panic!("setup: the created group must report its ARN, got {described}"))
        .to_string()
}

/// A bot whose `en_US` locale declares [`INTENT`] with one obfuscated slot, both
/// code hooks enabled, built and published, addressed through an alias that names
/// the function and the log destination.
struct Fixture {
    bot_id: String,
    bot_alias_id: String,
}

impl Fixture {
    async fn create(
        router: &MultiServiceRouter,
        lambda_arn: &str,
        log_group_arn: &str,
    ) -> Self {
        let created = lex_ok(
            router,
            "CreateBot",
            "PUT",
            "/bots",
            &json!({
                "botName": "RedeemBot",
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

        let intents = format!("{locales}/{LOCALE}/intents");
        let authored = json!({
            "intentName": INTENT,
            "sampleUtterances": [{"utterance": UTTERANCE}],
            "dialogCodeHook": {"enabled": true},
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
                "obfuscationSetting": {"obfuscationSettingType": DEFAULT_OBFUSCATION},
                "valueElicitationSetting": {
                    "slotConstraint": "Required",
                    "promptSpecification": {
                        "messageGroups": [
                            {"message": {"plainTextMessage": {"value": PROMPT}}},
                        ],
                        "maxRetries": MAX_RETRIES,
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
            if answer.body["botLocaleStatus"].as_str() == Some("Built") || Instant::now() >= deadline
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
            &json!({"botVersionLocaleSpecification": {LOCALE: {"sourceBotVersion": DRAFT}}})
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
                "conversationLogSettings": {
                    "textLogSettings": [{
                        "enabled": true,
                        "destination": {
                            "cloudWatch": {
                                "cloudWatchLogGroupArn": log_group_arn,
                                "logPrefix": LOG_PREFIX,
                            },
                        },
                    }],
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

/// One turn of the conversation `session_id`, with the request attributes that
/// steer the handler and the dialog state the caller carries.
async fn turn(
    router: &MultiServiceRouter,
    fixture: &Fixture,
    session_id: &str,
    case: &str,
    text: &str,
    request_attributes: Value,
    session_state: Option<Value>,
) -> Value {
    let mut body = json!({"text": text, "requestAttributes": request_attributes});
    if let Some(state) = session_state {
        body["sessionState"] = state;
    }
    let answer = dispatch(
        router,
        "POST",
        &format!("{}/text", fixture.session_path(session_id)),
        &body.to_string(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the turn must be served, got {} {:?}: {}",
        answer.status, answer.error_code, answer.raw_body
    );
    answer.body
}

/// The contents of the messages a turn answered with.
fn contents(turn: &Value) -> Vec<String> {
    turn["messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|message| message["content"].as_str().map(str::to_string))
        .collect()
}

/// RULES 1 and 2: the one message a dialog hook returns is what the turn says,
/// whatever the same reply does with the session attributes — on every turn of a
/// dialog the function conducts, well past the retries the slot's own prompt
/// allows, since none of those turns sent that prompt. The attribute map follows
/// its own rule beside it.
#[tokio::test]
async fn a_dialog_hook_reply_is_played_whatever_it_does_with_the_session_attributes() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-reply-messages",
        HANDLER_SOURCE,
    )
    .await;
    let log_group_arn = created_log_group(&router).await;
    let fixture = Fixture::create(&router, &function, &log_group_arn).await;

    // (case, what the user said on the turn, the treatment the reply gives the
    // session attributes, the keys the session's map must then hold)
    let rows: [(&str, &str, &str, &[&str]); 4] = [
        (
            "a reply that hands back a map of its own",
            UTTERANCE,
            TREATMENT_REPLACE,
            &[HOOK_ATTRIBUTE],
        ),
        (
            "a reply that carries no map at all",
            NO_VALUE_ANSWER,
            TREATMENT_OMIT,
            &[HOOK_ATTRIBUTE],
        ),
        (
            "a reply that hands back the empty map",
            NO_VALUE_ANSWER,
            TREATMENT_ERASE,
            &[],
        ),
        (
            // Two turns past the retries the prompt allows: the function is
            // conducting the question, so there is no budget of the bot's being
            // spent and the dialog goes on.
            "a reply that hands a map back again, past the prompt's retries",
            NO_VALUE_ANSWER,
            TREATMENT_REPLACE,
            &[HOOK_ATTRIBUTE],
        ),
    ];
    // One conversation, so each row is answered by a hook running at a different
    // step of the same dialog: the opening turn and the ones that follow it.
    let session = "reply-messages";
    let mut supplied = Some(json!({
        "sessionAttributes": {CALLER_ATTRIBUTE: CALLER_ATTRIBUTE_VALUE},
    }));
    for (case, said, treatment, due) in rows {
        let answered = turn(
            &router,
            &fixture,
            session,
            case,
            said,
            json!({TREATMENT_ATTRIBUTE: treatment}),
            supplied.take(),
        )
        .await;
        assert_eq!(
            contents(&answered),
            vec![HOOK_PROMPT.to_string()],
            "case {case:?}: the reply's own message is what the turn says, got {answered}"
        );
        let mut held: Vec<String> = answered["sessionState"]["sessionAttributes"]
            .as_object()
            .unwrap_or_else(|| {
                panic!("case {case:?}: every turn reports the session's attribute map, got {answered}")
            })
            .keys()
            .cloned()
            .collect();
        held.sort();
        assert_eq!(
            held,
            due.iter().map(|key| (*key).to_string()).collect::<Vec<String>>(),
            "case {case:?}: expected the session to hold {due:?} after the reply, got \
             {answered}"
        );
    }
}

/// RULE 2, the other way round: the asks the BOT makes with the slot's own prompt
/// DO spend its retries, so a dialog whose hook stays silent runs out of them and
/// ends — the budget is a bound on that prompt, not on the conversation.
#[tokio::test]
async fn the_bots_own_prompt_spends_the_retries_its_specification_allows() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-silent-hook",
        HANDLER_SOURCE,
    )
    .await;
    let log_group_arn = created_log_group(&router).await;
    let fixture = Fixture::create(&router, &function, &log_group_arn).await;
    let session = "silent-hook";

    // The hook is handed no treatment, so it delegates and says nothing: every
    // ask below is the BOT's own prompt.
    //
    // (case, what the user said, the messages due, the intent the turn ends on)
    let rows: [(&str, &str, &[&str], &str); 3] = [
        (
            "the opening turn, where the prompt is sent the first time",
            UTTERANCE,
            &[PROMPT],
            INTENT,
        ),
        (
            "the re-ask the prompt's one retry allows",
            NO_VALUE_ANSWER,
            &[PROMPT],
            INTENT,
        ),
        (
            // The prompt has been sent all it may, so the dialog it could not
            // carry ends: with nothing authored for a capture that failed, the
            // turn falls to the locale's fallback intent.
            "the answer past the prompt's retries",
            NO_VALUE_ANSWER,
            &[],
            FALLBACK_INTENT,
        ),
    ];
    for (case, said, due, intent) in rows {
        let answered = turn(&router, &fixture, session, case, said, json!({}), None).await;
        assert_eq!(
            (
                contents(&answered),
                answered["sessionState"]["intent"]["name"].as_str(),
            ),
            (
                due.iter().map(|text| (*text).to_string()).collect::<Vec<String>>(),
                Some(intent),
            ),
            "case {case:?}: expected {due:?} on intent {intent}, got {answered}"
        );
    }
}

/// The names of the streams the group holds, through CloudWatch Logs' own
/// `DescribeLogStreams`.
async fn stream_names(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = logs(
        router,
        "DescribeLogStreams",
        &json!({"logGroupName": LOG_GROUP}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["logStreams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
        .collect()
}

/// Every record one stream of the group holds, read through `GetLogEvents` and
/// parsed as the JSON documents the runtime delivered.
async fn records(router: &MultiServiceRouter, stream: &str) -> Vec<Value> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        &json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str())
        .filter_map(|message| serde_json::from_str::<Value>(message).ok())
        .collect()
}

/// Wait until the group holds at least `due` records, and answer them.
async fn delivered(router: &MultiServiceRouter, due: usize) -> Vec<Value> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let streams = stream_names(router).await;
        if let Some(stream) = streams.first() {
            let held = records(router, stream).await;
            if held.len() >= due {
                return held;
            }
        }
        assert!(
            Instant::now() < deadline,
            "expected {due} conversation log records in {LOG_GROUP}, whose streams are \
             {streams:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every place in `document` carrying `value`, as the path of the member that
/// carries it — a list entry reported as `[]`, so the paths of a record do not
/// depend on how many entries one of its lists holds.
fn carrying(document: &Value, value: &str, at: &str, found: &mut Vec<String>) {
    match document {
        Value::Object(members) => {
            for (name, member) in members {
                carrying(member, value, &format!("{at}.{name}"), found);
            }
        }
        Value::Array(elements) => {
            for element in elements {
                carrying(element, value, &format!("{at}[]"), found);
            }
        }
        Value::String(text) if text.contains(value) => found.push(at.to_string()),
        _ => {}
    }
}

/// RULE 3: the record of a turn carries the messages the bot sent, so the text a
/// code hook wrote from an obfuscated slot's value is the ONE place that value
/// appears in clear — the dialog state and the transcript are masked.
#[tokio::test]
async fn a_logged_turn_carries_the_messages_the_hook_wrote_with_the_slot_masked() {
    let router = build_router();
    let function = crate::lexv2_runtime_code_hook_refusals::create_granted_function(
        &router,
        "lex-logged-messages",
        HANDLER_SOURCE,
    )
    .await;
    let log_group_arn = created_log_group(&router).await;
    let fixture = Fixture::create(&router, &function, &log_group_arn).await;
    let session = "logged-messages";

    // The opening turn: the hook delegates, so the bot asks for the slot with its
    // own prompt.
    let case = "the opening turn";
    let opened = turn(&router, &fixture, session, case, UTTERANCE, json!({}), None).await;
    assert_eq!(
        contents(&opened),
        vec![PROMPT.to_string()],
        "case {case:?}: the delegated opening turn asks the slot's own prompt, got {opened}"
    );

    // The turn that answers it: the slot is captured, the dialog reaches its
    // fulfilment, and the function echoes the value it was handed.
    let case = "the turn whose fulfilment echoes the slot value";
    let answered = turn(
        &router,
        &fixture,
        session,
        case,
        SECRET_ANSWER,
        json!({}),
        None,
    )
    .await;
    let echoed = format!("Voucher {SECRET_ANSWER} redeemed.");
    assert_eq!(
        contents(&answered),
        vec![echoed.clone()],
        "case {case:?}: the code hook is handed the obfuscated slot's value in CLEAR, so \
         the text it wrote carries it, got {answered}"
    );

    // The RECORD of that turn: the messages are there, in clear, and they are the
    // only place the value appears — the slot the bot marked is masked wherever
    // the record reports it, the words said for it included.
    let held = delivered(&router, 2).await;
    let record = &held[1];
    let masked = format!("{{{SLOT}}}");
    assert_eq!(
        (
            record["messages"][0]["content"].as_str(),
            record["sessionState"]["intent"]["slots"][SLOT]["value"]["interpretedValue"].as_str(),
            record["inputTranscript"].as_str(),
        ),
        (
            Some(echoed.as_str()),
            Some(masked.as_str()),
            Some(masked.as_str()),
        ),
        "case {case:?}: the record must carry the turn's messages as they were sent, with \
         the obfuscated slot's value and the words said for it masked, got {record}"
    );
    let mut found: Vec<String> = Vec::new();
    carrying(record, SECRET_ANSWER, "", &mut found);
    found.sort();
    found.dedup();
    assert_eq!(
        found,
        vec![".messages[].content".to_string()],
        "case {case:?}: the only member of the record carrying the value in clear is the \
         text the hook wrote, got {record}"
    );

    // And the record of the OPENING turn carries the bot's own prompt, so the
    // member is the turn's messages and not the hook's alone.
    assert_eq!(
        held[0]["messages"][0]["content"].as_str(),
        Some(PROMPT),
        "the record of a turn the bot itself spoke on carries that message, got {}",
        held[0]
    );
}
