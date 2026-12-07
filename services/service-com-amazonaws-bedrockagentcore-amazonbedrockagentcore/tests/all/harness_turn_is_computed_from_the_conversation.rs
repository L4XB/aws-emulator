// SPDX-License-Identifier: CC0-1.0

//! What a served `InvokeHarness` turn is composed FROM, driven end to end over the two
//! components one invocation spans: the AgentCore CONTROL plane holds the harness, and this
//! plane's `InvokeHarness` runs the agent loop and frames what it served.
//!
//! THE RULES, read off the model (`smithy_query(query="operation",
//! operation="InvokeHarness")` and `smithy_query(query="shape",
//! shape="InvokeHarnessStreamOutput,HarnessContentBlockStart,HarnessContentBlockDelta,\
//! HarnessToolUseBlockStart,HarnessToolResultBlockStart,HarnessToolUseStatus,\
//! HarnessStopReason")`) rather than off any one recorded invocation:
//!
//! 1. A TURN IS DERIVED FROM THE CONVERSATION IT IS GIVEN. The assistant text a turn serves
//!    states what this emulator computed from the conversation in front of the loop — the
//!    value of the arithmetic the instruction asks for, evaluated by a real expression
//!    engine — so two invocations that differ in their operands differ in their answer. No
//!    language model runs in this emulator, so the turn also says so; what the rule forbids
//!    is a text that is the same whatever was asked.
//! 2. THE TOOLS ON OFFER ARE THE INVOCATION'S OWN WHEN IT DECLARES ANY.
//!    `InvokeHarnessRequest$tools` "overrides the harness default", so a turn that needs a
//!    tool requests one of the invocation's declared tools — the first the invocation allows
//!    — under a minted `toolUseId` inside `HarnessToolUseId`'s own pattern, with the
//!    arguments its declared schema describes, and the message ends on `tool_use`. The
//!    stored harness's tools are offered only to an invocation that declares none.
//! 3. A RESULT THE CALLER RETURNS IS REPORTED BACK. The turn whose conversation carries
//!    `toolResult` blocks opens one tool-result block per result, under the `toolUseId` it
//!    answers and with the status the call ended in, and then answers in text — which is
//!    what closes the round trip a request that STOOD opened.
//! 4. `maxIterations` BOUNDS THE LOOP. It overrides the harness default, and an invocation
//!    that allows one iteration gets one assistant message where the same invocation
//!    allowing two gets the second.
//! 5. A TOOL REQUEST STANDING IN THE FINAL MESSAGE IS REFUSED. A `toolUse` block is a
//!    question put to the caller, so one standing in the message the loop is asked to go on
//!    from is refused on the stream the invocation opened — the modelled
//!    `runtimeClientError` member, framed as the exception it is — while a request in an
//!    earlier message is the loop's own from a previous turn.
//!
//! The rows span what each rule generalises over: the operator, the magnitude and the form
//! of the operands and the prose around them; how many tools are declared, which of them the
//! invocation allows, and whether they are the invocation's or the harness's; how many
//! results are returned and what status each carries; and the iteration ceiling in force.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness_lambda_hooks::{
    call, create_function, create_harness as create_hooked_harness, decode_frames, event_kinds,
    hook, label, lambda_target, registered_tool_of, router, send, stop_reasons, Frame,
    EVENT_STREAM, ROLE_ARN, STOP_END_TURN, STOP_TOOL_RESULT, STOP_TOOL_USE,
};

/// The model every harness here is configured with: an Amazon Bedrock model, the one
/// provider this emulator serves in process.
const MODEL_ID: &str = "amazon.nova-pro-v1:0";

/// The session every invocation runs in: `SessionId` is `@length(33..100)` with
/// `@pattern(^[a-zA-Z0-9][a-zA-Z0-9-_]*$)`.
const SESSION: &str = "harness-turn-answer-session-00000001";

/// `HarnessToolUseStatus` for a call that produced the tool's own result.
const STATUS_SUCCESS: &str = "success";

/// See [`STATUS_SUCCESS`]: the other member of the same enum.
const STATUS_ERROR: &str = "error";

/// Create a harness configured with `tools` when the row declares any, and answer its
/// `harnessArn`.
async fn create_harness(router: &MultiServiceRouter, name: &str, tools: Option<Value>) -> String {
    let mut body = json!({
        "harnessName": name,
        "executionRoleArn": ROLE_ARN,
        "model": {"bedrockModelConfig": {"modelId": MODEL_ID}},
    });
    if let (Some(members), Some(tools)) = (body.as_object_mut(), tools) {
        members.insert("tools".to_string(), tools);
    }
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/harnesses",
        Some(body),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected HTTP 201 from CreateHarness, got {status} ({created})"
    );
    created["harness"]["arn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("setup {name:?}: the create reports the harness ARN, got {created}")
        })
        .to_string()
}

/// `InvokeHarness` with the request body `body`, answering the status, the media type and
/// the body as they arrived.
async fn invoke_raw(
    router: &MultiServiceRouter,
    harness_arn: &str,
    body: Value,
) -> (u16, String, Vec<u8>) {
    let uri = format!("/harnesses/invoke?harnessArn={}", label(harness_arn));
    send(
        router,
        "bedrock-agentcore",
        "POST",
        &uri,
        &[("X-Amzn-Bedrock-AgentCore-Runtime-Session-Id", SESSION)],
        Some(body),
    )
    .await
}

/// `InvokeHarness` with the request body `body`, answering the frames of the stream it
/// served.
async fn invoke(
    router: &MultiServiceRouter,
    case: &str,
    harness_arn: &str,
    body: Value,
) -> Vec<Frame> {
    let (status, media, raw) = invoke_raw(router, harness_arn, body).await;
    assert_eq!(
        (status, media.as_str()),
        (200, EVENT_STREAM),
        "case {case:?}: expected an event-stream answer from InvokeHarness, got {status} \
         ({media:?}) with {:?}",
        String::from_utf8_lossy(&raw)
    );
    decode_frames(case, &raw)
}

/// The `(:message-type, :event-type or :exception-type, payload)` of every frame of `body`,
/// read the way an SDK's event-stream decoder reads them — which is what tells an in-band
/// EXCEPTION apart from an event of the turn.
fn frame_kinds(case: &str, body: &[u8]) -> Vec<(String, String, Value)> {
    let mut buffer = ::bytes::Bytes::copy_from_slice(body);
    let mut kinds = Vec::new();
    while !buffer.is_empty() {
        let message = ::aws_smithy_eventstream::frame::read_message_from(&mut buffer)
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the body must decode as event-stream frames: {error}")
            });
        let header = |name: &str| {
            message
                .headers()
                .iter()
                .find(|header| header.name().as_str() == name)
                .map(|header| match header.value() {
                    ::aws_smithy_types::event_stream::HeaderValue::String(value) => {
                        value.as_str().to_string()
                    }
                    other => format!("{other:?}"),
                })
        };
        let message_type = header(":message-type").unwrap_or_default();
        let member = header(":event-type")
            .or_else(|| header(":exception-type"))
            .unwrap_or_default();
        let payload: Value = serde_json::from_slice(message.payload()).unwrap_or(Value::Null);
        kinds.push((message_type, member, payload));
    }
    kinds
}

/// One user turn stating `instruction`.
fn said(instruction: &str) -> Value {
    json!([{"role": "user", "content": [{"text": instruction}]}])
}

/// An inline-function tool an invocation declares: the kind, the name and the schema its
/// input takes (`HarnessInlineFunctionConfig$description` and `$inputSchema` are both
/// `@required`).
fn declared_tool(name: &str) -> Value {
    json!({
        "type": "inline_function",
        "name": name,
        "config": {"inlineFunction": {
            "description": format!("look up {name}"),
            "inputSchema": {
                "type": "object",
                "properties": {"tracking_code": {"type": "string"}},
                "required": ["tracking_code"],
            },
        }},
    })
}

/// The assistant TEXT the stream carried, in the order its deltas arrived.
fn streamed_text(frames: &[Frame]) -> String {
    frames
        .iter()
        .filter(|(event_type, _)| event_type == "contentBlockDelta")
        .filter_map(|(_, payload)| payload["delta"]["text"].as_str())
        .collect::<Vec<&str>>()
        .join("")
}

/// The `(name, toolUseId, contentBlockIndex)` of every tool REQUEST the stream opened.
fn tool_use_starts(frames: &[Frame]) -> Vec<(String, String, i64)> {
    frames
        .iter()
        .filter(|(event_type, payload)| {
            event_type == "contentBlockStart" && !payload["start"]["toolUse"].is_null()
        })
        .map(|(_, payload)| {
            let member = |name: &str| {
                payload["start"]["toolUse"][name]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            };
            (
                member("name"),
                member("toolUseId"),
                payload["contentBlockIndex"].as_i64().unwrap_or(-1),
            )
        })
        .collect()
}

/// The `(toolUseId, status)` of every tool RESULT block the stream opened, in order.
fn tool_result_starts(frames: &[Frame]) -> Vec<(String, String)> {
    frames
        .iter()
        .filter(|(event_type, payload)| {
            event_type == "contentBlockStart" && !payload["start"]["toolResult"].is_null()
        })
        .map(|(_, payload)| {
            let member = |name: &str| {
                payload["start"]["toolResult"][name]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            };
            (member("toolUseId"), member("status"))
        })
        .collect()
}

/// The tool-use input deltas the stream carried on `index`, concatenated — which is what a
/// client parses the call's arguments out of.
fn tool_use_input(frames: &[Frame], index: i64) -> String {
    frames
        .iter()
        .filter(|(event_type, payload)| {
            event_type == "contentBlockDelta"
                && payload["contentBlockIndex"].as_i64() == Some(index)
        })
        .filter_map(|(_, payload)| payload["delta"]["toolUse"]["input"].as_str())
        .collect::<Vec<&str>>()
        .join("")
}

/// Whether `text` carries `number` as a WHOLE number: present, and not glued to further
/// digits on either side.
fn carries_whole_number(text: &str, number: &str) -> bool {
    text.match_indices(number).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + number.len()..].chars().next();
        before.is_none_or(|digit| !digit.is_ascii_digit())
            && after.is_none_or(|digit| !digit.is_ascii_digit())
    })
}

/// RULE 1: the text a turn serves states the value this emulator computed from the
/// conversation, whatever the operator, the operands and the prose around them are.
#[tokio::test]
async fn the_turn_states_the_value_computed_from_the_conversation() {
    let router = router();
    let harness = create_harness(&router, "computed", None).await;

    // One row per thing the rule generalises over: the operator, the magnitude and the form
    // of the operands, the grouping, and the prose the arithmetic sits in.
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "an addition the instruction ends with a full stop",
            "Compute 4093 + 5724. Reply with ONLY the resulting integer digits.",
            "9817",
        ),
        (
            "another addition, over operands nothing else in this suite uses",
            "Compute 12 + 30 and reply with only the digits.",
            "42",
        ),
        (
            "an addition with no spaces around the operator",
            "What is 37+50? Digits only.",
            "87",
        ),
        (
            "a subtraction",
            "Compute 10318 - 501. Reply with ONLY the digits.",
            "9817",
        ),
        (
            "a multiplication of large operands",
            "Compute 123456 * 654321 and reply with the digits.",
            "80779853376",
        ),
        (
            "a grouped expression",
            "Compute (7 + 3) * 6. Digits only, please.",
            "60",
        ),
        (
            "an expression over decimals",
            "Compute 2.5 * 4 and reply with the number.",
            "10",
        ),
        (
            "an exponentiation",
            "Compute 2 ^ 10. Reply with ONLY the digits.",
            "1024",
        ),
    ];
    for (case, instruction, answer) in rows {
        let frames = invoke(
            &router,
            case,
            &harness,
            json!({"messages": said(instruction)}),
        )
        .await;
        let text = streamed_text(&frames);
        let kinds = event_kinds(&frames);
        assert!(
            carries_whole_number(&text, answer),
            "case {case:?}: expected the streamed text to carry the computed value {answer:?} \
             as a whole number, got {text:?}"
        );
        assert!(
            tool_use_starts(&frames).is_empty(),
            "case {case:?}: expected a turn that can answer out of the conversation to ask \
             for no tool, got the event kinds {kinds:?}"
        );
        assert_eq!(
            stop_reasons(&frames),
            vec![STOP_END_TURN.to_string()],
            "case {case:?}: expected the turn to end on {STOP_END_TURN}, got the event kinds \
             {kinds:?}"
        );
    }
}

/// RULE 1, the other half: the text is DERIVED from the conversation, so two invocations of
/// the one harness that differ only in their operands differ in the text they serve — which
/// a text decided before the request was read could not do.
#[tokio::test]
async fn two_conversations_that_differ_are_answered_differently() {
    let router = router();
    let harness = create_harness(&router, "derived", None).await;
    let answer_for = |text: &str| text.to_string();
    let first = invoke(
        &router,
        "the first pair of operands",
        &harness,
        json!({"messages": said("Compute 601 + 24. Reply with ONLY the digits.")}),
    )
    .await;
    let second = invoke(
        &router,
        "the second pair of operands",
        &harness,
        json!({"messages": said("Compute 602 + 24. Reply with ONLY the digits.")}),
    )
    .await;
    let (first_text, second_text) = (
        answer_for(&streamed_text(&first)),
        answer_for(&streamed_text(&second)),
    );
    assert!(
        carries_whole_number(&first_text, "625") && carries_whole_number(&second_text, "626"),
        "case \"two conversations differing only in their operands\": expected each turn to \
         carry its own value, got {first_text:?} and {second_text:?}"
    );
    assert_ne!(
        first_text, second_text,
        "case \"two conversations differing only in their operands\": expected the text to be \
         derived from the conversation, got the same answer twice"
    );
}

/// RULE 2: the tools the INVOCATION declares are the ones its turn may request, narrowed by
/// the `allowedTools` in force, and they override the harness's own.
#[tokio::test]
async fn the_invocations_own_tools_are_what_its_turn_requests() {
    let router = router();
    // The harness offers `station_code`, so a request for anything else can only have come
    // from the invocation's own declaration.
    let harness = create_harness(
        &router,
        "offered",
        Some(json!([registered_tool_of("inline_function", "station_code")])),
    )
    .await;
    let instruction = "look up parcel PK-4821 and report its weight";

    // One row per thing the rule generalises over: how many tools the invocation declares,
    // which of them it allows, and whether it declares any at all.
    /// One row: the case, the tools the invocation declares, the narrowing it applies and
    /// the tool its turn is expected to request.
    type ToolRow = (
        &'static str,
        Option<Value>,
        Option<Value>,
        Option<&'static str>,
    );
    let rows: Vec<ToolRow> = vec![
        (
            "one tool declared on the invocation",
            Some(json!([declared_tool("parcel_weight")])),
            None,
            Some("parcel_weight"),
        ),
        (
            "two tools declared, nothing narrowed",
            Some(json!([
                declared_tool("parcel_weight"),
                declared_tool("parcel_route")
            ])),
            None,
            Some("parcel_weight"),
        ),
        (
            "two tools declared, narrowed to the second",
            Some(json!([
                declared_tool("parcel_weight"),
                declared_tool("parcel_route")
            ])),
            Some(json!(["parcel_route"])),
            Some("parcel_route"),
        ),
        (
            "a tool of another kind declared",
            Some(json!([registered_tool_of("remote_mcp", "open_page")])),
            None,
            Some("open_page"),
        ),
        (
            "no tool declared, so the harness's own is offered",
            None,
            None,
            Some("station_code"),
        ),
        (
            "tools declared but none of them allowed",
            Some(json!([declared_tool("parcel_weight")])),
            Some(json!(["parcel_route"])),
            None,
        ),
    ];
    for (case, tools, allowed, expected) in rows {
        let mut body = json!({"messages": said(instruction)});
        if let Some(members) = body.as_object_mut() {
            if let Some(tools) = tools {
                members.insert("tools".to_string(), tools);
            }
            if let Some(allowed) = allowed {
                members.insert("allowedTools".to_string(), allowed);
            }
        }
        let frames = invoke(&router, case, &harness, body).await;
        let kinds = event_kinds(&frames);
        let requested = tool_use_starts(&frames);
        assert_eq!(
            requested
                .iter()
                .map(|(name, _, _)| name.as_str())
                .collect::<Vec<&str>>(),
            expected.map_or_else(Vec::new, |name| vec![name]),
            "case {case:?}: expected the turn to request {expected:?}, got {requested:?} from \
             the event kinds {kinds:?}"
        );
        let Some((_, tool_use_id, index)) = requested.first() else {
            assert_eq!(
                stop_reasons(&frames),
                vec![STOP_END_TURN.to_string()],
                "case {case:?}: expected a turn with no tool to answer in text, got the event \
                 kinds {kinds:?}"
            );
            continue;
        };
        // `HarnessToolUseId` is `@length(1..64)` with `@pattern(^[a-zA-Z0-9_-]+$)`.
        assert!(
            (1..=64).contains(&tool_use_id.chars().count())
                && tool_use_id
                    .chars()
                    .all(|held| held.is_ascii_alphanumeric() || held == '_' || held == '-'),
            "case {case:?}: expected a minted toolUseId inside HarnessToolUseId's pattern, \
             got {tool_use_id:?}"
        );
        // The input deltas of that block concatenate to the argument OBJECT a client passes
        // to the tool.
        let arguments = tool_use_input(&frames, *index);
        let parsed: Value = serde_json::from_str(&arguments).unwrap_or(Value::Null);
        assert!(
            parsed.is_object(),
            "case {case:?}: expected the toolUse input deltas to concatenate to a JSON \
             object, got {arguments:?}"
        );
        assert_eq!(
            stop_reasons(&frames),
            vec![STOP_TOOL_USE.to_string()],
            "case {case:?}: expected the message to end on {STOP_TOOL_USE}, got the event \
             kinds {kinds:?}"
        );
        assert!(
            kinds.contains(&"contentBlockStop".to_string()),
            "case {case:?}: expected the tool-use block to be closed, got the event kinds \
             {kinds:?}"
        );
    }
}

/// RULE 3: the turn whose conversation carries the results the caller produced reports one
/// block per result, under the id it answers and with the status that call ended in, and
/// then answers in text — closing the round trip the request that stood opened.
#[tokio::test]
async fn the_results_the_caller_returns_are_reported_back() {
    let router = router();
    let harness = create_harness(&router, "roundtrip", None).await;
    let instruction = "look up parcel PK-4821 and report its weight";
    // The request the first turn made, which the results below answer.
    let opened = invoke(
        &router,
        "the turn that requests the tool",
        &harness,
        json!({
            "messages": said(instruction),
            "tools": [declared_tool("parcel_weight")],
        }),
    )
    .await;
    let issued = tool_use_starts(&opened);
    let (requested_name, tool_use_id, _) = issued
        .first()
        .expect("the first turn requests the declared tool")
        .clone();
    assert_eq!(
        requested_name, "parcel_weight",
        "setup: expected the first turn to request the declared tool, got {issued:?}"
    );

    // One row per thing the rule generalises over: how many results the caller returns, what
    // each carries, and the status it reports.
    /// One row: the case, the results the caller returns, the blocks the stream is expected
    /// to open for them, and what the turn is expected to report of their content.
    type ResultRow = (&'static str, Value, Vec<(String, String)>, &'static str);
    let rows: Vec<ResultRow> = vec![
        (
            "one result, no status stated",
            json!([{"toolResult": {
                "toolUseId": tool_use_id,
                "content": [{"text": "4.25 kg"}],
            }}]),
            vec![(tool_use_id.clone(), STATUS_SUCCESS.to_string())],
            "4.25 kg",
        ),
        (
            "one result the caller reports an error for",
            json!([{"toolResult": {
                "toolUseId": tool_use_id,
                "content": [{"text": "no such parcel"}],
                "status": STATUS_ERROR,
            }}]),
            vec![(tool_use_id.clone(), STATUS_ERROR.to_string())],
            "no such parcel",
        ),
        (
            "two results in one message",
            json!([
                {"toolResult": {
                    "toolUseId": tool_use_id,
                    "content": [{"text": "4.25 kg"}],
                }},
                {"toolResult": {
                    "toolUseId": "tooluse-clientminted-0001",
                    "content": [{"json": {"route": "PDX"}}],
                }},
            ]),
            vec![
                (tool_use_id.clone(), STATUS_SUCCESS.to_string()),
                (
                    "tooluse-clientminted-0001".to_string(),
                    STATUS_SUCCESS.to_string(),
                ),
            ],
            "PDX",
        ),
    ];
    for (case, results, expected, reported) in rows {
        let frames = invoke(
            &router,
            case,
            &harness,
            json!({
                "messages": [
                    {"role": "user", "content": [{"text": instruction}]},
                    {"role": "assistant", "content": [{"toolUse": {
                        "name": "parcel_weight",
                        "toolUseId": tool_use_id,
                        "input": {"tracking_code": "PK-4821"},
                    }}]},
                    {"role": "user", "content": results},
                ],
                "tools": [declared_tool("parcel_weight")],
            }),
        )
        .await;
        let kinds = event_kinds(&frames);
        assert_eq!(
            tool_result_starts(&frames),
            expected,
            "case {case:?}: expected one block per returned result, under the id it answers, \
             got the event kinds {kinds:?}"
        );
        assert!(
            tool_use_starts(&frames).is_empty(),
            "case {case:?}: expected a turn handed its results to ask for no further tool, \
             got the event kinds {kinds:?}"
        );
        let text = streamed_text(&frames);
        assert!(
            text.contains(reported),
            "case {case:?}: expected the turn to report what the tool returned ({reported:?}), \
             got {text:?}"
        );
        assert_eq!(
            stop_reasons(&frames),
            vec![STOP_TOOL_RESULT.to_string(), STOP_END_TURN.to_string()],
            "case {case:?}: expected the results to be carried back before the turn answers, \
             got the event kinds {kinds:?}"
        );
    }
}

/// RULE: a conversation whose FINAL message carries a tool request is refused on the stream
/// the invocation opened — as the modelled `runtimeClientError` member, framed as the
/// exception it is — because a request standing there is a question put to the caller that
/// nothing can have answered. A request in an earlier message is the loop's own from a
/// previous turn, which the conversation goes on from.
#[tokio::test]
async fn a_tool_request_in_the_final_message_is_refused_in_the_stream() {
    let router = router();
    let harness = create_harness(&router, "incomplete", None).await;
    let instruction = "look up parcel PK-4821 and report its weight";
    let request = |id: &str| {
        json!({"role": "assistant", "content": [{"toolUse": {
            "name": "parcel_weight",
            "toolUseId": id,
            "input": {"tracking_code": "PK-4821"},
        }}]})
    };
    let result = |id: &str| {
        json!({"role": "user", "content": [{"toolResult": {
            "toolUseId": id,
            "content": [{"text": "4.25 kg"}],
        }}]})
    };

    // One row per shape the rule covers: a conversation ending on a request, a second
    // request standing after an answered one, and a conversation whose requests are all
    // answered.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a conversation ending on a tool request",
            json!([{"role": "user", "content": [{"text": instruction}]}, request("tooluse-a1")]),
            true,
        ),
        (
            "a second request standing after an answered one",
            json!([
                {"role": "user", "content": [{"text": instruction}]},
                request("tooluse-a1"),
                result("tooluse-a1"),
                request("tooluse-b2"),
            ]),
            true,
        ),
        (
            "a conversation that answers the request it carries",
            json!([
                {"role": "user", "content": [{"text": instruction}]},
                request("tooluse-a1"),
                result("tooluse-a1"),
            ]),
            false,
        ),
    ];
    for (case, messages, refused) in rows {
        let (status, media, raw) =
            invoke_raw(&router, &harness, json!({"messages": messages})).await;
        assert_eq!(
            (status, media.as_str()),
            (200, EVENT_STREAM),
            "case {case:?}: expected the invocation to be answered on its stream, got {status} \
             ({media:?}) with {:?}",
            String::from_utf8_lossy(&raw)
        );
        let frames = frame_kinds(case, &raw);
        let stated: Vec<(&str, &str)> = frames
            .iter()
            .filter(|(message_type, _, _)| message_type == "exception")
            .map(|(_, member, payload)| {
                (
                    member.as_str(),
                    payload["message"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        let kinds: Vec<(&str, &str)> = frames
            .iter()
            .map(|(message_type, member, _)| (message_type.as_str(), member.as_str()))
            .collect();
        let expected: Vec<(&str, &str)> = if refused {
            vec![(
                "runtimeClientError",
                "A toolUse content block is not permitted in the final message.",
            )]
        } else {
            Vec::new()
        };
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the stream to carry {expected:?}, got {stated:?} from the \
             frames {kinds:?}"
        );
    }
}

/// RULE 4: `maxIterations` bounds how many assistant messages one invocation serves, and the
/// invocation's own value overrides the harness default.
#[tokio::test]
async fn max_iterations_bounds_the_assistant_messages_one_invocation_serves() {
    let router = router();
    let denying = create_function(
        &router,
        "iterations-deny",
        "def handler(event, context):\n    return {\"decision\": \"deny\"}\n",
    )
    .await;
    let harness = create_hooked_harness(
        &router,
        "bounded",
        json!([hook("beforeToolCall", "guard", lambda_target(&denying, None))]),
        Some(json!([registered_tool_of("inline_function", "station_code")])),
    )
    .await;

    // One row per iteration ceiling in force: one iteration, two, and none at all.
    let rows: Vec<(&str, Option<i32>, Vec<&str>)> = vec![
        (
            "one iteration allowed",
            Some(1),
            vec![STOP_TOOL_USE, STOP_TOOL_RESULT],
        ),
        (
            "two iterations allowed",
            Some(2),
            vec![STOP_TOOL_USE, STOP_TOOL_RESULT, STOP_END_TURN],
        ),
        (
            "no ceiling at all",
            None,
            vec![STOP_TOOL_USE, STOP_TOOL_RESULT, STOP_END_TURN],
        ),
    ];
    for (case, iterations, stops) in rows {
        let mut body = json!({"messages": said("look up the code for the dock")});
        if let (Some(members), Some(iterations)) = (body.as_object_mut(), iterations) {
            members.insert("maxIterations".to_string(), json!(iterations));
        }
        let frames = invoke(&router, case, &harness, body).await;
        let kinds = event_kinds(&frames);
        assert_eq!(
            stop_reasons(&frames),
            stops
                .iter()
                .map(|stop| (*stop).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the loop to serve {stops:?}, got the event kinds {kinds:?}"
        );
    }
}
