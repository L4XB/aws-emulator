// SPDX-License-Identifier: CC0-1.0

//! The refusal a call on one MULTIPART UPLOAD earns for stating no object key at all.
//!
//! Every operation of the multipart loop addresses the upload by the triple
//! `(Bucket, Key, UploadId)` — the id in the `uploadId` query parameter and the key in the
//! `{Key+}` label, which carries `length {min 1}` on each of them
//! (`smithy_query(query="operation",operation="AbortMultipartUpload,CompleteMultipartUpload,
//! ListParts,UploadPart")` reports `Key: {httpLabel: true, required: true,
//! length: {min 1}}`) — so a request whose key states nothing addresses no object, and
//! therefore no upload of one. S3 refuses it as a request it cannot carry out as given,
//! `InvalidRequest` (400) with the sentence that refusal publishes
//! ([`crate::state::KEY_MUST_BE_SPECIFIED_MESSAGE`]).
//!
//! What the refusal stands in FRONT of is the route such a request would otherwise resolve
//! to: the address of an upload with an empty key is the BUCKET's own path
//! (`DELETE /{Bucket}/?uploadId=…`), which the model's routing table matches to the
//! bucket-level operation bound to the same method and bare path — a `DELETE` there is
//! `DeleteBucket`, so an abort stating no key would delete, or refuse to delete, the bucket
//! instead of answering the upload it addressed. The `uploadId` is what says the request is
//! an upload's: no bucket-level operation of this model binds that parameter.
//!
//! One refusal for every method, because the rule is the key's and not any one operation's,
//! and answered as an OPERATION for the reason [`super::invalid_bucket_name`] gives for its
//! own: the answer then carries this service's envelope and the request-correlation ids every
//! other answer of it is named by.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The routing key this refusal is held in the service's own table under — a key the model's
/// protocol never resolves, so no modelled request can reach it by name.
pub const REFUSE_UPLOAD_WITHOUT_A_KEY: &str = "@refuse-upload-without-a-key";

/// The query parameter every operation of the multipart loop addresses its upload by
/// (`UploadId: {httpQuery: "uploadId"}` on each of them), which is what tells such a request
/// from the bucket-level call bound to the same method and bare path.
pub const UPLOAD_ID_PARAMETER: &str = "uploadId";

/// The operation that answers the refusal. It holds nothing: what it answers is fixed.
pub struct RefuseUploadWithoutAKey;

impl RefuseUploadWithoutAKey {
    /// Build the refusal operation. INFALLIBLE and stateless.
    pub fn new() -> Self {
        Self
    }
}

impl Default for RefuseUploadWithoutAKey {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for RefuseUploadWithoutAKey {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Rendered through the SAME protocol every other answer of this service is
            // rendered through, so the document carries this service's envelope and its
            // correlation headers.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| svc.definition().protocol());
            let document = crate::scaffolded::UnmodeledMessage {
                message: crate::state::KEY_MUST_BE_SPECIFIED_MESSAGE.to_string(),
            };
            protocol
                .serialize_error(
                    &document,
                    &crate::scaffolded::UNMODELED_SCHEMA,
                    crate::state::INVALID_REQUEST_CODE,
                    crate::state::INVALID_REQUEST_STATUS,
                )
                // The serializer cannot fail on a fixed code, a fixed status and one string
                // member; if it ever did, the request keeps the framework's own answer rather
                // than panicking in the request path.
                .unwrap_or_else(|_| svc.definition().routing_error_response(req))
        })
    }
}
