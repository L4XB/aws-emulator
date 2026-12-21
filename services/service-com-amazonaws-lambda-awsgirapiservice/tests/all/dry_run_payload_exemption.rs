// SPDX-License-Identifier: CC0-1.0

//! Which invocation types the buffered `Invoke` payload cap is a cap OF.
//!
//! RULE: the per-invocation-type payload quota bounds the body an invocation hands to a RUN, so
//! it is passed only by the types whose call runs the function — the synchronous one (6 MB) and
//! the asynchronous one (1 MB), "For synchronous invocations, the maximum payload size is 6 MB.
//! For asynchronous invocations, the maximum payload size is 1 MB" (the model's own `Invoke`
//! documentation). The type that only "[v]alidate[s] parameter values and verif[ies] that the
//! user or role has permission to invoke the function" (the model's own `InvocationType`
//! documentation) enters no execution environment and hands no body to a runtime, so it passes
//! no such quota at any size: it answers the status its own documentation states ("For the
//! DryRun invocation type, the status code is 204", `Invoke$StatusCode`) with an empty body.
//! The invocation-type slot of the payload refusal therefore only ever holds a type that runs
//! the function.
//!
//! The rows differ along what the rule generalises over: the invocation type (each value the
//! model's enum admits, and the request that names none), the quota that type is held to (the
//! synchronous figure, the asynchronous figure, none at all) and the size class around each
//! figure (far under, exactly at, one byte over, far over, past the request's own entity
//! ceiling). Each refused row asserts the WHOLE sentence with its size slot taken from the
//! bytes the request carried, and every refusal is checked against naming the validating type,
//! so a cap keyed to the wrong set of types fails a row either way.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{create_active_function, package_bytes, router_on, send, Answer};
use crate::oversize_invocation_payload_refusal::{
    payload_of, payload_sentence, ASYNCHRONOUS_CAP, INVOCATION_TYPE_HEADER, INVOCATIONS_URI,
    TOO_LARGE_CODE, TOO_LARGE_STATUS,
};

/// "For synchronous invocations, the maximum payload size is 6 MB" (the model's own `Invoke`
/// documentation), written out here rather than read from the crate under test.
const SYNCHRONOUS_CAP: usize = 6 * 1024 * 1024;

/// The serialized request entity the invoke action accepts at all, one read buffer above the
/// synchronous payload quota: past it a request is refused before it is read as any invocation
/// type's payload, whichever type it named.
const ENTITY_CEILING: usize = SYNCHRONOUS_CAP + 64 * 1024;

/// The invocation type whose call validates the request and runs nothing.
const DRY_RUN: &str = "DryRun";

/// The invocation type an invocation naming none is: "RequestResponse (default) – Invoke the
/// function synchronously" (the model's own `InvocationType` documentation).
const DEFAULT_TYPE: &str = "RequestResponse";

/// "For the DryRun invocation type, the status code is 204" (`Invoke$StatusCode`).
const DRY_RUN_STATUS: u16 = 204;

/// "For the Event invocation type, this status code is 202" (the same documentation).
const EVENT_STATUS: u16 = 202;

/// The name AWS's request-size refusal for an invocation states: the invoke ACTION, not the
/// modelled name (`Invoke`) of the operation that serves it.
const INVOKE_ACTION: &str = "InvokeFunction";

/// What a row's request must be answered with.
#[derive(Clone, Copy, Debug)]
enum Expected {
    /// Served, at the status that invocation type's own documentation states.
    Served(u16),
    /// Refused at the payload quota of an invocation type: `(the type the sentence must name,
    /// that quota)`.
    PayloadCap(&'static str, usize),
    /// Refused at the serialized-request-entity ceiling of the action, which is stated as the
    /// request quota published for the operation.
    EntityCeiling,
}

/// One row: the invocation type the request names, how many bytes it carries, and the answer it
/// is owed.
struct Row {
    case: &'static str,
    /// The `InvocationType` header the request carries, or none at all.
    invocation_type: Option<&'static str>,
    bytes: usize,
    expected: Expected,
}

/// The rows. Each expectation is written out rather than derived from the row's own request, so
/// a row cannot agree with whatever answered it.
const ROWS: &[Row] = &[
    // The validating type runs nothing, so no payload quota is its: every size inside the
    // request's own entity ceiling is served.
    Row {
        case: "DryRun far under every quota",
        invocation_type: Some(DRY_RUN),
        bytes: 32,
        expected: Expected::Served(DRY_RUN_STATUS),
    },
    Row {
        case: "DryRun exactly at the asynchronous quota",
        invocation_type: Some(DRY_RUN),
        bytes: ASYNCHRONOUS_CAP,
        expected: Expected::Served(DRY_RUN_STATUS),
    },
    Row {
        case: "DryRun one byte over the asynchronous quota",
        invocation_type: Some(DRY_RUN),
        bytes: ASYNCHRONOUS_CAP + 1,
        expected: Expected::Served(DRY_RUN_STATUS),
    },
    Row {
        case: "DryRun exactly at the synchronous quota",
        invocation_type: Some(DRY_RUN),
        bytes: SYNCHRONOUS_CAP,
        expected: Expected::Served(DRY_RUN_STATUS),
    },
    Row {
        case: "DryRun one byte over the synchronous quota",
        invocation_type: Some(DRY_RUN),
        bytes: SYNCHRONOUS_CAP + 1,
        expected: Expected::Served(DRY_RUN_STATUS),
    },
    Row {
        case: "DryRun far over the synchronous quota, inside the entity ceiling",
        invocation_type: Some(DRY_RUN),
        bytes: ENTITY_CEILING,
        expected: Expected::Served(DRY_RUN_STATUS),
    },
    // The entity ceiling is the REQUEST's and not the invocation type's, so the validating type
    // is held to it like every other one — in the sentence that states nothing of the request.
    Row {
        case: "DryRun one byte past the entity ceiling",
        invocation_type: Some(DRY_RUN),
        bytes: ENTITY_CEILING + 1,
        expected: Expected::EntityCeiling,
    },
    // The types that RUN the function keep their quotas, and the body that the dry run carried
    // is refused on each of them.
    Row {
        case: "RequestResponse one byte over the synchronous quota",
        invocation_type: Some("RequestResponse"),
        bytes: SYNCHRONOUS_CAP + 1,
        expected: Expected::PayloadCap("RequestResponse", SYNCHRONOUS_CAP),
    },
    Row {
        case: "an invocation naming no type, one byte over the synchronous quota",
        invocation_type: None,
        bytes: SYNCHRONOUS_CAP + 1,
        expected: Expected::PayloadCap(DEFAULT_TYPE, SYNCHRONOUS_CAP),
    },
    Row {
        case: "Event one byte over the synchronous quota",
        invocation_type: Some("Event"),
        bytes: SYNCHRONOUS_CAP + 1,
        expected: Expected::PayloadCap("Event", ASYNCHRONOUS_CAP),
    },
    Row {
        case: "Event one byte over its own quota",
        invocation_type: Some("Event"),
        bytes: ASYNCHRONOUS_CAP + 1,
        expected: Expected::PayloadCap("Event", ASYNCHRONOUS_CAP),
    },
    Row {
        case: "Event exactly at its own quota",
        invocation_type: Some("Event"),
        bytes: ASYNCHRONOUS_CAP,
        expected: Expected::Served(EVENT_STATUS),
    },
];

/// The message a refusal carries, read from the member AWS's recorded body names it in. A body
/// that carries no such document carries no message at all.
fn message(answered: &Answer) -> String {
    let document: Value = serde_json::from_slice(&answered.body).unwrap_or(Value::Null);
    document
        .get("Message")
        .or_else(|| document.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Drive one payload at `function`, naming `invocation_type` when the row does.
async fn invoke(
    router: &MultiServiceRouter,
    function: &str,
    invocation_type: Option<&str>,
    payload: Vec<u8>,
) -> Answer {
    let headers: Vec<(&str, String)> = invocation_type
        .map(|named| vec![(INVOCATION_TYPE_HEADER, named.to_string())])
        .unwrap_or_default();
    send(
        router,
        "POST",
        &format!("{INVOCATIONS_URI}/{function}/invocations"),
        "application/octet-stream",
        payload,
        &headers,
    )
    .await
}

/// RULE: the payload quota belongs to the invocation types that run the function; the type that
/// only validates the request passes none of them and is served at any size inside the
/// request's own entity ceiling.
#[tokio::test]
async fn the_payload_quota_is_only_passed_by_the_types_that_run_the_function() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // Nothing here needs the handler to RUN: the validating type enters no execution
    // environment, the asynchronous one answers its receipt before any run, and the refusals are
    // answered before the function is reached at all.
    create_active_function(&router, &engine, "dry-run-cap", &package_bytes(64)).await;

    for row in ROWS {
        let case = row.case;
        let payload = payload_of(row.bytes);
        assert_eq!(
            payload.len(),
            row.bytes,
            "case {case:?}: the row's own payload must be {} bytes, got {}",
            row.bytes,
            payload.len()
        );
        let answered = invoke(&router, "dry-run-cap", row.invocation_type, payload).await;
        let stated = message(&answered);
        let body = String::from_utf8_lossy(&answered.body).to_string();

        match row.expected {
            Expected::Served(status) => {
                assert_eq!(
                    answered.status, status,
                    "case {case:?}: expected the status this invocation type answers, got {} \
                     {body}",
                    answered.status
                );
                assert!(
                    stated.is_empty(),
                    "case {case:?}: a served invocation carries no refusal, got {stated:?}"
                );
                if row.invocation_type == Some(DRY_RUN) {
                    assert!(
                        answered.body.is_empty(),
                        "case {case:?}: a dry run answers an empty body, got {body:?}"
                    );
                }
            }
            Expected::PayloadCap(named_type, cap) => {
                let expected = payload_sentence(row.bytes, named_type, cap);
                assert_eq!(
                    answered.status, TOO_LARGE_STATUS,
                    "case {case:?}: expected the status the model declares, got {} {body}",
                    answered.status
                );
                assert_eq!(
                    answered.error_code(),
                    TOO_LARGE_CODE,
                    "case {case:?}: expected the error code AWS answers, got {}",
                    answered.error_code()
                );
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
            Expected::EntityCeiling => {
                let expected = format!(
                    "Request must be smaller than {SYNCHRONOUS_CAP} bytes for the \
                     {INVOKE_ACTION} operation"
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

        // Whatever refused a row, the invocation-type slot of the payload sentence never holds
        // the type that runs nothing: there is no quota of its for a request to pass.
        assert!(
            !stated.contains(&payload_sentence_type_fragment()),
            "case {case:?}: no refusal may name the validating invocation type, got {stated:?}"
        );
    }
}

/// The fragment a payload sentence would carry if it named the validating invocation type.
fn payload_sentence_type_fragment() -> String {
    format!("the {DRY_RUN} invocation type")
}
