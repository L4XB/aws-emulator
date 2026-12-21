// SPDX-License-Identifier: CC0-1.0

//! The CLASS of the fault every error body of this service names, in its `Type` member.
//!
//! # The rule
//!
//! Every error shape this service's model declares carries a `Type` member — "The
//! exception type"
//! (`smithy_query(query="shape",shape="InvalidParameterValueException,ResourceNotFoundException,ResourceConflictException,ServiceException,TooManyRequestsException",model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json")`)
//! — and what it states is whose fault the failure is: the request's, or the service's.
//! The model already classifies that for every one of them: an `@error("client")` shape
//! carries a 4xx `@httpError` and an `@error("server")` shape a 5xx one, so the status
//! class of a failure IS its fault class. So an error body of this service reads
//!
//! ```json
//! HTTP/1.1 400 Bad Request
//! content-type: application/json
//!
//! {"Type":"User","message":"One or more of your tags had a problem, …"}
//! ```
//!
//! and a failure inside the service names [`SERVICE_FAULT`] there instead.
//!
//! # Why it is stated here
//!
//! The class is a property of the failure, not of the call that hit it, so no raise site
//! carries it: a handler builds the modelled error shape with its message and leaves the
//! member unset, and the JSON codec writes nothing at all for an unset member — so every
//! refusal this service answered went out with no `Type` member, whatever its status. The
//! error bodies the FRAMEWORK renders (the pre-handler refusal of a value outside a
//! declared bound, and the scaffold's 501) are built from synthetic shapes that do not
//! declare the member at all, so they could not carry it either.
//!
//! This module therefore names the class on the error bodies of this service, wherever
//! they were produced: one place that sees a whole rendered response, rather than the
//! hundreds of raise sites, so no later handler can forget it. The status, the error code,
//! the message, every other member, every header and the whole success path stay with the
//! renderer that owns them; a body that already names a class keeps the one it names, and
//! the body is re-serialized through `serde_json`, so its member names and values survive
//! while its byte-level layout is that serializer's.
//!
//! The same mechanism, for the same kind of reason, is stated in
//! `service-com-amazonaws-globalaccelerator-globalaccelerator-v20180706`
//! (`src/service/error_message_member.rs`) and
//! `service-com-amazonaws-connecthealth-connecthealth` (`src/service/error_detail.rs`);
//! only the member and the value differ. The structural home for it is the error renderer
//! itself, which is in the agent-immutable `vendor/` tree, so this service states it at the
//! seams that can see a whole rendered response: the operation wrapper every generated
//! modelled operation is served behind, and the one hand-written entry served outside that
//! wrapper (see below).
//!
//! # What it does NOT reach
//!
//! That wrapper is this service's GENERATED modelled-operation surface, so two answers are
//! outside it and keep the envelope their own renderer wrote:
//!
//! * the DOWNLOAD plane (`crate::service::Downloads`), which serves a deployment package
//!   or a layer archive rather than a modelled operation — its refusals are object-fetch
//!   refusals, not Lambda API errors, so a Lambda error shape's member has no place in
//!   them;
//! * the routing-error and framework-error paths, which answer a request that named no
//!   modelled operation or failed at the transport, so no error shape of this model is
//!   what they render.
//!
//! `InvokeWithResponseStream` is a modelled operation the wrapper does not serve — its
//! output binds a `@streaming` union, so it is served by its own hand-written entry — and
//! its errors are error shapes of this model like any other, so that entry names the class
//! on them through [`with_fault_class`] itself
//! (`crate::ops::invoke_with_response_stream`).
//!
//! And two answers inside that surface are held back from it deliberately: the OPAQUE
//! refusal of a service-minted token (`crate::service::opaque_members`), whose recorded body
//! is its fixed sentence and no other member at all — whichever seam stated it, the
//! constraint walk ahead of the handler or the handler that found the token addresses nothing
//! here — and the refusals listed in [`NAMES_NO_CLASS`], whose recorded bodies carry their
//! message alone.

use aws_smithy_runtime_api::http::Response as RtResponse;
use aws_smithy_types::body::SdkBody;
use serde_json::Value;

/// The class a failure the CALLER can fix names: a request this service refused.
pub const USER_FAULT: &str = "User";

/// The class a failure inside the service names.
pub const SERVICE_FAULT: &str = "Service";

/// The error-body member the class travels in, as every error shape of this model spells
/// it.
const FAULT_CLASS_MEMBER: &str = "Type";

/// The response header a renderer uses to advertise its body's length.
const CONTENT_LENGTH: &str = "content-length";

/// The member every error body of this service names its error shape in.
const SHAPE_MEMBER: &str = "__type";

/// One refusal whose recorded body names NO class of fault.
struct NamesNoClass {
    /// The operation that answers it, as the model names it.
    operation: &'static str,
    /// The error shape it is answered as, as the model names it.
    shape: &'static str,
    /// The FIXED text the sentence opens with, for an operation that answers ONE shape with
    /// several refusals and only some of them name no class; `None` matches every refusal
    /// of that shape from that operation.
    ///
    /// It is the fixed half of the sentence alone, never a value the request carried, so a
    /// row matches the refusal however the caller's own text completes it.
    states: Option<&'static str>,
}

/// Every refusal of this service that carries its message ALONE, one row each.
///
/// The member is optional on every error shape this model declares, and AWS populates it on
/// most of this service's refusals but not on all of them, so which refusals name a class is
/// recorded rather than derived: a row here is a refusal whose recorded body has no `Type`
/// member at all.
///
/// The rows are the REVISION PRECONDITION of the resource-policy operations — the refusal
/// for a `RevisionId` that is not the stored policy's, which both operations taking that
/// precondition answer identically (corpus `simparity-wire-aws-v1`, fixtures
/// `lambda-resource-policy-revision-mismatch`,
/// `lambda-resource-policy-conditional-update-and-stale-revision` and
/// `lambda-resource-policy-precondition-conflict`) — the refusal of the CODE-SIGNING
/// CONFIGURATION a request addresses by its ARN, the unissued-`Marker` refusal of the
/// listing that addresses one, and the PARAMETER refusal of `ListVersionsByFunction`. The
/// same shape raised by another operation of this service — the `RevisionId` precondition of
/// `AddPermission` and `RemovePermission`, recorded WITH the member, and the parameter
/// refusal of the sibling listings, recorded with it too — is not matched by these rows,
/// which is why a row names the operation as well as the shape, and names the sentence too
/// where one operation answers one shape both ways.
const NAMES_NO_CLASS: &[NamesNoClass] = &[
    NamesNoClass {
        operation: "PutResourcePolicy",
        shape: "PreconditionFailedException",
        states: None,
    },
    NamesNoClass {
        operation: "DeleteResourcePolicy",
        shape: "PreconditionFailedException",
        states: None,
    },
    // The refusal of the CODE-SIGNING CONFIGURATION the request addresses: the four
    // operations that take a configuration as their own resource bind `CodeSigningConfigArn`
    // as their `@httpLabel`
    // (`smithy_query(query="operation",operation="GetCodeSigningConfig,UpdateCodeSigningConfig,DeleteCodeSigningConfig,ListFunctionsByCodeSigningConfig",model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json")`),
    // and a refusal about the configuration so addressed — it is not there
    // (`ResourceNotFoundException`), or another operation holds it (the
    // `ResourceConflictException` only the deletion models) — is recorded with its message
    // alone (corpus `simparity-wire-aws-v1`, fixtures
    // `lambda-code-signing-config-enforcement`, `lambda-codesigning-config-crud-and-list`,
    // `lambda-function-codesigning-attach-detach-lifecycle` and
    // `lambda-function-codesigning-attach-error-paths`). The FUNCTION-scoped code-signing
    // operations — which address a function and name a configuration in the body, if at all
    // — are recorded WITH the member, which is why these rows name those four operations
    // and no other.
    NamesNoClass {
        operation: "GetCodeSigningConfig",
        shape: "ResourceNotFoundException",
        states: None,
    },
    NamesNoClass {
        operation: "UpdateCodeSigningConfig",
        shape: "ResourceNotFoundException",
        states: None,
    },
    NamesNoClass {
        operation: "DeleteCodeSigningConfig",
        shape: "ResourceNotFoundException",
        states: None,
    },
    NamesNoClass {
        operation: "DeleteCodeSigningConfig",
        shape: "ResourceConflictException",
        states: None,
    },
    NamesNoClass {
        operation: "ListFunctionsByCodeSigningConfig",
        shape: "ResourceNotFoundException",
        states: None,
    },
    // The refusal of a `Marker` `ListFunctionsByCodeSigningConfig` did not issue, recorded
    // with its message alone (corpus `simparity-wire-aws-v1`, fixture
    // `list-functions-by-code-signing-config-bounds-marker-and-missing-config`, step
    // `task#6`, where a `Marker` this service never issued is answered
    // `400 InvalidParameterValueException` with no `Type` member at all). The row names the
    // SENTENCE as well, because this listing's other parameter refusals — the page size
    // outside the modelled range among them — are recorded WITH the member, as the sibling
    // listings' refusals of the same shape are.
    NamesNoClass {
        operation: "ListFunctionsByCodeSigningConfig",
        shape: "InvalidParameterValueException",
        states: Some(crate::state::INVALID_MARKER_VALUE_PREFIX),
    },
    // The PARAMETER refusal of `ListVersionsByFunction`, recorded with its message alone
    // (corpus `simparity-wire-aws-v1`, fixture
    // `lambda-listing-qualified-identifier-and-missing-function-errors`, step `task#8`,
    // where a `FunctionName` carrying a version number is answered
    // `400 InvalidParameterValueException` with no `Type` member at all). The same shape
    // raised by the sibling listings — `ListAliases`, `ListFunctionEventInvokeConfigs`,
    // `ListFunctionUrlConfigs` — IS recorded with the member, which is why a row names the
    // operation as well as the shape.
    NamesNoClass {
        operation: "ListVersionsByFunction",
        shape: "InvalidParameterValueException",
        states: None,
    },
    // The PARAMETER refusal of `PutRuntimeManagementConfig`, recorded with its message alone
    // (corpus `simparity-wire-aws-v1`, fixture `lambda-runtime-version-arn-pattern`, step
    // `task#6`, where a `RuntimeVersionArn` naming no runtime version the service serves is
    // answered `400 InvalidParameterValueException` with no `Type` member at all). The same
    // shape raised by the other function-configuration operations IS recorded with the
    // member, which is why this row names this operation alone.
    NamesNoClass {
        operation: "PutRuntimeManagementConfig",
        shape: "InvalidParameterValueException",
        states: None,
    },
    // The ALIAS refusal of the runtime-management READ — the qualifier naming an alias, which
    // addresses no version's configuration
    // (`crate::state::alias_qualifier_unsupported_message`) — recorded with its message alone
    // (corpus `simparity-wire-aws-v1`, fixture
    // `lambda-get-runtime-management-config-qualifier-and-absent-function`, step `task#8`,
    // where it is answered `400 InvalidParameterValueException` with no `Type` member at all).
    // The row names the SENTENCE as well as the operation, because it is the one refusal of
    // this shape this read is recorded answering.
    NamesNoClass {
        operation: "GetRuntimeManagementConfig",
        shape: "InvalidParameterValueException",
        states: Some(crate::state::ALIAS_QUALIFIER_UNSUPPORTED_PREFIX),
    },
    // The PARAMETER refusal of `InvokeWithResponseStream`, recorded with its message alone
    // (corpus `simparity-wire-aws-v1`, fixture
    // `invoke-stream-tenant-id-length-bounds-on-isolated-function`, step `task#7`, where a
    // response-streaming invocation of a tenant-isolated function that names no tenant is
    // answered `400 InvalidParameterValueException` with no `Type` member at all). The same
    // refusal on `Invoke` — the sibling invoking operation, which binds the same member and
    // applies the same requirement (`crate::state::tenancy_invocation_refusal`) — is
    // recorded WITH the member, which is why this row names the response-streaming operation
    // alone.
    NamesNoClass {
        operation: "InvokeWithResponseStream",
        shape: "InvalidParameterValueException",
        states: None,
    },
];

/// The error shape `body` names, as the model names it: the shape member every error body of
/// this service carries, with the namespace a renderer may qualify it with dropped.
fn named_shape(body: &Value) -> Option<&str> {
    let named = body.get(SHAPE_MEMBER)?.as_str()?;
    Some(match named.rsplit_once('#') {
        Some((_, shape)) => shape,
        None => named,
    })
}

/// The `message` an error body of this service carries, under either casing this model's
/// error shapes spell it (`InvalidParameterValueException$message`,
/// `ResourceNotFoundException$Message`).
fn reported_message(body: &Value) -> Option<&str> {
    body.get("message")
        .or_else(|| body.get("Message"))?
        .as_str()
}

/// Whether the answer `operation` gave, whose body is `body`, is one of the refusals that
/// names no class of fault ([`NAMES_NO_CLASS`]).
fn names_no_class(operation: &str, body: &Value) -> bool {
    let Some(shape) = named_shape(body) else {
        return false;
    };
    // An OPAQUE refusal of a service-minted token is the fixed sentence ALONE, whichever seam
    // stated it (`crate::service::opaque_members`): the constraint walk ahead of the handler,
    // or the handler that found the token addresses nothing here.
    if super::opaque_members::states_an_opaque_refusal(shape, reported_message(body).unwrap_or(""))
    {
        return true;
    }
    NAMES_NO_CLASS.iter().any(|refusal| {
        refusal.operation == operation
            && refusal.shape == shape
            && refusal.states.is_none_or(|fixed| {
                reported_message(body).is_some_and(|stated| stated.starts_with(fixed))
            })
    })
}

/// The class of fault a response at `status` reports, or `None` for a status that reports
/// no failure at all.
///
/// The model's own classification: a client error is answered at a 4xx status and a server
/// error at a 5xx one, so the status class is what says which of the two a body names.
#[must_use]
pub fn fault_class(status: u16) -> Option<&'static str> {
    match status {
        400..=499 => Some(USER_FAULT),
        500..=599 => Some(SERVICE_FAULT),
        _ => None,
    }
}

/// The error body with `class` named in its [`FAULT_CLASS_MEMBER`], or `None` when there
/// is nothing to name it on: the body is not a JSON object, it already names one, or it is
/// one of the refusals `operation` answers with its message alone ([`NAMES_NO_CLASS`]).
///
/// Idempotent, and non-destructive: a body that already carries the member keeps the value
/// it carries, so a handler that states the class itself always wins.
fn naming_the_fault_class(operation: &str, body: &[u8], class: &str) -> Option<Vec<u8>> {
    let mut document: Value = serde_json::from_slice(body).ok()?;
    if names_no_class(operation, &document) {
        return None;
    }
    let object = document.as_object_mut()?;
    if object.contains_key(FAULT_CLASS_MEMBER) {
        return None;
    }
    object.insert(
        FAULT_CLASS_MEMBER.to_string(),
        Value::String(class.to_string()),
    );
    serde_json::to_vec(&document).ok()
}

/// The response as this service answers it: an error body naming the class of its fault.
///
/// `operation` is the operation that answered, because which refusals name a class is
/// recorded per refusal ([`NAMES_NO_CLASS`]).
///
/// A response that reports no failure, or whose body is not a JSON object (a streamed
/// body, an empty one, a download the service served), is returned untouched — status,
/// headers and every byte of the body exactly as the renderer wrote them.
#[must_use]
pub fn with_fault_class(operation: &str, mut resp: RtResponse) -> RtResponse {
    let Some(class) = fault_class(resp.status().as_u16()) else {
        return resp;
    };
    let rewritten = {
        // An error body is built in memory by its renderer, so the bytes are readable
        // here; a streamed body is not an error body and is left alone.
        let Some(bytes) = resp.body().bytes() else {
            return resp;
        };
        match naming_the_fault_class(operation, bytes, class) {
            Some(rewritten) => rewritten,
            None => return resp,
        }
    };
    // Only a renderer that advertised a length needs it corrected; the framework's error
    // renderers set `content-type` alone and leave framing to the transport.
    if resp.headers().get(CONTENT_LENGTH).is_some() {
        let length = rewritten.len().to_string();
        // A decimal length is always a valid header value, so this cannot fail today; if
        // it ever did, the header is REMOVED rather than left describing the body before
        // the member was added, so the two can never disagree.
        if resp
            .headers_mut()
            .try_insert(CONTENT_LENGTH, length)
            .is_err()
        {
            resp.headers_mut().remove(CONTENT_LENGTH);
        }
    }
    *resp.body_mut() = SdkBody::from(rewritten);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A response at `status` carrying `body`.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body),
        )
    }

    /// Decode a rewritten body for assertions.
    fn decoded(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).expect("the rewritten body is JSON")
    }

    /// The class named at each status this service's error shapes are answered at — every
    /// `@httpError` the model pins, one row each, plus the statuses no error of this
    /// service carries, so the rule is a property of the status class rather than of the
    /// one status the issue recorded.
    #[test]
    fn every_failure_status_names_its_own_fault_class() {
        let cases: &[(u16, Option<&str>)] = &[
            // The modelled client errors: 400 InvalidParameterValueException,
            // 404 ResourceNotFoundException, 409 ResourceConflictException,
            // 412 PreconditionFailedException, 429 TooManyRequestsException.
            (400, Some(USER_FAULT)),
            (403, Some(USER_FAULT)),
            (404, Some(USER_FAULT)),
            (409, Some(USER_FAULT)),
            (412, Some(USER_FAULT)),
            (429, Some(USER_FAULT)),
            // The modelled server errors: 500 ServiceException, 502 the KMS and mount
            // failures, and the scaffold's own 501.
            (500, Some(SERVICE_FAULT)),
            (501, Some(SERVICE_FAULT)),
            (502, Some(SERVICE_FAULT)),
            // Not failures at all: every success this service answers.
            (200, None),
            (201, None),
            (202, None),
            (204, None),
            (399, None),
        ];
        for (status, expected) in cases {
            let actual = fault_class(*status);
            assert_eq!(
                actual, *expected,
                "case {status}: expected the fault class {expected:?}, got {actual:?}"
            );
        }
    }

    /// One row per class of error body this service can answer with — a modelled
    /// exception at each status, and the two bodies the framework renders itself — so the
    /// member is a property of the error envelope rather than of one refusal. Every row is
    /// answered by an operation that is not among [`NAMES_NO_CLASS`].
    #[test]
    fn every_error_body_names_the_class_of_its_fault() {
        let cases: &[(u16, &str, &str, &str)] = &[
            (
                400,
                "InvalidParameterValueException",
                crate::state::FUNCTION_ONLY_OPERATION_MESSAGE,
                USER_FAULT,
            ),
            (
                404,
                "ResourceNotFoundException",
                "Function not found: arn:aws:lambda:us-east-1:000000000000:function:absent",
                USER_FAULT,
            ),
            (
                409,
                "ResourceConflictException",
                "Function already exist: probe",
                USER_FAULT,
            ),
            (
                429,
                "TooManyRequestsException",
                "Rate exceeded",
                USER_FAULT,
            ),
            (
                500,
                "ServiceException",
                "Lambda state is not reachable on this engine",
                SERVICE_FAULT,
            ),
            // The framework's own signals, rendered by the boundary validator and the
            // scaffold channel rather than by a handler.
            (
                400,
                "ValidationException",
                "1 validation error detected: Value 'bad name!' at 'functionName' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern",
                USER_FAULT,
            ),
            (
                501,
                "NotImplemented",
                "operation Invoke is scaffolded but not implemented in this emulator",
                SERVICE_FAULT,
            ),
        ];
        for (status, code, text, expected) in cases {
            let body = format!(r#"{{"__type":"{code}","message":"{text}"}}"#);
            let answered = with_fault_class("AddPermission", response(*status, &body));
            let document = decoded(answered.body().bytes().expect("an in-memory body"));
            assert_eq!(
                document.get(FAULT_CLASS_MEMBER).and_then(Value::as_str),
                Some(*expected),
                "case {code:?} at {status}: expected the class {expected:?}, got {document}"
            );
            assert_eq!(
                document.get("message").and_then(Value::as_str),
                Some(*text),
                "case {code:?} at {status}: the message must survive, got {document}"
            );
            assert_eq!(
                document.get("__type").and_then(Value::as_str),
                Some(*code),
                "case {code:?} at {status}: the discriminator must survive, got {document}"
            );
        }
    }

    /// The refusals recorded WITHOUT the member keep their message alone, and the SAME
    /// error shape raised by any other operation still names its class — one row per
    /// listed refusal, plus the operations that share its shape and its status, plus the
    /// refusal a listed SENTENCE does not match.
    #[test]
    fn a_refusal_recorded_without_the_member_keeps_its_message_alone() {
        /// A shape no row of [`NAMES_NO_CLASS`] names, for the rows that check a refusal
        /// the table does not match.
        const OTHER_SHAPE: &str = "TooManyRequestsException";

        /// The sentence a row that names none of its own is driven with.
        const REVISION_TEXT: &str = "The value of RevisionId provided doesn't match the \
                                     policy's latest revision ID.";

        // (case, the operation that answered, the shape, the message, the class expected)
        let mut cases: Vec<(String, &str, &str, String, Option<&str>)> = Vec::new();
        for refusal in NAMES_NO_CLASS {
            // A row that names a sentence is driven with that sentence, completed by a
            // value the caller might have sent, because the fixed half is what it matches.
            let stated = match refusal.states {
                Some(fixed) => format!("{fixed}a-value-the-caller-sent"),
                None => REVISION_TEXT.to_string(),
            };
            cases.push((
                format!("{} answering {}", refusal.operation, refusal.shape),
                refusal.operation,
                refusal.shape,
                stated,
                None,
            ));
            // The same operation answering another shape, and another operation answering
            // the same shape, both still name the class: a row is the pair, not either
            // half of it.
            cases.push((
                format!("{} answering another shape", refusal.operation),
                refusal.operation,
                OTHER_SHAPE,
                REVISION_TEXT.to_string(),
                Some(USER_FAULT),
            ));
            // And a row that names a sentence matches THAT refusal alone: the same
            // operation and shape saying anything else names its class.
            if refusal.states.is_some() {
                cases.push((
                    format!(
                        "{} answering {} about anything else",
                        refusal.operation, refusal.shape
                    ),
                    refusal.operation,
                    refusal.shape,
                    REVISION_TEXT.to_string(),
                    Some(USER_FAULT),
                ));
            }
        }
        // One operation per listed shape that is NOT listed with it: the permission
        // operations take the same revision precondition, and the function-scoped
        // code-signing operations raise the same not-found and conflict shapes about a
        // configuration they merely name.
        for (operation, shape) in [
            ("AddPermission", "PreconditionFailedException"),
            ("RemovePermission", "PreconditionFailedException"),
            ("PutFunctionCodeSigningConfig", "ResourceNotFoundException"),
            ("PutFunctionCodeSigningConfig", "ResourceConflictException"),
            ("GetFunctionCodeSigningConfig", "ResourceNotFoundException"),
            (
                "DeleteFunctionCodeSigningConfig",
                "ResourceConflictException",
            ),
            ("CreateCodeSigningConfig", "InvalidParameterValueException"),
            ("ListCodeSigningConfigs", "InvalidParameterValueException"),
        ] {
            cases.push((
                format!("{operation} answering {shape}"),
                operation,
                shape,
                REVISION_TEXT.to_string(),
                Some(USER_FAULT),
            ));
        }
        for (case, operation, shape, text, expected) in cases {
            let body = format!(r#"{{"__type":"{shape}","message":"{text}"}}"#);
            let answered = with_fault_class(operation, response(412, &body));
            let document = decoded(answered.body().bytes().expect("an in-memory body"));
            assert_eq!(
                document.get(FAULT_CLASS_MEMBER).and_then(Value::as_str),
                expected,
                "case {case:?}: expected the class {expected:?}, got {document}"
            );
            assert_eq!(
                document.get("message").and_then(Value::as_str),
                Some(text.as_str()),
                "case {case:?}: the message must survive, got {document}"
            );
        }
    }

    /// Nothing to name a class on: a body that already names one keeps it, a body that is
    /// not an object and one that is not JSON at all are left alone, and so is every
    /// success.
    #[test]
    fn a_body_that_names_no_class_of_its_own_is_left_alone() {
        let already = r#"{"__type":"ResourceInUseException","Type":"Service","Message":"busy"}"#;
        let answered = with_fault_class("GetFunction", response(400, already));
        assert_eq!(
            answered.body().bytes().expect("an in-memory body"),
            already.as_bytes(),
            "a body that names its own class must be byte-identical"
        );

        for (case, status, body) in [
            ("not an object", 400, r#"["InvalidParameterValueException"]"#),
            ("not JSON", 404, "<Error/>"),
            ("an empty body", 400, ""),
            (
                "a success",
                200,
                r#"{"ReservedConcurrentExecutions":null}"#,
            ),
            ("an empty success", 204, ""),
        ] {
            let answered = with_fault_class("GetFunction", response(status, body));
            assert_eq!(
                answered.body().bytes().expect("an in-memory body"),
                body.as_bytes(),
                "case {case:?}: expected the body untouched"
            );
        }
    }

    /// An OPAQUE refusal of a service-minted token carries its fixed sentence alone,
    /// whichever seam stated it — so the body a HANDLER rendered for a token that addresses
    /// nothing here names no class either, while every other refusal of the same operations,
    /// under the same shape, still names one.
    #[test]
    fn an_opaque_refusal_names_no_class_whichever_seam_stated_it() {
        // The fixed sentence the opaque member is refused with, as the one statement of it
        // spells it.
        let opaque = crate::state::INVALID_CALLBACK_ID_MESSAGE;
        /// The shape that sentence is answered as.
        const OPAQUE_SHAPE: &str = "InvalidParameterValueException";

        // (case, the operation that answered, the shape, the message, the class expected)
        let cases: &[(&str, &str, &str, &str, Option<&str>)] = &[
            // Every operation that binds the opaque member, because being opaque is a
            // property of the token rather than of the operation.
            (
                "a callback completed under an id this service never issued",
                "SendDurableExecutionCallbackSuccess",
                OPAQUE_SHAPE,
                opaque,
                None,
            ),
            (
                "a callback failed under such an id",
                "SendDurableExecutionCallbackFailure",
                OPAQUE_SHAPE,
                opaque,
                None,
            ),
            (
                "a callback kept alive under such an id",
                "SendDurableExecutionCallbackHeartbeat",
                OPAQUE_SHAPE,
                opaque,
                None,
            ),
            // The SAME shape from the same operation over anything else is not the opaque
            // refusal: it quotes the request, so it names its class like every other body.
            (
                "the same operation refusing an oversized payload",
                "SendDurableExecutionCallbackFailure",
                OPAQUE_SHAPE,
                "Request must be smaller than 1048576 bytes for the \
                 SendDurableExecutionCallbackFailure operation",
                Some(USER_FAULT),
            ),
            // And the other refusals of the same callback: a function that is really gone,
            // and a window that has closed.
            (
                "a callback of a function this account no longer holds",
                "SendDurableExecutionCallbackSuccess",
                "ResourceNotFoundException",
                "Function not found",
                Some(USER_FAULT),
            ),
            (
                "a callback whose window has closed",
                "SendDurableExecutionCallbackSuccess",
                "CallbackTimeoutException",
                "The callback operation has timed out",
                Some(USER_FAULT),
            ),
            // The same sentence is no opaque refusal under another shape: the pair is what
            // identifies the refusal.
            (
                "the same sentence under another shape",
                "SendDurableExecutionCallbackSuccess",
                "ResourceNotFoundException",
                opaque,
                Some(USER_FAULT),
            ),
        ];
        for (case, operation, shape, message, expected) in cases {
            let body = serde_json::json!({ "__type": shape, "message": message }).to_string();
            let answered = with_fault_class(operation, response(400, &body));
            let document = decoded(answered.body().bytes().expect("an in-memory body"));
            assert_eq!(
                document.get(FAULT_CLASS_MEMBER).and_then(Value::as_str),
                *expected,
                "case {case:?}: expected the class {expected:?}, got {document}"
            );
            assert_eq!(
                document.get("message").and_then(Value::as_str),
                Some(*message),
                "case {case:?}: the message must survive, got {document}"
            );
        }
    }

    /// A length a renderer advertised is corrected to the body it now describes.
    #[test]
    fn an_advertised_length_describes_the_body_that_names_the_class() {
        let body = r#"{"__type":"InvalidParameterValueException","message":"Invalid parameter."}"#;
        let mut resp = response(400, body);
        resp.headers_mut()
            .insert(CONTENT_LENGTH, body.len().to_string());
        let answered = with_fault_class("GetFunction", resp);
        let bytes = answered.body().bytes().expect("an in-memory body").to_vec();
        assert_eq!(
            answered.headers().get(CONTENT_LENGTH),
            Some(bytes.len().to_string().as_str()),
            "expected the advertised length to describe the rewritten body"
        );
    }
}
