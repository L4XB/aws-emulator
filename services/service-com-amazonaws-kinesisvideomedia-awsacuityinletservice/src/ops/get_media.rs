// SPDX-License-Identifier: CC0-1.0

//! @op GetMedia
//!
//! Reads a contiguous run of a stream's persisted chunks and answers them as the
//! response payload, in the order this operation states for the stream it returns — by
//! fragment number — framed the way Kinesis Video Streams frames
//! them: each stored chunk INCLUDES the Matroska `Tags` element carrying that chunk's
//! `AWS_KINESISVIDEO_*` metadata, carried into the chunk's own Segment in front of the
//! media it describes, including the continuation token that resumes
//! the stream with the chunks of the session that follow it.
//!
//! Nothing here is canned: every byte of the payload, every fragment number and
//! timestamp, and every continuation token come from [`crate::state`], which the
//! producer path writes through
//! [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment`](crate::state::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::put_fragment).
//! The stream a request addresses is the Kinesis Video Streams control plane's
//! resource, resolved in its registry through
//! [`ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::resolve_stream`](crate::state::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::resolve_stream),
//! so a stream `CreateStream` made is readable here — with an empty payload until a
//! producer writes to it — and `ResourceNotFoundException` is only ever for an
//! identifier that registry does not hold.
//!
//! Before any of that, the call is AUTHORIZED: AWS decides at the IAM layer, ahead of the
//! operation, so this handler asks [`crate::service::authorization`] whether the caller's
//! identity-based policies allow `kinesisvideo:GetMedia` on the stream the request
//! addresses, and a caller they do not allow is refused `AccessDeniedException` (HTTP 403)
//! with nothing resolved and no media served.
//!
//! The call is METERED next, on the rate this operation publishes for itself: "A client can
//! call `GetMedia` up to five times per second per stream", a rate per STREAM, so it is
//! accounted on the stream the read addresses ([`crate::state::read_rate`]) once that stream
//! is resolved and before any media is served. A read past the capacity that rate refills is
//! refused with the class declared for exceeded client calls
//! (`ClientLimitExceededException`, 400), and one that arrives while the stream is already
//! answering as many sessions as it serves at once with the class declared for exceeded
//! client connections (`ConnectionLimitExceededException`, 400) — the two readings of that
//! one published figure. A refused read serves no media, mints no cursor and spends no
//! capacity.
//!
//! Where this emulator stops short of the real service, it stops honestly: a real
//! `GetMedia` holds the connection open and keeps streaming new fragments, while this
//! one ends the session at the newest fragment persisted when the call arrived and
//! hands back the token that resumes there.
//!
//! That token is a RESUMPTION CREDENTIAL this service issued, not a value a caller composes,
//! and a credential has a window: a token is presentable for the span
//! [`crate::state::CONTINUATION_TOKEN_LIFETIME`] states, counted from the instant it was
//! minted, which the token itself carries ([`crate::state::continuation_token`]). A read
//! presenting one past that span is refused with the class the model declares for exactly
//! that — `NotAuthorizedException` (401), "The caller is not authorized to perform an
//! operation on the given stream, or the token has expired" — before the cursor is placed on
//! the stream, so an expired credential never resumes a session and is never answered as
//! text this service cannot decode. A token inside its window resumes the read it was minted
//! for, whatever the log's own cursors have done since.
//!
//! A session that STOPS on an error reports it where `GetMediaOutput$Payload` says such an
//! error is reported — in the payload, as the `AWS_KINESISVIDEO_ERROR_CODE` /
//! `AWS_KINESISVIDEO_ERROR_ID` pair of the chunk framing — because the response of a
//! streaming operation has already been answered 200 by the time its media is produced.
//! A payload is Matroska, so that pair reaches the client the way Matroska carries it: as
//! a level-1 `Tags` element inside a level-0 `Segment`, which for a session that carries
//! no chunk is a Segment the payload opens for it.
//! A request this handler cannot place on the stream at all never starts a session, and is
//! still refused with the modelled error for it.
//!
//! A read that resolved its stream at an address announced for a DIFFERENT stream used the
//! wrong endpoint, which this handler refuses with the modelled `InvalidEndpointException`
//! (400) — the class whose own documentation carries the remedy, re-running
//! `GetDataEndpoint` and retrying at the endpoint it reports
//! ([`crate::service::wrong_endpoint`]).
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetMedia::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back.
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetMedia`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")
//! ```
//!
//! Use this API to retrieve media content from a Kinesis video stream. In the request, you
//! identify the stream name or stream Amazon Resource Name (ARN), and the starting chunk.
//! Kinesis Video Streams then returns a stream of chunks in order by fragment number. You
//! must first call the GetDataEndpoint API to get an endpoint. Then send the GetMedia
//! requests to this endpoint using the --endpoint-url parameter. When you put media data
//! (fragments) on a stream, Kinesis Video Streams stores each incoming fragment and related
//! metadata in what is called a "chunk." For more information, see PutMedia. The GetMedia
//! API returns a stream of these chunks starting from the chunk that you specify in the
//! request. The following limits apply when using the GetMedia API: A client can call
//! GetMedia up to five times per second per stream. Kinesis Video Streams sends media data
//! at a rate of up to 25 megabytes per second (or 200 megabits per second) during a
//! GetMedia session. If an error is thrown after invoking a Kinesis Video Streams media
//! API, in addition to the HTTP status code and the response body, it includes the
//! following pieces of information: x-amz-ErrorType HTTP header – contains a more specific
//! error type in addition to what the HTTP status code provides. x-amz-RequestId HTTP
//! header – if you want to report an issue to AWS, the support team can better diagnose the
//! problem if given the Request Id. Both the HTTP status code and the ErrorType header can
//! be utilized to make programmatic decisions about whether errors are retry-able and under
//! what conditions, as well as provide information on what actions the client programmer
//! might need to take in order to successfully try again. For more information, see the
//! Errors section at the bottom of this topic, as well as Common Errors.
//!
//! ## Input
//!
//! * `StartSelector` (StartSelector) **required** — Identifies the starting chunk to get from
//!   the specified stream.
//! * `StreamARN` (ResourceARN, len 1..1024, pattern
//!   ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$) — The ARN of the
//!   stream from where you want to get the media content. If you don't specify the streamARN,
//!   you must specify the streamName.
//! * `StreamName` (StreamName, len 1..256, pattern ^[a-zA-Z0-9_.-]+$) — The Kinesis video
//!   stream name from where you want to get the media content. If you don't specify the
//!   streamName, you must specify the streamARN.
//!
//! ## Output
//!
//! * `ContentType` (ContentType, len 1..128, pattern ^[a-zA-Z0-9_\.\-]+$) — The content type
//!   of the requested media.
//! * `Payload` (Payload, default "") **required** — The payload Kinesis Video Streams returns
//!   is a sequence of chunks from the specified stream. For information about the chunks, see
//!   . The chunks that Kinesis Video Streams returns in the GetMedia call also include the
//!   following additional Matroska (MKV) tags: AWS_KINESISVIDEO_CONTINUATION_TOKEN (UTF-8
//!   string) - In the event your GetMedia call terminates, you can use this continuation
//!   token in your next request to get the next chunk where the last request terminated.
//!   AWS_KINESISVIDEO_MILLIS_BEHIND_NOW (UTF-8 string) - Client applications can use this tag
//!   value to determine how far behind the chunk returned in the response is from the latest
//!   chunk on the stream. …
//!
//! ## Errors
//!
//! * `ClientLimitExceededException` (HTTP 400) — Kinesis Video Streams has throttled the
//!   request because you have exceeded the limit of allowed client calls. Try making the call
//!   later.
//! * `ConnectionLimitExceededException` (HTTP 400) — Kinesis Video Streams has throttled the
//!   request because you have exceeded the limit of allowed client connections.
//! * `InvalidArgumentException` (HTTP 400) — The value for this input parameter is invalid.
//! * `InvalidEndpointException` (HTTP 400) — Status Code: 400, Caller used wrong endpoint to
//!   write data to a stream. On receiving such an exception, the user must call
//!   GetDataEndpoint with AccessMode set to "READ" and use the endpoint Kinesis Video returns
//!   in the next GetMedia call.
//! * `NotAuthorizedException` (HTTP 401) — Status Code: 403, The caller is not authorized to
//!   perform an operation on the given stream, or the token has expired.
//! * `ResourceNotFoundException` (HTTP 404) — Status Code: 404, The stream with the given
//!   name does not exist.

#[allow(unused_imports)]
use super::types::*;

use ::std::io::Cursor;

use ::webm_iterable::matroska_spec::{Master, MatroskaSpec};
use ::webm_iterable::{WebmIterator, WebmWriter};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetMediaError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetMediaError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.kinesisvideomedia#GetMedia")]
#[derive(Debug)]
pub enum GetMediaErrorModeled {
    ClientLimitExceededException(ClientLimitExceededException),
    ConnectionLimitExceededException(ConnectionLimitExceededException),
    InvalidArgumentException(InvalidArgumentException),
    InvalidEndpointException(InvalidEndpointException),
    NotAuthorizedException(NotAuthorizedException),
    ResourceNotFoundException(ResourceNotFoundException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_media::GetMediaError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all,
/// and what lets this IMPLEMENTED operation answer the two classes its model declares no
/// shape for: the `AccessDeniedException` IAM refuses a call with, and the
/// `InternalFailure` this emulator answers a fault of its own with.
pub type GetMediaError = crate::scaffolded::Scaffolded<GetMediaErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetMediaErrorModeled> for GetMediaError {
    fn from(modeled: GetMediaErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// `InvalidArgumentException` (HTTP 400) — "The value for this input parameter is
/// invalid": the request named no usable starting chunk or no usable stream identifier.
fn invalid_argument(message: impl Into<String>) -> GetMediaError {
    GetMediaErrorModeled::InvalidArgumentException(InvalidArgumentException {
        message: Some(message.into()),
    })
    .into()
}

/// The two input members a `GetMedia` names its stream in, as the model declares them
/// (`smithy_query(query="operation", operation="GetMedia")`): the identifiers this route
/// states the "exactly one of them" refusal in.
const STREAM_NAME_MEMBER: &str = "StreamName";

/// The ARN half of that pair. See [`STREAM_NAME_MEMBER`].
const STREAM_ARN_MEMBER: &str = "StreamARN";

/// The message a `StartSelector$ContinuationToken` this service never issued is refused
/// with: the one fixed sentence Kinesis Video Streams states when it cannot DECODE the
/// token a request presented.
///
/// A continuation token is an opaque value the service itself mints and encodes, so a token
/// it did not mint is a token it cannot decode, whatever text it carries. The whole message
/// is fixed: no part of it comes from the request or from this service's state, which is
/// what keeps a token and a stream name out of an error channel that states neither.
pub const UNDECODABLE_CONTINUATION_TOKEN_MESSAGE: &str = "Illegal embedded sign character";

/// The message a `StartSelector$StartTimestamp` the epoch-millisecond space cannot hold is
/// refused with, in the one cursor resolution that READS that member.
///
/// Fixed text naming the member that missed the requirement and nothing from the request or
/// from this service's state, like every other sentence this route refuses a value with.
const START_TIMESTAMP_OUT_OF_RANGE: &str = "StartSelector.StartTimestamp is out of range.";

/// `InvalidArgumentException` (HTTP 400) for a `StartSelector$AfterFragmentNumber` that
/// names no fragment on the stream the request addressed.
///
/// One condition — a fragment number the request carried that the stream's log does not
/// hold — stated in this family's ONE sentence for it, rendered where that sentence is
/// stated once for both read planes
/// ([`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::invalid_fragment_numbers_message`]),
/// exactly as a stream that is not there to serve is stated once for both. The sentence
/// carries the offending number as the REQUEST sent it and nothing this service's state
/// holds: not the stream's registered name, not its ARN, and not which fragments it does
/// hold, so a refusal tells a caller which of its own values missed the requirement and
/// nothing about the stream.
fn invalid_fragment_number(after: &str) -> GetMediaError {
    invalid_argument(
        ::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::invalid_fragment_numbers_message(
            &[after],
        ),
    )
}

/// `ResourceNotFoundException` (HTTP 404). The modelled shape documents exactly one
/// condition — "The stream with the given name does not exist" — so it is answered for
/// an unresolvable stream identifier and for nothing else.
fn resource_not_found(message: impl Into<String>) -> GetMediaError {
    GetMediaErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: Some(message.into()),
    })
    .into()
}

/// The sentence a read presenting a continuation token whose window has closed is refused
/// with: the modelled class's own documented sentence
/// (`smithy_query(query="shape", shape="NotAuthorizedException")`), without the status-code
/// prefix that documentation leads with — the status is the response's own, and this crate
/// states the other such sentence the same way ([`crate::service::wrong_endpoint::MESSAGE`]).
///
/// Fixed text end to end: a token, a stream name or an ARN from the request reaches it
/// nowhere, so a refusal tells a caller that the credential it presented is no longer current
/// and nothing about the stream behind it.
pub const EXPIRED_CONTINUATION_TOKEN_MESSAGE: &str =
    "The caller is not authorized to perform an operation on the given stream, or the token \
     has expired.";

/// `NotAuthorizedException` (HTTP 401) — the modelled refusal of a read whose presented
/// credential is no longer current: the class declared for the caller not being authorized
/// on the given stream "or the token has expired", answered for a continuation token this
/// service minted whose window has closed ([`crate::state::CONTINUATION_TOKEN_LIFETIME`]).
fn expired_continuation_token() -> GetMediaError {
    GetMediaErrorModeled::NotAuthorizedException(NotAuthorizedException {
        message: Some(EXPIRED_CONTINUATION_TOKEN_MESSAGE.to_string()),
    })
    .into()
}

/// `InvalidEndpointException` (HTTP 400) — the modelled refusal of a read that used the
/// wrong endpoint: it resolved its stream, but at an address announced for another one.
/// The sentence is the class's own, stated once for both of this endpoint's data routes
/// ([`crate::service::wrong_endpoint`]).
fn invalid_endpoint() -> GetMediaError {
    GetMediaErrorModeled::InvalidEndpointException(InvalidEndpointException {
        message: Some(crate::service::wrong_endpoint::MESSAGE.to_string()),
    })
    .into()
}

/// The sentence a read past the stream's published CALL rate is refused with: the class's
/// own, which carries the remedy a throttled client follows.
///
/// Fixed text end to end. The rate is PUBLISHED for the operation rather than stated per
/// call, so the sentence carries no name, identifier or value from the request and nothing
/// from this store: what a throttled caller has to know is that the request was throttled
/// and that the call can be made later.
pub const CLIENT_CALL_LIMIT_MESSAGE: &str =
    "Kinesis Video Streams has throttled the request because you have exceeded the limit of \
     allowed client calls. Try making the call later.";

/// The sentence a read that arrived while the stream was already answering as many sessions
/// as it serves at once is refused with: the other class's own, fixed text for the same
/// reason.
pub const CLIENT_CONNECTION_LIMIT_MESSAGE: &str =
    "Kinesis Video Streams has throttled the request because you have exceeded the limit of \
     allowed client connections.";

/// `ClientLimitExceededException` (HTTP 400) — the modelled refusal of a read past the
/// capacity the stream's published call rate refills ([`crate::state::read_rate`]).
fn client_limit_exceeded() -> GetMediaError {
    GetMediaErrorModeled::ClientLimitExceededException(ClientLimitExceededException {
        message: Some(CLIENT_CALL_LIMIT_MESSAGE.to_string()),
    })
    .into()
}

/// `ConnectionLimitExceededException` (HTTP 400) — the modelled refusal of a read that
/// arrived while the stream was already answering as many `GetMedia` sessions as it serves
/// at once ([`crate::state::read_rate`]).
fn connection_limit_exceeded() -> GetMediaError {
    GetMediaErrorModeled::ConnectionLimitExceededException(ConnectionLimitExceededException {
        message: Some(CLIENT_CONNECTION_LIMIT_MESSAGE.to_string()),
    })
    .into()
}

/// The connection one admitted `GetMedia` holds on its stream while the session is being
/// served, given back once it has been answered.
///
/// A `GetMedia` call holds its connection for the session it serves, so what the stream is
/// serving together is what this endpoint has not answered yet — and a count left raised by a
/// path that returned early would have the stream refuse connections for ever. So the
/// connection is given back by a GUARD, which every path out of the handler releases: the one
/// that stops a session with an error in its payload, the one that serves it, and an
/// unwinding one.
///
/// Constructed holding NO connection and armed by the read the stream admitted
/// ([`Self::opened`]), because the stream a call addresses is only known once it has been
/// resolved. It takes this service's store on release, so the handler constructs it BEFORE it
/// locks that store: locals are dropped in reverse order, so the session's lock is released
/// before this guard takes it.
struct OpenReadSession {
    /// This service's store, where the stream's rate is held.
    state: ::engine::ServiceState<
        crate::state::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState,
    >,
    /// The `StreamARN` of the stream whose connection is held, once a read has been admitted
    /// on it; `None` for a call that was never admitted, which holds nothing to give back.
    stream_arn: Option<String>,
}

impl OpenReadSession {
    /// A guard holding no connection yet: what a call that has not been metered holds.
    fn none(
        state: ::engine::ServiceState<
            crate::state::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState,
        >,
    ) -> Self {
        Self {
            state,
            stream_arn: None,
        }
    }

    /// Record that the stream `stream_arn` names admitted this read, so the connection it
    /// took is given back when the session ends.
    fn opened(&mut self, stream_arn: &str) {
        self.stream_arn = Some(stream_arn.to_string());
    }
}

impl Drop for OpenReadSession {
    fn drop(&mut self) {
        if let Some(stream_arn) = self.stream_arn.take() {
            self.state.lock().finished_read(&stream_arn);
        }
    }
}

// ---------------------------------------------------------------------------
// The companion member a `StartSelector` type requires, and how its absence is
// stated.
// ---------------------------------------------------------------------------
//
// `StartSelector$StartSelectorType` is the only `@required` member of the shape:
// `AfterFragmentNumber`, `StartTimestamp` and `ContinuationToken` are all optional
// (`smithy_query(query="shape", shape="StartSelector")`), so WHICH of the three a
// selector type needs is this handler's rule rather than the schema's. The model
// declares one error class for every one of them — `InvalidArgumentException`, "The
// value for this input parameter is invalid" — so the MESSAGE is the only thing that
// says which member was missing, and Kinesis Video Streams words it the same way for
// all three: the requirement that was not met, then the whole selector as the request
// carried it.

/// One class of "the selector named a type whose companion member is absent" refusal:
/// the requirement the sentence leads with, and how that sentence spells the member the
/// selector arrived in.
///
/// Both are FIXED text per class — the fragment-number class names the selector TYPE
/// that needed a companion, the other two name the absent MEMBER, and the two spellings
/// of `StartSelector` are the service's own — so they are stated here, once, beside the
/// one renderer of the selector itself.
#[derive(Clone, Copy, Debug)]
struct MissingCompanion {
    /// What the sentence says must be specified.
    requirement: &'static str,
    /// How the sentence spells the `StartSelector` member it then renders.
    selector: &'static str,
}

/// `FRAGMENT_NUMBER` with no `AfterFragmentNumber` — "Start with the chunk after a
/// specific fragment" names no fragment.
const FRAGMENT_NUMBER_WITHOUT_FRAGMENT: MissingCompanion = MissingCompanion {
    requirement: "FRAGMENT_NUMBER",
    selector: "startSelector",
};

/// `PRODUCER_TIMESTAMP` or `SERVER_TIMESTAMP` with no `StartTimestamp` — a timestamp
/// selector names no timestamp. One class for both types: the sentence states the absent
/// member, and the selector rendering beside it carries which of the two was asked for.
const TIMESTAMP_WITHOUT_START: MissingCompanion = MissingCompanion {
    requirement: "Start Timestamp",
    selector: "StartSelector",
};

/// `CONTINUATION_TOKEN` with no `ContinuationToken` — a resumption names no cursor.
const CONTINUATION_TOKEN_WITHOUT_TOKEN: MissingCompanion = MissingCompanion {
    requirement: "ContinuationToken",
    selector: "StartSelector",
};

/// The refusal for a selector missing the companion member its type requires:
/// `InvalidArgumentException` (HTTP 400) stating the requirement and then the selector
/// the request carried.
fn missing_companion(class: MissingCompanion, selector: &StartSelector) -> GetMediaError {
    invalid_argument(format!(
        "{} must be specified for {} : {}",
        class.requirement,
        class.selector,
        rendered_start_selector(selector)
    ))
}

/// The `StartSelector` a request carried, rendered as a modelled structure renders: the
/// shape's name over its four members, in the order the model declares them, each either
/// the value the request stated for it or the one spelling of a member the request left
/// unset.
///
/// Both the form and that spelling are the shared ones every clause of this emulator
/// quotes a structure through (`service_common::validation::rendered_record` over
/// `service_common::validation::UNSET_MEMBER`), so the sentence above and a boundary
/// clause about the same selector cannot render one value two ways. The member names are
/// the API's own lower-camel spellings, which is how this family's messages name them.
fn rendered_start_selector(selector: &StartSelector) -> String {
    let timestamp = selector.start_timestamp.as_ref().map(stated_instant);
    ::service_common::validation::rendered_record(
        "StartSelector",
        &[
            ("startSelectorType", selector.start_selector_type.as_str()),
            (
                "afterFragmentNumber",
                stated_or_unset(selector.after_fragment_number.as_deref()),
            ),
            (
                "startTimestamp",
                timestamp
                    .as_deref()
                    .unwrap_or(::service_common::validation::UNSET_MEMBER),
            ),
            (
                "continuationToken",
                stated_or_unset(selector.continuation_token.as_deref()),
            ),
        ],
    )
}

/// A string member as the rendering above states it: the value the request carried, or the
/// unset spelling when it carried none.
fn stated_or_unset(value: Option<&str>) -> &str {
    value.unwrap_or(::service_common::validation::UNSET_MEMBER)
}

/// An instant as the rendering above states it: the RFC 3339 date-time form, which is both
/// what Smithy's `date-time` is and what an SDK prints a timestamp member as.
///
/// An instant the date-time formatter cannot express keeps the epoch-second number the
/// request carried, rather than being stated as a member that was never sent.
fn stated_instant(value: &::aws_smithy_types::DateTime) -> String {
    value
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|_| value.secs().to_string())
}

/// Half a millisecond, in nanoseconds: what [`wire_timestamp_millis`] adds before it
/// divides, which is what makes that division round to the nearest millisecond.
const HALF_MILLISECOND_NANOS: i64 = 500_000;

/// A timestamp a request carried, in epoch milliseconds at the NEAREST millisecond, or
/// `None` for one the platform's millisecond space cannot hold.
///
/// Millisecond is the resolution this archive stamps a fragment at, and the resolution a
/// caller's timestamp has to be read at to name one: these protocols carry a timestamp as
/// epoch SECONDS with a fractional part, and a decimal fraction of a second is not a
/// binary fraction (`…9.484` arrives as `…9.48399996…`), so taking the sub-second nanos as
/// they stand and dividing them down would place a cursor one millisecond BEFORE the
/// instant the caller named. The sibling read plane reads the same wire form at the same
/// resolution
/// ([`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::date_time_millis`]),
/// so one archive is queried in one integer space.
///
/// A sub-second part that rounds up to a full second carries into the seconds, because
/// `secs * 1000 + 1000` is the next second in that same space.
fn wire_timestamp_millis(value: &::aws_smithy_types::DateTime) -> Option<i64> {
    value.secs().checked_mul(1000).and_then(|millis| {
        millis.checked_add((i64::from(value.subsec_nanos()) + HALF_MILLISECOND_NANOS) / 1_000_000)
    })
}

/// One fragment's SERVER stamp — the instant this service received it — in epoch
/// milliseconds. The stamp every selector that reads receive order resolves its cursor
/// from, the one every emitted chunk's `AWS_KINESISVIDEO_SERVER_TIMESTAMP` states, and the
/// one its `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW` is measured in.
fn server_millis_of(fragment: &crate::state::Fragment) -> i64 {
    crate::state::epoch_millis(fragment.server_timestamp)
}

/// One fragment's PRODUCER stamp — the instant the producer says it was captured — in
/// epoch milliseconds. The order [`crate::state::MediaStream::fragments`] is held in, the
/// stamp the selector that reads capture order resolves its cursor from, and the one every
/// emitted chunk's `AWS_KINESISVIDEO_PRODUCER_TIMESTAMP` states.
fn producer_millis_of(fragment: &crate::state::Fragment) -> i64 {
    crate::state::epoch_millis(fragment.producer_timestamp)
}

/// The greatest stamp any held fragment carries of the one `stamp` reads, or `0` for a log
/// that holds nothing.
fn newest_stamp(
    fragments: &[crate::state::Fragment],
    stamp: impl Fn(&crate::state::Fragment) -> i64,
) -> i64 {
    fragments.iter().map(stamp).max().unwrap_or_default()
}

/// Where a session starts, given which of the log's fragments the read has to DELIVER:
/// the LOWEST index of those fragments, and the end of the log when it has none to
/// deliver.
///
/// The one rule every cursor this handler resolves from a fragment's own properties
/// follows. A session is a CONTIGUOUS run of the log to its end, and the log is held in one
/// order only — by the instant the producer captured each fragment at
/// ([`crate::state::MediaStream::fragments`]) — so for any OTHER property of a fragment
/// index order and that property's order need not agree: the first fragment the read has to
/// deliver can sit behind another it also has to deliver, and starting at the one named
/// instead would leave that other fragment undelivered by every read of that kind. Taking
/// the lowest index leaves none of them behind, at the cost of also re-delivering the
/// chunks that sit between them in the log — which is the safe side, since a repeated chunk
/// is media the client already has while a skipped one is media no read would ever hand it
/// (the same reading the continuation tokens a session hands out follow). Where the log IS
/// ordered by the property being read, that index is the only one that qualifies anyway.
fn cursor_delivering(
    fragments: &[crate::state::Fragment],
    delivers: impl Fn(&crate::state::Fragment) -> bool,
) -> usize {
    fragments
        .iter()
        .position(delivers)
        .unwrap_or(fragments.len())
}

/// Where a session starts when the chunk it has to start with is named by one of a
/// fragment's two timestamps: the cursor of the fragments stamped at or after the instant
/// `wanted` resolves to ([`cursor_delivering`]).
///
/// The chunks that CONTAIN the instant `wanted` are the ones carrying the newest stamp that
/// is not after it, and the session delivers them and everything stamped later, so a run of
/// fragments sharing one instant is delivered whole rather than reduced to its newest
/// member. An instant older than every fragment carries no such stamp, so every fragment
/// held is one the read has to deliver and the cursor lands on the earliest chunk.
fn cursor_from_stamp(
    fragments: &[crate::state::Fragment],
    stamp: impl Fn(&crate::state::Fragment) -> i64,
    wanted: i64,
) -> usize {
    let covering = fragments
        .iter()
        .filter_map(|fragment| {
            let at = stamp(fragment);
            (at <= wanted).then_some(at)
        })
        .max();
    cursor_delivering(fragments, |fragment| match covering {
        Some(covering) => stamp(fragment) >= covering,
        None => true,
    })
}

/// Where a session starts when the chunk it has to start with is THE LATEST CHUNK on the
/// stream: the cursor of the ONE fragment this stream numbered last ([`cursor_delivering`]),
/// and the end of a log that holds no chunk at all.
///
/// "NOW - Start with the latest chunk on the stream" names ONE chunk — the newest — which
/// the model states beside "EARLIEST - Start with earliest available chunk on the stream",
/// so the two name the same chunk only for a log holding one. Which chunk is the newest is
/// the order this service RECEIVED the log's fragments in, and the finest receive order the
/// archive holds is the stream's own NUMBERING: one number is minted per fragment as it is
/// taken in ([`crate::state::MediaStream::next_fragment_number`]), so it separates fragments
/// a coarser proxy cannot. The server STAMP is such a proxy — it has millisecond resolution
/// and one ingest session dates every fragment it takes at the instant the request arrived
/// ([`crate::service::put_media`]) — so resolving this from the newest stamp would start the
/// session at the first chunk of the newest producer session rather than at its latest, and
/// for a log one session wrote would answer the whole backlog an `EARLIEST` read answers.
///
/// The session still runs contiguously from there to the end of the log, as every cursor
/// this handler resolves does ([`cursor_delivering`]): the log is held in capture order, so
/// a chunk the producer captured after the latest-received one sits behind it in the log and
/// is carried with it.
fn cursor_at_the_latest_chunk(fragments: &[crate::state::Fragment]) -> usize {
    let latest = fragments
        .iter()
        .map(|fragment| fragment.fragment_number.as_str())
        .max_by(|left, right| fragment_number_order(left, right));
    match latest {
        Some(latest) => {
            cursor_delivering(fragments, |fragment| fragment.fragment_number == latest)
        }
        None => fragments.len(),
    }
}

/// Where a session starts when the chunk it has to start with is named by the fragment it
/// starts AFTER: the cursor of the fragments this stream numbered after `after`
/// ([`cursor_delivering`]).
///
/// "FRAGMENT_NUMBER - Start with the chunk after a specific fragment" makes the caller's
/// value a resumption cursor over the stream's NUMBERING, so the chunks the read has to
/// deliver are the ones whose number the stream minted after that one
/// ([`fragment_number_order`] states that numbering's order). Numbers are minted in the
/// order fragments are RECEIVED while the log is held in capture order
/// ([`crate::state::MediaStream::fragments`]), so a fragment numbered later can sit at a
/// lower index, which is why this is resolved like any other cursor over a property the
/// index order need not run with rather than as the named fragment's own index plus one.
fn cursor_after_fragment_number(fragments: &[crate::state::Fragment], after: &str) -> usize {
    cursor_delivering(fragments, |fragment| {
        fragment_number_order(&fragment.fragment_number, after) == ::std::cmp::Ordering::Greater
    })
}

/// The order the chunks of one session are WRITTEN into the payload: the offsets into
/// `run`, the contiguous slice of the log the session delivers, ordered by the fragment
/// number each of those chunks carries.
///
/// The returned stream's order is the operation's own: "Kinesis Video Streams then returns
/// a stream of chunks in order by fragment number." WHICH chunks a session delivers is a
/// contiguous run of the log the cursor names, and the log is held in one order only — by
/// the instant the producer captured each fragment at
/// ([`crate::state::MediaStream::fragments`]) — so the run's index order is not the
/// numbering's wherever a producer session names instants an earlier one already covered.
/// The payload is therefore written in this order and not in the order the run sits in the
/// log, so a client stitching chunks by the documented ordering reads them as the
/// documentation states.
///
/// A stable sort, so two chunks whose numbers compare equal — which the stream's own
/// numbering never mints, since a number names one chunk of a stream for its whole
/// lifetime — keep the order the log holds them in rather than an arbitrary one.
fn delivery_order(run: &[crate::state::Fragment]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..run.len()).collect();
    order.sort_by(|left, right| {
        fragment_number_order(
            &run[*left].fragment_number,
            &run[*right].fragment_number,
        )
    });
    order
}

/// Order two fragment numbers as the stream's numbering orders them: by the VALUE of the
/// decimal number each spells.
///
/// One ingest records one fragment on BOTH read planes of a stream
/// ([`crate::state::ComAmazonawsKinesisvideomediaAwsacuityinletserviceState::ingest_fragment`]),
/// and both order that stream's fragments by the stream's own numbering — here the chunks
/// of a payload, the cursor a `FRAGMENT_NUMBER` selector resolves and the chunk the latest
/// one is, there the archived fragment list — so the order is stated ONCE, by the sibling
/// read plane's
/// [`::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::fragment_number_order`],
/// rather than by a second comparison here that could drift from it. That statement reads a
/// number at the modelled `FragmentNumberString` width, which is wider than any integer type
/// this platform has, and compares any other text as it stands, so the result is a total
/// order over whatever a log holds rather than a panic.
fn fragment_number_order(left: &str, right: &str) -> std::cmp::Ordering {
    ::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::fragment_number_order(
        left, right,
    )
}

// ---------------------------------------------------------------------------
// Chunk framing: the Matroska `Tags` element Kinesis Video Streams adds to each
// chunk it returns.
// ---------------------------------------------------------------------------
//
// `GetMediaOutput$Payload` is documented as "a sequence of chunks from the specified
// stream" whose chunks "also include the following additional Matroska (MKV) tags:
// AWS_KINESISVIDEO_CONTINUATION_TOKEN, AWS_KINESISVIDEO_MILLIS_BEHIND_NOW,
// AWS_KINESISVIDEO_FRAGMENT_NUMBER, AWS_KINESISVIDEO_SERVER_TIMESTAMP,
// AWS_KINESISVIDEO_PRODUCER_TIMESTAMP", and "if an error occurs" the further pair
// AWS_KINESISVIDEO_ERROR_CODE / AWS_KINESISVIDEO_ERROR_ID over an enumerated catalog of
// conditions. That is the only place the continuation token reaches the client, and the
// only channel the model gives an error that stops a session that has already been
// answered, so the framing is part of this operation's contract.
//
// `Tags` is a LEVEL-1 Matroska element — a child of the Segment — and the values it
// carries describe the chunk they were written for, so the element belongs INSIDE that
// chunk's own Segment, in front of the media it describes: the payload's chunks
// "include" these tags rather than being followed by them. A stored chunk is a complete
// Matroska document (the ingest plane closes the Segment of every chunk it writes), so
// carrying an element into one means writing into its element TREE — which is the
// maintained Matroska reader/writer's business and not this emulator's: a served chunk
// is read with `webm-iterable`'s reader and written back with that crate's writer,
// element for element, so nothing the producer wrote is dropped or re-muxed. It is the
// reading the same stream's archive plane serves its chunks by, so one producer reads
// the live chunks and the archived ones by one rule.
//
// Stored bytes that are not such a document have no tree to carry the element in, and
// the error that stops a session belongs to no chunk at all: those are the one `Tags`
// element this handler writes itself, from fixed Matroska elements whose ids the
// Matroska specification defines and whose sizes are EBML variable-size integers
// (RFC 8794 section 4). The payload a stopped session answers carries no media bytes at
// all, so it is the Matroska DOCUMENT that element is read as — the element inside a
// level-0 `Segment` opened for it ([`inside_a_segment`]), since a reader places a
// level-1 element inside a Segment and refuses one written at the top level, which is
// the same reason the ingest plane opens a Segment for a container that carried none
// ([`crate::service::matroska`]).


/// Matroska `Tags` (level-1 master element). Element ids are written verbatim: an id
/// is itself already an EBML variable-size integer.
pub const ID_TAGS: &[u8] = &[0x12, 0x54, 0xC3, 0x67];
/// Matroska `Tag` (a group of `SimpleTag`s inside `Tags`).
pub const ID_TAG: &[u8] = &[0x73, 0x73];
/// Matroska `Targets` (what a `Tag` describes; empty for a tag on the whole Segment).
pub const ID_TARGETS: &[u8] = &[0x63, 0xC0];
/// Matroska `SimpleTag` (one name/value pair).
pub const ID_SIMPLE_TAG: &[u8] = &[0x67, 0xC8];
/// Matroska `TagName` (the pair's name, UTF-8).
pub const ID_TAG_NAME: &[u8] = &[0x45, 0xA3];
/// Matroska `TagString` (the pair's value, UTF-8).
pub const ID_TAG_STRING: &[u8] = &[0x44, 0x87];
/// Matroska `Segment` (level 0): the parent the Matroska element hierarchy places a
/// level-1 element inside, so the parent a `Tags` element is SERVED and READ inside
/// ([`inside_a_segment`]).
pub const ID_SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];

/// How much media one `GetMedia` session carries before it ends and hands back the
/// continuation token that resumes there.
///
/// A real session streams continuously, at a rate this operation's documentation
/// states as "up to 25 megabytes per second"; this emulator answers one buffered
/// response, so it bounds a session at one second of that documented (decimal) rate
/// rather than at the size of the whole stream. A session always carries at least one
/// chunk, so a stream of larger fragments still makes progress.
const MAX_SESSION_BYTES: usize = 25_000_000;

/// Room allowed per chunk for its `Tags` element: five `SimpleTag`s of a tag name and
/// a short decimal value. Counted against [`MAX_SESSION_BYTES`] alongside the media
/// bytes, so a run of tiny chunks cannot carry an unbounded amount of framing past the
/// session bound, and reused as the response buffer's allocation hint. The element
/// itself is always written in full, whatever its size.
const TAGS_ELEMENT_BUDGET: usize = 256;

/// Append the EBML variable-size integer (RFC 8794 section 4.4) encoding `size`,
/// in the shortest width that can hold it.
fn push_ebml_size(out: &mut Vec<u8>, size: u64) {
    for width in 1..=8usize {
        let bits = 7 * width;
        // VINT_DATA of all ones is reserved for "unknown size", so the largest
        // representable length at this width is two less than the power of two.
        let max = (1u64 << bits) - 2;
        if size <= max {
            // The marker bit sits immediately above the VINT_DATA bits, which puts
            // the whole value in exactly `width` big-endian bytes.
            let encoded = (size | (1u64 << bits)).to_be_bytes();
            out.extend_from_slice(&encoded[8 - width..]);
            return;
        }
    }
    // Unreachable: `size` is a slice length, and no slice here approaches 2^56 - 2
    // bytes. Fail loudly in a test build rather than emit a differently-shaped
    // element; 0xFF, the "unknown size" VINT, is the honest encoding of a length this
    // writer cannot state.
    debug_assert!(false, "element body of {size} bytes exceeds the largest EBML size");
    out.push(0xFF);
}

/// Append one EBML element: its id, its size, then `body`.
///
/// The writer of the one `Tags` element written outside a document; a chunk's own
/// framing is carried into its element tree by the maintained Matroska writer instead
/// ([`carried_into_segment`]). `tests/all/get_media.rs` carries the inverse reader that
/// checks what this writes.
pub fn push_ebml_element(out: &mut Vec<u8>, id: &[u8], body: &[u8]) {
    out.extend_from_slice(id);
    push_ebml_size(out, body.len() as u64);
    out.extend_from_slice(body);
}

/// The `AWS_KINESISVIDEO_*` name/value pairs one returned chunk's framing states: the
/// five values `GetMediaOutput$Payload` documents for a chunk. Both timestamps are epoch
/// milliseconds, the unit the service reports them in.
fn kvs_tag_pairs(
    fragment_number: &str,
    server_timestamp_millis: i64,
    producer_timestamp_millis: i64,
    continuation_token: &str,
    millis_behind_now: i64,
) -> Vec<(&'static str, String)> {
    vec![
        (
            "AWS_KINESISVIDEO_FRAGMENT_NUMBER",
            fragment_number.to_string(),
        ),
        (
            "AWS_KINESISVIDEO_SERVER_TIMESTAMP",
            server_timestamp_millis.to_string(),
        ),
        (
            "AWS_KINESISVIDEO_PRODUCER_TIMESTAMP",
            producer_timestamp_millis.to_string(),
        ),
        (
            "AWS_KINESISVIDEO_CONTINUATION_TOKEN",
            continuation_token.to_string(),
        ),
        (
            "AWS_KINESISVIDEO_MILLIS_BEHIND_NOW",
            millis_behind_now.to_string(),
        ),
    ]
}

/// The whole payload a session an error stopped answers with: the `Tags` element carrying
/// the other pair `GetMediaOutput$Payload` documents — "The following tags will be present
/// if an error occurs: AWS_KINESISVIDEO_ERROR_CODE … AWS_KINESISVIDEO_ERROR_ID" — for the
/// condition that stopped it, as a Matroska document of its own.
///
/// That payload carries no chunk whose Segment the element could be carried into, so the
/// document opens a Segment for it ([`inside_a_segment`]): the payload is "Matroska (MKV)
/// tags", and `Tags` is a level-1 element a reader places inside a Segment and refuses at
/// the top level, so a client demuxing this payload reads the reported condition only
/// inside one.
fn kvs_error_tags_document(stop: SessionStop) -> Vec<u8> {
    inside_a_segment(&tags_element(&[
        ("AWS_KINESISVIDEO_ERROR_CODE", stop.code.to_string()),
        ("AWS_KINESISVIDEO_ERROR_ID", stop.id.to_string()),
    ]))
}

/// The bytes of a level-1 `element` as the Matroska document that element is read as:
/// inside the level-0 `Segment` the Matroska element hierarchy places it in.
///
/// The ONE statement of that framing, used wherever this handler needs the element as a
/// document rather than as a child of a stored chunk's own Segment: the payload a stopped
/// session answers with ([`kvs_error_tags_document`]) and the bytes the element is read
/// back out of as the tree a chunk's Segment carries ([`tags_tree`]).
fn inside_a_segment(element: &[u8]) -> Vec<u8> {
    let mut document = Vec::new();
    push_ebml_element(&mut document, ID_SEGMENT, element);
    document
}

/// One Matroska `Tags` element over `pairs`: a single `Tag` holding one `SimpleTag` per
/// name/value pair, in the order given, in front of an empty `Targets`.
///
/// The ONE statement of this operation's framing, whichever of its two forms a chunk is
/// served in: written straight as bytes for the element that sits OUTSIDE any document —
/// media that is not a Matroska document this can carry it into, and the error that stops
/// a session, whose payload is that element as a document of its own
/// ([`kvs_error_tags_document`]) — and read back out of those same bytes as the element
/// tree [`tags_tree`] carries into a chunk's Segment.
fn tags_element(pairs: &[(&str, String)]) -> Vec<u8> {
    let mut tag_body = Vec::new();
    // What the tag describes, stated as Matroska states "the whole Segment": an empty
    // `Targets`, which is the one child a `Tag` is required to carry.
    push_ebml_element(&mut tag_body, ID_TARGETS, &[]);
    for (name, value) in pairs {
        let mut simple_tag = Vec::new();
        push_ebml_element(&mut simple_tag, ID_TAG_NAME, name.as_bytes());
        push_ebml_element(&mut simple_tag, ID_TAG_STRING, value.as_bytes());
        push_ebml_element(&mut tag_body, ID_SIMPLE_TAG, &simple_tag);
    }
    let mut tags_body = Vec::new();
    push_ebml_element(&mut tags_body, ID_TAG, &tag_body);
    let mut element = Vec::new();
    push_ebml_element(&mut element, ID_TAGS, &tags_body);
    element
}

/// The element [`tags_element`] states, as the element TREE it is carried into a chunk's
/// Segment as — read back out of that element's own bytes by the maintained Matroska
/// reader, the inverse of the reading a stored chunk is served by ([`chunk_elements`]).
///
/// So the framing is stated once: whatever `tags_element` writes is what a chunk's Segment
/// carries, element for element, and neither form can drift from the other.
///
/// `None` when the element does not read back as a tree, which leaves that chunk served as
/// it was stored with the element written after it — the framing itself is never dropped
/// ([`push_framed_chunk_within`]).
fn tags_tree(pairs: &[(&str, String)]) -> Option<Vec<MatroskaSpec>> {
    // `Tags` is a level-1 element, which the reader reads as the child of a Segment it is:
    // the element's own bytes inside a Segment opened for this read alone, whose own two
    // elements are left out of the tree that comes back.
    let document = inside_a_segment(&tags_element(pairs));
    let mut tree: Vec<MatroskaSpec> = Vec::new();
    let mut reached = false;
    for read in WebmIterator::new(Cursor::new(document.as_slice()), &[]) {
        let element = read.ok()?;
        reached |= matches!(element, MatroskaSpec::Tags(Master::Start));
        let ends = matches!(element, MatroskaSpec::Tags(Master::End));
        if reached {
            tree.push(element);
        }
        if ends {
            break;
        }
    }
    // A tree that does not open and close the element states no framing to carry.
    let states_the_element = matches!(tree.first(), Some(MatroskaSpec::Tags(Master::Start)))
        && matches!(tree.last(), Some(MatroskaSpec::Tags(Master::End)));
    states_the_element.then_some(tree)
}

/// Write one emitted chunk into `payload` as this operation frames it: the stored chunk
/// with its own `Tags` element carried INTO the Segment its media sits in, in front of
/// that media.
///
/// Stored bytes that do not read as a Matroska document with a Segment of their own carry
/// no tree to put the element in — media written straight into the log rather than
/// ingested as a container, or a document larger than one read is allowed to walk — and
/// are served exactly as they were stored, with the element written after them: the
/// framing is part of this operation's contract (it is the only channel the continuation
/// token reaches the client through), so it is never dropped.
fn push_framed_chunk(payload: &mut Vec<u8>, media: &[u8], pairs: &[(&str, String)]) {
    push_framed_chunk_within(
        payload,
        media,
        pairs,
        crate::service::matroska::MAX_ELEMENTS_PER_CHUNK,
    );
}

/// [`push_framed_chunk`] with the step budget of the read of the stored bytes stated
/// rather than taken from the ingest plane's constant: `budget` is the most elements one
/// stored chunk is walked for, which a session always states as the budget that plane
/// admits a chunk under.
fn push_framed_chunk_within(
    payload: &mut Vec<u8>,
    media: &[u8],
    pairs: &[(&str, String)],
    budget: usize,
) {
    match carried_into_segment(media, pairs, budget) {
        Some(document) => payload.extend_from_slice(&document),
        None => {
            payload.extend_from_slice(media);
            payload.extend_from_slice(&tags_element(pairs));
        }
    }
}

/// `media` written back with the framing `pairs` state carried into its Segment, or
/// `None` when those bytes are not a Matroska document the element can be written into
/// within a read of `budget` elements.
fn carried_into_segment(
    media: &[u8],
    pairs: &[(&str, String)],
    budget: usize,
) -> Option<Vec<u8>> {
    let elements = chunk_elements(media, budget)?;
    let tree = tags_tree(pairs)?;
    let mut written: Vec<u8> = Vec::with_capacity(media.len().saturating_add(TAGS_ELEMENT_BUDGET));
    {
        let mut writer = WebmWriter::new(&mut written);
        let mut carried = false;
        for element in &elements {
            if !carried && at_insertion_point(element) {
                for tag in &tree {
                    writer.write(tag).ok()?;
                }
                carried = true;
            }
            writer.write(element).ok()?;
        }
        // A document with nowhere to carry the element is not one this writes back: the
        // chunk would then be served with its framing silently dropped.
        if !carried {
            return None;
        }
    }
    Some(written)
}

/// Where the framing is carried in: the first element of the Segment that is media, or
/// the one that closes the Segment for a chunk carrying no media at all.
///
/// In FRONT of the media it describes, so a client reading the chunk forwards knows which
/// fragment a frame belongs to by the time it reads one — the place the same stream's
/// archive plane carries the same family's tags at.
fn at_insertion_point(element: &MatroskaSpec) -> bool {
    matches!(
        element,
        MatroskaSpec::Cluster(Master::Start) | MatroskaSpec::Segment(Master::End)
    )
}

/// The elements of one stored chunk, in document order, or `None` when those bytes are
/// not a Matroska document whose Segment an element can be carried into within a read of
/// `budget` elements.
///
/// The container is read by the maintained Matroska reader: the element tree, its
/// variable-size integers and every element's own value are that crate's business. What
/// this requires of the tree is that it OPENS and CLOSES the Segment the media sits in —
/// a document the framing has a place in and that can be written back whole. Every chunk
/// this service's ingest plane persists is such a document: it writes each one inside a
/// Segment of its own ([`crate::service::matroska`]); anything else is served as it was
/// stored.
///
/// `budget` is the step budget of the read, so the work one read can ask for is bounded
/// whatever shape the stored bytes have. A session states it as the budget the ingest
/// plane admits one chunk under — the budget it read the whole submitted container under
/// plus the Segment it framed the chunk with — so no chunk that plane admitted is too
/// large to re-read here.
fn chunk_elements(media: &[u8], budget: usize) -> Option<Vec<MatroskaSpec>> {
    if media.is_empty() {
        return None;
    }
    let mut elements: Vec<MatroskaSpec> = Vec::new();
    for read in WebmIterator::new(Cursor::new(media), &[]) {
        if elements.len() >= budget {
            return None;
        }
        elements.push(read.ok()?);
    }
    let opens = elements
        .iter()
        .any(|element| matches!(element, MatroskaSpec::Segment(Master::Start)));
    let closes = elements
        .iter()
        .any(|element| matches!(element, MatroskaSpec::Segment(Master::End)));
    (opens && closes).then_some(elements)
}

// ---------------------------------------------------------------------------
// What stops a session, and how it is reported.
// ---------------------------------------------------------------------------
//
// A `GetMedia` response is answered 200 before its media is produced — the payload is a
// stream of chunks — so an error that stops the session cannot be reported as the HTTP
// status or as a modelled error shape. `GetMediaOutput$Payload` gives it its own channel:
// `AWS_KINESISVIDEO_ERROR_CODE`, "String description of an error that caused GetMedia to
// stop", and `AWS_KINESISVIDEO_ERROR_ID`, "Integer code of the error", over the catalog
// that documents them.
//
// The modelled errors stay what they are for: a request that names no single stream, no
// usable selector, a stream the registry does not hold or an identifier this handler
// cannot place on the stream never starts a session at all, and is answered with the
// modelled refusal for it.

/// One condition of the `GetMediaOutput$Payload` error catalog: the description the
/// payload reports as `AWS_KINESISVIDEO_ERROR_CODE` and the integer the catalog assigns
/// it, which it reports as `AWS_KINESISVIDEO_ERROR_ID`.
#[derive(Clone, Copy, Debug)]
struct SessionStop {
    /// "String description of an error that caused GetMedia to stop."
    code: &'static str,
    /// "Integer code of the error."
    id: u64,
}

/// "4000 - Requested fragment is not found": the session was asked to start at a fragment
/// of this stream that its media log no longer holds. The description and the id are the
/// catalog's own
/// (`smithy_query(query="doc", shape="GetMediaOutput", member="Payload")`).
const REQUESTED_FRAGMENT_NOT_FOUND: SessionStop = SessionStop {
    code: "Requested fragment is not found",
    id: 4000,
};

/// Where a resolved request's session starts, or why it stopped before a chunk.
#[derive(Clone, Copy, Debug)]
enum SessionStart {
    /// The index in the stream's log of the first chunk the session delivers.
    At(usize),
    /// The session started, and stopped on this condition with no chunk delivered.
    Stopped(SessionStop),
}

/// What one resolved request answers with: the stream it addressed, and either the run of
/// chunks its session delivers or the error that stopped that session.
struct ResolvedSession {
    /// The addressed stream's registered `StreamName`.
    stream_name: String,
    /// The addressed stream's `StreamARN`, which its media log is held under.
    stream_arn: String,
    /// The log's id, which its continuation tokens are minted from.
    stream_id: u64,
    /// The content type the stream's media is reported with.
    content_type: String,
    /// The greatest server timestamp any fragment on the stream carries, in epoch
    /// milliseconds — the instant the chunk received most recently reached the service:
    /// what every emitted chunk's `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW` is measured from.
    newest_server_millis: i64,
    /// Where the session starts, or what stopped it.
    start: SessionStart,
    /// How many chunks this session carries, and how many media bytes they hold.
    chunks: usize,
    /// The media bytes of those chunks, for the response buffer's allocation.
    bytes: usize,
    /// The order those chunks are written into the payload: offsets into the run the
    /// session delivers, in fragment-number order ([`delivery_order`]).
    order: Vec<usize>,
}

/// The `GetMedia` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetMedia<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetMedia<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetMedia<Eng>
{
    type Input = GetMediaInput;
    type Output = GetMediaOutput;
    type Error = GetMediaError;

    const NAME: &'static str = "GetMedia";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_MEDIA_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_MEDIA_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            // Unreachable in this emulator: the router builds one `InMemoryEngine` and
            // hands it to every service. This operation IS implemented, so the condition
            // is not "nobody has written it": it is this emulator assembled without the
            // store the operation reads, which is a fault on the SERVER side and nothing
            // the caller can fix by changing its request. Answered as the internal failure
            // it is, in the one sentence this crate states for a missing media store —
            // the same answer the ingest route beside it gives the same condition
            // (`crate::service::put_media`).
            return Err(crate::scaffolded::Scaffolded::internal_failure(
                crate::state::STORE_UNAVAILABLE_MESSAGE,
            ));
        };

        // The stream is identified by EXACTLY one of the two identifiers, by the crate's
        // one statement of that rule (`crate::service::addressing`) — the same rule the
        // ingest route beside this one names its stream by: "If you
        // don't specify the streamName, you must specify the streamARN", and the two
        // name one resource, so a request carrying both says nothing about which to
        // believe.
        let name = input.stream_name.as_deref();
        let arn = input.stream_arn.as_deref();
        // The region the call is scoped to, which is the region its stream is resolved
        // in: the control plane holds a stream as a per-account, per-region record.
        let region = crate::state::request_region(ctx.parts());
        crate::service::addressing::exactly_one_stream_identifier(
            name,
            arn,
            STREAM_NAME_MEMBER,
            STREAM_ARN_MEMBER,
        )
        .map_err(invalid_argument)?;

        // IAM decides next, on this operation's own action and the stream the request
        // addresses: AWS evaluates authorization at the IAM layer ahead of the operation, so
        // a caller whose identity-based policies do not allow the call is refused with the
        // code and status AWS refuses an unauthorized call with — `AccessDeniedException`
        // (403), which this service's model declares no shape for (see `crate::scaffolded`)
        // — and nothing about the stream is resolved or served. Asked before this service's
        // store is locked, so only one store is ever held at a time.
        //
        // It follows the identifier check above only because the decision names the
        // resource the request addresses, and a request naming no single stream names none:
        // that check reads the request alone, exactly as the boundary validator that ran
        // before this handler does.
        let resource = crate::service::authorization::AddressedStream::of(
            &*self.engine,
            &region,
            name,
            arn,
        );
        if let Some(refusal) = crate::service::authorization::authorization_refusal(
            &*self.engine,
            ctx,
            Self::NAME,
            &resource,
        ) {
            return Err(GetMediaError::access_denied(refusal));
        }

        // Each selector type carries its own companion member, per
        // `StartSelector$StartSelectorType`: FRAGMENT_NUMBER needs
        // `AfterFragmentNumber`, PRODUCER_TIMESTAMP / SERVER_TIMESTAMP need
        // `StartTimestamp`, CONTINUATION_TOKEN needs `ContinuationToken`, and NOW /
        // EARLIEST take nothing further. A member the type the request chose does NOT
        // need says nothing about the chunk that type names, so it is read nowhere but
        // in the arm that resolves the cursor from it: each companion is decoded,
        // checked and refused THERE, which is what keeps a value no cursor resolution
        // looks at from deciding whether the read is served at all.
        let selector = &input.start_selector;
        let selector_type = selector.start_selector_type.as_str();
        match selector_type {
            "FRAGMENT_NUMBER" if selector.after_fragment_number.is_none() => {
                return Err(missing_companion(
                    FRAGMENT_NUMBER_WITHOUT_FRAGMENT,
                    selector,
                ))
            }
            "PRODUCER_TIMESTAMP" | "SERVER_TIMESTAMP" if selector.start_timestamp.is_none() => {
                return Err(missing_companion(TIMESTAMP_WITHOUT_START, selector))
            }
            "CONTINUATION_TOKEN" if selector.continuation_token.is_none() => {
                return Err(missing_companion(
                    CONTINUATION_TOKEN_WITHOUT_TOKEN,
                    selector,
                ))
            }
            "EARLIEST" | "NOW" | "FRAGMENT_NUMBER" | "PRODUCER_TIMESTAMP" | "SERVER_TIMESTAMP"
            | "CONTINUATION_TOKEN" => {}
            other => {
                // Defensive: the framework's schema validation refuses a value outside
                // the modelled `StartSelectorType` enum with a 400 before `handle`
                // runs (pinned by the refusal table in `tests/all/get_media.rs`), so
                // this arm answers a type no request can actually carry.
                return Err(invalid_argument(format!(
                    "StartSelector.StartSelectorType must be one of [{}], got {other}.",
                    START_SELECTOR_TYPE_VALUES.join(", ")
                )))
            }
        }

        // The connection an admitted read holds on its stream while the session is served.
        // Constructed BEFORE the store is locked, so the store's own guard is released first
        // and this one can take the store to give the connection back ([`OpenReadSession`]).
        let mut session = OpenReadSession::none(state.clone());

        // The instant this call is answered at, read ONCE: the window of a continuation token
        // the request presented is measured against it, and it is the instant every token
        // this session hands out is minted at — so one call reads one clock and cannot admit
        // a credential it would then mint as already expired.
        let now = ::std::time::SystemTime::now();

        let mut store = state.lock();

        // Resolve the stream, the cursor the selector names, and how much of the
        // stream this session carries.
        let ResolvedSession {
            stream_name,
            stream_arn,
            stream_id,
            content_type,
            newest_server_millis,
            start,
            chunks,
            bytes,
            order,
        } = {
            // The stream is the Kinesis Video Streams control plane's resource, so it
            // is resolved in that registry in the shared engine; this store holds only
            // the media produced to it, which is empty for a stream just created.
            let stream = store
                .resolve_stream(&*self.engine, &region, name, arn)
                .ok_or_else(|| {
                    // The one sentence this family states for a stream that is not there
                    // to serve, held by the archive read plane and stated by the control
                    // plane too: fixed text carrying nothing from the request.
                    resource_not_found(
                        ::service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::STREAM_NOT_FOUND_MESSAGE
                            .to_string(),
                    )
                })?;
            // And the stream has to be the one the ADDRESS serves: an announced data
            // endpoint is the endpoint of the stream it was discovered for, so a read at
            // it naming another stream used the wrong endpoint — the one condition
            // `InvalidEndpointException` is declared for, and whose remedy is to discover
            // this stream's own endpoint and read there.
            if !crate::service::addressing::serves_the_addressed_stream(
                &*self.engine,
                &crate::service::addressing::RequestAddress::of_parts(ctx.parts()),
                &stream.arn,
            ) {
                return Err(invalid_endpoint());
            }
            let fragments = stream.fragments;
            // The instant the latest chunk on the stream reached this service: the GREATEST
            // server stamp the log carries and not the stamp of its last element, since the
            // log is held in capture order ([`crate::state::MediaStream::fragments`]) and
            // the fragment received last can sit at any index. It is what every emitted
            // chunk's `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW` is measured from ("how far behind
            // the chunk returned in the response is from the latest chunk on the stream"),
            // so no chunk reports a negative distance; WHICH chunk is the latest is the
            // stream's receive numbering ([`cursor_at_the_latest_chunk`]).
            let newest_server_millis = newest_stamp(fragments, server_millis_of);
            let start = match selector_type {
                // "EARLIEST - Start with earliest available chunk on the stream."
                "EARLIEST" => SessionStart::At(0),
                // "NOW - Start with the latest chunk on the stream": the ONE chunk this
                // service received most recently, which is the fragment the stream numbered
                // last and not every fragment sharing the newest server millisecond
                // ([`cursor_at_the_latest_chunk`] states that rule). An empty log carries no
                // chunk at all, and its cursor sits at its end.
                "NOW" => SessionStart::At(cursor_at_the_latest_chunk(fragments)),
                // "FRAGMENT_NUMBER - Start with the chunk AFTER a specific fragment."
                "FRAGMENT_NUMBER" => {
                    let after = selector.after_fragment_number.as_deref().unwrap_or_default();
                    if fragments
                        .iter()
                        .any(|fragment| fragment.fragment_number == after)
                    {
                        // The chunks to deliver are the ones this stream numbered after the
                        // one the caller named, wherever the log holds them
                        // ([`cursor_after_fragment_number`]).
                        SessionStart::At(cursor_after_fragment_number(fragments, after))
                    } else if stream.names_a_dropped_fragment(after) {
                        // A number this stream MINTED whose chunk its log no longer
                        // holds names a fragment of the stream that is not there to
                        // start after: the documented condition, reported in the
                        // payload of the session it stops rather than as a refusal of
                        // the caller's value, which is not invalid.
                        SessionStart::Stopped(REQUESTED_FRAGMENT_NOT_FOUND)
                    } else {
                        // A number no fragment of this stream was ever stored under
                        // names nothing on it, so no session starts. The stream
                        // exists, so this is an invalid argument and not the one
                        // condition `ResourceNotFoundException` documents ("The
                        // stream with the given name does not exist"). The sentence
                        // states the fragment number the REQUEST carried and nothing
                        // this store holds.
                        return Err(invalid_fragment_number(after));
                    }
                }
                // "PRODUCER_TIMESTAMP or SERVER_TIMESTAMP - Start with the chunk
                // CONTAINING a fragment with the specified timestamp": the cursor is the
                // one this crate resolves from a stamp, over whichever of the two stamps
                // the selector names ([`cursor_from_stamp`] states that rule).
                "PRODUCER_TIMESTAMP" | "SERVER_TIMESTAMP" => {
                    // The caller's `StartTimestamp` in epoch milliseconds, read HERE
                    // because this is the only cursor resolution that reads it: a
                    // member no other selector type consumes says nothing about the
                    // session those types name, so it is neither converted nor
                    // refused for them. The member carries no modelled range, so a
                    // client may send any JSON number — the conversion is CHECKED, so
                    // nothing on this path can panic or silently wrap into a
                    // different cursor, and a number the millisecond space cannot
                    // hold names no instant this archive stamps a fragment at.
                    let wanted = match selector.start_timestamp.as_ref() {
                        Some(timestamp) => wire_timestamp_millis(timestamp)
                            .ok_or_else(|| invalid_argument(START_TIMESTAMP_OUT_OF_RANGE))?,
                        // Unreachable: a read of these two types carrying no
                        // `StartTimestamp` was refused above.
                        None => 0,
                    };
                    let stamp: fn(&crate::state::Fragment) -> i64 =
                        if selector_type == "PRODUCER_TIMESTAMP" {
                            producer_millis_of
                        } else {
                            server_millis_of
                        };
                    SessionStart::At(cursor_from_stamp(fragments, stamp, wanted))
                }
                // "CONTINUATION_TOKEN - Read using the specified continuation token":
                // the cursor is the one this service recorded when it minted the token,
                // which the log keeps naming the first fragment the session it resumes
                // has not been handed ([`crate::state::MediaStream::insert_fragment`]) —
                // the same reading every cursor resolved here follows
                // ([`cursor_delivering`]). A token it never minted (or one minted for
                // another stream) names no chunk.
                "CONTINUATION_TOKEN" => {
                    let token = selector.continuation_token.as_deref().unwrap_or_default();
                    // A token is a credential this service issued for a window of its own,
                    // so whether it is still current is decided BEFORE it is placed on the
                    // log: one this service minted for this stream whose window has closed
                    // is refused with the class the model declares for an expired token,
                    // whatever has become of the fragment it named.
                    if store.continuation_token_has_expired(token, &stream.arn, now) {
                        return Err(expired_continuation_token());
                    }
                    match store.continuation(token, &stream.arn) {
                        Some(index) => SessionStart::At(index),
                        // A cursor of THIS log whose fragment has since been dropped
                        // still names a fragment of the stream —
                        // one that is not there to resume at — which is the same
                        // documented condition the fragment-number arm above reports,
                        // and reported the same way.
                        None if store.cursor_names_a_dropped_fragment(token, &stream.arn) => {
                            SessionStart::Stopped(REQUESTED_FRAGMENT_NOT_FOUND)
                        }
                        // A token this service cannot place on the stream at all is a
                        // token it cannot decode, whatever text it carries.
                        None => return Err(invalid_argument(UNDECODABLE_CONTINUATION_TOKEN_MESSAGE)),
                    }
                }
                // Every modelled selector type is handled above, and an unmodelled one
                // was already refused.
                _ => SessionStart::At(0),
            };
            // A cursor at or past the end of the log names no chunk, which is an empty
            // payload rather than a failure. A session an error stopped delivers none.
            let start = match start {
                SessionStart::At(index) => SessionStart::At(index.min(fragments.len())),
                stopped @ SessionStart::Stopped(_) => stopped,
            };
            // How much of the log this session carries: one session's worth of media,
            // and always at least one chunk so a stream of oversized fragments still
            // makes progress.
            let mut chunks = 0usize;
            let mut bytes = 0usize;
            if let SessionStart::At(start) = start {
                for fragment in &fragments[start..] {
                    let grown = bytes.saturating_add(fragment.chunk.len());
                    // The framing this chunk will carry counts against the session too:
                    // measuring media bytes alone would let a long run of tiny chunks
                    // answer far more than one session's worth of payload.
                    let framed = grown.saturating_add(
                        chunks.saturating_add(1).saturating_mul(TAGS_ELEMENT_BUDGET),
                    );
                    if chunks > 0 && framed > MAX_SESSION_BYTES {
                        break;
                    }
                    bytes = grown;
                    chunks += 1;
                }
            }
            // The order those chunks are written into the payload: the documented order of
            // the returned stream, which the run's own index order is not whenever a
            // producer session named instants an earlier one already covered.
            let order = match start {
                SessionStart::At(start) => {
                    delivery_order(&fragments[start..start.saturating_add(chunks)])
                }
                SessionStart::Stopped(_) => Vec::new(),
            };
            ResolvedSession {
                stream_name: stream.name.clone(),
                stream_arn: stream.arn.clone(),
                stream_id: stream.id,
                content_type: stream.content_type.clone(),
                newest_server_millis,
                start,
                chunks,
                bytes,
                order,
            }
        };

        // The stream's own published read rate, metered now that the call has resolved the
        // one stream it addresses — the identity that rate is stated per — and before any
        // media is served or any cursor minted: "A client can call GetMedia up to five times
        // per second per stream" ([`crate::state::read_rate`] states that rule and both
        // readings of it). A read the stream does not serve spends no capacity and holds no
        // connection, and the connection an admitted one takes is given back by the guard
        // above when this session ends, however it ends.
        match store.arriving_read(&stream_arn, ::std::time::Instant::now()) {
            crate::state::ReadAdmission::Admitted => session.opened(&stream_arn),
            refused => {
                let refusal = match refused {
                    crate::state::ReadAdmission::PastTheConnectionLimit => {
                        connection_limit_exceeded()
                    }
                    _ => client_limit_exceeded(),
                };
                drop(store);
                tracing::debug!(
                    operation = Self::NAME,
                    stream = %stream_name,
                    stream_arn = %stream_arn,
                    start_selector_type = selector_type,
                    refused = ?refused,
                    request_uri = ?ctx.parts().uri,
                    "throttled a media read"
                );
                return Err(refusal);
            }
        }

        // A session an error stopped carries that error where the payload contract
        // states it, and no media: the response was already answered 200, so the
        // condition reaches the client as the `Tags` element the session ends with.
        let start = match start {
            SessionStart::At(index) => index,
            SessionStart::Stopped(stop) => {
                drop(store);
                tracing::debug!(
                    operation = Self::NAME,
                    stream = %stream_name,
                    stream_arn = %stream_arn,
                    start_selector_type = selector_type,
                    error_code = stop.code,
                    error_id = stop.id,
                    request_uri = ?ctx.parts().uri,
                    "stopped a media session"
                );
                return Ok(GetMediaOutput {
                    content_type: Some(content_type),
                    payload: kvs_error_tags_document(stop),
                });
            }
        };

        // One continuation token per emitted chunk, each resuming with the chunks of this
        // session the client has not been handed yet — which is what makes two sequential
        // calls deliver every chunk of the stream between them. A cursor names ONE position
        // in the log, and the chunks a session has left can sit either side of the ones it
        // already delivered once the two orders disagree, so the token a chunk carries names
        // the LOWEST log position still to deliver after it: everything the session had left
        // is then delivered by the read that resumes there, at the cost of repeating a chunk
        // that sits behind it in the log — which is the safe side of "get the next chunk
        // where the last request terminated", since a repeated chunk is media the client
        // already has while a skipped one is media no read would ever hand it. The token the
        // last chunk carries resumes past the whole run, where a session that delivered
        // everything stops. Where the delivered order IS the log's own — every read of a log
        // a single in-order producer wrote — that position is the one right after the chunk
        // itself, so such a session repeats nothing.
        //
        // The cursor is recorded on the stream's own log, which moves it with the fragments
        // every later write shifts and hands it the fragment a later write takes into the log
        // BEHIND it, so the session it resumes still delivers media no read of that cursor
        // chain would otherwise hand over
        // ([`crate::state::MediaStream::insert_fragment`]).
        //
        // Walked once from the end of the run, so each chunk's resume position is the
        // running lowest offset of the chunks behind it in the delivered order.
        let mut resume_positions = vec![chunks; order.len()];
        let mut lowest_left = chunks;
        for delivered in (0..order.len()).rev() {
            resume_positions[delivered] = lowest_left;
            lowest_left = lowest_left.min(order[delivered]);
        }
        let tokens: Vec<String> = resume_positions
            .iter()
            .map(|resume_at| {
                store.record_continuation(
                    &stream_arn,
                    stream_id,
                    start.saturating_add(*resume_at),
                    now,
                )
            })
            .collect();

        // The payload: each stored chunk, carrying its own `Tags` element inside the
        // Segment its media sits in ([`push_framed_chunk`]). The media bytes are read
        // once, straight out of the store. The slice is
        // taken through `get`, so the cursor can only ever bound the run the block
        // above measured under this same lock — and a registered stream with no log
        // here carries no chunk at all, which is the empty payload.
        let mut payload =
            Vec::with_capacity(bytes.saturating_add(chunks.saturating_mul(TAGS_ELEMENT_BUDGET)));
        let emitted = store
            .streams
            .get(&stream_arn)
            .map_or(&[][..], |stream| stream.fragments.as_slice())
            .get(start..start.saturating_add(chunks));
        debug_assert!(
            emitted.is_some(),
            "the stream and its cursor were resolved from this same locked store"
        );
        if let Some(fragments) = emitted {
            for (offset, token) in order.iter().zip(&tokens) {
                let Some(fragment) = fragments.get(*offset) else {
                    debug_assert!(
                        false,
                        "the delivery order indexes the run it was computed from"
                    );
                    continue;
                };
                let server_millis = server_millis_of(fragment);
                let pairs = kvs_tag_pairs(
                    &fragment.fragment_number,
                    server_millis,
                    producer_millis_of(fragment),
                    token,
                    // "how far behind the chunk returned in the response is from the
                    // latest chunk on the stream". Never negative: the stamp it is
                    // measured from is the greatest the log carries, so no chunk's own
                    // stamp is after it.
                    newest_server_millis.saturating_sub(server_millis),
                );
                push_framed_chunk(&mut payload, &fragment.chunk, &pairs);
            }
        }
        drop(store);

        tracing::debug!(
            operation = Self::NAME,
            stream = %stream_name,
            // The ARN the control-plane registry holds for this stream: the one identity
            // both planes address it by, whichever identifier the request carried.
            stream_arn = %stream_arn,
            start_selector_type = selector_type,
            cursor = start,
            chunks,
            payload_bytes = payload.len(),
            // Debug-formatted, not interpolated: the URI is raw request input, so it
            // reaches the log as a quoted, escaped value and cannot forge a log line.
            request_uri = ?ctx.parts().uri,
            "served a media session"
        );

        Ok(GetMediaOutput {
            content_type: Some(content_type),
            payload,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One stored chunk as the ingest plane writes it: an EBML header, then a Segment
    /// carrying the segment information and ONE Cluster of `frames` frames.
    fn chunk_of(frames: usize) -> Vec<u8> {
        let mut elements = vec![
            MatroskaSpec::Ebml(Master::Start),
            MatroskaSpec::DocType("matroska".to_string()),
            MatroskaSpec::Ebml(Master::End),
            MatroskaSpec::Segment(Master::Start),
            MatroskaSpec::Info(Master::Start),
            // One millisecond per tick, Matroska's own default.
            MatroskaSpec::TimestampScale(1_000_000),
            MatroskaSpec::Info(Master::End),
            MatroskaSpec::Cluster(Master::Start),
            MatroskaSpec::Timestamp(0),
        ];
        for index in 0..frames {
            // A `SimpleBlock` body: the track number as a variable-size integer, the
            // frame's signed 16-bit offset from the Cluster timecode, one flags byte,
            // then the frame itself.
            let mut block = vec![0x81, 0x00, 0x00, 0x80];
            block.extend_from_slice(&[0xA0 ^ (index as u8), index as u8, 0xFF]);
            elements.push(MatroskaSpec::SimpleBlock(block));
        }
        elements.push(MatroskaSpec::Cluster(Master::End));
        elements.push(MatroskaSpec::Segment(Master::End));
        let mut writer = WebmWriter::new(Vec::new());
        for element in &elements {
            writer.write(element).expect("the element writes");
        }
        writer.into_inner().expect("the document writes")
    }

    /// What one walk of a served payload sees: how many `Tags` masters sit inside a
    /// Segment, how many at level 0, and how many frames the payload carries.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Walked {
        inside_a_segment: usize,
        outside_a_segment: usize,
        frames: usize,
    }

    /// Walk `payload` with the maintained Matroska reader: what a client's demuxer sees.
    fn walk(case: &str, payload: &[u8]) -> Walked {
        let mut seen = Walked::default();
        // How many Segments are open: the level the element being read sits at.
        let mut depth = 0usize;
        for read in WebmIterator::new(Cursor::new(payload), &[]) {
            let element = read.unwrap_or_else(|error| {
                panic!("case {case:?}: the payload must read as Matroska, got {error:?}")
            });
            match element {
                MatroskaSpec::Segment(Master::Start) => depth += 1,
                MatroskaSpec::Segment(Master::End) => depth = depth.saturating_sub(1),
                MatroskaSpec::Tags(Master::Start) => {
                    if depth == 0 {
                        seen.outside_a_segment += 1;
                    } else {
                        seen.inside_a_segment += 1;
                    }
                }
                MatroskaSpec::SimpleBlock(_) => seen.frames += 1,
                _ => {}
            }
        }
        seen
    }

    /// How many elements a document holds, as the reader walks it.
    fn element_count(document: &[u8]) -> usize {
        let mut held = 0usize;
        for read in WebmIterator::new(Cursor::new(document), &[]) {
            read.expect("the document reads as Matroska");
            held += 1;
        }
        held
    }

    /// RULE: a served chunk's `AWS_KINESISVIDEO_*` element is carried INSIDE the Segment
    /// its media sits in — `Tags` is a level-1 element — for every chunk whose elements
    /// the read's step budget allows it to walk, up to and including a chunk of exactly
    /// that many elements; only bytes it cannot walk are served as they were stored, with
    /// the element after them, so the framing is never dropped.
    #[test]
    fn a_chunks_framing_is_carried_into_its_segment_up_to_the_reads_step_budget() {
        let pairs = kvs_tag_pairs("7", 1_700_000_001_000, 1_700_000_000_000, "cursor-7", 25);
        for frames in [0usize, 1, 5] {
            let media = chunk_of(frames);
            let held = element_count(&media);
            // (case, the step budget of the read, whether the chunk is walked)
            let rows: &[(&str, usize, bool)] = &[
                ("at the budget", held, true),
                ("inside the budget", held + 8, true),
                ("one element past the budget", held - 1, false),
            ];
            for (row, budget, walked) in rows {
                let case = format!("{frames} frame(s), {row}");
                let mut payload = Vec::new();
                push_framed_chunk_within(&mut payload, &media, &pairs, *budget);
                if *walked {
                    assert_eq!(
                        walk(&case, &payload),
                        Walked {
                            inside_a_segment: 1,
                            outside_a_segment: 0,
                            frames,
                        },
                        "case {case:?}: the chunk's framing belongs inside its Segment, \
                         with the frames the producer submitted still in it"
                    );
                } else {
                    // Nothing to carry the element into: the stored bytes are served as
                    // they were stored and the framing follows them.
                    let mut expected = media.clone();
                    expected.extend_from_slice(&tags_element(&pairs));
                    assert_eq!(
                        payload, expected,
                        "case {case:?}: bytes this read cannot walk are served as stored \
                         with the framing after them, got {} byte(s) for {} expected",
                        payload.len(),
                        expected.len()
                    );
                }
            }
        }
    }

    /// The run of elements of the one `Tags` element `document` carries, from the master's
    /// start to its end, as the maintained Matroska reader sees it.
    fn tags_run(case: &str, document: &[u8]) -> Vec<MatroskaSpec> {
        let mut run: Vec<MatroskaSpec> = Vec::new();
        let mut inside = false;
        for read in WebmIterator::new(Cursor::new(document), &[]) {
            let element = read.unwrap_or_else(|error| {
                panic!("case {case:?}: these bytes must read as Matroska, got {error:?}")
            });
            let ends = matches!(element, MatroskaSpec::Tags(Master::End));
            inside |= matches!(element, MatroskaSpec::Tags(Master::Start));
            if inside {
                run.push(element);
            }
            if ends {
                break;
            }
        }
        assert!(
            !run.is_empty(),
            "case {case:?}: these bytes must carry a Tags element, got {} byte(s)",
            document.len()
        );
        run
    }

    /// The name/value pairs a run of elements states, in document order.
    fn run_pairs(case: &str, run: &[MatroskaSpec]) -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = Vec::new();
        let mut name: Option<String> = None;
        for element in run {
            match element {
                MatroskaSpec::TagName(value) => name = Some(value.clone()),
                MatroskaSpec::TagString(value) => {
                    let held = name.take().unwrap_or_else(|| {
                        panic!("case {case:?}: a TagString with no TagName in front of it")
                    });
                    pairs.push((held, value.clone()));
                }
                _ => {}
            }
        }
        pairs
    }

    /// RULE: the framing is ONE element shape wherever a session writes it — the element a
    /// chunk's Segment carries is, element for element, the element written outside a
    /// document for media that is no Matroska document and for the error that stops a
    /// session, with the pairs it was given in the order it was given them.
    ///
    /// The rows span what the framing generalises over: how many pairs it states (none, one,
    /// the two of a stopped session, the five a chunk documents) and how long their values
    /// are, including a value that carries the element's body past the one-byte EBML size.
    #[test]
    fn both_forms_of_the_framing_state_one_element() {
        let long = "c".repeat(300);
        let rows: Vec<(&str, Vec<(&'static str, String)>)> = vec![
            ("no pairs", Vec::new()),
            (
                "one pair",
                vec![("AWS_KINESISVIDEO_FRAGMENT_NUMBER", "42".to_string())],
            ),
            (
                "the pair a stopped session reports",
                vec![
                    (
                        "AWS_KINESISVIDEO_ERROR_CODE",
                        REQUESTED_FRAGMENT_NOT_FOUND.code.to_string(),
                    ),
                    (
                        "AWS_KINESISVIDEO_ERROR_ID",
                        REQUESTED_FRAGMENT_NOT_FOUND.id.to_string(),
                    ),
                ],
            ),
            (
                "the five pairs a chunk documents",
                kvs_tag_pairs("7", 1_700_000_001_000, 1_700_000_000_000, "cursor-7", 25),
            ),
            (
                "a value past the one-byte EBML size",
                kvs_tag_pairs("8", 1_700_000_002_000, 1_700_000_000_000, &long, 0),
            ),
        ];

        for (case, pairs) in rows {
            // The element as the session writes it OUTSIDE a document: the media served as
            // it was stored, with the element after it.
            let opaque: &[u8] = b"not-a-matroska-document";
            let mut verbatim = Vec::new();
            push_framed_chunk(&mut verbatim, opaque, &pairs);
            assert!(
                verbatim.starts_with(opaque),
                "case {case:?}: media that is no document is served as it was stored"
            );
            let written = tags_run(case, &inside_a_segment(&verbatim[opaque.len()..]));

            // The same element as the TREE a chunk's Segment carries.
            let mut document = Vec::new();
            push_framed_chunk(&mut document, &chunk_of(2), &pairs);
            let carried = tags_run(case, &document);

            assert_eq!(
                carried, written,
                "case {case:?}: a chunk's Segment must carry the element this session \
                 writes outside a document, element for element, got {carried:?} for \
                 {written:?}"
            );
            let expected: Vec<(String, String)> = pairs
                .iter()
                .map(|(name, value)| ((*name).to_string(), value.clone()))
                .collect();
            assert_eq!(
                run_pairs(case, &carried),
                expected,
                "case {case:?}: the element states the pairs it was given, in order"
            );
        }
    }

    /// RULE, through the third writer of the framing: the payload that ends a session an
    /// error stopped carries that one element shape too, over the catalog's conditions, and
    /// carries it where Matroska places a level-1 element — inside a level-0 `Segment`, so
    /// a client demuxing the payload reads the condition that stopped the session.
    #[test]
    fn a_stopped_sessions_element_is_that_one_element() {
        // Conditions of the catalog `GetMediaOutput$Payload` documents
        // (`smithy_query(query="doc", shape="GetMediaOutput", member="Payload")`), one of
        // them a condition this handler does not itself report, so the shape is checked
        // over the catalog rather than over the one condition it reaches.
        for stop in [
            REQUESTED_FRAGMENT_NOT_FOUND,
            SessionStop {
                code: "Error writing to the stream",
                id: 3002,
            },
            SessionStop {
                code: "Access denied for the stream's KMS key",
                id: 4500,
            },
        ] {
            let case = format!("stop {}", stop.id);
            let payload = kvs_error_tags_document(stop);
            // The payload a client demuxes: one `Tags` element, inside the Segment the
            // element hierarchy places it in, and no media.
            assert_eq!(
                walk(&case, &payload),
                Walked {
                    inside_a_segment: 1,
                    outside_a_segment: 0,
                    frames: 0,
                },
                "case {case:?}: a stopped session's payload is a Matroska document whose \
                 framing sits inside its Segment"
            );
            let run = tags_run(&case, &payload);
            assert_eq!(
                run_pairs(&case, &run),
                vec![
                    (
                        "AWS_KINESISVIDEO_ERROR_CODE".to_string(),
                        stop.code.to_string()
                    ),
                    (
                        "AWS_KINESISVIDEO_ERROR_ID".to_string(),
                        stop.id.to_string()
                    ),
                ],
                "case {case:?}: a stopped session reports the condition that stopped it"
            );
            let tree = tags_tree(&[
                ("AWS_KINESISVIDEO_ERROR_CODE", stop.code.to_string()),
                ("AWS_KINESISVIDEO_ERROR_ID", stop.id.to_string()),
            ])
            .unwrap_or_else(|| panic!("case {case:?}: the framing reads back as a tree"));
            assert_eq!(
                run, tree,
                "case {case:?}: the element a stopped session ends with is the element a \
                 chunk's Segment would carry, got {run:?} for {tree:?}"
            );
        }
    }

    /// RULE, at the budget a session really states: a chunk of the size the ingest plane
    /// admits is walked, so its framing is carried into its Segment rather than written
    /// after it.
    #[test]
    fn a_session_states_the_budget_the_ingest_plane_admits_a_chunk_under() {
        let pairs = kvs_tag_pairs("1", 1_700_000_001_000, 1_700_000_000_000, "cursor-1", 0);
        for frames in [0usize, 1, 4] {
            let case = format!("{frames} frame(s)");
            let media = chunk_of(frames);
            let mut payload = Vec::new();
            push_framed_chunk(&mut payload, &media, &pairs);
            assert_eq!(
                walk(&case, &payload),
                Walked {
                    inside_a_segment: 1,
                    outside_a_segment: 0,
                    frames,
                },
                "case {case:?}: a chunk of the size this service's ingest plane admits is \
                 served with its framing inside its Segment"
            );
        }
    }
}
