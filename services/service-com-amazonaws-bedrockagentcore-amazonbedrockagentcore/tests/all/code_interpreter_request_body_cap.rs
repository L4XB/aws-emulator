// SPDX-License-Identifier: CC0-1.0

//! How LARGE a request `InvokeCodeInterpreter` serves, read off the request's own length before
//! any tool runs.
//!
//! THE RULE: the tool-invocation endpoint reads a request body of up to
//! `MAX_TOOL_INVOCATION_BYTES` INCLUSIVE — a body of exactly that many bytes is served, and the
//! tool it names runs — while a body of one byte more is refused before any tool runs, with HTTP
//! 413 and the one sentence naming the limit it crossed, under the text media type and with no
//! modelled error shape anywhere in it (the layer ahead of the service refused the call, so the
//! service's own error envelope is not what a client reads).
//!
//! The rows span what the rule generalises over: a body at the bound, one byte past it, and one
//! far past it; and, for the bodies that are served, the tool the invocation names.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! with the body built to an exact byte count, so what is asserted is the length a client
//! actually sends.

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::code_interpreter_tools::{emulator, SYSTEM_INTERPRETER};

/// The largest body this endpoint serves, which is the service's own published cap and the
/// limit the refusal names.
const CAP: usize = agentcore::service::tool_invocation_size::MAX_TOOL_INVOCATION_BYTES;

/// The status a request past that cap is refused with.
const TOO_LARGE_STATUS: u16 = 413;

/// One tool invocation whose serialized body is EXACTLY `total` bytes: the invocation the row
/// means, padded inside the one string member it carries, so the byte count is the test's own
/// and not a function of how the document happens to be written.
fn invocation_of(total: usize, name: &str) -> String {
    let head = format!(r#"{{"name":"{name}","arguments":{{"language":"python","code":""#);
    let tail = r#""}}"#;
    let padding = total
        .checked_sub(head.len() + tail.len())
        .expect("the row asks for a body at least as long as the invocation around its padding");
    let mut body = String::with_capacity(total);
    body.push_str(&head);
    for _ in 0..padding {
        body.push('x');
    }
    body.push_str(tail);
    assert_eq!(
        body.len(),
        total,
        "the body this row sends must be exactly {total} bytes"
    );
    body
}

/// Dispatch one `InvokeCodeInterpreter` request carrying `body` verbatim, and answer
/// `(status, the body as text)`.
async fn invoke_with_body(
    router: &smithy_server_runtime::MultiServiceRouter,
    body: String,
) -> (u16, String, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com/code-interpreters/\
             {SYSTEM_INTERPRETER}/tools/invoke"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let text = String::from_utf8_lossy(response.body()).to_string();
    (status, media_type, text)
}

/// RULE: the invocation endpoint's body cap is INCLUSIVE — a body of exactly the cap is served
/// and a body past it is refused with the 413 naming that cap.
#[tokio::test]
async fn a_tool_invocation_body_at_the_cap_is_served_and_one_past_it_is_refused() {
    let (router, _engine) = emulator();

    // (case, how many bytes the body carries, whether the endpoint refuses it)
    let rows: [(&str, usize, bool); 4] = [
        ("a small body", 128, false),
        ("a body of exactly the cap", CAP, false),
        ("a body one byte past the cap", CAP + 1, true),
        ("a body far past the cap", CAP + 4_096, true),
    ];

    for (case, bytes, refused) in rows {
        let (status, media_type, text) =
            invoke_with_body(&router, invocation_of(bytes, "executeCode")).await;
        if refused {
            assert_eq!(
                status, TOO_LARGE_STATUS,
                "case {case:?}: expected HTTP {TOO_LARGE_STATUS}, got {status} with \
                 {:?}",
                text.get(..160)
            );
            assert_eq!(
                text,
                format!("HTTP content length exceeded {CAP} bytes."),
                "case {case:?}: expected the sentence naming the cap, got {text:?}"
            );
            assert!(
                !media_type.contains("json"),
                "case {case:?}: the refusal is the sentence itself rather than this service's \
                 error envelope, got {media_type:?}"
            );
        } else {
            assert_ne!(
                status, TOO_LARGE_STATUS,
                "case {case:?}: a body within the cap must reach the operation, got {status} \
                 with {:?}",
                text.get(..160)
            );
            assert!(
                !text.starts_with("HTTP content length exceeded"),
                "case {case:?}: a body within the cap carries no content-length refusal, got \
                 {text:?}"
            );
        }
    }
}
