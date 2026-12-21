// SPDX-License-Identifier: CC0-1.0

//! The refusal a request DOCUMENT earns when the schema this API publishes for it cannot
//! READ the document at all — and the refusals that come AHEAD of it.
//!
//! # What this covers
//!
//! A document whose members are all readable and whose values break a declared constraint is
//! refused by the validating walk, and this service words that refusal itself
//! (`crate::service::s3_refusal`: a value refused inside the request's XML document is
//! `MalformedXML`, "the XML you provided was not well-formed or did not validate against our
//! published schema"). A document carrying a value of the wrong SHAPE for the member it was
//! written for — a boolean spelled outside the lexical forms XML gives one, say — never
//! reaches that walk: the codec fails while BUILDING the input, which the framework answers
//! with its own generic code and the codec's own sentence about Rust types.
//!
//! To a caller both are one fault: the document did not validate against the published
//! schema, which is the one refusal S3 answers a payload it cannot take with. So an
//! operation wrapped in [`ReadableDocument`] answers that same refusal
//! ([`SCHEMA_REFUSAL`], under this service's own envelope) for a document its published
//! schema cannot read, before the operation behind it runs.
//!
//! WHICH refusal that is belongs to the API FAMILY the payload is part of, not to this
//! wrapper: S3's bucket plane answers a document it cannot read with the schema refusal, and
//! the metadata-configuration family answers every request it cannot carry out as given with
//! one terse `InvalidRequest` instead ([`TERSE_REFUSAL`]), so the refusal travels with the
//! row that wraps the operation.
//!
//! # The refusals ahead of the document
//!
//! A schema refusal says nothing about the resource the request addressed, and S3 does not
//! let it speak first: what a call is refused for AHEAD of its document — the resource it
//! names not being there, the state that operation requires that resource to be in, and a
//! payload element the published schema names that the operation does not support — is
//! decided before the document is judged, each with its own code, status and contextual
//! members. A client branching on "the object is gone" or "this bucket is not versioned"
//! against "fix your XML" reads the two apart, and retry logic keyed on the first never fires
//! for the second.
//!
//! So an operation may be wrapped with a JUDGE ([`ReadableDocument::ahead_of_the_document`])
//! that answers such a refusal from the request itself. It is consulted for a request that
//! reaches NO handler: one whose document the published schema cannot read, and one whose
//! document the validating walk behind this wrapper refuses. A document that reads and
//! validates is left to the operation, whose handler already answers these same refusals in
//! this same order — and puts the refusals it makes FIRST, the expected bucket owner among
//! them, ahead of them — so the judge is what keeps that order for a request whose document
//! never reaches it.
//!
//! # Why a wrapper
//!
//! The framework hands a codec failure to no service seam: its refusal hook
//! (`smithy_server_runtime::Service::override_refusal`) is reached for an absent required
//! member and for a value outside a declared bound, and the codec's own failure renders
//! straight from its message. An operation wrapper is the one place ahead of that sequence,
//! and it is per operation — which is what keeps the document rule with the operations whose
//! payload rules this service states, rather than rewording every codec failure of every
//! operation at once.
//!
//! An ABSENT required member is left to the walk here (the framework folds it into exactly
//! the violation the walk reports), so it keeps whatever wording the operation's own door or
//! this service's refusal seam gives it — but the judge above is consulted for it too, since
//! an absent element is a document the operation never reads either.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::SerdeError;
use aws_smithy_schema_server::protocol::ServerProtocol;
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext, Refused,
    ServerHttpProtocol, Service,
};

use super::wire::UnwrappedXmlRestXml;

/// The refusal an operation answers a request document its published schema cannot READ with:
/// the wire code it goes out under and the fixed sentence that code publishes.
#[derive(Debug, Clone, Copy)]
pub struct UnreadableDocument {
    /// The S3 error code.
    pub code: &'static str,
    /// The fixed sentence that code publishes, whatever is wrong with the document.
    pub message: &'static str,
}

/// What S3's bucket plane answers a document that "was not well-formed or did not validate
/// against our published schema" with — the refusal every payload whose family publishes an
/// XML schema earns.
pub const SCHEMA_REFUSAL: UnreadableDocument = UnreadableDocument {
    code: crate::state::MALFORMED_XML_CODE,
    message: crate::state::MALFORMED_XML_MESSAGE,
};

/// What the METADATA-CONFIGURATION family answers one with instead: recorded behaviour for
/// every call of that family is the code of a request S3 cannot carry out as given, under that
/// refusal's own terse fixed sentence
/// ([`crate::state::METADATA_CONFIGURATION_INVALID_REQUEST_MESSAGE`]) — the same answer the
/// boundary gives a value of those documents that is outside the set its member publishes
/// (`crate::service::published_refusal`), so one family answers one way however its document
/// failed.
pub const TERSE_REFUSAL: UnreadableDocument = UnreadableDocument {
    code: crate::state::INVALID_REQUEST_CODE,
    message: crate::state::METADATA_CONFIGURATION_INVALID_REQUEST_MESSAGE,
};

/// The refusal `operation` answers a request document its published schema cannot read with.
///
/// The METADATA-CONFIGURATION family answers [`TERSE_REFUSAL`] and every other operation the
/// schema refusal: the code and the sentence belong to the API FAMILY the payload is part of
/// rather than to one of its calls, which is why this is one catalog rather than a row per
/// operation ([`METADATA_CONFIGURATION_CALLS`] is that catalog, and it is the same set
/// `crate::service::published_refusal` words a value of those documents by).
#[must_use]
pub fn unreadable_document_refusal(operation: &str) -> UnreadableDocument {
    match METADATA_CONFIGURATION_CALLS.contains(&operation) {
        true => TERSE_REFUSAL,
        false => SCHEMA_REFUSAL,
    }
}

/// Every call whose payload is a document of the S3 METADATA CONFIGURATION family: the create
/// that settles a configuration and the three updates of the tables one holds.
///
/// The same set `crate::service::published_refusal` answers a value outside a published set in
/// one of those documents with the family's own terse `InvalidRequest`, named here as the
/// operations rather than as their payload members because this wrapper is per operation.
const METADATA_CONFIGURATION_CALLS: [&str; 4] = [
    "CreateBucketMetadataConfiguration",
    "UpdateBucketMetadataAnnotationTableConfiguration",
    "UpdateBucketMetadataInventoryTableConfiguration",
    "UpdateBucketMetadataJournalTableConfiguration",
];

/// A refusal this call earns BEFORE its document is judged: the code and status S3 publishes
/// for it, the sentence it carries, and the member its error document names the resource or
/// the value by.
#[derive(Debug, Clone)]
pub struct AheadOfTheDocument {
    /// The S3 error code.
    pub code: &'static str,
    /// The HTTP status S3's published error list carries for that code — which is NOT always
    /// the 400 a schema refusal answers with, and is exactly what a client branches on.
    pub status: u16,
    /// Why the request was refused.
    pub message: String,
    /// What the refusal is ABOUT, for a class whose error document carries contextual members
    /// (`crate::scaffolded::ErrorDetail`); `None` for one whose document is the code and the
    /// sentence alone.
    pub detail: Option<crate::scaffolded::ErrorDetail>,
}

/// What a request is refused for ahead of its document, read off the request itself.
///
/// It is handed the request AFTER the document has been read against the published schema, so
/// it may also read the notes that reading recorded — the bucket and the object the request
/// addresses (`crate::state::addressed_bucket`) and the document as it arrived
/// (`crate::service::wire::request_document`).
pub type AheadJudge = Box<dyn Fn(&RtRequest) -> Option<AheadOfTheDocument> + Send + Sync>;

/// One operation served with the refusals that stand in front of its request document: what
/// the call is refused for ahead of the document, and then the document the published schema
/// cannot read.
///
/// NOT generic over the operation. Every one of the seventy-odd calls this service wraps would
/// otherwise compile its own copy of the whole body below, which is a count of the operations
/// rather than a constant of the crate in every binary that links this service. What is per
/// operation is captured as values instead — the input schema, and the two function pointers
/// that are the only things about its input TYPE ([`ReadDocument`],
/// [`ViolatedDocument`]) — exactly as the shared validating walk keeps its own share constant
/// (`service_common::validation`'s read).
pub struct ReadableDocument {
    served: Box<dyn ErasedOperation>,
    /// The input schema the document is read against: the operation's own, which is what makes
    /// this reading the same one the sequence behind the wrapper makes.
    input_schema: &'static ::aws_smithy_schema::Schema,
    /// The READ of the document as that operation's input type.
    read: ReadDocument,
    /// Whether the validating walk would refuse that document.
    violated: ViolatedDocument,
    /// The refusal a document this operation's published schema cannot read earns.
    unreadable: UnreadableDocument,
    /// What this call is refused for ahead of its document, for an operation that publishes
    /// such a refusal.
    ahead: Option<AheadJudge>,
    /// This service's own envelope, built ONCE where the service is constructed: the renderer
    /// an `ahead` refusal goes out through, because that refusal carries its own status and
    /// its own contextual members and the wording seam carries neither.
    protocol: UnwrappedXmlRestXml,
}

/// The read of one request's document as the operation's own input type, handed over as a
/// function pointer so that it is the only thing about that type compiled per operation.
///
/// What it BUILT is dropped: the wrapper judges whether the document read, and the sequence
/// behind it builds the input the handler is given.
pub type ReadDocument = fn(&mut dyn ::aws_smithy_schema::serde::ShapeDeserializer) -> Result<(), SerdeError>;

/// Whether the validating walk would refuse the document `req` carries, for the operation's own
/// input type — handed over as a function pointer for the reason [`ReadDocument`] is.
pub type ViolatedDocument = fn(&dyn ServerHttpProtocol, &RtRequest) -> bool;

impl ReadableDocument {
    /// `served` wrapped with everything that stands in front of `operation`'s request
    /// document: the refusal its API family answers a document it cannot read with
    /// ([`unreadable_document_refusal`]), and what the call is refused for ahead of that
    /// document ([`super::ahead_of_the_document::judge`]).
    ///
    /// The ONE constructor every routing table of this service wraps an operation with, so a
    /// row there cannot carry a different answer from the catalogs. `Judged` is the modelled
    /// operation whose input schema the document is read against and `Served` is what actually
    /// serves the request — the same operation, two parameters because a door is an erased
    /// operation and only the modelled one carries the schema and the input type. Both are
    /// consumed HERE and nothing below is compiled per operation.
    pub fn in_front_of<Judged, Served, Eng>(
        served: Served,
        operation: &str,
        engine: &::std::sync::Arc<Eng>,
    ) -> Self
    where
        Judged: Operation,
        Served: ErasedOperation + 'static,
        Eng: Send + Sync + 'static,
    {
        Self::built(
            Box::new(served),
            Judged::INPUT_SCHEMA,
            |deserializer| {
                <Judged::Input as DeserializableStruct>::deserialize(deserializer).map(|_| ())
            },
            |protocol, req| {
                !::service_common::front_door::body_violations::<Judged>(protocol, req).is_empty()
            },
            operation,
            super::ahead_of_the_document::judge(operation, engine),
        )
    }

    /// [`ReadableDocument::in_front_of`] with everything about the operation's TYPE already
    /// resolved into values: the one body of that constructor, compiled once.
    fn built(
        served: Box<dyn ErasedOperation>,
        input_schema: &'static ::aws_smithy_schema::Schema,
        read: ReadDocument,
        violated: ViolatedDocument,
        operation: &str,
        ahead: Option<AheadJudge>,
    ) -> Self {
        Self {
            served,
            input_schema,
            read,
            violated,
            unreadable: unreadable_document_refusal(operation),
            ahead,
            protocol: UnwrappedXmlRestXml::new(),
        }
    }
}

impl ErasedOperation for ReadableDocument {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The answer is computed in one call that reads, uses and drops the protocol:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send` (the reading the shared front door
            // gives its own refusal).
            if let Some(response) = self.refusal(svc, req) {
                return response;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

impl ReadableDocument {
    /// This service's answer to a request whose document the published schema cannot read,
    /// or `None` when it can read it — in which case what is wrapped serves the request.
    ///
    /// The read is the framework's own, through the codec the request is SERVED in (the
    /// author's `override_protocol` when the service replaces the model-derived one, else the
    /// definition's), so this cannot judge the document by a different reading from the
    /// sequence that follows it. The cost is a second parse of the same bytes, bounded by the
    /// body limits the framework already enforces — the same cost the shared front door pays
    /// for the same reason.
    ///
    /// The JUDGE is consulted for a request that reaches NO handler: one whose document did
    /// not read, and one whose document the validating walk behind this wrapper refuses. A
    /// document that reads AND validates is left to the operation, which judges the rest of
    /// the call in its own order.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().protocol());
        // The read, taken first because it is what records the request-scoped notes the judge
        // reads the address off (`crate::service::wire::UnwrappedXmlRestXml::deserialize_input`
        // records them before it refuses anything itself, so they are this request's whatever
        // it answers). `None` is a body the protocol refused on its own, which the framework
        // answers behind this wrapper.
        let read = protocol
            .deserialize_input(req, self.input_schema)
            .ok()
            .map(|mut deserializer| (self.read)(&mut *deserializer));
        // Whether the call reaches its handler AT ALL. A document that reads AND validates does:
        // the operation then judges the rest of the call itself, in its own order, which puts
        // the refusals it makes first — the expected bucket owner, say — ahead of the ones the
        // judge makes. A document that does not read, and one the validating walk behind this
        // wrapper refuses, reach no handler, which is exactly where the order S3 answers in has
        // to be kept here instead.
        //
        // The walk is only asked for an operation that HAS a judge (three of them), and it is
        // the shared collecting walk the framework itself refuses by
        // (`service_common::front_door::body_violations`), so this cannot find a different
        // verdict from the sequence behind it.
        let handled = matches!(read, Some(Ok(_)))
            && (self.ahead.is_none() || !(self.violated)(protocol, req));
        // What the call is refused for AHEAD of its document, which answers first — for a
        // request that SENT a document. A request that sent none where the operation requires
        // one is refused for its BODY (`crate::state::MISSING_REQUEST_BODY_CODE`: the caller
        // has to send a document rather than fix the one it sent), and that refusal is about
        // the request itself rather than about anything a document says, so it keeps its place;
        // the judge is about a call that did send one.
        if !handled && sent_a_document() {
            if let Some(refusal) = self
                .ahead
                .as_ref()
                .and_then(|judge| judge(req))
                .and_then(|refusal| self.ahead_refusal_response(&refusal))
            {
                return Some(refusal);
            }
        }
        match read {
            // The document reads, so the layers behind this wrapper serve or refuse the call;
            // and a body the protocol refused keeps the refusal the protocol made.
            Some(Ok(_)) | None => None,
            // The one failure that is a VIOLATION rather than an unreadable document: the
            // walk finds it, so it is left to the layers behind this wrapper.
            Some(Err(SerdeError::MissingMember { .. })) => None,
            _ => Some(svc.definition().refusal_response(
                // No violation to carry: nothing was built, so there is no member to name
                // and no value to echo. The wording travels with the refusal instead, and
                // this service's renderer answers it in the envelope every other answer of
                // this service carries (`crate::service::EmulatedService::refusal_response`).
                ProtocolError::Invalid(Vec::new()),
                Some(Refused {
                    code: self.unreadable.code.to_string(),
                    message: self.unreadable.message.to_string(),
                }),
                req,
            )),
        }
    }

    /// `refusal` rendered in the envelope every other answer of this service carries, at the
    /// status S3 publishes for its own code and with the members its class names the resource
    /// or the value by.
    ///
    /// Rendered HERE rather than through the wording seam for exactly those two reasons: that
    /// seam chooses a code and a sentence and renders every refusal at one status, where a
    /// refusal ahead of the document may be a 403 or a 404 and may have to name the key or the
    /// bucket it is about.
    ///
    /// `None` on the serializer failure a fixed code, a status and one named resource cannot
    /// actually provoke, which leaves the document refusal to answer rather than panicking in
    /// the request path.
    fn ahead_refusal_response(&self, refusal: &AheadOfTheDocument) -> Option<RtResponse> {
        match refusal.detail.clone() {
            Some(detail) => self.protocol.serialize_error(
                &crate::scaffolded::UnmodeledWithDetail {
                    message: refusal.message.clone(),
                    detail,
                },
                &crate::scaffolded::UNMODELED_SCHEMA,
                refusal.code,
                refusal.status,
            ),
            None => self.protocol.serialize_error(
                &crate::scaffolded::Unmodeled {
                    code: refusal.code,
                    status: refusal.status,
                    message: refusal.message.clone(),
                },
                &crate::scaffolded::UNMODELED_SCHEMA,
                refusal.code,
                refusal.status,
            ),
        }
        .ok()
    }
}

/// Whether the request being read carried a DOCUMENT at all: a body holding anything but
/// the layout whitespace that may surround one, read through the one place this service
/// asks that question (`crate::service::wire::carries_no_document`), off the note the read
/// above recorded.
fn sent_a_document() -> bool {
    super::wire::request_document()
        .is_some_and(|document| !super::wire::carries_no_document(&document))
}
