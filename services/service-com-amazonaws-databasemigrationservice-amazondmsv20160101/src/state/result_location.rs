// SPDX-License-Identifier: CC0-1.0

//! The WRITE DMS makes into an Amazon S3 location it has been pointed at, to establish that
//! it can store there what it is being asked to store.
//!
//! DMS does not take a caller's word for a result location, and it does not establish that
//! location by asking whether the bucket exists: it performs the write itself, under the
//! fixed probe key [`S3_ACCESS_PROBE_KEY`], with an EMPTY body — there is nothing to store
//! yet, only access to establish. The object that write leaves behind is an ordinary object
//! of the bucket, so the account sees it in a listing of the bucket and reads it like any
//! other, which is exactly how an operator confirms that DMS reached the location at all.
//!
//! The object store is reached the way any emulated service reaches another: the AWS SDK
//! driven over the emulator's own in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), through the one shared
//! construction of that hop ([`service_common::s3_client`]), so nothing here opens a socket
//! or resolves a name. The write declares no media type, no storage class and no checksum
//! algorithm of its own: the object store applies its own defaults to a write that named
//! none, and a later read of the probe object reports those rather than a choice this hop
//! invented.
//!
//! What the probe ESTABLISHES is only ever what the object store ANSWERED
//! ([`ProbedLocation`], read through [`service_common::s3_object_read::answered_refusal`],
//! the one classification of such an answer in this tree): an answered absence and an
//! answered refusal are each a fact about the location the request named, and any other
//! outcome establishes nothing about it at all.

use ::service_common::s3_object_read::ObjectRead;

/// The key DMS writes its Amazon S3 access probe under.
///
/// One key, at the ROOT of the location's bucket: what the probe establishes is access to
/// the bucket DMS would store under, which is the same question wherever within the bucket
/// the results themselves would land, so a request naming a folder probes the same key as
/// one naming none.
pub const S3_ACCESS_PROBE_KEY: &str = "dms-s3-role-access-test-file";

/// What the probe write established about the Amazon S3 location DMS was pointed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbedLocation {
    /// The object store TOOK the write: the location can be stored to, and the probe object
    /// is in the bucket.
    Writable,
    /// The object store answered that it holds no bucket under the name the request named.
    BucketAbsent,
    /// The object store answered that the write is not permitted.
    Denied,
    /// Nothing was established: there is no object store mounted to ask, or the store
    /// answered something that says nothing about this location.
    Unestablished,
}

/// Write the access probe into `bucket` of `region`, and report what the write established.
///
/// Call it with NO state guard held — it awaits.
pub async fn probe_s3_access(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> ProbedLocation {
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    let error = match client
        .put_object()
        .bucket(bucket)
        .key(S3_ACCESS_PROBE_KEY)
        // An empty body: the probe stores no content, it establishes access.
        .body(::aws_sdk_s3::primitives::ByteStream::from_static(&[]))
        .send()
        .await
    {
        Ok(_) => return ProbedLocation::Writable,
        Err(error) => error,
    };
    match ::service_common::s3_object_read::answered_refusal(&error) {
        ObjectRead::Absent => ProbedLocation::BucketAbsent,
        ObjectRead::Denied => ProbedLocation::Denied,
        // Every other answer says nothing about THIS location: the store answered something
        // no write can be made through, or nothing answered at all. `Served` cannot arise
        // from a refusal and is named rather than caught, so a further answer the shared
        // reading grows has to be placed here deliberately.
        ObjectRead::Served(_) | ObjectRead::Unreadable | ObjectRead::Unanswered => {
            ProbedLocation::Unestablished
        }
    }
}
