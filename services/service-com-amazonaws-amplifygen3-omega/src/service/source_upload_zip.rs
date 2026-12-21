// SPDX-License-Identifier: CC0-1.0

//! Serves the .zip artifact of a source upload at the presigned destination
//! `CreateSourceUpload` publishes for it.
//!
//! `CreateSourceUpload` "creates a source upload and returns a presigned URL for uploading
//! application source artifacts from .zip files", and `ZipUpload$UploadUrl` is "the
//! presigned URL to upload the .zip file to" — so the destination is an address of THIS
//! emulator, under the reservation's own path
//! ([`crate::state::source_upload_zip_path`]), query-signed through the framework's URL
//! signer ([`crate::state::source_upload_zip_url`]).
//!
//! The model binds no operation to those paths — an artifact is not an API call, it is what
//! the API points at — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`], and the path space it lives in
//! through [`smithy_server_runtime::Service::can_handle`], rather than through the generated
//! routing table. It is claimed only for a PRESIGNED request ([`is_presigned`]), and this
//! route VERIFIES that presentation itself before anything is written: every field of the
//! SigV4 query authorization a request presents must be the one this emulator SIGNED for
//! that destination, signature included
//! ([`crate::state::SourceUpload::authorizes_write`]). So the write is served to a caller
//! holding a URL this emulator signed, and to no anonymous one. WHICH reservation the
//! address reaches is then decided by the stored source uploads alone.
//!
//! What the write is held to is the reservation: a source upload reserves ONE artifact, the
//! one its `ZipUpload$Digest` names, so bytes that hash to anything else are refused and
//! change nothing ([`crate::state::digest_names_bytes`]). Nothing else about the service is
//! reachable here — the only state this route can touch is that one artifact.
//!
//! A destination is an OBJECT ADDRESS rather than a modelled operation, so what it answers
//! is framed the way an object store frames one: a write that lands answers `200` with no
//! body and the entity tag of the bytes it stored, and a refusal answers the `<Error>`
//! document ([`plane_error`]) with the code and the status that error class carries — not
//! this service's own restJson1 envelope, which belongs to its modelled operations.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};

/// The method a destination is written by, which is the method its address was signed for.
const WRITE_METHOD: &str = "PUT";

/// Serves the write of one source upload's artifact.
///
/// Owns the shared engine, as an operation does, because the artifact it writes belongs to
/// the stored reservation: nothing is held beside the source uploads, so a write and a read
/// of the same upload cannot disagree about what was uploaded.
pub struct SourceUploadZipRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> SourceUploadZipRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The destination `req` writes to, or `None` when the request is not a write this
    /// route serves.
    ///
    /// Two things make it one: the path, read back by the same rule the address is built
    /// from ([`crate::state::parse_source_upload_zip_path`]), and the SigV4 query
    /// presentation of a presigned request ([`is_presigned`]). Whether that presentation is
    /// the one THIS service signed for the destination is checked where the reservation is
    /// ([`Self::write_artifact`]), and whether a reservation is HELD under that address at
    /// all is decided there too, so an address for a source upload the store has dropped is
    /// answered exactly as one that never existed.
    pub fn claims(&self, req: &RtRequest) -> Option<crate::state::SourceUploadTarget> {
        if !is_presigned(req.uri()) {
            return None;
        }
        crate::state::parse_source_upload_zip_path(::service_common::request_path(req.uri()))
    }

    /// Whether `parts` addresses the destination path space at all — the claim
    /// [`smithy_server_runtime::Service::can_handle`] makes, so a URL this service handed
    /// out reaches the service that published it even though nothing else in the request
    /// names one (a presigned URL carries no `Authorization` header, and a loopback
    /// endpoint host names no service).
    ///
    /// The path is read by the same rule [`Self::claims`] reads it by, and the claim is
    /// made only for a destination THIS store published: one this emulator never handed out
    /// is claimed by nobody and gets the router's own unknown-endpoint refusal, which is
    /// what an address that does not exist should answer.
    pub fn claims_path(&self, parts: &http::request::Parts) -> bool {
        let Some(target) = crate::state::parse_source_upload_zip_path(parts.uri.path()) else {
            return false;
        };
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return false;
        };
        let store = state.lock();
        store.holds_source_upload_zip(&target)
    }

    /// Write the artifact of the one source upload `target` names.
    fn write_artifact(
        &self,
        req: &RtRequest,
        target: &crate::state::SourceUploadTarget,
    ) -> RtResponse {
        if req.method() != WRITE_METHOD {
            return plane_error(405, "MethodNotAllowed", ZIP_METHOD_MESSAGE);
        }
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return plane_error(
                500,
                "InternalError",
                &crate::state::state_unavailable_message(),
            );
        };
        // The body is what this route STORES, so a request whose body this process cannot
        // read is refused rather than stored as an empty artifact: answering 200 to a write
        // that kept nothing would tell the caller its source had landed.
        let Some(body) = req.body().bytes() else {
            return plane_error(400, "IncompleteBody", ZIP_UNREADABLE_MESSAGE);
        };
        if body.len() > crate::state::MAX_ZIP_BYTES {
            return plane_error(413, "EntityTooLarge", ZIP_TOO_LARGE_MESSAGE);
        }
        let now = crate::state::now();
        let mut store = state.lock();
        // What the whole store already holds, apart from the artifact this write replaces:
        // the per-upload clamp above bounds ONE artifact and this bounds the TOTAL kept in
        // this process, so no number of reservations grows it without limit.
        let stored = store.retained_zip_bytes_apart_from(&target.source_upload_id);
        let Some(upload) = store.source_upload_of_target(target) else {
            return plane_error(404, "NoSuchKey", ZIP_NOT_FOUND_MESSAGE);
        };
        // The CREDENTIAL this surface admits a caller against: the request must present the
        // SigV4 query authorization this emulator signed for this destination — the
        // signature included, which cannot be produced without the emulator's own key.
        // Checked before anything is written, and here because it is checked against the
        // destination the reservation PUBLISHED. The framework cannot check it for this
        // surface: its verifier recomputes a presigned signature over the body unless the
        // caller declares the payload unsigned in a header, which a client that simply
        // follows the URL it was handed does not send
        // (`vendor/server/src/request_authentication.rs`). Nothing of this service beyond
        // this one artifact is reachable even once the authorization holds.
        if !upload.authorizes_write(req.uri().split_once('?').map_or("", |(_, query)| query)) {
            return plane_error(403, "SignatureDoesNotMatch", ZIP_SIGNATURE_MESSAGE);
        }
        // The destination stops being written to when its own published expiry passes,
        // whether or not anybody called, so a write after it is refused.
        if upload.url_has_expired(now) {
            return plane_error(403, "AccessDenied", ZIP_EXPIRED_MESSAGE);
        }
        // A source upload reserves ONE artifact: the bytes written here are stored only
        // when they are the artifact whose digest the reservation carries. The refusal is
        // worded for the digest the reservation STATED, which is the value a caller can
        // check its own upload against.
        if !crate::state::digest_names_bytes(&upload.digest, body) {
            return plane_error(
                400,
                "BadDigest",
                crate::state::digest_mismatch_message(&upload.digest),
            );
        }
        if stored.saturating_add(body.len()) > crate::state::MAX_STORED_ZIP_BYTES {
            return plane_error(413, "EntityTooLarge", ZIP_STORE_FULL_MESSAGE);
        }
        // A destination is written by one caller and may be written again while its URL
        // holds, exactly as an object store's key is; every write that lands is the same
        // artifact, because every write is held to the same digest.
        upload.zip = body.to_vec();

        let mut resp = RtResponse::new(
            StatusCode::try_from(200u16).expect("200 is a valid status"),
            SdkBody::empty(),
        );
        resp.headers_mut().insert("content-length", "0");
        // The entity tag of the bytes just stored, as an object store answers a write with:
        // the digest of the content itself, quoted.
        resp.headers_mut().insert("etag", entity_tag(body));
        resp
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for SourceUploadZipRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The context is not consulted, because a PRESIGNED write carries no caller
        // identity for it to hold: what [`SourceUploadZipRoute::write_artifact`] verifies is
        // the authorization the URL itself presents. WHICH reservation the address reaches
        // is decided by the stored source uploads alone.
        let answer = match self.claims(req) {
            Some(target) => self.write_artifact(req, &target),
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answer })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // This surface carries its own authorization and checks it ITSELF
        // ([`crate::state::SourceUpload::authorizes_write`], applied in
        // [`SourceUploadZipRoute::write_artifact`] before any state is touched), so the
        // framework's own verification is not asked for here — it cannot verify a presigned
        // write whose caller sends no payload marker, which is every client that simply
        // follows the URL it was handed. Nothing modelled is affected: this route is reached
        // only for a request to a destination this service published, which the model binds
        // no operation to.
        Some(&[])
    }
}

/// The entity tag of `bytes`: their MD5 in lowercase hexadecimal, quoted, which is the tag
/// an object store answers a single write with.
fn entity_tag(bytes: &[u8]) -> String {
    use ::sha2::Digest as _;
    format!("\"{}\"", ::hex::encode(::md5::Md5::digest(bytes)))
}

/// Whether `uri` STATES the SigV4 query presentation of a presigned request for this
/// service: the shared reading of that presentation
/// ([`service_common::sigv4_presentation::presigned_presentation_is_complete`]) — the
/// algorithm, a credential scope naming this service, a signature field, and a window that
/// still holds.
///
/// It is NOT the admission decision and nothing is served on it alone: WHETHER the
/// presentation is the one this service signed for the destination is checked against the
/// published destination itself ([`crate::state::SourceUpload::authorizes_write`]) before
/// anything is written. What this adds is that a request which is not a presigned request
/// for THIS service at all is not served from these paths, so an artifact's only address is
/// a URL this service signed for it.
pub(crate) fn is_presigned(uri: &str) -> bool {
    let Ok(parsed) = uri.parse::<::http::Uri>() else {
        return false;
    };
    ::service_common::sigv4_presentation::presigned_presentation_is_complete(
        &parsed,
        crate::state::ARN_SERVICE,
        ::std::time::SystemTime::now(),
    )
}

/// The body of a refusal of a method other than the one write a destination accepts.
const ZIP_METHOD_MESSAGE: &str = "This upload destination is written by a single PUT";

/// The body of a refusal that found no destination: one sentence carrying nothing from the
/// request, so a caller cannot probe for source uploads it was not handed a URL for.
const ZIP_NOT_FOUND_MESSAGE: &str = "The requested upload destination does not exist";

/// The body of a refusal of a write to a destination whose own published window has
/// closed, as a store of objects words a lapsed presigned window.
pub(crate) const ZIP_EXPIRED_MESSAGE: &str = "Request has expired";

/// The body of a refusal of a request to a destination that presents no presigned
/// authorization at all — a different class from a lapsed window, and worded as one.
pub(crate) const ZIP_UNAUTHORIZED_MESSAGE: &str = "Access Denied";

/// The body of a refusal of a request whose presented authorization is not the one this
/// service signed for the destination, as a store of objects words that class.
const ZIP_SIGNATURE_MESSAGE: &str = "The request signature we calculated does not match the \
                                     signature you provided. Check your key and signing \
                                     method.";

/// The body of a refusal of an artifact larger than this emulator keeps for one source
/// upload ([`crate::state::MAX_ZIP_BYTES`]).
const ZIP_TOO_LARGE_MESSAGE: &str = "The upload is larger than this endpoint accepts";

/// The body of a refusal of a write the store's own total ceiling
/// ([`crate::state::MAX_STORED_ZIP_BYTES`]) stops.
const ZIP_STORE_FULL_MESSAGE: &str =
    "This endpoint holds as much uploaded source as it accepts at once";

/// The body of a refusal of a request whose body this process cannot read as bytes, and so
/// cannot store.
const ZIP_UNREADABLE_MESSAGE: &str = "The upload's body could not be read";

/// One answer of this route that is not the write itself: the status, the code, and the
/// `<Error>` document carrying both with the reason.
///
/// The route serves an object address rather than a modelled operation, so it answers in the
/// document form a store of objects answers one in, which is what a client following a
/// presigned destination reads a refusal from — not this service's restJson1 envelope. The
/// message is built from constants, never from the request, so a caller cannot probe for
/// source uploads it was not handed a URL for. The code also travels as `x-amzn-errortype`,
/// the header this emulator's own callers read an error code from.
pub(crate) fn plane_error(status: u16, code: &str, message: &str) -> RtResponse {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <Error><Code>{code}</Code><Message>{message}</Message></Error>"
    );
    let mut resp = RtResponse::new(
        StatusCode::try_from(status).expect("the status is a constant of this module"),
        SdkBody::from(body),
    );
    resp.headers_mut().insert("content-type", "application/xml");
    resp.headers_mut()
        .insert("x-amzn-errortype", code.to_string());
    resp
}
