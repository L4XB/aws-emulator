// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence this service refuses an oversize request in, with both size refusals it
//! owns driven in ONE table so neither sentence can be worded globally for the other's path.
//!
//! RULE: a size refusal states the ceiling that refused it, and WHICH ceiling that is follows
//! from the request rather than from how far over it was. An invocation that NAMES its
//! invocation type is held to the cap of the type it named and refused `413` naming the size
//! the request carried, that invocation type and that cap — `<size> byte payload is too large
//! for the <InvocationType> invocation type (limit <limit> bytes)` — because the cap is the
//! TYPE's, and switching type or splitting the payload is what gets the request under it. A
//! request that names no type chose no cap of a type, and every other request is held to the
//! request-size ceiling published for the OPERATION it addresses: that one is refused `413`
//! naming the ceiling and the operation — `Request must be smaller than <quota> bytes for the
//! <operation> operation` — because the ceiling is the operation's and no choice of the
//! caller's moves it. Both are answered under the error code AWS's own answer names
//! (`RequestEntityTooLargeException`, the wire code of the modelled `RequestTooLargeException`,
//! `@error("client")` with `@httpError(413)`:
//! `smithy_query(query="shape", shape="RequestTooLargeException")`), so the code alone does
//! not say which ceiling was passed — the sentence does.
//!
//! The rows differ along what the rule generalises over: which ceiling the request passes (the
//! cap of a type it named, an operation's request ceiling, none at all), the entry point the
//! bytes arrive through (`Invoke`, `InvokeWithResponseStream`, `AddPermission`), the invocation
//! type (named `Event`, named `RequestResponse`, named `DryRun`, named not at all), the cap
//! that type is held to (the asynchronous one, the synchronous one) and the size class around
//! it (exactly at, one byte over, far over). Each refused row asserts the WHOLE sentence, with
//! its size slot taken from the bytes the request actually carried, so a wording chosen for
//! the other path — or one chosen for both paths at once — fails the row it does not belong
//! to, a pair of rows that differ only in how far over the ceiling they are is refused in the
//! same sentence, and a row inside every ceiling asserts neither sentence appears at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};
use crate::synchronous_invoke_run::package;

/// "For synchronous invocations, the maximum payload size is 6 MB" (the model's own `Invoke`
/// documentation), written out here rather than read from the crate under test.
const SYNCHRONOUS_CAP: usize = 6 * 1024 * 1024;

/// "For asynchronous invocations, the maximum payload size is 1 MB" (the same sentence).
const ASYNCHRONOUS_CAP: usize = 1024 * 1024;

/// The request-body quota AWS publishes for `AddPermission`, in bytes — the figure its own
/// refusal states.
const ADD_PERMISSION_QUOTA: usize = 5_120;

/// The error code AWS answers either size refusal with, and the status the modelled
/// `RequestTooLargeException` declares.
const TOO_LARGE_CODE: &str = "RequestEntityTooLargeException";
/// See [`TOO_LARGE_CODE`].
const TOO_LARGE_STATUS: u16 = 413;

/// Where `Invoke` is bound (`POST /2015-03-31/functions/{FunctionName}/invocations`), which is
/// also the prefix `AddPermission` is bound under.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `InvokeWithResponseStream` is bound
/// (`POST /2021-11-15/functions/{FunctionName}/response-streaming-invocations`).
const RESPONSE_STREAMING_URI: &str = "/2021-11-15/functions";

/// The request header `Invoke$InvocationType` is bound to.
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";

/// The invocation type an invocation naming none is: "RequestResponse (default) – Invoke the
/// function synchronously" (the model's own `InvocationType` documentation).
const DEFAULT_TYPE: &str = "RequestResponse";

/// The name AWS's request-size refusal for an invocation states: the invoke ACTION, not the
/// modelled name (`Invoke`) of the operation that serves it.
const INVOKE_ACTION: &str = "InvokeFunction";

/// The fixed text of the invocation-payload sentence, as a probe for the sentence being used
/// where the other one belongs.
const PAYLOAD_TEXT: &str = "byte payload is too large for the";

/// The fixed text of the per-operation request sentence, used the same way.
const OPERATION_TEXT: &str = "Request must be smaller than";

/// The status a grant inside this operation's request quota is served at.
const GRANT_SERVED_STATUS: u16 = 201;

/// A handler that returns at once, whatever event it is handed: the control rows are about the
/// request being SERVED, so the run behind it has to be one that finishes.
const HANDLER_SOURCE: &str = "def lambda_handler(event, context):\n    return {}\n";

/// Where that handler lives in the package [`package`] writes, as `Handler` names it.
const HANDLER: &str = "lambda_function.lambda_handler";

/// Which call a row's bytes arrive through.
#[derive(Clone, Copy, Debug)]
enum Call {
    /// `Invoke`, carrying the `InvocationType` header when a row names one.
    Invoke(Option<&'static str>),
    /// `InvokeWithResponseStream`, whose request half is a synchronous invocation's.
    ResponseStream(Option<&'static str>),
    /// `AddPermission`, a control-plane operation with a published request quota.
    AddPermission,
}

/// Which quota a row's request passes, and so which sentence it must be refused in.
#[derive(Clone, Copy, Debug)]
enum Passed {
    /// Nothing: the request is inside every quota it is held to.
    Nothing,
    /// The cap of an invocation type: `(the type the sentence must name, that cap)`.
    InvocationType(&'static str, usize),
    /// The quota of an operation: `(the operation the sentence must name, that quota)`.
    Operation(&'static str, usize),
}

/// One row: how the bytes arrive, how many there are, and which quota that passes.
struct Row {
    case: &'static str,
    call: Call,
    bytes: usize,
    passed: Passed,
}

/// The rows. Each row writes out the type/operation and the figure its sentence must state,
/// rather than deriving them from its own request, so a row cannot agree with whatever
/// answered it.
const ROWS: &[Row] = &[
    Row {
        case: "an Event invocation exactly at the asynchronous cap",
        call: Call::Invoke(Some("Event")),
        bytes: ASYNCHRONOUS_CAP,
        passed: Passed::Nothing,
    },
    Row {
        case: "an Event invocation one byte over the asynchronous cap",
        call: Call::Invoke(Some("Event")),
        bytes: ASYNCHRONOUS_CAP + 1,
        passed: Passed::InvocationType("Event", ASYNCHRONOUS_CAP),
    },
    Row {
        case: "an Event invocation far over the asynchronous cap",
        call: Call::Invoke(Some("Event")),
        bytes: ASYNCHRONOUS_CAP + 16_412,
        passed: Passed::InvocationType("Event", ASYNCHRONOUS_CAP),
    },
    Row {
        case: "an Event invocation over the asynchronous cap but under the synchronous one",
        call: Call::Invoke(Some("Event")),
        bytes: SYNCHRONOUS_CAP - 1,
        passed: Passed::InvocationType("Event", ASYNCHRONOUS_CAP),
    },
    // A named type's cap is what refused the request even where the operation's own ceiling is
    // passed too: the caller named the type, so the cap it named is the one stated.
    Row {
        case: "an Event invocation over the operation's request ceiling as well",
        call: Call::Invoke(Some("Event")),
        bytes: SYNCHRONOUS_CAP + 2_048,
        passed: Passed::InvocationType("Event", ASYNCHRONOUS_CAP),
    },
    Row {
        case: "a RequestResponse invocation exactly at the synchronous cap",
        call: Call::Invoke(Some("RequestResponse")),
        bytes: SYNCHRONOUS_CAP,
        passed: Passed::Nothing,
    },
    Row {
        case: "a RequestResponse invocation one byte over the synchronous cap",
        call: Call::Invoke(Some("RequestResponse")),
        bytes: SYNCHRONOUS_CAP + 1,
        passed: Passed::InvocationType("RequestResponse", SYNCHRONOUS_CAP),
    },
    // The same cap, the same sentence, a request that overshoots it by a margin rather than by
    // one byte: how far over the request was is no part of which sentence refuses it.
    Row {
        case: "a RequestResponse invocation far over the synchronous cap",
        call: Call::Invoke(Some("RequestResponse")),
        bytes: SYNCHRONOUS_CAP + 65_611,
        passed: Passed::InvocationType("RequestResponse", SYNCHRONOUS_CAP),
    },
    // An invocation that named no type named no cap of a type either, so what refuses it is the
    // request-size ceiling published for the operation — one byte over it and far over it
    // alike, and in the operation's own sentence.
    Row {
        case: "an invocation naming no type, one byte over the operation's ceiling",
        call: Call::Invoke(None),
        bytes: SYNCHRONOUS_CAP + 1,
        passed: Passed::Operation(INVOKE_ACTION, SYNCHRONOUS_CAP),
    },
    Row {
        case: "an invocation naming no type, far over the operation's ceiling",
        call: Call::Invoke(None),
        bytes: SYNCHRONOUS_CAP + 9_001,
        passed: Passed::Operation(INVOKE_ACTION, SYNCHRONOUS_CAP),
    },
    Row {
        case: "a DryRun invocation, held to the synchronous cap, one byte over it",
        call: Call::Invoke(Some("DryRun")),
        bytes: SYNCHRONOUS_CAP + 1,
        passed: Passed::InvocationType("DryRun", SYNCHRONOUS_CAP),
    },
    Row {
        case: "a response-streaming invocation naming no type, one byte over the cap",
        call: Call::ResponseStream(None),
        bytes: SYNCHRONOUS_CAP + 1,
        passed: Passed::InvocationType(DEFAULT_TYPE, SYNCHRONOUS_CAP),
    },
    Row {
        case: "a response-streaming invocation naming RequestResponse, far over the cap",
        call: Call::ResponseStream(Some("RequestResponse")),
        bytes: SYNCHRONOUS_CAP + 4_096,
        passed: Passed::InvocationType("RequestResponse", SYNCHRONOUS_CAP),
    },
    Row {
        case: "a grant request exactly at this operation's quota",
        call: Call::AddPermission,
        bytes: ADD_PERMISSION_QUOTA,
        passed: Passed::Nothing,
    },
    Row {
        case: "a grant request one byte over this operation's quota",
        call: Call::AddPermission,
        bytes: ADD_PERMISSION_QUOTA + 1,
        passed: Passed::Operation("AddPermission", ADD_PERMISSION_QUOTA),
    },
    Row {
        case: "a grant request far over this operation's quota",
        call: Call::AddPermission,
        bytes: ADD_PERMISSION_QUOTA * 3,
        passed: Passed::Operation("AddPermission", ADD_PERMISSION_QUOTA),
    },
];

/// A JSON payload of exactly `bytes` bytes: a quoted string padded to length, so the size the
/// refusal states is the size the request carried and the body is still the JSON an invocation
/// carries.
fn payload_of(bytes: usize) -> Vec<u8> {
    format!("\"{}\"", "p".repeat(bytes.saturating_sub(2))).into_bytes()
}

/// An `AddPermission` body whose serialized length is exactly `bytes`, padded in its
/// `SourceArn` — a member the model admits up to 10000 characters in, well past this
/// operation's request quota, so the padding is what the size of the request is varied along.
/// Reported beside the body is the length the request carries, so the sentence's size slot is
/// checked against what was sent rather than against what the row asked for.
fn grant_of_size(statement_id: &str, bytes: usize) -> (Value, usize) {
    let request = |padding: usize| {
        json!({
            "StatementId": statement_id,
            "Action": "lambda:InvokeFunction",
            "Principal": "s3.amazonaws.com",
            "SourceArn": format!("arn:aws:s3:::{}", "b".repeat(padding)),
        })
    };
    let empty = serde_json::to_vec(&request(0))
        .expect("the grant request must serialize")
        .len();
    let built = request(bytes.saturating_sub(empty));
    let length = serde_json::to_vec(&built)
        .expect("the grant request must serialize")
        .len();
    assert_eq!(
        length, bytes,
        "the row needs a grant request of exactly {bytes} bytes, got {length}"
    );
    (built, length)
}

/// Drive one invocation payload of exactly `row.bytes` bytes at `uri`, naming
/// `invocation_type` when the row does.
async fn invoke(
    router: &MultiServiceRouter,
    uri: &str,
    invocation_type: Option<&str>,
    row: &Row,
) -> (Answer, usize) {
    let payload = payload_of(row.bytes);
    assert_eq!(
        payload.len(),
        row.bytes,
        "case {:?}: the row's own payload must be {} bytes, got {}",
        row.case,
        row.bytes,
        payload.len()
    );
    let sent = payload.len();
    let headers: Vec<(&str, String)> = invocation_type
        .map(|named| vec![(INVOCATION_TYPE_HEADER, named.to_string())])
        .unwrap_or_default();
    let answered = send(
        router,
        "POST",
        uri,
        "application/octet-stream",
        payload,
        &headers,
    )
    .await;
    (answered, sent)
}

/// Drive one row's bytes at `function`, and report what was answered beside the number of
/// bytes the request actually carried.
async fn drive(
    router: &MultiServiceRouter,
    function: &str,
    row: &Row,
    index: usize,
) -> (Answer, usize) {
    match row.call {
        Call::Invoke(invocation_type) => {
            let uri = format!("{FUNCTIONS_URI}/{function}/invocations");
            invoke(router, &uri, invocation_type, row).await
        }
        Call::ResponseStream(invocation_type) => {
            let uri =
                format!("{RESPONSE_STREAMING_URI}/{function}/response-streaming-invocations");
            invoke(router, &uri, invocation_type, row).await
        }
        Call::AddPermission => {
            let (body, sent) = grant_of_size(&format!("grant-{index}"), row.bytes);
            let answered = json_call(
                router,
                "POST",
                &format!("{FUNCTIONS_URI}/{function}/policy"),
                &body,
            )
            .await;
            (answered, sent)
        }
    }
}

/// The message a refusal carries, read from the member AWS's recorded body names it in. A body
/// that carries no such document — an accepted invocation answers one that is empty or is no
/// JSON object at all — carries no message.
fn message(answered: &Answer) -> String {
    let document: Value = serde_json::from_slice(&answered.body).unwrap_or(Value::Null);
    document
        .get("Message")
        .or_else(|| document.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: each size refusal states the ceiling that refused it — the cap of the invocation type
/// the request NAMED in the payload sentence, the operation's own request ceiling in the
/// per-operation sentence — and never the other path's wording, with the variable slots of
/// each filled from the request that was refused.
#[tokio::test]
async fn a_size_refusal_states_the_quota_that_refused_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "size-refusal";
    // A package whose handler really runs, so a row inside every quota is SERVED rather than
    // answered some other refusal: what is under test is which sentence a size refusal states,
    // and the control rows only say that where the request they carry would otherwise succeed.
    let created = create_function(
        &router,
        &json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Code": { "ZipFile": zip_file(&package(HANDLER_SOURCE)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "the function under test must be created, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (answered, sent) = drive(&router, function, row, index).await;
        let stated = message(&answered);
        let body = String::from_utf8_lossy(&answered.body);

        match row.passed {
            Passed::Nothing => {
                assert_ne!(
                    answered.status, TOO_LARGE_STATUS,
                    "case {case:?}: a request inside every quota must not be refused for its \
                     size, got {} {body}",
                    answered.status
                );
                assert!(
                    !stated.contains(PAYLOAD_TEXT) && !stated.contains(OPERATION_TEXT),
                    "case {case:?}: a request inside every quota must carry no size refusal, \
                     got {stated:?}"
                );
                // A control row has to be SERVED, not merely answered something other than the
                // refusal: a row that failed for an unrelated reason shows nothing about which
                // sentence belongs to which quota. The exact success status is the entry
                // point's own — the create answers its 201, an invocation the status of the
                // run it started — so what is asserted here is that the request was served.
                assert!(
                    (200..300).contains(&answered.status),
                    "case {case:?}: a request inside every quota must be served, got {} {body}",
                    answered.status
                );
                if matches!(row.call, Call::AddPermission) {
                    assert_eq!(
                        answered.status, GRANT_SERVED_STATUS,
                        "case {case:?}: a grant inside the quota must be served, got {} {body}",
                        answered.status
                    );
                }
            }
            Passed::InvocationType(named_type, cap) => {
                let expected = format!(
                    "{sent} byte payload is too large for the {named_type} invocation type \
                     (limit {cap} bytes)"
                );
                assert_eq!(
                    answered.status, TOO_LARGE_STATUS,
                    "case {case:?}: expected the status the model declares, got {} {body}",
                    answered.status
                );
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
            Passed::Operation(operation, quota) => {
                let expected = format!(
                    "Request must be smaller than {quota} bytes for the {operation} operation"
                );
                assert_eq!(
                    answered.status, TOO_LARGE_STATUS,
                    "case {case:?}: expected the status the model declares, got {} {body}",
                    answered.status
                );
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }

        // Both refusals are answered under the one code AWS's own answer names, which is why
        // the sentence is what tells a client which quota it passed — including the
        // response-streaming route, which answers this same refusal before it streams
        // anything.
        if answered.status == TOO_LARGE_STATUS {
            assert_eq!(
                answered.error_code(),
                TOO_LARGE_CODE,
                "case {case:?}: expected the error code AWS answers, got {}",
                answered.error_code()
            );
        }
    }
}
