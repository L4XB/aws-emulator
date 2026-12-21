// SPDX-License-Identifier: CC0-1.0

//! How LARGE a request the memory WRITE surface accepts, judged before anything reads it.
//!
//! THE RULE, in two stages, both read off the request's own body length and neither
//! expressible as a modelled constraint:
//!
//! 1. the ENDPOINT reads no body longer than [`MAX_REQUEST_BYTES`] at all: the front door's
//!    own verdict, in the tree's one wrapper for it
//!    (`service_common::front_door::ContentLengthCapped`), stated as the status alone because
//!    that is what the recorded refusal of an oversized event carries — no body, and no error
//!    shape in a header or in it, so a client resolves no modelled error and reports the
//!    status itself;
//! 2. a SUBMISSION of content for long-term extraction is bounded in its own right: the
//!    recorded `IngestData` refuses a request reaching
//!    [`crate::service::payload_bounds::MAX_PAYLOAD_BYTES`] with the modelled
//!    `ValidationException` (HTTP 400) and ingests nothing, whether one payload item reaches
//!    it alone or several reach it together ([`SubmissionCapped`]). `CreateEvent` carries no
//!    such bound on the whole request — the recorded service serves an event of the hundred
//!    conversational entries the model admits, each of the hundred thousand characters it
//!    admits — so only the submission surface is served behind this stage, and what an
//!    EVENT's payload may carry is bounded on the payload itself
//!    ([`crate::service::payload_bounds`]).
//!
//! WHY A WRAPPER AND NOT A LINE IN EACH HANDLER: both bounds are on the request's own length,
//! and a handler is handed its deserialized INPUT — the bytes the caller sent are no longer
//! there to count. A wrapper around the operation is where the request still is, which is
//! also where the real service judges it: ahead of deserialization, of input validation and
//! of the handler.
//!
//! Which requests the stages cover is the memory write surface — `CreateEvent` and
//! `IngestData`, the two calls that hand a container content — read off the modelled URIs
//! (`POST /memories/{memoryId}/events`, `POST /memories/{memoryId}/ingest`, source:
//! `smithy_query(query="operation", operation="CreateEvent,IngestData")`), so every request
//! of either is bounded alike and a request of any other operation is untouched.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use service_common::error_type_locator::ERROR_TYPE_HEADER;
use service_common::front_door::content_length;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The longest request body this endpoint reads at all, in bytes: ten mebibytes.
///
/// A body past it is refused with no error shape named at all, which is what the recorded
/// refusal of an oversized event carries, while a body up to it reaches the application — a
/// payload of the hundred conversational entries the model admits, each of the hundred
/// thousand characters `Content$text` admits, is about that size and is served. The model
/// declares no such bound, so this is the recorded ceiling rather than a modelled one.
pub(crate) const MAX_REQUEST_BYTES: usize = 10 * 1024 * 1024;

/// One submission served behind stage 2: a request reaching `cap` is refused with the
/// modelled `ValidationException` and nothing is ingested, and anything smaller is served by
/// the operation behind this wrapper exactly as it would be without it.
///
/// The modelled auth schemes stay the wrapped operation's own: how large a request may be does
/// not change which schemes sign it.
pub(crate) struct SubmissionCapped<O> {
    operation: O,
    /// The size a request to this operation may not reach, and the size its refusal names.
    cap: usize,
    /// The member the refusal names, as the request carries the submitted content under it.
    member: &'static str,
}

impl<O> SubmissionCapped<O> {
    /// Serve `operation` behind a `cap`-byte submission bound, refused naming `member` — the
    /// member the request carries the submitted content under.
    pub(crate) fn new(operation: O, cap: usize, member: &'static str) -> Self {
        Self {
            operation,
            cap,
            member,
        }
    }
}

impl<O: ErasedOperation> ErasedOperation for SubmissionCapped<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The bound is read before the future is built, so this layer compiles to a branch
        // rather than to one state machine per operation it wraps: a request inside it is
        // served by the future the operation itself built, which this hands straight back.
        //
        // A body whose length is not known here — a streamed body the transport did not
        // buffer and that declared no length — is served: the bound refuses a request that IS
        // over it, not one that might be, which is the shared reading of the endpoint's own
        // cap.
        if content_length(req).is_some_and(|sent| sent >= self.cap) {
            return service_common::served_future::answered(submission_too_large_response(
                self.member,
                self.cap,
            ));
        }
        self.operation.run(svc, req, ctx)
    }

    /// The wrapped operation's modelled auth schemes.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The modelled `ValidationException` (HTTP 400) a submission reaching its cap is refused
/// with, in the envelope this `restJson1` service renders a modelled error in: the shape in
/// `x-amzn-errortype` and in the body's own discriminator, the sentence under `message`, and
/// the reason a constraint failure carries.
///
/// The SENTENCE is the one a payload past the same size is refused with
/// ([`crate::service::payload_bounds::payload_too_large`]), naming the member the request
/// carried the content under, so the two stages of one bound do not word it differently.
fn submission_too_large_response(member: &str, cap: usize) -> RtResponse {
    let body = ::serde_json::json!({
        "__type": VALIDATION_EXCEPTION,
        "message": crate::service::payload_bounds::payload_too_large(member, cap),
        "reason": crate::service::validation::FIELD_VALIDATION_FAILED,
    })
    .to_string();
    let length = body.len();
    let mut response = RtResponse::new(
        StatusCode::try_from(VALIDATION_EXCEPTION_STATUS)
            .expect("the refusal's status is a constant"),
        SdkBody::from(body),
    );
    let headers = response.headers_mut();
    let _ = headers.try_insert("content-type", JSON_CONTENT_TYPE);
    let _ = headers.try_insert("content-length", length.to_string());
    let _ = headers.try_insert(ERROR_TYPE_HEADER, VALIDATION_EXCEPTION);
    response
}

/// The modelled error a refused submission names, and its `@httpError` (source: smithy_query
/// query="operation" operation="IngestData", error `ValidationException`, HTTP 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";
/// See [`VALIDATION_EXCEPTION`].
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The media type this `restJson1` service renders a body in.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The member `IngestData` carries the submitted content's payload under, as a refusal of it
/// names it (source: smithy_query query="operation" operation="IngestData": `source` targets
/// the `ContentSource` union, whose `inline` member targets `InlineMemoryContent$payload`).
pub(crate) const SUBMITTED_PAYLOAD_MEMBER: &str = "source.inline.payload";

/// WHICH memory write a request addresses, for the seam that routes one behind the stages
/// above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MemoryWrite {
    /// `CreateEvent`: `POST /memories/{memoryId}/events`.
    Event,
    /// `IngestData`: `POST /memories/{memoryId}/ingest`.
    Ingest,
}

/// The write `path` addresses, or `None` for a path that addresses neither: the two modelled
/// URIs named in the module header, matched on their segments so the `memoryId` label between
/// them is whatever the request spelled.
///
/// The METHOD is not read here: the one seam that asks this question has already answered the
/// request of any other method ([`crate::service::EmulatedService::override_operation`]), so
/// both writes are routed for the `POST` their model binds and for nothing else.
pub(crate) fn addressed_memory_write(path: &str) -> Option<MemoryWrite> {
    if service_common::nth_path_segment(path, 0) != Some(MEMORIES_SEGMENT)
        || service_common::nth_path_segment(path, 3).is_some()
    {
        return None;
    }
    match service_common::nth_path_segment(path, 2)? {
        EVENTS_SEGMENT => Some(MemoryWrite::Event),
        INGEST_SEGMENT => Some(MemoryWrite::Ingest),
        _ => None,
    }
}

/// The segments of those two URIs.
const MEMORIES_SEGMENT: &str = "memories";
/// See [`MEMORIES_SEGMENT`].
const EVENTS_SEGMENT: &str = "events";
/// See [`MEMORIES_SEGMENT`].
const INGEST_SEGMENT: &str = "ingest";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the two memory writes are the requests these stages cover, at whatever
    /// `memoryId` the request spells, and no other path of this service is.
    #[test]
    fn the_bounds_cover_the_memory_write_surface() {
        // (case, the request path, the write it addresses)
        let rows: [(&str, &str, Option<MemoryWrite>); 7] = [
            (
                "the event write",
                "/memories/m-0123456789/events",
                Some(MemoryWrite::Event),
            ),
            (
                "the ingest write",
                "/memories/m-0123456789/ingest",
                Some(MemoryWrite::Ingest),
            ),
            (
                "an ARN-spelled container's event write",
                "/memories/arn:aws:bedrock-agentcore:us-east-1:123456789012:memory%2Fm-0123456789/events",
                Some(MemoryWrite::Event),
            ),
            (
                "the records listing",
                "/memories/m-0123456789/memoryRecords",
                None,
            ),
            (
                "a read of one event",
                "/memories/m-0123456789/events/1%230a",
                None,
            ),
            (
                "a browser session start",
                "/browsers/b-1/sessions/start",
                None,
            ),
            ("the memories root", "/memories", None),
        ];
        for (case, path, expected) in rows {
            assert_eq!(
                addressed_memory_write(path),
                expected,
                "case {case:?}: expected {expected:?} for {path:?}"
            );
        }
    }

    /// RULE: a submission reaching its cap is refused with the modelled error in this
    /// service's own envelope, naming the member the request carried the content under and
    /// the size it may not reach.
    #[test]
    fn a_submission_past_its_cap_is_the_modelled_error() {
        let response = submission_too_large_response(SUBMITTED_PAYLOAD_MEMBER, 102_400);
        assert_eq!(
            response.status().as_u16(),
            400,
            "expected the modelled error's own status"
        );
        assert_eq!(
            response.headers().get(ERROR_TYPE_HEADER),
            Some(VALIDATION_EXCEPTION),
            "expected the shape a restJson1 client resolves the error by"
        );
        let body = String::from_utf8(
            response
                .body()
                .bytes()
                .expect("the refusal's body is built here")
                .to_vec(),
        )
        .expect("the refusal's body is JSON text");
        let answered: ::serde_json::Value =
            ::serde_json::from_str(&body).expect("the refusal's body is one JSON document");
        assert_eq!(
            answered["message"].as_str(),
            Some("source.inline.payload must not exceed 102400 bytes."),
            "expected the member the request carried the content under, got {body}"
        );
    }
}
