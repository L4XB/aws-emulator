// SPDX-License-Identifier: CC0-1.0

//! Serves the download an export to a signed URL PUBLISHES.
//!
//! A job of `Type` `EXPORT_ASSET_TO_SIGNED_URL` exports one asset's content to a URL its
//! caller fetches the copy from (`Details.ExportAssetToSignedUrl.SignedUrl`). AWS answers
//! an Amazon S3 presigned URL there, whose query credential Amazon S3 verifies; this
//! emulator has no object store, so the URL is signed for the emulator's own base URL by
//! the framework's signer (`crate::ops::start_job`) and this plane answers the GET.
//!
//! WHAT AUTHORIZES THE READ is the URL itself, exactly as it is for the uploads
//! [`super::upload_plane`] serves: a presigned URL carries its own authorization in its
//! query and is unguessable, so holding it IS the authority it confers — and this plane
//! admits a request only when it presents the authenticator the export published for that
//! job (`crate::state::upload_authenticator` reads it off the request target, and
//! `crate::state::ComAmazonawsDataexchangeDataexchangeState::exported_asset` checks it
//! against the one stored with the download). A request that presents none, or another
//! job's, is answered exactly as one addressing a download that does not exist.
//!
//! WHAT IT SERVES is the content of the asset the job's own details name, read out of the
//! revision holding it: the exported copy IS that asset's content, so this service keeps
//! one copy of those bytes rather than two that could disagree about what was exported.
//!
//! The model binds no operation to that path — a download is not an API call, it is the
//! location the API points at — so the plane is reached through
//! [`smithy_server_runtime::Service::override_routing_error`], which the router reaches
//! for a request naming no modelled operation.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;

use super::upload_plane::{plane_error, status};

/// The one method a published download URL serves: a presigned download target hands the
/// bytes over by `GET`, which is also the method its URL is signed for.
const DOWNLOAD_METHOD: &str = "GET";

/// The sentence for a path that is not a download URL this service published — which is
/// also the answer to a request that presents no authority to read one, and to one whose
/// asset the revision no longer holds, so none of the three is distinguishable to a
/// caller.
const NO_SUCH_DOWNLOAD_MESSAGE: &str =
    "The requested path is not a download URL this service published";

/// The sentence for a request to a URL whose announced window has closed.
const EXPIRED_MESSAGE: &str = "Request has expired";

/// The media type a copy whose source declared none is served as: Amazon S3's own answer
/// for an object stored without a content type.
const DEFAULT_CONTENT_TYPE: &str = "binary/octet-stream";

/// Serves one GET to a published download URL.
///
/// Owns the shared engine, as an operation does, because the bytes it serves are the
/// content of a stored asset: nothing is held beside the asset store, so a download and a
/// read of the same asset cannot disagree about what it holds.
pub(super) struct ExportPlane<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ExportPlane<Eng> {
    /// Build the plane from the shared engine, as the service's operations are built.
    pub(super) fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Serve one request to a published download URL, or `None` when the request
    /// addresses no path this service publishes downloads at.
    ///
    /// Every method of such a path is served here, not only the one that is accepted: a
    /// published path states which methods it serves rather than appearing absent.
    pub(super) fn serve(&self, req: &RtRequest) -> Option<RtResponse> {
        let job_id =
            crate::state::parse_download_path(::service_common::request_path(req.uri()))?;
        let presented = crate::state::upload_authenticator(req.uri()).unwrap_or_default();
        Some(self.get(req, &job_id, &presented))
    }

    /// Answer one GET with the copy the job's export published.
    ///
    /// The decision is made in this order: the method; the authority the request presents,
    /// which a request presenting none fails before the store is consulted at all; and
    /// then the store, which judges that authority against the one the export published
    /// and resolves the asset the copy is of (see
    /// [`crate::state::ComAmazonawsDataexchangeDataexchangeState::exported_asset`]).
    fn get(&self, req: &RtRequest, job_id: &str, presented: &str) -> RtResponse {
        if req.method() != DOWNLOAD_METHOD {
            return method_not_allowed();
        }
        if presented.is_empty() {
            return plane_error(404, "NotFound", NO_SUCH_DOWNLOAD_MESSAGE);
        }
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return plane_error(
                500,
                "InternalServerException",
                "the dataexchange store is unavailable",
            );
        };
        let store = state.lock();
        match store.exported_asset(job_id, presented, crate::state::now()) {
            crate::state::DownloadOutcome::Served(object) => served_response(&object),
            crate::state::DownloadOutcome::NoSuchDownload => {
                plane_error(404, "NoSuchKey", NO_SUCH_DOWNLOAD_MESSAGE)
            }
            crate::state::DownloadOutcome::Expired => {
                plane_error(403, "AccessDenied", EXPIRED_MESSAGE)
            }
        }
    }
}

/// The refusal this plane answers a method it does not serve with. RFC 9110 requires a
/// `405` to state which methods the target does support, so the refusal names it in the
/// `Allow` header as well as in its message.
fn method_not_allowed() -> RtResponse {
    let mut response = plane_error(
        405,
        "MethodNotAllowed",
        "A published download URL is served by GET",
    );
    response.headers_mut().insert("allow", DOWNLOAD_METHOD);
    response
}

/// The answer to a read of the exported copy: the status a presigned download target
/// answers, carrying those bytes, the media type the asset was imported declaring, and
/// the content's own entity tag.
fn served_response(object: &crate::state::ExportedObject) -> RtResponse {
    let length = object.content.len();
    let etag = crate::state::content_etag(&object.content);
    let body = SdkBody::from(::bytes::Bytes::from(object.content.clone()));
    let mut response = RtResponse::new(status(200), body);
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        object
            .content_type
            .clone()
            .unwrap_or_else(|| DEFAULT_CONTENT_TYPE.to_string()),
    );
    headers.insert("content-length", length.to_string());
    headers.insert("etag", etag);
    response
}
