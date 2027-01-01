// SPDX-License-Identifier: CC0-1.0

//! How the ANSWER to one integration call is read: the result a `Task` state reports, and
//! the failure a refusal of that call is to the state that asked for it.
//!
//! Split out of `super`'s file so that file stays inside the project's length limit; the
//! calls themselves are made there ([`super::call_api_as`], which drives the dispatch and
//! hands what came back to [`answered_call_as`]).

use super::*;

/// The sibling modules of `super` this reading reaches, so each is named here as that file
/// names it rather than through the whole path.
use crate::state::{asl, execution_role_session, xml_answer};

/// As [`call_api_as`], with the TEXT the answer's own bytes held beside the answer for a
/// call whose result is those bytes ([`CallAnswer`]).
///
/// What the walk's own calls are made through, because a `Task` state whose `Resource` names
/// a Lambda FUNCTION reports the run's answer itself: the calls made OUTSIDE a walk read an
/// operation's output document and ask for the answer alone ([`call_api_as`]).
pub async fn answered_call_as(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    call: &Call,
    request: &Value,
    signing: Option<&execution_role_session::RoleSession>,
) -> CallAnswer {
    let api = call.api;
    // Parameters the invoked operation cannot be called with at all fail the task on its
    // own parameters, before a request is built out of them ([`unusable_parameters`]).
    if let Some(failed) = unusable_parameters(call, request) {
        return (Err(failed), None);
    }
    let built = match wired(call, request) {
        Ok(built) => built,
        Err(why) => {
            return (
                Err(Failed {
                    error: asl::RUNTIME_ERROR.to_string(),
                    cause: format!(
                        "the request this task would have sent could not be built: {why}"
                    ),
                }),
                None,
            )
        }
    };
    // The call goes to the endpoint the request's own target names when that target
    // carries one ([`addressed_region`]), and to the Region it is handed otherwise: the
    // caller's own, or — for a target named by a value that carries no Region at all —
    // the one it was resolved to before the call was handed over
    // ([`super::target_addressing`]).
    let addressed = addressed_region(call, request);
    let region = addressed.as_deref().unwrap_or(region);
    match dispatch(callback, api, region, built, signing).await {
        Ok(answered) => {
            // How the answer NAMED the request it answered, which a refusal of it reports
            // ([`Refused`]).
            let named_request = answered.header(REQUEST_ID_HEADER);
            let extended_request = answered.header(EXTENDED_REQUEST_ID_HEADER);
            let read = match call.rest {
                // A REST answer's members are spread over its status, its headers and
                // its body, so the operation's own bindings are what reads it; a
                // refusal is read the same way whichever protocol carried it.
                Some(rest) if (200..300).contains(&answered.status) => {
                    Ok(rest.result(&answered, call.family))
                }
                _ => match api.wire {
                    // An `awsQuery` answer is an XML document wrapping the operation's
                    // own result, so the result is read out of that wrapper.
                    Wire::Query { .. } if (200..300).contains(&answered.status) => {
                        query_result(&call.operation, &answered.payload)
                    }
                    // An `ec2Query` answer wraps them in no result element at all, and
                    // names each under the element its own model gives it ([`ec2`]).
                    Wire::Ec2Query { .. } if (200..300).contains(&answered.status) => {
                        ec2::ec2_result(&call.operation, &answered.payload)
                    }
                    _ => answer_of(
                        Called {
                            api,
                            family: call.family,
                            client: call.client(),
                            operation: &call.operation,
                        },
                        answered.status,
                        answered.error_type.as_deref(),
                        &answered.payload,
                        Refused {
                            request_id: named_request.as_deref(),
                            extended_request_id: extended_request.as_deref(),
                        },
                        answered.query_error_code().as_deref(),
                    ),
                },
            };
            // The result of an OPTIMIZED integration is the literal SDK response of
            // the call, which renders each instant the response carries as whole
            // epoch milliseconds and carries the SDK's own response envelope beside
            // the operation's members; a refusal carries no result to wrap. A
            // `Resource` that named the FUNCTION reports the function's own payload
            // out of that response instead.
            let answer = match read {
                // An invocation Lambda SERVED whose function ERRORED is not a result:
                // the unit of work this task is failed, so it is read as the failure it
                // is before any result is built out of the answer.
                Ok(document) => match function_error(call, &document, &answered.payload) {
                    Some(failed) => Err(failed),
                    None if call.invokes.is_some() => Ok(invocation_payload(call, &document)),
                    None => {
                        // Each member the answer carried as TEXT — a header field, an
                        // element of an XML document — is reported as the value the
                        // invoked model types it as ([`in_kinds`]), so what the state
                        // reads is that operation's own output member rather than the
                        // text its wire form carried. A value the invoked model describes
                        // through a UNION keeps the name that model's own protocol gives
                        // the arm it carries: the arm names an answer's own DATA — which
                        // attribute value the table holds — rather than a member of the
                        // invoked operation, and data is never re-spelled.
                        let document = in_instants(
                            in_kinds(document, call.answer_kinds),
                            call.instants,
                            call.family,
                        );
                        match call.sdk_envelope {
                            true => Ok(with_sdk_envelope(document, &answered, call.rest)),
                            false => Ok(document),
                        }
                    }
                },
                other => other,
            };
            // And the TEXT those bytes held, for the one form whose result IS them: a
            // `Resource` that named the FUNCTION reports the run's own answer, so the
            // bytes travel beside the document the walk reads ([`CallAnswer`]).
            let answered_text = call
                .invokes
                .is_some()
                .then(|| String::from_utf8_lossy(&answered.payload).to_string());
            (answer, answered_text)
        }
        Err(why) => (
            Err(Failed {
                error: asl::RUNTIME_ERROR.to_string(),
                cause: format!(
                    "the '{}' call of {} could not be made: {why}",
                    call.operation, api.sdk_id
                ),
            }),
            None,
        ),
    }
}

/// The member a task's result carries the HTTP facts of the call under, as the SDK
/// response reports them: the status the call answered, and its headers under both
/// spellings the SDK exposes them in.
pub(super) const SDK_HTTP_METADATA: &str = "SdkHttpMetadata";

/// The member of that envelope that carries the status the invoked service answered.
pub(super) const SDK_HTTP_STATUS: &str = "HttpStatusCode";

/// The HTTP status the answer to one `Task` state's call came back with, read off the
/// RESULT that call answered.
///
/// The envelope the SDK puts the response's HTTP facts in ([`with_sdk_envelope`]) carries
/// it, and every value in that envelope is the answer's own — so this is the status the
/// invoked service really answered, which is what a trace of the call reports.
///
/// `None` for a result that keeps none of the answer's HTTP facts: the function payload a
/// `Resource` that is a function's ARN reports, the document a callback answered, or text
/// that is no document at all.
#[must_use]
pub fn answered_status(result: &str) -> Option<u16> {
    let document: Value = ::serde_json::from_str(result).ok()?;
    u16::try_from(
        document
            .get(SDK_HTTP_METADATA)?
            .get(SDK_HTTP_STATUS)?
            .as_u64()?,
    )
    .ok()
}

/// What a task whose `Resource` named a Lambda FUNCTION reports out of the
/// invocation's answer: the function's own response payload, the member that operation
/// binds its body to.
///
/// The rest of the answer's members are facts of the API CALL — the status it came
/// back with, the version that ran — rather than of the function's output, and this
/// form is the function's output. An invocation whose function returned nothing
/// answers no payload at all, which is reported as the null document rather than as an
/// object the function did not produce.
///
/// Pure, so the reading is pinned by this module's own tests.
pub(super) fn invocation_payload(call: &Call, document: &Value) -> Value {
    let member = call
        .rest
        .and_then(Rest::response_member)
        .unwrap_or(PAYLOAD_MEMBER);
    document.get(member).cloned().unwrap_or(Value::Null)
}

/// The failure a Lambda invocation that RAN and whose function ERRORED is to the `Task`
/// state that asked for it, or `None` for any other answer.
///
/// An invocation is served with HTTP 200 whether the function returned a value or
/// raised: "The status code in the API response doesn't reflect function errors", and
/// what distinguishes the two is [`FUNCTION_ERROR_MEMBER`], which Lambda sets only when
/// "an error occurred during function execution". A `Task` state's work is the function's
/// RUN, so a run that errored is a failed task rather than a result whose document
/// happens to describe an error — and the name the state reports for it is the error's
/// own class out of the document the run produced, which is what a `Retry` or a `Catch`
/// naming the exception the handler raised matches. A document carrying no class names
/// nothing of the function's own to report, so the failure is reported under the name an
/// unattributable Lambda error is reported by ([`LAMBDA_UNKNOWN_ERROR`]).
///
/// The cause is the error document ITSELF, as the run produced it, so the message and the
/// trace the handler raised reach the client rather than a sentence written here. WHICH
/// rendering of it the state reads is the integration's own: a `Resource` that named the
/// FUNCTION makes the invocation's answer the task's, so the document reaches the state as
/// the run answered it — `answered`, the response body's bytes, text and member order and
/// separators included — while the optimized integration's result is the SDK response,
/// whose `Payload` is a member this emulator read as a document, so there the state reads
/// that document as the integration renders it.
///
/// Pure, so the reading of every answer form is pinned by this module's own tests.
pub(super) fn function_error(call: &Call, document: &Value, answered: &[u8]) -> Option<Failed> {
    if call.api.namespace != LAMBDA_NAMESPACE || call.operation != LAMBDA_INVOKE_OPERATION {
        return None;
    }
    let signal = document
        .get(FUNCTION_ERROR_MEMBER)
        .and_then(Value::as_str)
        .filter(|signal| !signal.is_empty())?;
    let payload = document.get(
        call.rest
            .and_then(Rest::response_member)
            .unwrap_or(PAYLOAD_MEMBER),
    );
    // The error document the run produced, read out of whichever form the payload member
    // carries it in: the AWS SDK family answers that member as the TEXT of the bytes the
    // invocation came back with ([`Body::BlobMember`]), so the document is what that text
    // holds, and the optimized integration answers the document itself.
    let produced = match payload {
        Some(Value::String(text)) => ::serde_json::from_str(text).ok(),
        other => other.cloned(),
    };
    let error = produced
        .as_ref()
        .and_then(|produced| produced.get(ERROR_TYPE_MEMBER))
        .and_then(Value::as_str)
        .filter(|class| !class.is_empty())
        .unwrap_or(LAMBDA_UNKNOWN_ERROR)
        .to_string();
    let cause = match payload {
        Some(Value::String(text)) => text.clone(),
        // A `Resource` that named the FUNCTION makes the invocation's own answer the
        // task's, so the document it reports is the one the run ANSWERED, text and all:
        // the body's bytes as they came back, which is what the function's runtime wrote.
        // The optimized integration reports the SDK response instead, whose `Payload` is
        // a member this emulator read as a document — so what it reports is that document
        // as the integration renders it, which is the text below.
        Some(_) if call.invokes.is_some() && !answered.is_empty() => {
            // Those bytes are a DOCUMENT rather than a sentence, so a document past what
            // the cause member carries is reported as NO cause at all: cutting it would
            // report a fragment of JSON as the document the run answered, which is not what
            // the run answered. A cause this service WORDED is cut instead
            // ([`asl::clip_cause`]), because a sentence cut short still says what
            // happened. The count is of CHARACTERS, which is what the member's own maximum
            // counts.
            match String::from_utf8_lossy(answered).chars().count()
                > asl::MAX_CAUSE_BYTES
            {
                true => String::new(),
                false => String::from_utf8_lossy(answered).to_string(),
            }
        }
        Some(document) => document.to_string(),
        None => format!(
            "{} reported a '{signal}' function error for this invocation, and the run produced \
             no error document",
            call.api.sdk_id
        ),
    };
    Some(Failed { error, cause })
}

/// The member a task's result carries the call's response metadata under: the
/// identifier of the request the call made.
pub(super) const SDK_RESPONSE_METADATA: &str = "SdkResponseMetadata";

/// The header an AWS service names the request it answered in, which the SDK reports
/// as the response's request id.
pub(super) const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The header the services that mint an EXTENDED identifier for an answer name it in
/// (Amazon S3's `x-amz-id-2`, "a special token that helps Amazon Web Services troubleshoot
/// problems"), which the SDK reports as the response's extended request id. A service that
/// mints none carries no such field, so a refusal of its call names none
/// ([`Refused`]).
pub(super) const EXTENDED_REQUEST_ID_HEADER: &str = "x-amz-id-2";

/// How the ANSWER to one call NAMED the request it answered.
///
/// Every AWS answer names the request by an identifier, and the services that mint an
/// EXTENDED one name that beside it ([`EXTENDED_REQUEST_ID_HEADER`]) — both of which the
/// current SDK's own exception message reports, in that order
/// ([`sdk_attempt_metadata`]), so a `Catch` path reading the cause finds the very ids the
/// answer carried. The two travel together because they name ONE answer.
///
/// A field the answer did not carry is `None` rather than invented: a call that was never
/// made names no request at all, and a service that mints no extended id names none.
#[derive(Debug, Clone, Copy, Default)]
pub struct Refused<'a> {
    /// The identifier the answer named the request by.
    pub request_id: Option<&'a str>,
    /// The extended identifier it named beside that one.
    pub extended_request_id: Option<&'a str>,
}

impl<'a> Refused<'a> {
    /// An answer naming the request `request_id` and nothing beside it, which is every
    /// answer of a service that mints no extended identifier.
    #[must_use]
    pub fn named(request_id: Option<&'a str>) -> Self {
        Self {
            request_id,
            extended_request_id: None,
        }
    }
}

/// `document` as a `Task` state reports the literal SDK response of the call that
/// answered it: the operation's own members, plus the envelope the SDK puts the
/// response's HTTP facts in.
///
/// Every value in it is the ANSWER's own — the status the call came back with, and the
/// headers it carried, the request id among them — so a definition reading
/// `$.SdkHttpMetadata.HttpStatusCode` or `$.SdkResponseMetadata.RequestId` reads what
/// the call really answered, and a fact the answer did not carry is reported by
/// nothing rather than filled in: the envelope's members are there because the
/// integration returns them, and each holds exactly what came back. A response whose
/// body is not an object carries no members to put the envelope beside, so it is
/// reported as it stands.
///
/// A header is reported under the FIELD NAME the invoked operation binds it to, which
/// is the name the service writes on the wire and so the name the SDK's own envelope
/// exposes it under: HTTP field names are case-insensitive and the client library this
/// call goes through normalises every one it parses to lower case, so the spelling the
/// envelope reports is read back off that operation's bindings ([`Rest`]) rather than
/// from the parsed answer. A header the operation binds no member to is reported as the
/// answer carried it.
///
/// Pure, so the shape of the envelope is pinned by this module's own tests.
pub(super) fn with_sdk_envelope(document: Value, answered: &Answered, rest: Option<&Rest>) -> Value {
    let Value::Object(mut members) = document else {
        return document;
    };
    // `HttpHeaders` carries one value per header and `AllHttpHeaders` every value a
    // header was repeated with, which is the pair the SDK exposes.
    let mut single = Map::new();
    let mut all: Map<String, Value> = Map::new();
    for (carried, value) in &answered.headers {
        let name = bound_field(rest, carried);
        single.insert(name.clone(), Value::String(value.clone()));
        match all.get_mut(&name).and_then(Value::as_array_mut) {
            Some(values) => values.push(Value::String(value.clone())),
            None => {
                all.insert(name, Value::Array(vec![Value::String(value.clone())]));
            }
        }
    }
    let mut http = Map::new();
    if !single.is_empty() {
        http.insert("AllHttpHeaders".to_string(), Value::Object(all));
        http.insert("HttpHeaders".to_string(), Value::Object(single));
    }
    http.insert(
        SDK_HTTP_STATUS.to_string(),
        Value::Number(answered.status.into()),
    );
    members.insert(SDK_HTTP_METADATA.to_string(), Value::Object(http));
    let mut response = Map::new();
    if let Some(request_id) = answered.header(REQUEST_ID_HEADER) {
        response.insert("RequestId".to_string(), Value::String(request_id));
    }
    members.insert(SDK_RESPONSE_METADATA.to_string(), Value::Object(response));
    Value::Object(members)
}

/// The field name `carried` is reported under: the spelling the invoked operation's
/// own bindings give that header ([`Rest::response_headers`]) where it binds a member
/// to it, and the spelling the answer carried it in where it binds none.
///
/// HTTP field names are case-insensitive, so the two name one header; which of them the
/// envelope reports is what a definition reading `$.SdkHttpMetadata.HttpHeaders` sees,
/// and that is the name the invoked service writes — the one its model states.
///
/// A header the operation binds NO member to — the transport's own `content-type` and
/// `content-length`, the request id — is reported as the answer carried it, because
/// nothing in the operation's model states a spelling for it and this emulator does not
/// invent one.
///
/// Pure, so it is pinned by this module's own tests.
pub(super) fn bound_field(rest: Option<&Rest>, carried: &str) -> String {
    rest.into_iter()
        .flat_map(|rest| rest.response_headers.iter())
        .find(|(_, field)| field.eq_ignore_ascii_case(carried))
        .map_or_else(|| carried.to_string(), |(_, field)| (*field).to_string())
}

/// The result or the failure one answer carries.
///
/// A 2xx answers the response document, which IS the state's result; an operation
/// whose output carries no member answers an empty body, which is the empty
/// document. Anything else is a refusal, reported as the error name Step Functions
/// gives a failed service call — the service as it names it in a task error, and the
/// SDK exception the code it answered is deserialized into ([`Api::task_error`]) — so
/// a definition's `Retry` and `Catch` match on the error the service's own client
/// raises. The cause is that exception's own message ([`sdk_exception_cause`]).
/// A refusal with no code at all is left as ASL's own [`TASK_FAILED_ERROR`].
///
/// `refused` is how the ANSWER named the request it refused in its HEADERS, which the SDK
/// reports in the exception's metadata; an answer that names the request in the error
/// ENVELOPE instead — which is where a form protocol carries it, and where a REST-XML one
/// carries the extended identifier — is read out of the document ([`envelope_request_id`],
/// [`envelope_extended_request_id`]), and a refusal naming none anywhere is reported
/// without one rather than with an invented identifier. `query_code` is the legacy query
/// code the answer named the class by for a service whose model is query-compatible
/// ([`Api::query_compatible`]), which is the code such a service's own client reports.
///
/// Pure, so the reading of every answer form is pinned by this module's own tests.
pub(super) fn answer_of(
    called: Called<'_>,
    status: u16,
    error_type: Option<&str>,
    payload: &[u8],
    refused: Refused<'_>,
    query_code: Option<&str>,
) -> Answer {
    let Called {
        api,
        family,
        operation,
        ..
    } = called;
    let document: Option<Value> = if payload.is_empty() {
        None
    } else {
        // A refusal is read in whichever of the two protocols this crate calls carried
        // it: an AWS JSON body is the document itself, and a REST-XML one carries its
        // `Code` and `Message` as the document's own elements, which is read to the
        // same object so one reading answers for both.
        ::serde_json::from_slice(payload)
            .ok()
            .or_else(|| xml_answer::as_document(payload))
    };
    if (200..300).contains(&status) {
        return Ok(document.unwrap_or_else(|| Value::Object(Map::new())));
    }
    let shape = error_shape(error_type, document.as_ref());
    let named_request = refused
        .request_id
        .map(str::to_string)
        .or_else(|| document.as_ref().and_then(envelope_request_id));
    let named_extended = refused
        .extended_request_id
        .map(str::to_string)
        .or_else(|| document.as_ref().and_then(envelope_extended_request_id));
    let named = Refused {
        request_id: named_request.as_deref(),
        extended_request_id: named_extended.as_deref(),
    };
    let message = document
        .as_ref()
        .and_then(error_message)
        .unwrap_or_default();
    // A gap in this emulator is not the service refusing the call: nothing was run
    // for the task, which is what it reports.
    if shape.as_deref().map(bare_name) == Some(NOT_IMPLEMENTED_CODE) {
        return Err(Failed {
            error: asl::RUNTIME_ERROR.to_string(),
            cause: format!(
                "the '{operation}' operation of {} is not implemented by this emulator, so \
                 nothing was run for this task",
                api.sdk_id
            ),
        });
    }
    let (error, cause) = match shape {
        Some(shape) => (
            // A refusal of an UNAUTHORIZED call is answered BEFORE the invoked
            // operation is reached, by the authorization layer in front of the service
            // and under the class AWS names that refusal by for every service
            // ([`COMMON_ACCESS_DENIED_CODE`]): it names no error shape of that
            // operation's model, so the service's client resolves it to the base
            // exception — which is also how the gate standing in for the same answer
            // reports it ([`super::task_authorization`]). An operation that MODELS an
            // access-denied error of its own answers that error's own class, which the
            // gate names from the model ([`Denied`]).
            match bare_name(&shape) == COMMON_ACCESS_DENIED_CODE {
                true => api.base_error(family),
                false => api.task_error(family, &shape),
            },
            // The code the exception reports is the one that service's own client
            // matches the class on: the legacy query code where the service names
            // one, and the error shape's name where it does not.
            sdk_exception_cause(
                called,
                &message,
                query_code.unwrap_or_else(|| bare_name(&shape)),
                status,
                named,
            ),
        ),
        None => (
            TASK_FAILED_ERROR.to_string(),
            format!(
                "{} answered the '{operation}' call with HTTP {status} and no error code",
                api.sdk_id
            ),
        ),
    };
    Err(Failed { error, cause })
}

/// WHICH call an answer is being read for: the service whose API answered, the
/// integration family whose `Resource` named the call — the two that together decide
/// the error name a refusal is reported under ([`Api::task_error`]) — the client that
/// call was made with, which decides the form a refusal is rendered in
/// ([`SdkClient`]), and the operation it was made on.
#[derive(Debug, Clone, Copy)]
pub(super) struct Called<'a> {
    pub(super) api: &'a Api,
    pub(super) family: Family,
    pub(super) client: SdkClient,
    pub(super) operation: &'a str,
}

/// What an `awsQuery` 2xx answered, as the operation's own output document.
///
/// Such an answer wraps the operation's result in a `<{Operation}Response>` element
/// carrying a `<{Operation}Result>` element and the `<ResponseMetadata>` beside it, so
/// the operation's own members are the children of that result element — which is what
/// this reports ([`xml_answer::as_value`]). An operation whose output carries no
/// member answers no result element, which is the empty document; a document that is
/// not that shape is reported from the response element with its metadata left out,
/// rather than read as members it does not carry.
pub(super) fn query_result(operation: &str, payload: &[u8]) -> Answer {
    let root = xml_answer::read(payload).map_err(|why| Failed {
        error: asl::RUNTIME_ERROR.to_string(),
        cause: format!("the answer to the '{operation}' call could not be read: {why}"),
    })?;
    if let Some(result) = root.child(&format!("{operation}{RESULT_SUFFIX}")) {
        return Ok(xml_answer::as_value(result));
    }
    let mut reported = root.clone();
    reported
        .children
        .retain(|child| child.name != RESPONSE_METADATA_ELEMENT);
    Ok(xml_answer::as_value(&reported))
}

/// The element an `awsQuery` answer wraps the operation's own members in, and the one
/// it carries the call's own metadata in beside them.
pub(super) const RESULT_SUFFIX: &str = "Result";
/// See [`RESULT_SUFFIX`].
pub(super) const RESPONSE_METADATA_ELEMENT: &str = "ResponseMetadata";

/// The cause a failed `Task` reports for a refusal: the message the exception the
/// invoked service's SDK raised carries.
///
/// An AWS SDK renders a service exception as the service's own message followed by the
/// metadata that answer carried, and that rendering is what Step Functions puts in the
/// task's cause — which is why a `Catch` path reading the cause finds the status and the
/// service in it. WHICH rendering is the serving client's
/// ([`sdk_exception_message`]). The ONE rendering of it: a refusal the authorization gate
/// makes on the service's behalf is reported the same way, through that same function. A
/// fact the answer did not carry is left out rather than invented: a refusal naming no
/// request is reported without one, and a refusal carrying no message of its own says
/// which call of which service came back under that code.
pub(super) fn sdk_exception_cause(
    called: Called<'_>,
    message: &str,
    code: &str,
    status: u16,
    refused: Refused<'_>,
) -> String {
    let Called {
        api,
        client,
        operation,
        ..
    } = called;
    let message = match message.is_empty() {
        true => format!("{} refused the '{operation}' call with {code}", api.sdk_id),
        false => message.to_string(),
    };
    sdk_exception_message(api, client, &message, code, status, refused)
}

/// One SDK exception as its own client renders it: the service's sentence, then the
/// metadata the answer carried.
///
/// Step Functions serves its integration flavours through different clients of the
/// invoked service ([`SdkClient`], read off the call by [`Call::client`]), and each
/// generation of client renders a service exception in its own form — so the cause
/// carries the form the SERVING client wrote:
///
/// * the current AWS SDK's message is the sentence followed by ONE parenthesised group of
///   COMMA-separated fields — the service as that SDK's own client names it
///   ([`Api::sdk_error_prefix`]), the status, and EVERY id the answer named the refused
///   request by ([`Refused`]) — and then a second group naming how many attempts the call
///   took ([`sdk_attempt_metadata`]). It names no error code and no proxy;
/// * the EARLIER generation of clients writes the sentence followed by
///   SEMICOLON-separated fields: the name that client carries ([`Api::sdk_client`]), the
///   status, the code the answer named the class by, the refused request, and the proxy
///   the call went through — there is none, so `Proxy: null`.
///
/// Public to this crate because a refusal the emulator answers FOR the invoked service
/// ([`super::task_authorization`]) is the same exception reaching the state the same
/// way: one rendering, so the two cannot drift. `refused` is how the answer named the
/// request it refused, left out where there is none — a call that was never made has no
/// request to name.
pub fn sdk_exception_message(
    api: &Api,
    client: SdkClient,
    message: &str,
    code: &str,
    status: u16,
    refused: Refused<'_>,
) -> String {
    match client {
        SdkClient::Current => {
            sdk_attempt_metadata(api.sdk_error_prefix, message, status, refused)
        }
        SdkClient::Earlier => {
            let request = refused
                .request_id
                .map_or_else(String::new, |id| format!("Request ID: {id}; "));
            format!(
                "{message}{SDK_SERVICE_FIELD}{}{SDK_FIELD_SEPARATOR}{SDK_STATUS_FIELD}{status}\
                 {SDK_FIELD_SEPARATOR}Error Code: {code}{SDK_FIELD_SEPARATOR}{request}Proxy: null)",
                api.sdk_client
            )
        }
    }
}

/// The field an SDK exception's own metadata names the status the answer carried by.
pub(super) const SDK_STATUS_FIELD: &str = "Status Code: ";

/// The HTTP status a REFUSAL this service reported came back with, read off the cause it
/// states.
///
/// Both renderings of an SDK exception put the answer's own status in the exception's
/// metadata under [`SDK_STATUS_FIELD`] — which is why "a `Catch` path reading the cause
/// finds the status and the service in it" — so the status of a refused call is read back
/// from the one place the cause states it, and the reading is stated here beside the two
/// renderings that write it.
///
/// `None` for a cause that states no status: a failure no answer came back for (work this
/// emulator did not run, a call that timed out), and a task whose work ANSWERED and
/// reported a failure of its own, like a function that raised.
#[must_use]
pub fn refused_status(cause: &str) -> Option<u16> {
    let (_, metadata) = cause.rsplit_once(SDK_STATUS_FIELD)?;
    metadata
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok()
}

/// How many attempts the client made for the call a refusal came back from, which the
/// current SDK's rendering reports last.
///
/// One: this emulator's client makes each integration call once and does not make it
/// again, so a refusal is the first attempt's. A `Retry` in the state's own definition
/// does not add to it — each retry is a fresh call, made by a client of its own.
pub(super) const SDK_ATTEMPTS: u32 = 1;

/// The field the OPTIMIZED family's rendering opens its metadata with, and the separator
/// between its fields.
pub(super) const SDK_SERVICE_FIELD: &str = " (Service: ";
/// See [`SDK_SERVICE_FIELD`].
pub(super) const SDK_FIELD_SEPARATOR: &str = "; ";
/// The field that rendering names the refused request by.
pub(super) const SDK_REQUEST_FIELD: &str = "Request ID: ";
/// The field the current SDK's rendering names the EXTENDED identifier of that request by,
/// for a service whose answers carry one ([`EXTENDED_REQUEST_ID_HEADER`]).
pub(super) const SDK_EXTENDED_REQUEST_FIELD: &str = "Extended Request ID: ";

/// The refusal `cause` as the CURRENT AWS SDK renders it, for a cause the EARLIER
/// generation of clients rendered.
///
/// One answer, two renderings ([`sdk_exception_message`]): the EARLIER generation of
/// client states the metadata as semicolon-separated fields and
/// names the service by its own client's name, while the current SDK states them
/// comma-separated with the attempt count and names the service as that SDK does. What a
/// TRACE of the call reports is the current SDK's rendering, because the segments a
/// service records about its own calls are written through that SDK — so a cause the
/// earlier client rendered is re-rendered here, out of the fields it states and the table
/// those names come from, rather than reported in the other client's words.
///
/// `None` for a cause that is not that rendering: one the current SDK already rendered,
/// a failure no service answered at all, and a refusal naming a service this crate holds
/// no wire facts of.
#[must_use]
pub fn current_sdk_rendering(cause: &str) -> Option<String> {
    let (message, metadata) = cause.rsplit_once(SDK_SERVICE_FIELD)?;
    let mut fields = metadata.strip_suffix(')')?.split(SDK_FIELD_SEPARATOR);
    // The first field is the service as the serving client names it; the rendering of the
    // current SDK separates its own fields with commas, so a cause it rendered carries
    // its whole metadata in this one field and names no service of this form.
    let client = fields.next().filter(|client| !client.contains(','))?;
    let api = APIS
        .iter()
        .chain(AWS_SDK_APIS.iter().copied())
        .find(|api| api.sdk_client == client)?;
    let mut status = None;
    let mut request_id = None;
    for field in fields {
        if let Some(digits) = field.strip_prefix(SDK_STATUS_FIELD) {
            status = digits.parse::<u16>().ok();
        }
        if let Some(named) = field.strip_prefix(SDK_REQUEST_FIELD) {
            request_id = Some(named);
        }
    }
    Some(sdk_attempt_metadata(
        api.sdk_error_prefix,
        message,
        status?,
        Refused::named(request_id),
    ))
}

/// A refusal as the CURRENT AWS SDK renders it: `service`'s own sentence, the metadata
/// the answer carried, and how many attempts the call took ([`SDK_ATTEMPTS`]).
///
/// `pub(super)` because a KMS refusal this service relays ([`super::encryption`]) reached
/// it through a client of that same generation, so it is rendered here too rather than
/// worded a second time. `service` is the name that SDK's own client gives the service.
///
/// The ids the answer named the refused request by are written in the order that SDK's own
/// message states them — the request id, and the extended one after it where the answer
/// carried one ([`Refused`]) — and a field the answer did not carry is written by nothing.
pub(crate) fn sdk_attempt_metadata(
    service: &str,
    message: &str,
    status: u16,
    refused: Refused<'_>,
) -> String {
    let request = refused
        .request_id
        .map_or_else(String::new, |id| format!(", {SDK_REQUEST_FIELD}{id}"));
    let extended = refused
        .extended_request_id
        .map_or_else(String::new, |id| format!(", {SDK_EXTENDED_REQUEST_FIELD}{id}"));
    format!(
        "{message} (Service: {service}, {SDK_STATUS_FIELD}{status}{request}{extended}) \
         (SDK Attempt Count: {SDK_ATTEMPTS})"
    )
}

/// The error SHAPE an AWS JSON refusal names: the `X-Amzn-Errortype` header, else the
/// body's `__type` discriminator, else its `code` member.
///
/// The NAMESPACE is kept, because it is what says whose shape the class belongs to: a
/// service's own model, or the request-handling framework in front of it
/// ([`FRAMEWORK_NAMESPACES`]). Only the decoration that is no part of a shape id — a URL
/// after `:` — is dropped.
/// The error SHAPE an AWS JSON refusal names: the `X-Amzn-Errortype` header, else the
/// body's `__type` discriminator, else its `code` member.
///
/// The NAMESPACE is kept, because it is what says whose shape the class belongs to: a
/// service's own model, or the request-handling framework in front of it
/// ([`FRAMEWORK_NAMESPACES`]). Only the decoration that is no part of a shape id — a URL
/// after `:` — is dropped.
pub(super) fn error_shape(error_type: Option<&str>, document: Option<&Value>) -> Option<String> {
    let discriminator = error_type.map(str::to_string).or_else(|| {
        let document = document?;
        ["__type", "code", "Code"]
            .iter()
            .find_map(|member| document.get(*member).and_then(Value::as_str))
            .map(str::to_string)
    })?;
    let named = discriminator
        .split(':')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    (!named.is_empty()).then_some(named)
}

/// The bare name of a shape id: what follows its namespace, read through the tree's one
/// reading of a shape id ([`::service_common::shape_local_name`]).
pub(super) fn bare_name(shape: &str) -> &str {
    ::service_common::shape_local_name(shape)
}

/// The message an AWS JSON refusal carries, under either of the member spellings the
/// protocol allows.
pub(super) fn error_message(document: &Value) -> Option<String> {
    ["message", "Message"]
        .iter()
        .find_map(|member| document.get(*member).and_then(Value::as_str))
        .map(str::to_string)
}

/// The identifier a refusal's own ENVELOPE names the request it answers by, under either
/// of the spellings a form protocol writes it in: `RequestId` in the `awsQuery` envelope
/// and `RequestID` in the `ec2Query` one, read out of the document the refusal was read as
/// ([`xml_answer::as_document`], which carries the envelope's own children beside
/// the error's).
///
/// It is the identifier the SDK reports in the exception's metadata for such a service,
/// which no header of those answers carries — so this is where the id a `Catch` path reads
/// out of the cause comes from.
pub(super) fn envelope_request_id(document: &Value) -> Option<String> {
    ["RequestId", "RequestID"]
        .iter()
        .find_map(|member| document.get(*member).and_then(Value::as_str))
        .filter(|named| !named.is_empty())
        .map(str::to_string)
}

/// The EXTENDED identifier a refusal's own envelope names the answer by, which a REST-XML
/// error document carries as its `HostId` element beside the request id.
///
/// It is the identifier the SDK reports as the response's extended request id, which is
/// what its exception message names after the request id ([`sdk_attempt_metadata`]) — so a
/// refusal of a service that mints one carries both ids a client correlates the call by.
pub(super) fn envelope_extended_request_id(document: &Value) -> Option<String> {
    ["HostId", "HostID"]
        .iter()
        .find_map(|member| document.get(*member).and_then(Value::as_str))
        .filter(|named| !named.is_empty())
        .map(str::to_string)
}
