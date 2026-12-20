// SPDX-License-Identifier: CC0-1.0

//! What a CONVERSATION may carry, end to end over the router: the media its
//! content blocks declare, and what one turn of it may hold.
//!
//! Two rules, each asserted over a SET of conversations rather than over the one
//! request that showed them:
//!
//! 1. **A media block's bytes have to BE the type the block declared.** A content
//!    block that carries media names the format those bytes are in — an image
//!    block's `format`, a document block's `format` — and the model reads the bytes
//!    themselves, so a block whose bytes announce another type is a model-side
//!    error of the turn the request asked for: `Converse` refuses it
//!    `400 ValidationException` naming both types it compared behind the Converse
//!    API's model-errors prefix, and `ConverseStream` — whose HTTP response has
//!    already begun, because an event stream opens before the model is reached —
//!    ends its stream with the `validationException` member of its own output
//!    union, with no content block, no `messageStop` and no metadata frame. It
//!    holds wherever the request carries media: a turn's own blocks, a
//!    `toolResult`'s, and the `system` blocks it opens with.
//! 2. **One turn carries either tool requests or tool results.** The messages
//!    appended under one `ConversationRole` without the other side speaking are one
//!    turn, and a turn that both asks for a tool and answers it is a conversation no
//!    model produced: both Converse surfaces refuse it naming that turn's own
//!    `content`. The same result under the other side is served, and its text
//!    reaches the turn's accounting.
//!
//! The rows differ along what the rules generalise over: the media KIND and its
//! declared format, where in the conversation the block sits, and where in the
//! message history the tool blocks sit. Every assertion names its case and the
//! actual value.

use serde_json::{json, Value};

use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;

use crate::bedrock_runtime_inference::{emulator, post_json, Call};
use crate::bedrock_runtime_streaming::{decode_stream, stream_exception};

/// A model both Converse surfaces serve.
const MODEL: &str = "amazon.nova-lite-v1:0";

/// The leading bytes of a real PNG: the signature that format publishes.
const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// The leading bytes of a real portable document.
const PDF: &[u8] = b"%PDF-1.7\n1 0 obj\n";

/// Plain text, which announces no binary format at all.
const TEXT: &[u8] = b"Release notes: the emulator persists every record.";

/// `bytes` as the wire carries a blob member.
fn blob(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// One conversation whose media the rule is read over.
struct MediaRow {
    case: &'static str,
    /// The `messages` the request carries.
    messages: Value,
    /// The refusal owed, or `None` for a conversation whose blocks all agree with
    /// their own declarations.
    refusal: Option<String>,
}

/// The sentence a mislabelled block earns, as the Converse API states a model-side
/// error of a turn it was asked to serve.
fn mismatch(detected: &str, declared: &str) -> String {
    state::context_window::model_errors_message(&state::media_type::mismatch_message(
        detected, declared,
    ))
}

/// A user turn carrying `blocks` beside a line of text.
fn turn(blocks: Value) -> Value {
    let mut content = vec![json!({"text": "What is in this attachment?"})];
    for block in blocks.as_array().into_iter().flatten() {
        content.push(block.clone());
    }
    json!([{ "role": "user", "content": content }])
}

/// The rows: the two media kinds, several declared formats each, a block nested in a
/// tool result, and the sound declarations the rule must not refuse.
fn media_rows() -> Vec<MediaRow> {
    vec![
        MediaRow {
            case: "a picture declared as another picture format",
            messages: turn(json!([
                {"image": {"format": "jpeg", "source": {"bytes": blob(&PNG)}}},
            ])),
            refusal: Some(mismatch("image/png", "image/jpeg")),
        },
        MediaRow {
            case: "a picture declared as the format it is",
            messages: turn(json!([
                {"image": {"format": "png", "source": {"bytes": blob(&PNG)}}},
            ])),
            refusal: None,
        },
        MediaRow {
            case: "text declared as a portable document",
            messages: turn(json!([
                {"document": {
                    "format": "pdf",
                    "name": "release notes",
                    "source": {"bytes": blob(TEXT)},
                }},
            ])),
            refusal: Some(mismatch("text/plain", "application/pdf")),
        },
        MediaRow {
            case: "a portable document declared as one",
            messages: turn(json!([
                {"document": {
                    "format": "pdf",
                    "name": "release notes",
                    "source": {"bytes": blob(PDF)},
                }},
            ])),
            refusal: None,
        },
        MediaRow {
            case: "text declared as a text document",
            messages: turn(json!([
                {"document": {
                    "format": "txt",
                    "name": "release notes",
                    "source": {"bytes": blob(TEXT)},
                }},
            ])),
            refusal: None,
        },
        MediaRow {
            case: "a picture declared as a spreadsheet",
            messages: turn(json!([
                {"document": {
                    "format": "xlsx",
                    "name": "figures",
                    "source": {"bytes": blob(&PNG)}
                }},
            ])),
            refusal: Some(mismatch(
                "image/png",
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            )),
        },
        MediaRow {
            case: "a mislabelled picture handed back in a tool result",
            messages: json!([
                {"role": "user", "content": [{"text": "Which station?"}]},
                {"role": "assistant", "content": [{"toolUse": {
                    "toolUseId": "tooluse-1",
                    "name": "find_station",
                    "input": {"city": "Lisbon"},
                }}]},
                {"role": "user", "content": [{"toolResult": {
                    "toolUseId": "tooluse-1",
                    "content": [{"image": {
                        "format": "webp",
                        "source": {"bytes": blob(&PNG)},
                    }}],
                }}]},
            ]),
            refusal: Some(mismatch("image/png", "image/webp")),
        },
        MediaRow {
            case: "a conversation carrying no media at all",
            messages: turn(json!([])),
            refusal: None,
        },
    ]
}

/// The `message` member of a modelled refusal.
fn message_of(call: &Call) -> String {
    call.json()["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// RULE 1, on the unary surface: a block whose bytes are not of the type it declared
/// is refused `400 ValidationException` naming both types, and a block whose bytes
/// agree with its declaration is served.
#[tokio::test]
async fn converse_reads_a_media_block_against_the_type_it_declared() {
    let router = emulator();
    for row in media_rows() {
        let case = row.case;
        let call = post_json(
            &router,
            &format!("/model/{MODEL}/converse"),
            &json!({ "messages": row.messages }),
        )
        .await;
        let Some(expected) = row.refusal else {
            assert_eq!(
                call.status,
                200,
                "case {case:?}: expected the turn to be served, got {} / {}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            continue;
        };
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected 400, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            call.error_code()
        );
        assert_eq!(
            message_of(&call),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message_of(&call)
        );
    }

    // The same rule over the SYSTEM blocks a request opens with, which carry one
    // media kind of their own: the image a `guardContent` block submits for the
    // guardrail to read.
    let case = "a mislabelled picture in the system blocks";
    let call = post_json(
        &router,
        &format!("/model/{MODEL}/converse"),
        &json!({
            "system": [
                {"text": "You are terse."},
                {"guardContent": {"image": {
                    "format": "jpeg",
                    "source": {"bytes": blob(&PNG)},
                }}},
            ],
            "messages": [{"role": "user", "content": [{"text": "Is this safe?"}]}],
        }),
    )
    .await;
    assert_eq!(
        call.status,
        400,
        "case {case:?}: expected 400, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    let expected = mismatch("image/png", "image/jpeg");
    assert_eq!(
        message_of(&call),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        message_of(&call)
    );
}

/// RULE 1, on the streaming surface: the same conversations, answered with the
/// `validationException` member of the operation's own output union inside an HTTP
/// 200 — the whole stream, with no delta, no `messageStop` and no metadata before
/// it — while a sound conversation streams its turn as usual.
#[tokio::test]
async fn converse_stream_ends_a_mislabelled_attachment_with_a_validation_event() {
    let router = emulator();
    for row in media_rows() {
        let case = row.case;
        let call = post_json(
            &router,
            &format!("/model/{MODEL}/converse-stream"),
            &json!({ "messages": row.messages }),
        )
        .await;
        assert_eq!(
            call.status,
            200,
            "case {case:?}: a model-side failure of a streamed turn keeps the transport \
             status, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        let frames = decode_stream(case, &call.body);
        let named: Vec<&str> = frames.iter().map(|(_, named, _)| named.as_str()).collect();
        let carried = stream_exception(&frames);
        let Some(expected) = row.refusal else {
            assert_eq!(
                carried, None,
                "case {case:?}: a sound conversation streams no exception, got {carried:?}"
            );
            assert!(
                named.contains(&"messageStop") && named.contains(&"metadata"),
                "case {case:?}: expected the turn's own frames, got {named:?}"
            );
            continue;
        };
        assert_eq!(
            carried,
            Some(("validationException".to_string(), expected.clone())),
            "case {case:?}: expected the stream to end with the validationException event \
             carrying {expected:?}, got {carried:?} in {named:?}"
        );
        assert_eq!(
            named,
            vec!["validationException"],
            "case {case:?}: expected that one frame to be the whole stream, got {named:?}"
        );
    }
}

/// One message history, and whether a turn of it both asks for a tool and answers
/// it.
struct TurnRow {
    case: &'static str,
    messages: Value,
    /// The index of the offending turn's first message, or `None` for a history
    /// every turn of which is sound.
    offending_turn: Option<usize>,
}

/// A tool configuration the histories below answer against.
fn tool_config() -> Value {
    json!({
        "tools": [{"toolSpec": {
            "name": "top_song",
            "description": "The song playing on a station.",
            "inputSchema": {"json": {
                "type": "object",
                "properties": {"sign": {"type": "string"}},
                "required": ["sign"],
            }},
        }}],
    })
}

/// The rows: the round trip as a client builds it, the result appended under the
/// side that ASKED (both as a second message of that turn and inside the one
/// message), and the histories the rule must not refuse.
fn turn_rows() -> Vec<TurnRow> {
    let question = json!({"role": "user", "content": [{"text": "What song is playing on WZPZ?"}]});
    let request = json!({"role": "assistant", "content": [{"toolUse": {
        "toolUseId": "tooluse-wzpz-1",
        "name": "top_song",
        "input": {"sign": "WZPZ"},
    }}]});
    let result = json!({"toolResult": {
        "toolUseId": "tooluse-wzpz-1",
        "content": [{"text": "Elemental Hotel by 8 Storey Hike"}],
    }});
    vec![
        TurnRow {
            case: "the result under the side that ran the tool",
            messages: json!([
                question,
                request,
                {"role": "user", "content": [result]},
            ]),
            offending_turn: None,
        },
        TurnRow {
            case: "the result appended under the side that asked",
            messages: json!([
                question,
                request,
                {"role": "assistant", "content": [result]},
            ]),
            offending_turn: Some(1),
        },
        TurnRow {
            case: "both blocks inside the one message",
            messages: json!([
                question,
                {"role": "assistant", "content": [
                    {"toolUse": {
                        "toolUseId": "tooluse-wzpz-1",
                        "name": "top_song",
                        "input": {"sign": "WZPZ"},
                    }},
                    result,
                ]},
            ]),
            offending_turn: Some(1),
        },
        TurnRow {
            case: "the request repeated in the turn it was asked in",
            messages: json!([
                question,
                request,
                {"role": "assistant", "content": [{"toolUse": {
                    "toolUseId": "tooluse-wzpz-2",
                    "name": "top_song",
                    "input": {"sign": "WKRP"},
                }}]},
                {"role": "user", "content": [result]},
            ]),
            offending_turn: None,
        },
        TurnRow {
            case: "a conversation carrying no tool block at all",
            messages: json!([question]),
            offending_turn: None,
        },
    ]
}

/// RULE 2: a turn that both asks for a tool and answers it is refused naming that
/// turn's own `content`, on BOTH Converse surfaces, and a history whose turns each
/// carry one of the two is served — with the tool result's own text reaching the
/// turn's accounting.
#[tokio::test]
async fn a_turn_may_not_both_request_tools_and_answer_them() {
    let router = emulator();
    for row in turn_rows() {
        let case = row.case;
        let body = json!({ "messages": row.messages, "toolConfig": tool_config() });
        for surface in ["converse", "converse-stream"] {
            let call = post_json(&router, &format!("/model/{MODEL}/{surface}"), &body).await;
            let Some(index) = row.offending_turn else {
                assert_eq!(
                    call.status,
                    200,
                    "case {case:?} on {surface}: expected the conversation to be served, \
                     got {} / {}",
                    call.status,
                    String::from_utf8_lossy(&call.body)
                );
                continue;
            };
            let expected =
                state::conversation_turns::same_turn_tool_blocks_message(index);
            assert_eq!(
                call.status,
                400,
                "case {case:?} on {surface}: expected 400, got {} / {}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            assert_eq!(
                call.error_code(),
                "ValidationException",
                "case {case:?} on {surface}: expected ValidationException, got {:?}",
                call.error_code()
            );
            assert_eq!(
                message_of(&call),
                expected,
                "case {case:?} on {surface}: expected {expected:?}, got {:?}",
                message_of(&call)
            );
        }
    }

    // The POSITIVE control the rule must not swallow: the served round trip counts
    // the tool result's own text, so the value a client sent back reached the turn.
    let question = json!({"role": "user", "content": [{"text": "What song is playing on WZPZ?"}]});
    let request = json!({"role": "assistant", "content": [{"toolUse": {
        "toolUseId": "tooluse-wzpz-1",
        "name": "top_song",
        "input": {"sign": "WZPZ"},
    }}]});
    let without = served_input_tokens(&router, json!([question.clone(), request.clone()])).await;
    let with = served_input_tokens(
        &router,
        json!([
            question,
            request,
            {"role": "user", "content": [{"toolResult": {
                "toolUseId": "tooluse-wzpz-1",
                "content": [{"text": "Elemental Hotel by 8 Storey Hike"}],
            }}]},
        ]),
    )
    .await;
    assert!(
        with > without,
        "case \"the served round trip\": expected the tool result's text to reach the turn's \
         input tokens, got {with} against {without}"
    );
}

/// The `usage.inputTokens` a served conversation reports, asserting it was served.
async fn served_input_tokens(
    router: &smithy_server_runtime::MultiServiceRouter,
    messages: Value,
) -> i64 {
    let call = post_json(
        router,
        &format!("/model/{MODEL}/converse"),
        &json!({ "messages": messages, "toolConfig": tool_config() }),
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "case \"the served round trip\": expected 200, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    call.json()["usage"]["inputTokens"]
        .as_i64()
        .unwrap_or_default()
}
