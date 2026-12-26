// SPDX-License-Identifier: CC0-1.0

//! The OTLP trace export this service takes in at `POST /v1/traces`.
//!
//! X-Ray's endpoint serves one route the Smithy model does not declare: the OpenTelemetry
//! protocol's own HTTP trace export, which an OTLP exporter posts a batch of spans to. It is
//! an HTTP endpoint rather than a modelled operation, so nothing about it comes from the
//! model and the routing table names no operation for it — which is why it is served here, at
//! the one seam a service has in front of dispatch
//! ([`crate::service::EmulatedService::override_operation`]).
//!
//! What the route IS, and what it is not:
//!
//! * it is the same ingest. An exported span is a segment of a trace: the export is read with
//!   the protocol's own published message definitions (the `opentelemetry-proto` crate), each
//!   span is written as the segment document that span records, and those documents are handed
//!   to `PutTraceSegments` — the one ingest of this service, with its per-document refusals,
//!   its per-trace budget and its delivery to the account's trace segment destination. So a
//!   span an exporter sent is read back by `BatchGetTraces`, summarised by
//!   `GetTraceSummaries`, and queried as a log by a client that enabled Transaction Search,
//!   exactly as a segment uploaded through the API is;
//! * the action it asks for is `xray:PutTraceSegments`, which is the ingest it performs, so a
//!   caller whose identity-based policies do not grant that action is refused
//!   `AccessDeniedException` (HTTP 403) here, before anything is read or written
//!   ([`crate::service::authorization`], the one decision every operation of this service is
//!   served behind). An export authenticated by an API KEY asks for the use of that key
//!   besides, which is its own action ([`BEARER_TOKEN_ACTION`]), and an export that NAMES a
//!   destination log group performs CloudWatch Logs' own ingestion into it, so the actions
//!   that ingestion asks for are decided against the same policies before the export is taken
//!   ([`OtlpTraces::may_write_spans`]) and an export the caller may not write there is refused
//!   as a bad request;
//! * it answers in the PROTOCOL's own terms: HTTP 200 with an `ExportTraceServiceResponse`,
//!   carrying the partial success an exporter reconciles its batch against when some of the
//!   spans were refused — the count of spans the ingest did not take, which is what the OTLP
//!   specification has a receiver report rather than failing the whole export — and a REFUSED
//!   export with the `google.rpc.Status` that protocol states a rejection in, carrying the
//!   sentence stating the refusal while the classification travels in the HTTP status and the
//!   error-type header. An OTLP exporter decodes a rejection as that message to learn whether
//!   to retry or to re-authenticate, and an AWS JSON envelope decodes to nothing under it.
//!   Both messages are written through CloudWatch Logs' own OTLP encoding
//!   (`state::open_telemetry`), which is where this tree already states them, so the two
//!   endpoints that serve this protocol cannot answer it two ways.
//!
//! # WHO an export speaks for
//!
//! An export carries either of the two credentials this endpoint takes ([`Credential`]).
//!
//! A BEARER credential is an X-Ray API key, which is a long-term service-specific credential
//! IAM issued for this service's own principal
//! ([`crate::state::destination_switch::XRAY_SERVICE_PRINCIPAL`]) — the key an OpenTelemetry
//! exporter is configured with to export spans without signing. IAM holds the verifier of
//! every such credential's secret, so the account itself answers whether the presented token
//! is one it issued and still holds `Active` and unexpired, and WHICH IAM user it was created
//! for (`iam::state::…::service_specific_credential_for_secret`): this service holds no second
//! copy of that credential and invents no token of its own. WHAT that user may then do is its
//! own identity-based policies' answer, taken through the same decision every operation of
//! this service is served behind ([`crate::service::authorization`]). A request presenting no
//! bearer credential this account issued, or one it no longer holds `Active`, authenticates
//! nobody and is refused.
//!
//! A SIGV4 SIGNATURE is the other, and it authenticates an export exactly as it authenticates
//! every modelled operation of this service: the SIGNATURE is verified by the one front door
//! every signed request of this emulator passes through, never here (a service never checks
//! signatures itself), and WHO it speaks for is the principal the request's access key id
//! resolves to.
//!
//! Because a bearer-presented export carries no SigV4 credential scope, nothing about it names
//! a target service to the front door, so this endpoint's path is claimed by the service
//! itself ([`claims_parts`]) exactly as every other emulated data plane claims its own traffic.
//!
//! The span-to-segment reading is the one X-Ray documents for a W3C trace id: "a W3C trace ID
//! 4efaaf4d1e8720b39541901950019ee5 should be formatted as 1-4efaaf4d-1e8720b39541901950019ee5
//! when sending to X-Ray" (`smithy_query(query="doc",shape="com.amazonaws.xray#PutTraceSegments")`),
//! which is the first 4 bytes of the id as its time field and the remaining 12 as its unique
//! field; a span id is the 16 hexadecimal digits of its 8 bytes, which is exactly the form that
//! documentation gives a segment's `id`. Nothing is invented for a span: a span carrying no
//! end makes an in-progress segment, which is what that documentation says an unfinished
//! segment is, and a span whose ids are not of the protocol's own widths records no entity this
//! service could hold and is counted as rejected rather than stored under an id no reader can
//! ask for.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use opentelemetry_proto::tonic::collector::trace::v1::{
    ExportTracePartialSuccess, ExportTraceServiceRequest, ExportTraceServiceResponse,
};
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::trace::v1::Span;
use prost::Message as _;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use std::marker::PhantomData;

mod span_event;

/// The method and path the protocol's HTTP trace export is posted to
/// (OpenTelemetry protocol, OTLP/HTTP: "the default URL path for `/v1/traces`").
const EXPORT_METHOD: &str = "POST";
const EXPORT_PATH: &str = "/v1/traces";

/// The action an export asks for: the ingest it performs.
const EXPORT_ACTION: &str = "PutTraceSegments";

/// The action an export authenticated by an API KEY asks for BESIDES the ingest: the use of
/// the bearer token itself.
///
/// Calling an endpoint with a long-term API key is a permission of its own, held by the IAM
/// user the key was issued to and spelled under this service's own action prefix; a signed
/// request presents no such key and asks for nothing of the sort.
const BEARER_TOKEN_ACTION: &str = "CallWithBearerToken";

/// The actions an export asks for, in the order the call performs them: the use of the bearer
/// token (asked for only by an export an API key authenticated, so it is the one the signed
/// dispatch skips) and then the ingest the export performs. The ORDER is what makes a refusal
/// name the permission actually missing rather than the first one listed.
const ASKED_ACTIONS: [&str; 2] = [BEARER_TOKEN_ACTION, EXPORT_ACTION];

/// The media type an OTLP/HTTP export and its answer are carried in.
const PROTOBUF_CONTENT_TYPE: &str = "application/x-protobuf";

/// The media type this service renders a refusal in.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The resource attribute an exporter names the service a span was recorded by with
/// (OpenTelemetry semantic conventions, `service.name`), which is the `name` of the segment
/// that span becomes — "the name of the service that handled the request", the first of the
/// required segment document fields.
const SERVICE_NAME_ATTRIBUTE: &str = "service.name";

/// How many nanoseconds a span's instants are counted in per second: a span carries
/// "`start_time_unix_nano` … nanoseconds since the UNIX epoch" and a segment document carries
/// "floating point seconds in epoch time".
const NANOS_PER_SECOND: f64 = 1_000_000_000.0;

/// What a span's `name` member says the segment it becomes is a SUBSEGMENT of its parent
/// span: "send a subsegment document with a `parent_id` and `type` of `subsegment`" is how
/// `PutTraceSegments` takes a child entity recorded on its own.
const SUBSEGMENT_TYPE: &str = "subsegment";

/// Whether `req` is the protocol's trace export.
#[must_use]
pub fn is_export(req: &RtRequest) -> bool {
    req.method().eq_ignore_ascii_case(EXPORT_METHOD) && path_of(req) == EXPORT_PATH
}

/// Whether the request these parts came from addresses the protocol's trace export.
///
/// The claim is the METHOD and the PATH, which are this endpoint's own: an export presenting a
/// BEARER credential carries no SigV4 credential scope, so the front door can resolve no target
/// service from it and would answer that no service serves it. A request of another method to
/// the same path is no export at all and is left to the framework's own routing refusal.
#[must_use]
pub fn claims_parts(parts: &::smithy_server_runtime::http::request::Parts) -> bool {
    parts.method == EXPORT_METHOD && parts.uri.path() == EXPORT_PATH
}

/// WHICH credential a dispatch of this endpoint authenticates, which is the one thing the two
/// differ in: an export presenting either is served by the dispatch that takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credential {
    /// An X-Ray API key, presented as a bearer token and verified here.
    BearerApiKey,
    /// A SigV4 signature, verified by the front door before this dispatch is reached.
    SigV4,
}

/// The bearer token `req` presents, or `None` when it presents no bearer credential.
///
/// STRICT: a credential presented to this endpoint is a bearer credential or nothing — a
/// request under any other scheme presents no credential this endpoint can authenticate. The
/// scheme itself is compared case-insensitively, as RFC 7235 §2.1 defines it, through the
/// tree's own spelling of it.
fn presented_token(req: &RtRequest) -> Option<&str> {
    let credential = req.headers().get("authorization")?.trim();
    let (scheme, token) = credential.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case(::service_common::jwt::BEARER_SCHEME)
        .then(|| token.trim())
        .filter(|token| !token.is_empty())
}

/// Whether an export is SIGV4-SIGNED: it presents a SigV4 credential in either of the two
/// presentations that protocol defines.
///
/// Read through the tree's one reading of a SigV4 presentation
/// (`service_common::sigv4_presentation`), which is the same reading the front door's own
/// refusal layer asks about a request — this one decides which dispatch serves the export, and
/// the front door then verifies the signature of a request this one called signed, so the two
/// cannot disagree about what was presented.
#[must_use]
pub fn presents_sigv4(req: &RtRequest) -> bool {
    ::service_common::sigv4_presentation::presents_a_credential(
        req.headers().get("authorization"),
        req.uri().split_once('?').map(|(_, query)| query),
    )
}

/// The path `req` addresses, without a query string.
fn path_of(req: &RtRequest) -> &str {
    let uri = req.uri();
    let path = uri.split('?').next().unwrap_or(uri);
    // An absolute-form request target carries the scheme and authority before the path.
    match path.find("://") {
        Some(scheme) => match path[scheme + 3..].find('/') {
            Some(at) => &path[scheme + 3 + at..],
            None => "/",
        },
        None => path,
    }
}

/// The export `req` carries, read in whichever of the protocol's two encodings it was sent
/// in, or `None` for a body that is neither.
///
/// "OTLP/HTTP … uses Protobuf binary format in the request body … [and] MAY also use JSON
/// encoded Protobuf payloads" (OpenTelemetry protocol specification), the two keyed by the
/// request's own media type: both are read with the protocol's PUBLISHED messages, so the
/// encodings cannot be read as two different protocols here. The media type decides which is
/// tried first and the other is still tried, because an exporter that mislabels its payload
/// has still sent one of the two.
///
/// Either encoding may have TRAVELLED compressed — "the client MAY gzip the content and in
/// that case MUST include `Content-Encoding: gzip` request header" (the same specification),
/// which is what an exporter configured to compress its exports sends — so the body is read
/// with the content coding it declares undone, through the tree's one bounded reading of such
/// a body (`service_common::transport_decoded_body`). The coding is how the export travelled
/// rather than part of what it says, so a compressed export carries exactly the batch the same
/// export sent uncompressed carries.
fn decoded_export(req: &RtRequest) -> Option<ExportTraceServiceRequest> {
    let body = ::service_common::transport_decoded_body::decoded(req)?;
    let body: &[u8] = &body;
    let json_first = req
        .headers()
        .get("content-type")
        .is_some_and(|media_type| media_type.to_ascii_lowercase().contains("json"));
    let as_protobuf = || ExportTraceServiceRequest::decode(body).ok();
    let as_json = || ::serde_json::from_slice::<ExportTraceServiceRequest>(body).ok();
    if json_first {
        return as_json().or_else(as_protobuf);
    }
    as_protobuf().or_else(as_json)
}

/// The operation this service serves the protocol's trace export with.
///
/// An [`ErasedOperation`] rather than a response built in
/// [`Service::override_operation`], because that seam hands the router a BORROWED operation.
/// It holds the shared engine, which is what the authorization decision reads the caller's
/// identity and its policies through, and nothing else: the ingest itself is the generated
/// `PutTraceSegments`, reached through the routing table.
pub struct OtlpTraces<Eng> {
    engine: ::std::sync::Arc<Eng>,
    /// The credential this dispatch authenticates ([`Credential`]).
    credential: Credential,
    served: PhantomData<Eng>,
}

impl<Eng> OtlpTraces<Eng> {
    /// The one export endpoint a service holds for an export presenting `credential`, built
    /// from the shared engine.
    pub fn new(engine: ::std::sync::Arc<Eng>, credential: Credential) -> Self {
        Self {
            engine,
            credential,
            served: PhantomData,
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for OtlpTraces<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // WHO the export speaks for, before anything of its body is read: a BEARER
            // credential is an API key this account issued to an IAM user and is verified here,
            // naming that user; a SIGNED export was already verified by the front door, and the
            // principal its access key id resolves to is read with the decision below.
            let presented = match self.credential {
                Credential::BearerApiKey => {
                    // An export under no credential at all, or under a scheme this endpoint
                    // does not take, presented nothing to authenticate; one that presented a
                    // bearer token the account holds no active key for presented a credential
                    // that authenticates nobody. The two are different facts about the
                    // request, so each is stated as what it is.
                    let Some(token) = presented_token(req) else {
                        return refused(
                            ACCESS_DENIED_STATUS,
                            Some(ACCESS_DENIED_EXCEPTION),
                            NO_CREDENTIAL_MESSAGE,
                        );
                    };
                    let Some(identity) = self.api_key_identity(token) else {
                        return refused(
                            ACCESS_DENIED_STATUS,
                            Some(ACCESS_DENIED_EXCEPTION),
                            UNAUTHENTICATED_KEY_MESSAGE,
                        );
                    };
                    Some(identity)
                }
                Credential::SigV4 => None,
            };

            // The decision AWS takes in front of the ingest: an export is an ingest, so the
            // action it asks for is the ingest's, and an export authenticated by an API KEY
            // asks for the use of that key besides. Every action the call performs is decided
            // against the SAME identity-based policies, in the order the call performs them, so
            // the refusal names the permission actually missing. A refused export reads and
            // writes nothing, and is told so in the protocol's own rejection message.
            let addressed = crate::service::authorization::Addressed::no_resource();
            let prefix = crate::service::authorization::action_prefix(ctx);
            // The use of the bearer token is asked for only by an export an API KEY
            // authenticated; a signed export presents no key and asks for the ingest alone.
            let asked = ASKED_ACTIONS
                .iter()
                .skip(usize::from(presented.is_none()));
            for name in asked {
                let action = format!("{prefix}:{name}");
                if let Err(denial) =
                    self.authorize(ctx, presented.as_deref(), &action, &addressed)
                {
                    return refused(
                        ACCESS_DENIED_STATUS,
                        Some(ACCESS_DENIED_EXCEPTION),
                        &denial.message,
                    );
                }
            }

            // An export that NAMES a destination log group has the caller's spans written into
            // that group, so the caller's own grant to write there is part of what this export
            // asks for and is decided here — before anything is read or written, as IAM decides
            // every action a call performs.
            let destination = destination_log_group(req);
            if let Some(destination) = &destination {
                if !self.may_write_spans(ctx, presented.as_deref(), destination) {
                    return refused(
                        BAD_REQUEST_STATUS,
                        Some(INVALID_REQUEST_EXCEPTION),
                        LOG_GROUP_WRITE_DENIED_MESSAGE,
                    );
                }
            }

            let Some(export) = decoded_export(req) else {
                return refused(
                    BAD_REQUEST_STATUS,
                    Some(INVALID_REQUEST_EXCEPTION),
                    UNREADABLE_EXPORT_MESSAGE,
                );
            };

            // Each span as the segment document it records, beside the event it is delivered
            // as; a span this service can hold no entity for is counted rather than stored. At
            // most ONE span past what the ingest takes in a batch is read: a batch past that
            // maximum is refused whole, so nothing past it has to be seen and no export can
            // grow this walk without bound. The events are built under one budget for the whole
            // export ([`DeliveryBudget`]), so neither can an export grow what is built by the
            // spans it carries times the size of the resource they share.
            let mut budget = DeliveryBudget::for_delivery(destination.is_some());
            let mut documents: Vec<Written> = Vec::new();
            let mut rejected: i64 = 0;
            for (span, resource_attributes) in
                spans_of(&export, crate::state::MAX_SEGMENT_DOCUMENTS_PER_CALL.saturating_add(1))
            {
                let service_name = attribute(resource_attributes, SERVICE_NAME_ATTRIBUTE);
                match segment_document(span, service_name.as_deref()) {
                    Some(segment) => documents.push(Written {
                        event: budget.event_for(span, resource_attributes),
                        segment,
                    }),
                    None => rejected = rejected.saturating_add(1),
                }
            }

            // An export carrying no span at all is a well-formed export of nothing, which the
            // protocol has a receiver accept; the ingest of an EMPTY batch is a mistake in a
            // request that meant to submit documents, so the two are not the same call.
            if documents.is_empty() {
                return accepted(rejected, &[]);
            }

            let submitted: Vec<String> = documents
                .iter()
                .map(|written| written.segment.document.clone())
                .collect();
            let answered = self.ingest(svc, req, ctx, &submitted).await;
            let Some(answered) = answered else {
                return refused(UNSERVED_STATUS, None, UNSERVED_EXPORT_MESSAGE);
            };
            if answered.status != 200 {
                // The ingest refused the batch as a whole and said why; the exporter is told
                // that — the ingest's own status, class and sentence — in the protocol's
                // rejection message rather than in this service's envelope, which an exporter
                // cannot read.
                return refused(
                    answered.status,
                    answered.error_type.as_deref(),
                    &answered.refusal,
                );
            }

            // An export that NAMES its destination log group has its accepted spans delivered
            // there as well, through the one delivery this service writes a span with.
            if let Some(destination) = destination {
                let refused_ids: ::std::collections::BTreeSet<&str> = answered
                    .unprocessed
                    .iter()
                    .filter_map(|entry| entry.id.as_deref())
                    .collect();
                let accepted: Vec<crate::state::span_delivery::Span> = documents
                    .iter()
                    .filter(|written| !refused_ids.contains(written.segment.id.as_str()))
                    .filter_map(|written| {
                        Some(crate::state::span_delivery::Span {
                            document: written.event.clone()?,
                            start_time: written.segment.start_time,
                        })
                    })
                    .collect();
                crate::state::span_delivery::deliver_to(
                    &*self.engine,
                    &self.destination_region(ctx, &destination),
                    &destination.log_group,
                    &destination.log_stream,
                    &accepted,
                );
            }

            let unprocessed = i64::try_from(answered.unprocessed.len()).unwrap_or(i64::MAX);
            let reasons: Vec<String> = answered
                .unprocessed
                .iter()
                .map(|entry| entry.message.clone())
                .collect();
            accepted(rejected.saturating_add(unprocessed), &reasons)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // This endpoint is no operation of the model, so there is nothing to read schemes
        // from. The dispatch that takes an API KEY declares NO scheme, which is what the
        // router reads as "served unsigned": such an export authenticates with a bearer
        // credential rather than with a SigV4 signature, and this endpoint is what verifies it
        // ([`OtlpTraces::api_key_identity`]). The dispatch that takes a SIGNED export
        // overrides nothing, which leaves the request to be verified by whichever registered
        // authenticator recognises it, the SigV4 one; it does NOT leave the request unsigned.
        match self.credential {
            Credential::BearerApiKey => Some(&[]),
            Credential::SigV4 => None,
        }
    }
}

/// What the ingest answered: its status, what it said when it refused, and the documents it
/// did not process.
struct Ingested {
    status: u16,
    /// The error shape the ingest classified a refusal as, where it refused one — the class
    /// its own answer carried, so the export reports the ingest's classification rather than
    /// one of its own.
    error_type: Option<String>,
    /// The sentence the ingest refused the batch with, where it refused one.
    refusal: String,
    /// One entry per document the ingest did not process: which document it is about, and
    /// what the ingest said — what an export's partial success tells the exporter about the
    /// spans that were refused.
    unprocessed: Vec<Unprocessed>,
}

/// One `UnprocessedTraceSegments` entry of the ingest's answer.
struct Unprocessed {
    /// The `Id` the entry is keyed under, which is the segment id of the document it is
    /// about, or `None` where that document named no entity.
    id: Option<String>,
    /// The `Message` the entry carries.
    message: String,
}

/// One span written as the document it records: the document, the entity id it is keyed
/// under, and the instant it started — which is what a delivered event carries.
struct Segment {
    id: String,
    document: String,
    start_time: f64,
}

/// One span as everything this endpoint writes it as: the segment it records
/// ([`segment_document`]), and the event an export addressed at a log group delivers it as
/// ([`span_event::span_event`]) — `None` for a span no event was built for, which is every span
/// of an export that addresses no log group, and one past the delivery's own budget
/// ([`DeliveryBudget`]).
struct Written {
    segment: Segment,
    event: Option<String>,
}

/// How many bytes of delivered events ONE export builds, at most.
///
/// An export delivers its spans into the named group as one batch of log events, so what it may
/// build is what CloudWatch Logs takes in one such batch
/// ([`logs::MAX_LOG_EVENT_BATCH_BYTES`](::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::MAX_LOG_EVENT_BATCH_BYTES)).
/// The budget is over the TOTAL rather than per event, and the first span that would take the
/// delivery past it ends the building: an export carries many spans of ONE resource, so a
/// per-event bound alone would leave what is built to grow as the spans times the size of the
/// resource they share. A span the budget delivers nothing for is still ingested as the segment
/// it records — what the budget bounds is the delivery, which the owning service's own ingest
/// would refuse past this size anyway.
struct DeliveryBudget {
    /// How many more bytes of events may be built.
    remaining: usize,
}

impl DeliveryBudget {
    /// The budget of an export that does (`deliver`) or does not address a log group: an export
    /// that addresses none delivers nothing, so it builds no event at all.
    fn for_delivery(deliver: bool) -> Self {
        let remaining = if deliver {
            usize::try_from(
                ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::MAX_LOG_EVENT_BATCH_BYTES,
            )
            .unwrap_or(usize::MAX)
        } else {
            0
        };
        Self { remaining }
    }

    /// The event `span` is delivered as, taken out of this budget, or `None` where the budget
    /// has nothing left for it.
    fn event_for(&mut self, span: &Span, resource_attributes: &[KeyValue]) -> Option<String> {
        if self.remaining == 0 {
            return None;
        }
        let event = span_event::span_event(span, resource_attributes);
        let Some(left) = self.remaining.checked_sub(event.len()) else {
            // The spans of this export do not fit one batch of log events. Nothing further is
            // built: the delivery is already at the size the owning service's own ingest
            // refuses a batch at, so it is reported where an operator can see it.
            ::tracing::warn!(
                bytes = event.len(),
                remaining = self.remaining,
                "the exported spans are larger than one batch of log events; the rest of the \
                 batch was not delivered"
            );
            self.remaining = 0;
            return None;
        };
        self.remaining = left;
        Some(event)
    }
}

/// The destination a request NAMES for the spans it exports.
struct Destination {
    log_group: String,
    log_stream: String,
}

/// The destination log group `req` names, with the stream it names beside it.
///
/// The headers are CloudWatch Logs' own, the ones that service's OTLP endpoint takes a
/// destination in ([`logs::http_ingestion::LOG_GROUP_HEADER`] and its companion), so an
/// exporter addresses one destination the same way whichever endpoint it ships to; a request
/// that names no group names no destination of its own, and its spans go where the account's
/// trace segment destination sends them. A request that names a group but no stream is
/// delivered to the stream a vended group carries
/// ([`crate::state::span_delivery::SPANS_LOG_STREAM`]).
fn destination_log_group(req: &RtRequest) -> Option<Destination> {
    use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::http_ingestion as logs;

    let named = |header: &str| {
        req.headers()
            .get(header)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    Some(Destination {
        log_group: named(logs::LOG_GROUP_HEADER)?,
        log_stream: named(logs::LOG_STREAM_HEADER)
            .unwrap_or_else(|| crate::state::span_delivery::SPANS_LOG_STREAM.to_string()),
    })
}

impl<Eng: Send + Sync + 'static> OtlpTraces<Eng> {
    /// Hand `documents` to this service's one ingest — the generated `PutTraceSegments`,
    /// reached through the routing table — over the SAME request this export arrived in, so
    /// the ingest reads the caller's own credential scope (the Region a delivered span is
    /// logged in) and answers with its own per-document refusals.
    ///
    /// `None` when the request cannot be rebuilt for it, which is a request whose body cannot
    /// be replayed, or an emulator whose routing table somehow names no ingest.
    async fn ingest(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
        documents: &[String],
    ) -> Option<Ingested> {
        let body = ::serde_json::json!({ "TraceSegmentDocuments": documents }).to_string();
        let mut ingest = req.try_clone()?;
        ingest.set_uri(INGEST_PATH).ok()?;
        ingest
            .headers_mut()
            .insert("content-type", JSON_CONTENT_TYPE);
        if ingest.headers().get("content-length").is_some() {
            ingest
                .headers_mut()
                .insert("content-length", body.len().to_string());
        }
        *ingest.body_mut() = SdkBody::from(body);
        let operation = svc.definition().routing_table().get(EXPORT_ACTION)?;
        let answered = operation.run(svc, &ingest, ctx).await;
        let status = answered.status().as_u16();
        // The class the ingest's own answer named the refusal as, which is the one the export
        // reports: the endpoint reclassifies nothing the ingest decided.
        let error_type = answered
            .headers()
            .get("x-amzn-errortype")
            .map(str::to_string);
        let body: Option<::serde_json::Value> = answered
            .body()
            .bytes()
            .and_then(|bytes| ::serde_json::from_slice(bytes).ok());
        let unprocessed = body
            .as_ref()
            .and_then(|body| body.get("UnprocessedTraceSegments"))
            .and_then(::serde_json::Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| Unprocessed {
                        id: entry
                            .get("Id")
                            .and_then(::serde_json::Value::as_str)
                            .map(str::to_string),
                        message: entry
                            .get("Message")
                            .and_then(::serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        // The sentence the ingest refused with, whichever casing its envelope rendered it in.
        let refusal = body
            .as_ref()
            .and_then(|body| {
                body.get("Message")
                    .or_else(|| body.get("message"))
                    .and_then(::serde_json::Value::as_str)
            })
            .unwrap_or_default()
            .to_string();
        Some(Ingested {
            status,
            error_type,
            refusal,
            unprocessed,
        })
    }

    /// Whether the caller may write the spans of this export into the destination it named.
    ///
    /// An export addressed at a log group has its spans written into that group as log events,
    /// so it performs CloudWatch Logs' own ingestion on the caller's behalf, and AWS decides
    /// every action a call performs against the SAME identity-based policies: the put itself —
    /// `logs:PutLogEvents` ("Uploads a batch of log events to the specified log stream") on the
    /// stream the export named — and, for a stream the account does not hold yet, the creation
    /// that has to open it, `logs:CreateLogStream` ("Creates a log stream for the specified log
    /// group"). Both are decided against the STREAM's ARN, which is the resource that service
    /// decides its own signed calls against ([`logs::log_stream_creation`]), so a grant written
    /// for the group covers them exactly as it covers that service's own calls.
    ///
    /// An engine carrying no CloudWatch Logs store holds no stream, so such an export is
    /// decided as the creation it would have to make.
    fn may_write_spans(
        &self,
        ctx: &OperationContext<'_>,
        presented: Option<&str>,
        destination: &Destination,
    ) -> bool {
        use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;

        let region = self.destination_region(ctx, destination);
        let stream_arn =
            logs::log_stream_arn(&region, &destination.log_group, &destination.log_stream);
        let addressed = crate::service::authorization::Addressed {
            resource: stream_arn.clone(),
            stated: Some(stream_arn),
        };
        let mut actions = vec![logs::log_stream_creation::PUT_LOG_EVENTS_ACTION];
        if !self.holds_stream(destination) {
            actions.push(logs::log_stream_creation::CREATE_LOG_STREAM_ACTION);
        }
        actions.into_iter().all(|action| {
            self.authorize(
                ctx,
                presented,
                &logs::identity_authorization::action_for(action),
                &addressed,
            )
            .is_ok()
        })
    }

    /// IAM's decision about `action` on `addressed` for the principal this export speaks for:
    /// the IAM user a presented API KEY was issued to, or the principal the request's own
    /// credential scope resolves to for a signed export.
    ///
    /// The two differ only in how the principal is NAMED; the documents read and the sentence a
    /// refusal carries are the same decision either way
    /// ([`crate::service::authorization::authorize_action`]).
    fn authorize(
        &self,
        ctx: &OperationContext<'_>,
        presented: Option<&str>,
        action: &str,
        addressed: &crate::service::authorization::Addressed,
    ) -> Result<(), crate::service::authorization::Denial> {
        match presented {
            Some(identity) => crate::service::authorization::authorize_action_as_identity(
                &*self.engine,
                identity,
                action,
                addressed,
            ),
            None => crate::service::authorization::authorize_action(
                &*self.engine,
                ctx,
                action,
                addressed,
            ),
        }
    }

    /// The IAM USER a presented token speaks for: the ARN of the user holding the X-Ray API key
    /// whose secret is `token`, where the account issued one it still holds `Active` and
    /// unexpired. `None` for a token the account never issued, one it no longer holds, or one
    /// of another service's credentials — none of which authenticates anything here.
    ///
    /// Asked of IAM's own store, which holds the verifier of every service-specific
    /// credential's secret and the user that holds it: this service keeps no copy of a
    /// credential and cannot mint one. An export on an engine carrying no IAM store presents a
    /// credential nothing issued, so it authenticates nobody.
    fn api_key_identity(&self, token: &str) -> Option<String> {
        use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

        let iam = iam_store::service_state(&*self.engine)?;
        let store = iam.lock();
        let credential = store.service_specific_credential_for_secret(
            crate::state::destination_switch::XRAY_SERVICE_PRINCIPAL,
            token,
            crate::state::now_epoch_secs(),
        )?;
        // The principal is the USER the credential was created for, named by the ARN the
        // account holds that user under; a credential whose user the account no longer holds
        // speaks for nobody.
        store
            .users
            .get(&iam_store::name_key(&credential.user_name))
            .map(|user| user.arn.clone())
    }

    /// Whether the account already holds the stream `destination` names, read through the store
    /// that owns it.
    fn holds_stream(&self, destination: &Destination) -> bool {
        use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;

        logs::service_state(&*self.engine).is_some_and(|state| {
            state
                .lock()
                .log_groups
                .get(&destination.log_group)
                .is_some_and(|group| group.streams.contains_key(&destination.log_stream))
        })
    }

    /// The Region the destination log group lives in: the one the OWNING service holds that
    /// group under, read off the ARN it reports for it, else the Region this request's own
    /// credential scope names.
    ///
    /// A grant is written against the group's ARN, and an export authenticated by an API KEY
    /// carries no credential scope to read a Region from — so the Region is taken from the
    /// resource rather than from the request wherever the account already holds it, which is
    /// the same reading an authorization decision of this service takes for a resource a
    /// request names by name ([`crate::service::authorization`]). A group the account does not
    /// hold yet is created by the delivery itself, in the Region the request names.
    fn destination_region(&self, ctx: &OperationContext<'_>, destination: &Destination) -> String {
        use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;

        let held = logs::service_state(&*self.engine).and_then(|state| {
            let store = state.lock();
            let group = store.log_groups.get(&destination.log_group)?;
            ::service_common::arn::region_of(&group.log_group_arn, logs::LOGS_ARN_VENDOR)
                .map(str::to_string)
        });
        held.unwrap_or_else(|| crate::state::request_region(ctx.parts()))
    }
}

/// The route the modelled ingest is addressed by, which is where the rebuilt request is sent
/// (`smithy_query(query="operation",operation="PutTraceSegments")` binds it to
/// `POST /TraceSegments`).
const INGEST_PATH: &str = "/TraceSegments";

/// What an export this service could not read as the protocol's own message is refused with,
/// and the HTTP status that refusal carries: the request itself is at fault.
const UNREADABLE_EXPORT_MESSAGE: &str =
    "The request body is not an OTLP ExportTraceServiceRequest";
const BAD_REQUEST_STATUS: u16 = 400;

/// The error shape a request this endpoint refuses on its own terms is classified as: the
/// shape this service names a bad request by (`smithy_query(query="operation",
/// operation="PutTraceSegments")` declares `InvalidRequestException`).
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The error shape an authorization failure is classified as, and the status IAM answers one
/// at.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// What an export whose BEARER credential authenticated nobody is refused with: no API key
/// this account issued and still holds was presented, so there is no identity to decide the
/// export for.
///
/// The whole sentence is fixed text for this class — it quotes nothing of the credential that
/// was presented, and says only that it did not authenticate, never whether the account ever
/// issued such a key, so a client learns nothing about another account's keys from it.
const UNAUTHENTICATED_KEY_MESSAGE: &str =
    "The bearer token presented is not an active X-Ray API key of this account";

/// What an export presenting NO credential this endpoint takes is refused with: neither a
/// bearer token nor a SigV4 signature was presented, so there is nothing to authenticate.
///
/// A different fact about the request from a token that authenticated nobody, and stated as
/// one: the sentence asserts no presentation, and quotes nothing of the request.
const NO_CREDENTIAL_MESSAGE: &str =
    "The request presented no credential this endpoint can authenticate";

/// What an export naming a destination log group its caller may not write to is refused with.
///
/// The whole sentence is fixed text for this class: it states the header the destination was
/// named in and the actions that have to be allowed on it, and nothing in it comes from the
/// request — so a caller reading it is told what to add to its identity-based policies rather
/// than what it sent.
const LOG_GROUP_WRITE_DENIED_MESSAGE: &str =
    "The caller is not authorized to write to the log group in x-aws-log-group. Allow \
     logs:PutLogEvents on the log group and log stream in the caller's identity-based \
     policies, and retry.";

/// What an export is refused with when this emulator cannot reach its own ingest for it,
/// which is a misconfiguration of the emulator rather than anything about the request — so it
/// is the status an exporter retries, not one that blames the request.
const UNSERVED_EXPORT_MESSAGE: &str = "The trace ingest is unavailable on this emulator engine";
const UNSERVED_STATUS: u16 = 503;

/// Every span of the export, with the attributes its resource describes the producing service
/// with, and at most `limit` of them.
///
/// The encoding nests the spans two levels deep — `resource_spans[].scope_spans[].spans[]` —
/// so one export ships the spans of several resources and scopes together; what is read is
/// every span of all of them, because each one is one segment, bounded by `limit` so that an
/// export cannot grow this walk, or what it builds, past what the ingest takes. A resource
/// that describes nothing carries no attribute.
fn spans_of(
    export: &ExportTraceServiceRequest,
    limit: usize,
) -> Vec<(&Span, &[KeyValue])> {
    export
        .resource_spans
        .iter()
        .flat_map(|resource_spans| {
            let attributes: &[KeyValue] = resource_spans
                .resource
                .as_ref()
                .map_or(&[], |resource| resource.attributes.as_slice());
            resource_spans
                .scope_spans
                .iter()
                .flat_map(|scope| scope.spans.iter())
                .map(move |span| (span, attributes))
        })
        .take(limit)
        .collect()
}

/// The string value `attributes` carries at `key`.
fn attribute(attributes: &[KeyValue], key: &str) -> Option<String> {
    use opentelemetry_proto::tonic::common::v1::any_value::Value;

    attributes
        .iter()
        .find(|attribute| attribute.key == key)
        .and_then(|attribute| attribute.value.as_ref())
        .and_then(|value| value.value.as_ref())
        .and_then(|value| match value {
            Value::StringValue(text) => Some(text.clone()),
            _ => None,
        })
}

/// The segment document `span` records, or `None` for a span carrying ids no entity of this
/// service could be held under.
///
/// `service_name` is what the exporter's resource names the service as; a span whose resource
/// names none is recorded under the span's own name, which is the only name it carries.
fn segment_document(span: &Span, service_name: Option<&str>) -> Option<Segment> {
    let trace_id = xray_trace_id(&span.trace_id)?;
    let id = entity_id(&span.span_id)?;
    let name = service_name
        .filter(|name| !name.is_empty())
        .unwrap_or(span.name.as_str());
    let start_time = epoch_seconds(span.start_time_unix_nano);
    let mut document = ::serde_json::json!({
        "id": id,
        "name": name,
        "trace_id": trace_id,
        "start_time": start_time,
    });
    let members = document
        .as_object_mut()
        .expect("the document just written is a JSON object");
    // "Specify either an end_time or in_progress": a span the exporter sent before it closed
    // carries no end, which is the in-progress segment that documentation describes.
    if span.end_time_unix_nano == 0 {
        members.insert("in_progress".to_string(), ::serde_json::json!(true));
    } else {
        members.insert(
            "end_time".to_string(),
            ::serde_json::json!(epoch_seconds(span.end_time_unix_nano)),
        );
    }
    // A span recorded under another span of the same trace is that span's child, which is
    // what a subsegment document records.
    if let Some(parent) = entity_id(&span.parent_span_id) {
        members.insert("parent_id".to_string(), ::serde_json::json!(parent));
        members.insert("type".to_string(), ::serde_json::json!(SUBSEGMENT_TYPE));
    }
    Some(Segment {
        id,
        document: document.to_string(),
        start_time,
    })
}

/// How many bytes the protocol gives a trace id, and how many of its leading bytes X-Ray
/// writes as the time field of the trace id that id becomes.
const TRACE_ID_BYTES: usize = 16;
const TRACE_ID_TIME_BYTES: usize = 4;

/// How many bytes the protocol gives a span id.
const SPAN_ID_BYTES: usize = 8;

/// The X-Ray trace id of the protocol's 16-byte trace id, in the form X-Ray's own
/// documentation gives for a W3C one, or `None` for an id of another width or an unset one
/// (the protocol writes an absent id as all zero bytes).
fn xray_trace_id(trace_id: &[u8]) -> Option<String> {
    if trace_id.len() != TRACE_ID_BYTES || trace_id.iter().all(|byte| *byte == 0) {
        return None;
    }
    let (time, unique) = trace_id.split_at(TRACE_ID_TIME_BYTES);
    Some(format!("1-{}-{}", hexadecimal(time), hexadecimal(unique)))
}

/// The entity id of the protocol's 8-byte span id — the 16 hexadecimal digits a segment's
/// `id` is — or `None` for an id of another width or an unset one.
fn entity_id(span_id: &[u8]) -> Option<String> {
    (span_id.len() == SPAN_ID_BYTES && span_id.iter().any(|byte| *byte != 0))
        .then(|| hexadecimal(span_id))
}

/// `bytes` in lower-case hexadecimal, through the maintained encoder this crate already
/// writes an identifier's published form with.
fn hexadecimal(bytes: &[u8]) -> String {
    ::data_encoding::HEXLOWER.encode(bytes)
}

/// `nanos` nanoseconds after the epoch as the floating point epoch seconds a segment
/// document's instants are carried in.
#[allow(clippy::cast_precision_loss)]
fn epoch_seconds(nanos: u64) -> f64 {
    nanos as f64 / NANOS_PER_SECOND
}

/// HTTP 200 with the protocol's own `ExportTraceServiceResponse`.
///
/// `rejected` is how many spans of the export were not ingested, and `reasons` what the
/// ingest said about them: the protocol has a receiver report a partially accepted export
/// that way — "the server MUST initialize the `rejected_spans` field with the number of
/// spans it rejected" — rather than fail the whole export, and an export every span of which
/// was accepted carries no partial success at all.
fn accepted(rejected: i64, reasons: &[String]) -> RtResponse {
    let partial_success = (rejected > 0).then(|| ExportTracePartialSuccess {
        rejected_spans: rejected,
        error_message: reasons.join("; "),
    });
    let mut body = Vec::new();
    ExportTraceServiceResponse { partial_success }
        .encode(&mut body)
        .expect("a Vec is written to without failing");
    let mut response = RtResponse::new(
        StatusCode::try_from(200u16).expect("the status is a constant of this module"),
        SdkBody::from(body),
    );
    response
        .headers_mut()
        .insert("content-type", PROTOBUF_CONTENT_TYPE);
    response
}

/// A REFUSED export, in the message the protocol states a rejection in: the HTTP status the
/// class carries, the error shape `error_type` names it as, and the `google.rpc.Status` whose
/// `message` is the sentence stating it.
///
/// The CLASSIFICATION of a refusal travels in the answer's own HTTP status and in the
/// `x-amzn-errortype` header this endpoint's service names an error shape in — not in the
/// body, which carries the sentence alone. So the body is the message-only `google.rpc.Status`
/// of CloudWatch Logs' own OTLP encoding (`state::open_telemetry`), which is where this tree
/// already states that message, and an exporter reads the sentence at the field the protocol
/// assigns the message with nothing ahead of it. A refusal of a class no error shape of this
/// service names states none.
fn refused(status: u16, error_type: Option<&str>, message: &str) -> RtResponse {
    use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::open_telemetry as otlp;

    let body = otlp::status_message_body(message);
    let mut response = RtResponse::new(
        StatusCode::try_from(status).expect("the status is a constant of this module"),
        SdkBody::from(body),
    );
    response
        .headers_mut()
        .insert("content-type", PROTOBUF_CONTENT_TYPE);
    if let Some(error_type) = error_type {
        response
            .headers_mut()
            .insert("x-amzn-errortype", error_type.to_string());
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry_proto::tonic::common::v1::{any_value, AnyValue, KeyValue};
    use opentelemetry_proto::tonic::resource::v1::Resource;
    use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans};

    /// One span carrying the ids and instants given.
    fn span(trace_id: Vec<u8>, span_id: Vec<u8>, parent: Vec<u8>, ended: u64) -> Span {
        Span {
            trace_id,
            span_id,
            parent_span_id: parent,
            name: "span".to_string(),
            start_time_unix_nano: 1_700_000_100_000_000_000,
            end_time_unix_nano: ended,
            ..Span::default()
        }
    }

    /// RULE: a span becomes the segment document it records — its trace id in the form X-Ray
    /// documents for a W3C one, its span id as the entity's own 16 hexadecimal digits, its
    /// instants in epoch seconds, and a parented span as a subsegment of it — and a span
    /// whose ids are of no width the protocol gives becomes nothing at all.
    #[test]
    fn a_span_becomes_the_segment_document_it_records() {
        let trace = (0u8..16).collect::<Vec<u8>>();
        let id = vec![0x9a, 0xb0, 0, 0, 0, 0, 0, 1];
        let parent = vec![0x9a, 0xb0, 0, 0, 0, 0, 0, 2];
        // (case, the span, the document it records)
        let rows: Vec<(&str, Span, Option<::serde_json::Value>)> = vec![
            (
                "a closed root span",
                span(trace.clone(), id.clone(), Vec::new(), 1_700_000_101_500_000_000),
                Some(::serde_json::json!({
                    "id": "9ab0000000000001",
                    "name": "exporter",
                    "trace_id": "1-00010203-0405060708090a0b0c0d0e0f",
                    "start_time": 1_700_000_100.0,
                    "end_time": 1_700_000_101.5,
                })),
            ),
            (
                "a span the exporter sent before it closed",
                span(trace.clone(), id.clone(), Vec::new(), 0),
                Some(::serde_json::json!({
                    "id": "9ab0000000000001",
                    "name": "exporter",
                    "trace_id": "1-00010203-0405060708090a0b0c0d0e0f",
                    "start_time": 1_700_000_100.0,
                    "in_progress": true,
                })),
            ),
            (
                "a span recorded under another span",
                span(trace.clone(), id.clone(), parent, 1_700_000_101_000_000_000),
                Some(::serde_json::json!({
                    "id": "9ab0000000000001",
                    "name": "exporter",
                    "trace_id": "1-00010203-0405060708090a0b0c0d0e0f",
                    "start_time": 1_700_000_100.0,
                    "end_time": 1_700_000_101.0,
                    "parent_id": "9ab0000000000002",
                    "type": "subsegment",
                })),
            ),
            (
                "a span carrying no trace id",
                span(vec![0; 16], id.clone(), Vec::new(), 1_700_000_101_000_000_000),
                None,
            ),
            (
                "a trace id of another width",
                span(vec![1; 8], id.clone(), Vec::new(), 1_700_000_101_000_000_000),
                None,
            ),
            (
                "a span carrying no span id",
                span(trace.clone(), vec![0; 8], Vec::new(), 1_700_000_101_000_000_000),
                None,
            ),
            (
                "a span id of another width",
                span(trace, vec![1; 16], Vec::new(), 1_700_000_101_000_000_000),
                None,
            ),
        ];
        for (case, span, expected) in rows {
            let written = segment_document(&span, Some("exporter"));
            let actual: Option<::serde_json::Value> = written.as_ref().map(|written| {
                ::serde_json::from_str(&written.document).expect("a JSON document")
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the document {expected:?}, got {actual:?}"
            );
            if let (Some(written), Some(expected)) = (written.as_ref(), expected.as_ref()) {
                assert_eq!(
                    (written.id.as_str(), written.start_time),
                    ("9ab0000000000001", 1_700_000_100.0),
                    "case {case:?}: the written span is keyed under its entity id and carries \
                     the instant it started, got {expected}"
                );
            }
        }
    }

    /// RULE: the segment's name is the service the export's resource names, and the span's
    /// own name where the resource names none — the only name such a span carries.
    #[test]
    fn the_segments_name_is_the_service_the_resource_names() {
        let written = segment_document(
            &span(
                (0u8..16).collect(),
                vec![0x9a, 0xb0, 0, 0, 0, 0, 0, 1],
                Vec::new(),
                1_700_000_101_000_000_000,
            ),
            None,
        )
        .expect("the span records a document");
        let document: ::serde_json::Value =
            ::serde_json::from_str(&written.document).expect("a JSON document");
        assert_eq!(
            document.get("name").and_then(::serde_json::Value::as_str),
            Some("span"),
            "a span whose resource names no service is recorded under its own name, got \
             {document}"
        );
    }

    /// RULE: every span of the export is read, whatever resource and scope carries it, each
    /// with the service its own resource names.
    #[test]
    fn every_span_of_the_export_is_read_with_its_own_services_name() {
        let export = ExportTraceServiceRequest {
            resource_spans: vec![
                ResourceSpans {
                    resource: Some(Resource {
                        attributes: vec![KeyValue {
                            key: SERVICE_NAME_ATTRIBUTE.to_string(),
                            value: Some(AnyValue {
                                value: Some(any_value::Value::StringValue("front".to_string())),
                            }),
                            ..KeyValue::default()
                        }],
                        ..Resource::default()
                    }),
                    scope_spans: vec![
                        ScopeSpans {
                            spans: vec![span(vec![1; 16], vec![1; 8], Vec::new(), 1)],
                            ..ScopeSpans::default()
                        },
                        ScopeSpans {
                            spans: vec![span(vec![2; 16], vec![2; 8], Vec::new(), 1)],
                            ..ScopeSpans::default()
                        },
                    ],
                    ..ResourceSpans::default()
                },
                ResourceSpans {
                    resource: None,
                    scope_spans: vec![ScopeSpans {
                        spans: vec![span(vec![3; 16], vec![3; 8], Vec::new(), 1)],
                        ..ScopeSpans::default()
                    }],
                    ..ResourceSpans::default()
                },
            ],
        };
        let read: Vec<Option<String>> = spans_of(&export, usize::MAX)
            .into_iter()
            .map(|(_, resource_attributes)| attribute(resource_attributes, SERVICE_NAME_ATTRIBUTE))
            .collect();
        assert_eq!(
            read,
            vec![
                Some("front".to_string()),
                Some("front".to_string()),
                None
            ],
            "expected every span of every resource and scope, got {read:?}"
        );
    }

    /// RULE: the events one export delivers are built under one budget for the whole export —
    /// CloudWatch Logs' own maximum for a batch of log events — so the first span that would
    /// take the delivery past it, and every span after it, is delivered nothing; and an export
    /// that addresses no log group builds no event at all.
    #[test]
    fn the_events_one_export_delivers_are_bounded() {
        // One resource attribute large enough that two of its events pass the batch maximum,
        // which is what an export carrying many spans of ONE resource would copy per span.
        let bulky = vec![KeyValue {
            key: "deployment.note".to_string(),
            value: Some(AnyValue {
                value: Some(any_value::Value::StringValue("x".repeat(600_000))),
            }),
            ..KeyValue::default()
        }];
        let exported = span(
            (0u8..16).collect(),
            vec![0x9a, 0xb0, 0, 0, 0, 0, 0, 1],
            Vec::new(),
            1_700_000_101_000_000_000,
        );

        let mut budget = DeliveryBudget::for_delivery(true);
        let built: Vec<bool> = (0..3)
            .map(|_| budget.event_for(&exported, &bulky).is_some())
            .collect();
        assert_eq!(
            built,
            vec![true, false, false],
            "expected the batch maximum to end the building, got {built:?}"
        );

        let mut undelivered = DeliveryBudget::for_delivery(false);
        assert!(
            undelivered.event_for(&exported, &[]).is_none(),
            "an export addressing no log group builds no event at all"
        );
    }

    /// RULE: the export route is the protocol's own method and path, whatever request target
    /// form the exporter addressed it in, and nothing else.
    #[test]
    fn the_export_route_is_the_protocols_own_method_and_path() {
        // (case, the method, the request target, whether it is the export)
        let rows: &[(&str, &str, &str, bool)] = &[
            ("the protocol's path", "POST", "/v1/traces", true),
            (
                "an absolute request target",
                "POST",
                "https://xray.us-east-1.amazonaws.com/v1/traces",
                true,
            ),
            ("a query string beside it", "POST", "/v1/traces?x=1", true),
            ("the metrics export", "POST", "/v1/metrics", false),
            ("a read of the same path", "GET", "/v1/traces", false),
            ("a modelled route", "POST", "/TraceSegments", false),
        ];
        for (case, method, target, expected) in rows {
            let mut req = RtRequest::new(SdkBody::empty());
            req.set_method(method).expect("a method");
            req.set_uri(*target).expect("a request target");
            let actual = is_export(&req);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_export {expected}, got {actual}"
            );
        }
    }

    /// RULE: an export is read in whichever of the protocol's two encodings it was sent in —
    /// the protobuf message, and the protocol's own JSON encoding of that same message, whose
    /// ids are hexadecimal text and whose nanosecond instants are decimal text — and a body
    /// that is neither is read as no export at all.
    ///
    /// The JSON document below is written as the protocol publishes it (an exporter's own
    /// `application/json` payload), so a reading that does not take that form fails here
    /// rather than at an exporter.
    #[test]
    fn an_export_is_read_in_either_encoding_the_protocol_defines() {
        let exported = ExportTraceServiceRequest {
            resource_spans: vec![ResourceSpans {
                resource: Some(Resource {
                    attributes: vec![KeyValue {
                        key: SERVICE_NAME_ATTRIBUTE.to_string(),
                        value: Some(AnyValue {
                            value: Some(any_value::Value::StringValue("checkout".to_string())),
                        }),
                        ..KeyValue::default()
                    }],
                    ..Resource::default()
                }),
                scope_spans: vec![ScopeSpans {
                    spans: vec![Span {
                        trace_id: vec![
                            0x4e, 0xfa, 0xaf, 0x4d, 0x1e, 0x87, 0x20, 0xb3, 0x95, 0x41, 0x90, 0x19,
                            0x50, 0x01, 0x9e, 0xe5,
                        ],
                        span_id: vec![0x9a, 0xb0, 0, 0, 0, 0, 0, 1],
                        parent_span_id: Vec::new(),
                        name: "handler".to_string(),
                        start_time_unix_nano: 1_700_000_400_000_000_000,
                        end_time_unix_nano: 1_700_000_401_500_000_000,
                        ..Span::default()
                    }],
                    ..ScopeSpans::default()
                }],
                ..ResourceSpans::default()
            }],
        };
        let mut protobuf = Vec::new();
        exported
            .encode(&mut protobuf)
            .expect("a Vec is written to without failing");
        let json = br#"{
            "resourceSpans": [{
                "resource": {
                    "attributes": [
                        {"key": "service.name", "value": {"stringValue": "checkout"}}
                    ]
                },
                "scopeSpans": [{
                    "spans": [{
                        "traceId": "4efaaf4d1e8720b39541901950019ee5",
                        "spanId": "9ab0000000000001",
                        "parentSpanId": "",
                        "name": "handler",
                        "startTimeUnixNano": "1700000400000000000",
                        "endTimeUnixNano": "1700000401500000000",
                        "kind": 2
                    }]
                }]
            }]
        }"#;

        // (case, the media type the export declares, the body, the export it is read as)
        let rows: Vec<(&str, &str, Vec<u8>, bool)> = vec![
            (
                "the protobuf encoding",
                PROTOBUF_CONTENT_TYPE,
                protobuf.clone(),
                true,
            ),
            (
                "the protocol's JSON encoding",
                JSON_CONTENT_TYPE,
                json.to_vec(),
                true,
            ),
            (
                "a JSON payload declared as protobuf",
                PROTOBUF_CONTENT_TYPE,
                json.to_vec(),
                true,
            ),
            (
                "a protobuf payload declared as JSON",
                JSON_CONTENT_TYPE,
                protobuf,
                true,
            ),
            (
                "a body that is no export at all",
                PROTOBUF_CONTENT_TYPE,
                b"not an export at all".to_vec(),
                false,
            ),
        ];
        for (case, media_type, body, readable) in rows {
            let mut req = RtRequest::new(SdkBody::from(body));
            req.headers_mut().insert("content-type", media_type);
            let read = decoded_export(&req);
            let Some(read) = read else {
                assert!(
                    !readable,
                    "case {case:?}: the export must be read, got nothing"
                );
                continue;
            };
            assert!(
                readable,
                "case {case:?}: a body that is no export must be read as none, got {read:?}"
            );
            let documents: Vec<String> = spans_of(&read, usize::MAX)
                .into_iter()
                .filter_map(|(span, resource_attributes)| {
                    let service_name = attribute(resource_attributes, SERVICE_NAME_ATTRIBUTE);
                    segment_document(span, service_name.as_deref())
                })
                .map(|written| written.document)
                .collect();
            assert_eq!(
                documents,
                vec![
                    r#"{"id":"9ab0000000000001","name":"checkout","trace_id":"1-4efaaf4d-1e8720b39541901950019ee5","start_time":1700000400.0,"end_time":1700000401.5}"#
                        .to_string()
                ],
                "case {case:?}: every encoding records the same segment, got {documents:?}"
            );
        }
    }
}
