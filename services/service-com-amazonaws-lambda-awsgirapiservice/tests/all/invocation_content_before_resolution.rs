// SPDX-License-Identifier: CC0-1.0

//! WHEN an invocation's payload is judged against WHERE the function it names is resolved.
//!
//! RULE: the content of an invocation request — the event body it carries — is validated
//! before the `FunctionName` it names is resolved, so a body carrying no JSON is answered
//! with the modelled `InvalidRequestContentException` (client, 400) and its parse
//! diagnostic whether or not the named function exists; a body that IS JSON is handed on,
//! and the name that resolves to nothing is then the modelled `ResourceNotFoundException`
//! (404). It binds every entry point that takes an event: `Invoke`
//! (`POST /2015-03-31/functions/{FunctionName}/invocations`), `InvokeAsync`
//! (`POST /2014-11-13/functions/{FunctionName}/invoke-async`) and
//! `InvokeWithResponseStream`
//! (`POST /2021-11-15/functions/{FunctionName}/response-streaming-invocations`), each of
//! which models both errors.
//!
//! The rows span what the rule generalises over: which form the unresolvable target takes
//! (a bare name nothing was created under, that name carrying a version qualifier, a
//! partial ARN, a full function ARN, and a function that was created and then deleted), the
//! class of content fault (a bare word, a character no value starts with, a container left
//! open, a body of whitespace), and — as the control side of the same rule — a function
//! that DOES exist, which is refused for the same bodies and not refused for a body that is
//! JSON.
//!
//! The diagnostic itself (which token, which line and column) is the subject of
//! [`crate::invocation_refusal_diagnostics`]; what is asserted here is that the same
//! refusal is reached before resolution.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_active_function, json_call, package_bytes, router_on, send, Answer, ACCOUNT, REGION,
};

/// The modelled 400 a request body that is not JSON is refused with
/// (`smithy_query(query="operation", operation="Invoke")`: `InvalidRequestContentException`,
/// errorKind client, httpError 400).
const INVALID_REQUEST_CONTENT: &str = "InvalidRequestContentException";

/// The modelled 404 a `FunctionName` that resolves to nothing is refused with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The two fixed prefixes a payload-parse refusal carries: the request body, then the
/// payload inside it.
const PARSE_PREFIXES: &str =
    "Could not parse request body into json: Could not parse payload into json: ";

/// What the location clause names in place of the payload, which is the caller's and so
/// withheld.
const WITHHELD_SOURCE: &str =
    "REDACTED (`StreamReadFeature.INCLUDE_SOURCE_IN_LOCATION` disabled)";

/// The classes a JSON value may begin with, as a parse diagnostic lists them.
const VALUE_CLASSES: &str =
    "JSON String, Number, Array, Object or token 'null', 'true' or 'false'";

/// The function every row's control side is driven against: one that exists and is `Active`.
const PRESENT_FUNCTION: &str = "content-order-present";

/// The function that is created and then deleted, so a name that once resolved resolves to
/// nothing again.
const DELETED_FUNCTION: &str = "content-order-deleted";

/// The body of an answer, for a failure message.
fn body_text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// The `message` of a wire error, under either casing the JSON envelope uses.
fn message_of(answer: &Answer) -> String {
    if answer.body.is_empty() {
        return String::new();
    }
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| body_text(answer))
}

/// The wire error code of an answer, and the empty string for an answer carrying no body at
/// all — which is what a SERVED invocation answers and so is no error code.
fn code_of(answer: &Answer) -> String {
    if answer.body.is_empty() {
        return answer.header("x-amzn-errortype").unwrap_or_default();
    }
    answer.error_code()
}

/// Which entry point a row is driven through.
#[derive(Clone, Copy, Debug)]
enum EntryPoint {
    Invoke,
    InvokeAsync,
    InvokeWithResponseStream,
}

impl EntryPoint {
    /// The operation's name, stated in every assertion.
    fn name(self) -> &'static str {
        match self {
            Self::Invoke => "Invoke",
            Self::InvokeAsync => "InvokeAsync",
            Self::InvokeWithResponseStream => "InvokeWithResponseStream",
        }
    }

    /// The path this entry point is bound to for the target `reference`.
    fn uri(self, reference: &str) -> String {
        match self {
            Self::Invoke => format!("/2015-03-31/functions/{reference}/invocations"),
            Self::InvokeAsync => format!("/2014-11-13/functions/{reference}/invoke-async"),
            Self::InvokeWithResponseStream => {
                format!("/2021-11-15/functions/{reference}/response-streaming-invocations")
            }
        }
    }

    /// Invoke `reference` with the raw body `payload`.
    ///
    /// The synchronous entry points are driven as a DRY RUN where they admit one, so a row
    /// whose body is JSON validates and runs nothing — the rule under test is about which
    /// check is reached first, not about what a handler produces.
    async fn call(self, router: &MultiServiceRouter, reference: &str, payload: &[u8]) -> Answer {
        let headers: Vec<(&str, String)> = match self {
            Self::Invoke => vec![("x-amz-invocation-type", "DryRun".to_string())],
            _ => Vec::new(),
        };
        send(
            router,
            "POST",
            &self.uri(reference),
            "application/json",
            payload.to_vec(),
            &headers,
        )
        .await
    }
}

/// Every entry point that takes an event.
const ENTRY_POINTS: &[EntryPoint] = &[
    EntryPoint::Invoke,
    EntryPoint::InvokeAsync,
    EntryPoint::InvokeWithResponseStream,
];

/// One body the rule is asserted over: what a failing assertion calls it, the bytes, and the
/// diagnostic the refusal must carry after the two prefixes.
struct Body {
    case: &'static str,
    payload: &'static [u8],
    diagnostic: String,
}

/// The bodies that carry no JSON, one per class of fault a parse stops on.
fn bodies() -> Vec<Body> {
    vec![
        Body {
            case: "a bare word",
            payload: b"this",
            diagnostic: format!(
                "Unrecognized token 'this': was expecting ({VALUE_CLASSES})\n at [Source: \
                 {WITHHELD_SOURCE}; line: 1, column: 1]"
            ),
        },
        Body {
            case: "a bare word on the second line",
            payload: b"\n  nope",
            diagnostic: format!(
                "Unrecognized token 'nope': was expecting ({VALUE_CLASSES})\n at [Source: \
                 {WITHHELD_SOURCE}; line: 2, column: 3]"
            ),
        },
        Body {
            case: "a character no value starts with",
            payload: b"%",
            diagnostic: format!(
                "Unexpected character ('%' (code 37)): expected a valid value \
                 ({VALUE_CLASSES})\n at [Source: {WITHHELD_SOURCE}; line: 1, column: 1]"
            ),
        },
        Body {
            case: "an array left open",
            payload: b"[1",
            diagnostic: format!(
                "Unexpected end-of-input: expected close marker for Array (start marker at \
                 [Source: {WITHHELD_SOURCE}; line: 1, column: 1])\n at [Source: \
                 {WITHHELD_SOURCE}; line: 1, column: 3]"
            ),
        },
        Body {
            case: "whitespace and nothing else",
            payload: b" \n ",
            diagnostic: "No payload content found".to_string(),
        },
    ]
}

/// The targets a row addresses, each with whether this endpoint resolves it to a function.
fn targets() -> Vec<(&'static str, String, bool)> {
    vec![
        (
            "a bare name nothing was created under",
            "content-order-absent".to_string(),
            false,
        ),
        (
            "that name carrying a version qualifier",
            "content-order-absent:7".to_string(),
            false,
        ),
        (
            "a partial ARN of an absent function",
            format!("{ACCOUNT}:function:content-order-absent"),
            false,
        ),
        (
            "a full ARN of an absent function",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:content-order-absent"),
            false,
        ),
        (
            "a function that was created and then deleted",
            DELETED_FUNCTION.to_string(),
            false,
        ),
        (
            "a function that exists",
            PRESENT_FUNCTION.to_string(),
            true,
        ),
    ]
}

/// Assert `answered` is the modelled content refusal carrying `diagnostic`.
fn assert_content_refusal(case: &str, operation: &str, answered: &Answer, diagnostic: &str) {
    assert_eq!(
        (answered.status, code_of(answered)),
        (400, INVALID_REQUEST_CONTENT.to_string()),
        "case {case:?} ({operation}): expected 400 {INVALID_REQUEST_CONTENT}, got {} {}",
        answered.status,
        body_text(answered)
    );
    let expected = format!("{PARSE_PREFIXES}{diagnostic}");
    let reported = message_of(answered);
    assert_eq!(
        reported, expected,
        "case {case:?} ({operation}): expected the message {expected:?}, got {reported:?}"
    );
}

/// RULE: an invocation whose body carries no JSON is refused with the modelled content
/// error and its diagnostic before the function it names is resolved, so the refusal is the
/// same for a name that resolves to nothing as for one that resolves to a function.
#[tokio::test]
async fn a_body_that_is_not_json_is_refused_before_the_function_is_resolved() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_active_function(&router, &engine, PRESENT_FUNCTION, &package_bytes(48)).await;
    create_active_function(&router, &engine, DELETED_FUNCTION, &package_bytes(48)).await;
    let deleted = json_call(
        &router,
        "DELETE",
        &format!("/2015-03-31/functions/{DELETED_FUNCTION}"),
        &json!(null),
    )
    .await;
    assert_eq!(
        deleted.status,
        204,
        "setup: expected 204 from DeleteFunction, got {} {}",
        deleted.status,
        body_text(&deleted)
    );

    for (target, reference, resolves) in targets() {
        for body in bodies() {
            for entry in ENTRY_POINTS {
                let case = format!("{target}, {}", body.case);
                let answered = entry.call(&router, &reference, body.payload).await;
                assert_content_refusal(&case, entry.name(), &answered, &body.diagnostic);
            }
        }

        // The other side of the ordering: a body that IS JSON is handed on, so the name is
        // resolved and a name that resolves to nothing is then the modelled 404 — the
        // content check refuses nothing it should not, and swallows no resolution.
        for entry in ENTRY_POINTS {
            let answered = entry.call(&router, &reference, br#"{"event": 1}"#).await;
            if resolves {
                assert_ne!(
                    code_of(&answered),
                    INVALID_REQUEST_CONTENT.to_string(),
                    "case {target:?} ({}): a body that is JSON must not be refused as \
                     unparseable content, got {} {}",
                    entry.name(),
                    answered.status,
                    body_text(&answered)
                );
            } else {
                assert_eq!(
                    (answered.status, code_of(&answered)),
                    (404, RESOURCE_NOT_FOUND.to_string()),
                    "case {target:?} ({}): expected 404 {RESOURCE_NOT_FOUND} for a name that \
                     resolves to nothing, got {} {}",
                    entry.name(),
                    answered.status,
                    body_text(&answered)
                );
            }
        }
    }
}
