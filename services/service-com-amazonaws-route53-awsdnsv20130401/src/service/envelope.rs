// SPDX-License-Identifier: CC0-1.0

//! Route 53's error envelope: the one place every failure this service answers is
//! finished off before it goes on the wire.
//!
//! Route 53 is `restXml`, and its error document is
//! `<ErrorResponse><Error><Type/><Code/><Message/></Error><RequestId/></ErrorResponse>`:
//! the `Error` element states WHAT failed, and the `RequestId` BESIDE it names the
//! request it failed for, so a caller — or the SDK middleware that reads it for retry
//! correlation and support escalation — can tie the failure to the service's own record
//! of it. `RequestId` is a property of the ENVELOPE, not a member of any error shape the
//! model declares (`smithy_query(query="shape",shape="NoSuchHostedZone")` lists only
//! `message`), so the protocol serializer — which renders an error from its shape's
//! members — cannot put it there. [`ErrorEnvelope`] does, for every response this
//! service answers: a modelled error a handler raised, and a refusal the request
//! boundary made before any handler ran, alike.
//!
//! Where the element BELONGS is the vendored wrapped-restXml renderer
//! (`aws_smithy_schema_server::rest_xml`'s `serialize_error_wrapped`, which already
//! writes a `RequestId` on the `noErrorWrapping` path beside the `x-amz-request-id`
//! header mirroring it). That tree is read-only from here, and the framework's
//! pre-dispatch renderer for a boundary refusal lives in it too, so the element is
//! added to the finished document instead — delete both halves of this seam once the
//! vendored renderer carries it. Three sibling services splice the same element into
//! their own envelope the same way —
//! `service-com-amazonaws-cloudfront-cloudfront2020-05-31`'s `service::envelope` (also
//! `restXml`), `service-com-amazonaws-cloudformation-cloudformation`'s
//! `query_error_envelope` and
//! `service-com-amazonaws-sns-amazonsimplenotificationservice`'s `service` (both
//! awsQuery) — so the four are named here together: the splice is per-service today
//! because the envelope and the renderer that writes it are, and hoisting all four
//! belongs with the vendored change that makes them unnecessary rather than with this
//! fix.
//!
//! EVERY failure this service answers passes through here: a modelled error and a
//! boundary refusal reach [`ErrorEnvelope`] on the dispatch path, and the three the
//! router renders OUTSIDE it — a request that names no modelled operation, a
//! transport-level failure, and a refusal the router makes before any operation runs —
//! reach [`Route53Definition`], which wraps the generated definition's own renderers.
//!
//! Two things are finished on every response, together ([`finished`]): the ID THAT NAMES THE
//! REQUEST it answers — the `x-amzn-RequestId` header every response carries and the
//! envelope's `RequestId` above, both read from the ONE id the request is being served under
//! ([`super::request_correlation`], the name this crate reaches the tree's owner of that rule
//! by) — and the MEDIA TYPE the document is announced under — Route 53 answers
//! XML under `text/xml`, where the framework's renderers stamp the type the protocol trait
//! implies ([`STATED_MEDIA_TYPE`], the shared pair that owns that rule). A client of an
//! XML-protocol service reads the error code out of the body it is handed, so the label and
//! the document travel together or neither is usable.
//!
//! The definition also wraps the generated entry in the shared restatement of an
//! AUTHENTICATION refusal ([`super::authentication_refusal`]), so a refusal the emulator's
//! one authentication layer made is answered with the class this endpoint names for it,
//! inside this same envelope.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, OperationRoutingTable,
    ServerHttpProtocol, Service, ServiceIdentity,
};

/// The envelope element the request-correlation id sits beside `Error` in.
const REQUEST_ID_ELEMENT: &str = "RequestId";

/// The media type this service announces its XML documents under, against the one the
/// framework's `restXml` renderers stamp: Route 53's recorded answers carry `text/xml`, where
/// those renderers label a document with the generic XML type the protocol trait implies.
///
/// Stated as the shared pair ([`::service_common::response_media_type`], which owns the rule
/// and the whole-value comparison that leaves a label its producer chose alone), so a
/// response labelled anything else — a payload's own type, or no type at all — is untouched.
const STATED_MEDIA_TYPE: ::service_common::response_media_type::ResponseMediaType =
    ::service_common::response_media_type::ResponseMediaType::new("application/xml", "text/xml");

/// The envelope root, whose close is where a missing [`REQUEST_ID_ELEMENT`] is added.
const ERROR_RESPONSE_OPEN: &str = "<ErrorResponse";
const ERROR_RESPONSE_CLOSE: &str = "</ErrorResponse>";

/// The body of `resp` as text, when it is in memory and valid UTF-8.
fn body_text(resp: &RtResponse) -> Option<&str> {
    std::str::from_utf8(resp.body().bytes()?).ok()
}

/// The body `resp` should carry so its error envelope names the request, or `None` when
/// it is not an envelope that is missing one (a success, an empty body, an envelope that
/// already carries the element).
fn request_id_insertion(resp: &RtResponse, request_id: &str) -> Option<String> {
    // A success is never an error envelope, whatever its document happens to contain:
    // the status is what says this response states a failure.
    if resp.status().as_u16() < 400 {
        return None;
    }
    let body = body_text(resp)?;
    if !body.contains(ERROR_RESPONSE_OPEN) || body.contains(&format!("<{REQUEST_ID_ELEMENT}>")) {
        return None;
    }
    let close_at = body.rfind(ERROR_RESPONSE_CLOSE)?;
    let mut rewritten = String::with_capacity(body.len() + 64);
    rewritten.push_str(&body[..close_at]);
    rewritten.push_str(&format!(
        "<{REQUEST_ID_ELEMENT}>{request_id}</{REQUEST_ID_ELEMENT}>"
    ));
    rewritten.push_str(&body[close_at..]);
    Some(rewritten)
}

/// `resp` naming the request it answers: the header EVERY response carries, which the shared
/// reporter states ([`super::request_correlation::with_stated_request_id_header`], idempotent,
/// so an id a renderer already stated is kept), and — for a restXml error envelope that is
/// missing it — the envelope element beside `Error`.
///
/// Both halves name the SAME request, so a caller reading the header and a caller reading
/// the document read one id. A response that is not an error envelope, or one that already
/// names the request in its document, keeps its document byte for byte — so this is applied
/// to EVERY response without having to know which ones are errors.
///
/// A stated report: the shared scope that decides one id per request hands the answer and that
/// id to it.
fn with_request_id(resp: RtResponse, request_id: &str) -> RtResponse {
    let resp = match request_id_insertion(&resp, request_id) {
        Some(body) => with_body(resp, body),
        None => resp,
    };
    super::request_correlation::with_stated_request_id_header(resp, request_id)
}

/// The id a response names the request it answers by: the one the request is being SERVED
/// under, and a freshly minted one for a response answered outside a request's scope — a
/// failure a router renderer answered before any dispatch was opened.
fn answering_request_id() -> String {
    super::request_correlation::served_request_id()
        .unwrap_or_else(super::request_correlation::new_request_id)
}

/// Every response this service answers, finished: its error envelope names the request it
/// answers, and its document is announced under the media type this service answers XML
/// under ([`STATED_MEDIA_TYPE`]).
///
/// The ONE exit this crate's seams hand a rendered response to, so a document and its media
/// type can never come from two different layers.
pub fn finished(resp: RtResponse) -> RtResponse {
    STATED_MEDIA_TYPE.announce(with_request_id(resp, &answering_request_id()))
}

/// `resp` carrying `body` instead of the document the renderer wrote, with the framing it
/// states brought along.
///
/// The one place a response's document is replaced, shared by every seam of this service
/// that finishes a document the renderer could not write on its own (see
/// [`super::deletion_protection`]).
pub fn with_body(mut resp: RtResponse, body: String) -> RtResponse {
    let length = body.len();
    *resp.body_mut() = SdkBody::from(body);
    // Only a response that already states its length gets the new one: a renderer that
    // left the framing to the transport keeps doing so.
    if resp.headers().get("content-length").is_some() {
        resp.headers_mut()
            .insert("content-length", length.to_string());
    }
    resp
}

/// The generated definition, with the error envelope finished on the three failures the
/// router renders OUTSIDE the dispatch path: a request that names no modelled operation,
/// a transport-level failure, and a refusal made before any operation runs. Each is the
/// generated renderer's own document with the envelope's request id added, so a caller
/// correlating a failure never has to care which layer refused it.
///
/// Identity, the protocol and the routing table come from the generated
/// [`crate::ServiceDefinition`] untouched — nothing model-derived is restated here.
/// Identity, the protocol and every framework-level error renderer come from the generated
/// entry untouched. The ONE thing between this wrapper and that entry is the AUDIT leg
/// ([`super::management_events`]): the table every request is routed from is the audited one,
/// whose keys are the same modelled operation names, so no request can be served by a path
/// that records nothing.
pub struct Route53Definition<Eng: Send + Sync + 'static> {
    entry: ::service_common::authentication_refusal::AuthenticationRefusalDefinition<
        super::management_events::AuditedDefinition<crate::ServiceDefinition<Eng>>,
    >,
    /// A table naming NO operation, answered while this endpoint is serving a request whose
    /// signature it verified ITSELF ([`super::sigv4_verification`]).
    ///
    /// What the framework reads this table for, between selecting the service and running the
    /// operation, is the AUTH SCHEMES of the modelled operation the request's routing key
    /// names: those schemes are what its own verifier re-signs the request under, and for this
    /// one class of request that verifier reads a signed header's value differently from the
    /// sender. Naming no operation leaves the statement of how the request is authenticated to
    /// the operation this service's routing seam resolved for it
    /// ([`ErrorEnvelope::auth_schemes`]), which is the seam that holds the verdict. Every
    /// other request gets the generated table unchanged, so a wrong signature is still
    /// refused for the signature.
    verified_here: OperationRoutingTable,
}

impl<Eng: Send + Sync + 'static> Route53Definition<Eng> {
    /// Build the definition from the shared engine, which the generated entry threads
    /// into every operation.
    ///
    /// The generated entry sits behind the shared wrapper that restates a refusal the
    /// emulator's authentication layer made in THIS endpoint's vocabulary (see
    /// [`super::authentication_refusal`]): the layer reports one structural refusal for every
    /// way a credential can fail, and the three classes AWS splits it into are what a client
    /// branches on.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self {
            entry: ::service_common::authentication_refusal::AuthenticationRefusalDefinition::new(
                super::management_events::AuditedDefinition::new(
                    crate::ServiceDefinition::new(::std::sync::Arc::clone(&engine)),
                    super::management_events::audited_table(&engine),
                ),
                super::authentication_refusal::STATED,
            ),
            verified_here: OperationRoutingTable::new(),
        }
    }

    /// Whether the generated routing table can serve this request — the condition under
    /// which this service claims it for [`ErrorEnvelope`].
    ///
    /// A request addressed at an EARLIER published API version is judged at its modelled
    /// path ([`super::api_version`]), which is the path the dispatch seam routes: the
    /// generated table knows the modelled prefix alone, so without this a request a client
    /// pinned to an older version sent would name no operation at all.
    pub fn routes(&self, req: &RtRequest) -> bool {
        let readdressed = super::api_version::at_modelled_version(req);
        let req = readdressed.as_ref().unwrap_or(req);
        self.entry
            .protocol()
            .routing_key(req)
            .ok()
            .and_then(|key| self.entry.routing_table().get(key))
            .is_some()
    }
}

/// Forget what this endpoint judged about the signature of the request it was serving.
///
/// The verdict is a note about ONE request ([`super::sigv4_verification`]), read by the
/// two seams that state how that request is authenticated — the routing table this
/// definition hands the framework and [`ErrorEnvelope::auth_schemes`] — and both of them
/// are read BEFORE a request is dispatched. So every exit a request can leave by has to
/// clear it, or a request answered without reaching a dispatch at all would leave the note
/// behind for the next request on this thread, which would then be admitted with no scheme
/// to authenticate it under. The dispatch path clears it at the far end of the dispatch
/// that recorded it ([`ErrorEnvelope::run`]); the three renderers below are the other
/// exits, each of which answers a request the dispatch path never reaches, so each clears
/// it on the way out too.
///
/// Clearing here cannot withhold the verdict from the decision it exists for: these
/// renderers answer a request the framework has already admitted or already refused, which
/// is past the point where either seam is read.
fn forget_the_verdict() {
    crate::service::sigv4_verification::forget();
}

impl<Eng: Send + Sync + 'static> ErasedServiceDefinition for Route53Definition<Eng> {
    fn identity(&self) -> &ServiceIdentity {
        self.entry.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.entry.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        // The generated table, except while this endpoint is serving a request whose signature
        // it verified ITSELF, when it names no operation (see [`Self::verified_here`]). The
        // framework's own fallback LOOKUP through this table is never reached: every request
        // this service serves is resolved by `Service::override_operation`, and the seam that
        // runs the modelled operation ([`ErrorEnvelope::run`]) forgets the verdict before it
        // reads the table.
        match crate::service::sigv4_verification::verified_here() {
            true => &self.verified_here,
            false => self.entry.routing_table(),
        }
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        forget_the_verdict();
        finished(self.entry.routing_error_response(req))
    }

    fn framework_error_response(
        &self,
        error: aws_smithy_schema_server::ProtocolError,
        req: &RtRequest,
    ) -> RtResponse {
        forget_the_verdict();
        finished(self.entry.framework_error_response(error, req))
    }

    fn refusal_response(
        &self,
        error: aws_smithy_schema_server::ProtocolError,
        chosen: Option<smithy_server_runtime::Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        forget_the_verdict();
        finished(ErasedServiceDefinition::refusal_response(
            &self.entry,
            error,
            chosen,
            req,
        ))
    }

    fn wire_protocol(&self, req: &RtRequest) -> smithy_server_runtime::WireProtocol<'_> {
        self.entry.wire_protocol(req)
    }
}

/// The routing key the model's own table resolves this request to — the modelled
/// operation's name — or `None` when the request names none.
///
/// Read from the model-derived protocol (never from the service's own override, which
/// routes straight back here), so the name a refusal is stated against is the one the
/// table dispatched.
fn routing_key<'r>(svc: &dyn Service, req: &'r RtRequest) -> Option<&'r str> {
    svc.definition().protocol().routing_key(req).ok()
}

/// The modelled operation the request names, read from the model-derived routing table
/// (never from the service's own override, which routes straight back here).
fn modelled_operation<'s>(
    svc: &'s dyn Service,
    req: &RtRequest,
) -> Option<&'s dyn ErasedOperation> {
    svc.definition().routing_table().get(routing_key(svc, req)?)
}

/// The seam every request this service serves runs through: it dispatches the modelled
/// operation unchanged, then finishes the response's error envelope (see the module
/// docs).
///
/// The operation it runs is looked up on the service the router hands it, so this holds
/// nothing per request. It DOES hold the shared engine, because one of the documents it
/// finishes is a SUCCESS document whose added element is read off this service's store
/// ([`super::deletion_protection`]), and the framework hands an operation no engine.
#[derive(Debug)]
pub struct ErrorEnvelope<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ErrorEnvelope<Eng> {
    /// Build the seam from the shared engine the router mounts this service on.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for ErrorEnvelope<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The admission decision has been taken by the time this runs: the framework read
        // the verdict this service recorded about the request's own signature before it
        // dispatched. So the verdict is FORGOTTEN HERE, in the body of `run` itself rather
        // than inside the future it builds — a future that is dropped before its first poll
        // (a cancelled request, a client disconnect, a timeout) would otherwise leave the
        // note behind for the next request on this thread, which is exactly what the
        // invariant above forbids. Nothing from now on may be decided on it, and the
        // modelled operation below is read from the generated routing table rather than from
        // the table that names none ([`Route53Definition::routing_table`]).
        crate::service::sigv4_verification::forget();
        // Two facts about THIS request are put in scope around its whole dispatch, because
        // the seams that need them are handed no request: the ONE id every response names the
        // request it answers with — which the handler that records a change batch and
        // [`finished`] must agree on, so it is decided by the tree's owner of that rule before
        // the walk begins and reported on the way out — and the API version the request was
        // sent at, which decides what its document may carry (see `super::api_version`).
        Box::pin(crate::service::api_version::serving(
            req,
            super::request_correlation::answered_under_one_request_id(
                async move {
            // Cleared again at the far end of the one dispatch that recorded it, so a
            // verdict recorded between building this future and polling it is not carried
            // past this point either.
            crate::service::sigv4_verification::forget();
            // A request sent at an EARLIER published API version is dispatched at its
            // MODELLED path, so the one operation that serves it reads its path labels and
            // its body exactly as it does for the modelled version; which version it was
            // sent at stays readable through the scope above. Every other request is
            // dispatched exactly as it arrived.
            let readdressed = crate::service::api_version::at_modelled_version(req);
            let req = readdressed.as_ref().unwrap_or(req);
            // The generated deserialize -> validate -> handle -> serialize walk, run
            // exactly as the router would have run it. A request that names no modelled
            // operation never reaches here: the service claims only the ones its routing
            // table resolves.
            let Some(op) = modelled_operation(svc, req) else {
                return finished(svc.definition().routing_error_response(req));
            };
            // The request SCHEMA is checked before the request is read, exactly as
            // the service checks it while parsing the body: an element whose
            // accepted values the schema enumerates is held to that set here, so no
            // handler is ever given a value the service would not have parsed. The
            // renderer it answers through already finishes the envelope.
            if let Some(refused) = crate::service::xml_schema::refusal(svc, req) {
                return refused;
            }
            // The pagination token of a CIDR collection listing is held to the length
            // those APIs accept, which is narrower than the length their model declares
            // for the field: a token inside the field bound that those APIs still do not
            // accept would otherwise reach a handler with the request already read (see
            // `pagination_token_bound`).
            if let Some(refused) = crate::service::pagination_token_bound::refusal(svc, req) {
                return refused;
            }
            // A key-signing key is addressed by `(HostedZoneId, Name)`, and Route 53 resolves
            // the ZONE half of that address before it holds the rest of the request to its
            // shape: a request naming a zone that does not exist is told THAT, whatever its
            // name looks like (see `key_signing_key_address`). Every other request — one
            // whose zone exists, and one whose own zone id breaks its bound — is handed on.
            if let Some(refused) =
                crate::service::key_signing_key_address::refusal(&*self.engine, svc, req)
            {
                return finished(refused);
            }
            // A traffic policy version is addressed by `(Id, Version)`, and Route 53
            // resolves that address before it holds the rest of the request to its
            // shape: a request naming a version the addressed policy does not hold is
            // told THAT, whatever number it names (see
            // `traffic_policy_version_address`, which states the rule it shares with the
            // key-signing key's address).
            if let Some(refused) =
                crate::service::traffic_policy_version_address::refusal(&*self.engine, svc, req)
            {
                return finished(refused);
            }
            // The resource type a tag request names is put in scope around the run, so
            // a refusal of one of its resource ids can be stated at the field that type
            // reports its own id at, and the OPERATION the request resolved to is put in
            // scope the same way, so a refusal of an identifier can be stated at the
            // validation field of the type that member targets; so are the VALUES the
            // request's URI carries, so a clause quotes the whole value the caller sent
            // rather than the framework's elision of it: the seam that words a refusal
            // (`Service::override_refusal`) is handed no request, and all three are
            // properties of this one. Every other request is run untouched.
            // The success document of the single-zone read carries the zone's
            // deletion-protection posture, which the serializer cannot write (see
            // `deletion_protection`); every other response passes through untouched.
            let served = crate::service::quoted_values::serving(
                req,
                crate::service::validation_field::serving(
                    routing_key(svc, req),
                    crate::service::tag_resource_id::serving(req, op.run(svc, req, ctx)),
                ),
            )
            .await;
            finished(crate::service::deletion_protection::reported(
                &self.engine,
                req,
                served,
            ))
                },
                with_request_id,
            ),
        ))
    }

    /// NO scheme for a request whose signature THIS ENDPOINT verified itself, and the modelled
    /// operation's own schemes for every other request.
    ///
    /// The framework reads an operation's schemes to decide which registered authenticator
    /// verifies the request. For the one class of request whose canonical form two readers can
    /// build differently — a signed header value carrying a byte outside ASCII, which the
    /// emulator's own verifier is handed as text and therefore drops — this endpoint has
    /// already recomputed the signature over the bytes the request sent and matched it
    /// ([`super::sigv4_verification`]), so what admitted the caller is that signature rather
    /// than nothing. Every other request keeps the model's SigV4 and is verified exactly as
    /// before: the note this reads is only ever set for a request whose signature matched.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        crate::service::sigv4_verification::verified_here().then_some(&[])
    }
}

#[cfg(test)]
mod tests {
    //! The envelope surgery itself, read off documents rather than through the router
    //! (the crate's integration suite drives the same rule end to end over HTTP).

    use super::*;
    use aws_smithy_runtime_api::http::StatusCode;

    /// The header every Route 53 response names the request it answers in, which an SDK
    /// surfaces as `ResponseMetadata.RequestId`.
    ///
    /// Written out here rather than read off the shared reporter, so these tests pin the
    /// header instead of agreeing with whatever it states.
    const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

    /// One response with `status` and `body`.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            StatusCode::try_from(status).expect("the test status must be valid"),
            SdkBody::from(body.to_owned()),
        )
    }

    /// The text of the first `<RequestId>` element of a document.
    fn request_id(body: &str) -> Option<&str> {
        let after_open = body.split_once("<RequestId>")?.1;
        Some(after_open.split_once("</RequestId>")?.0)
    }

    /// A document the framework's renderers labelled with the protocol-implied XML type is
    /// announced under the media type this service answers XML under, and every other label
    /// is left as the layer that chose it wrote it.
    ///
    /// The rows differ along what the rule generalises over: the label (the renderers' own,
    /// the announced one already, a payload's own type, none at all) and the status, which the
    /// label does not depend on.
    #[test]
    fn a_document_the_renderers_labelled_is_announced_under_the_media_type_this_service_answers()
    {
        // (case, the label the response arrives with, the label it leaves with)
        let rows: [(&str, Option<&str>, Option<&str>); 4] = [
            (
                "the renderers' protocol-implied XML type",
                Some(STATED_MEDIA_TYPE.implied()),
                Some(STATED_MEDIA_TYPE.announced()),
            ),
            (
                "the announced type already",
                Some(STATED_MEDIA_TYPE.announced()),
                Some(STATED_MEDIA_TYPE.announced()),
            ),
            (
                "a type an operation chose",
                Some("application/octet-stream"),
                Some("application/octet-stream"),
            ),
            ("no label at all", None, None),
        ];
        for (case, labelled, expected) in rows {
            for status in [200u16, 403, 404] {
                let mut resp = response(status, "<ErrorResponse><Error/></ErrorResponse>");
                if let Some(labelled) = labelled {
                    resp.headers_mut().insert("content-type", labelled);
                }
                let answered = finished(resp);
                let actual = answered.headers().get("content-type");
                assert_eq!(
                    actual, expected,
                    "case {case:?} at {status}: expected {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// An error envelope with no `RequestId` gets one, as the LAST child of the
    /// envelope root (after `</Error>`), whatever status the failure carries.
    #[test]
    fn an_envelope_without_a_request_id_gets_one() {
        let body = "<?xml version=\"1.0\"?><ErrorResponse xmlns=\"ns\"><Error><Type>Sender</Type>\
             <Code>NoSuchHostedZone</Code><Message>m</Message></Error></ErrorResponse>";
        for status in [400u16, 404, 409, 500] {
            let minted = crate::service::request_correlation::new_request_id();
            let answered = with_request_id(response(status, body), &minted);
            let header = answered
                .headers()
                .get(REQUEST_ID_HEADER)
                .map(str::to_string);
            assert_eq!(
                header.as_deref(),
                Some(minted.as_str()),
                "case {status}: expected the response header to name the request"
            );
            let answered = body_text(&answered)
                .unwrap_or_else(|| panic!("case {status}: the body must still be readable"))
                .to_string();
            let id = request_id(&answered);
            assert!(
                id.is_some_and(|id| !id.is_empty()),
                "case {status}: expected a RequestId element, got {answered:?}"
            );
            assert!(
                answered.contains(&format!(
                    "</Error><RequestId>{}</RequestId></ErrorResponse>",
                    id.unwrap_or_default()
                )),
                "case {status}: expected RequestId as the envelope's last child, got \
                 {answered:?}"
            );
            assert_eq!(
                id,
                header.as_deref(),
                "case {status}: the header and the document must name the same request"
            );
        }
    }

    /// A document that is not an error envelope this service is missing an id on keeps its
    /// document byte for byte — a success (whatever it contains), an envelope that already
    /// names the request, and a failure rendered in some other document — while the response
    /// still names the request in its header.
    #[test]
    fn a_response_that_needs_no_request_id_keeps_its_document() {
        let cases = [
            (
                "a success",
                200u16,
                "<GetHostedZoneResponse><HostedZone/></GetHostedZoneResponse>",
            ),
            (
                "an envelope that already names the request",
                404,
                "<ErrorResponse><Error/><RequestId>already</RequestId></ErrorResponse>",
            ),
            ("a failure in another document", 500, "<Error><Code>x</Code></Error>"),
            ("an empty body", 400, ""),
        ];
        for (case, status, body) in cases {
            let minted = crate::service::request_correlation::new_request_id();
            let answered = with_request_id(response(status, body), &minted);
            assert_eq!(
                body_text(&answered),
                Some(body),
                "case {case:?}: the document must be handed back unchanged"
            );
            assert_eq!(
                answered.headers().get(REQUEST_ID_HEADER),
                Some(minted.as_str()),
                "case {case:?}: every response names the request it answers"
            );
        }
    }

    /// Two responses carry two different ids, so a caller can tell the failures apart.
    #[test]
    fn two_responses_name_two_requests() {
        let envelope = "<ErrorResponse><Error/></ErrorResponse>";
        let first = with_request_id(
            response(404, envelope),
            &crate::service::request_correlation::new_request_id(),
        );
        let second = with_request_id(
            response(404, envelope),
            &crate::service::request_correlation::new_request_id(),
        );
        let first = body_text(&first).map(str::to_string).unwrap_or_default();
        let second = body_text(&second).map(str::to_string).unwrap_or_default();
        assert_ne!(
            request_id(&first),
            request_id(&second),
            "two responses must name two requests, got {first:?} and {second:?}"
        );
    }
}
