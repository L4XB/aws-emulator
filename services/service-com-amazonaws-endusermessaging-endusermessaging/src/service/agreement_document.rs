// SPDX-License-Identifier: CC0-1.0

//! Serves an agreement's document at the presigned URL `GetAgreement` hands out for it.
//!
//! `Agreement$agreementUrl` is "a presigned URL for the agreement document", and the
//! location this emulator keeps that document at is this emulator itself: `GetAgreement`
//! signs a URL addressing the path `crate::state::agreement_document_path` gives the
//! agreement, so the URL leads back here and verifies, and this route answers a `GET` on
//! that address with the document of the published agreement that address names
//! (`crate::state::agreement_document`).
//!
//! The model binds no operation to those paths — an agreement document is not an API
//! call, it is the artifact `agreementUrl` points at — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the
//! generated routing table. It is claimed only for a PRESIGNED request (the one reading
//! every published address of this service shares, [`super::published_address`]), whose
//! signature and one-hour window the framework verifies before the route runs; WHICH
//! agreement an address reaches is then read back off the path by the one reader of that
//! form (`crate::state::parse_agreement_document_path`), so an agreement's document has
//! exactly the address its own URL named.
//!
//! An address naming no published agreement serves nothing: no document is invented for
//! a name or a version this service does not publish.

use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;

use super::published_address::{decoded_segments, is_presigned, FETCH_METHOD};

/// The media type a document is served as: the terms are text.
const DOCUMENT_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// What this route answers an address that names no agreement this service publishes: a
/// presigned download URL is fetched by a plain HTTP client rather than by an AWS SDK, so
/// the answer is the status itself with a one-line reason and no API error envelope.
const NO_DOCUMENT: &str = "no agreement document at this location\n";

/// Serves a download of one published agreement's document.
///
/// Holds nothing: an agreement is service content rather than account state
/// (`crate::state::AGREEMENTS`), so the document this route serves is read from the same
/// catalog the API reports the agreement from.
pub struct AgreementDocumentRoute;

impl AgreementDocumentRoute {
    /// The agreement name and version `req` asks for, or `None` when it is not a download
    /// this route serves.
    ///
    /// Two things make it one: the path, read the way the signer wrote it — its segments
    /// percent-decoded — and the SigV4 query authentication of a presigned request, both
    /// read by the one reading every published address of this service shares
    /// ([`super::published_address`]).
    pub fn claims(&self, req: &RtRequest) -> Option<(String, String)> {
        if req.method() != FETCH_METHOD || !is_presigned(req.uri()) {
            return None;
        }
        crate::state::parse_agreement_document_path(&decoded_segments(req.uri()))
    }
}

impl ErasedOperation for AgreementDocumentRoute {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The context is not consulted, because a presigned fetch carries no caller
        // identity for it to hold: what the framework verified before this route ran is a
        // signature over this method, this path and this query, inside the window the URL
        // was signed for.
        let answer = match self.claims(req) {
            Some((name, version)) => match crate::state::agreement(&name, &version) {
                Some(entry) => document_response(
                    200,
                    crate::state::agreement_document(entry).into_bytes(),
                    Some(content_disposition(entry.name, entry.version)),
                ),
                None => document_response(404, NO_DOCUMENT.as_bytes().to_vec(), None),
            },
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named
            // no operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answer })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: the URL this route
        // serves is SigV4 query-signed, and nothing here may weaken that.
        None
    }
}

/// One download response: the document, its media type, its length and — for a document
/// this service publishes — how the download is to be presented and named.
fn document_response(status: u16, body: Vec<u8>, disposition: Option<String>) -> RtResponse {
    let length = body.len();
    let mut response = RtResponse::new(document_status(status), SdkBody::from(body));
    let _ = response
        .headers_mut()
        .try_insert("content-type", DOCUMENT_MEDIA_TYPE);
    if let Some(disposition) = disposition {
        // Inserted through the FALLIBLE `try_insert`, never the panicking `insert`: the
        // name is built from catalog content, so this cannot fail in practice, and a
        // value no HTTP header could carry must leave the document served unnamed rather
        // than panicking inside a request.
        let _ = response
            .headers_mut()
            .try_insert("content-disposition", disposition);
    }
    let _ = response
        .headers_mut()
        .try_insert("content-length", length.to_string());
    response
}

/// How a download of one agreement's document is presented and named: served INLINE —
/// these are terms a caller reads — under the pair that addresses the agreement, so two
/// versions of one agreement are never saved over each other.
fn content_disposition(name: &str, version: &str) -> String {
    format!("inline; filename=\"{name}-{version}.txt\"")
}

/// A status this route answers with. Every call site passes a constant, so the conversion
/// cannot fail.
fn document_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("an agreement document download answers constant statuses")
}
