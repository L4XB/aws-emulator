// SPDX-License-Identifier: CC0-1.0

//! WHERE the Amazon S3 bucket an AMI object is stored into lives, and the refusal for a bucket
//! that is not in the Region the request was signed for.
//!
//! "Stores an AMI as a single object in an Amazon S3 bucket" (`CreateStoreImageTask`): the
//! object is written through Amazon S3, and Amazon S3 serves a bucket ONLY through the endpoint
//! of the Region that bucket is in — which is why `GetBucketLocation` exists at all ("returns
//! the Region the bucket resides in") and why a request addressed anywhere else is answered a
//! PERMANENT redirect, the bucket's Region never changing. An EC2 write addressed to the Region
//! the request was signed for therefore cannot reach a bucket in any other Region, whatever
//! that bucket holds, so a request naming one is refused before a task is recorded or an object
//! written: a task claiming to store an AMI into a bucket it can never write to is a success
//! nothing backs.
//!
//! WHERE a bucket is, is Amazon S3's own fact, so it is ASKED of Amazon S3 — over the tree's one
//! construction of the in-process client (`service_common::s3_client`), the same hop
//! [`super::write_stored_ami_object`] writes the object through — rather than assumed or copied
//! into this service's state. Nothing here opens a socket or names another service crate.
//!
//! A bucket Amazon S3 shows no location for — no bucket of that name, a read it would not serve,
//! no Amazon S3 mounted to ask — establishes NO Region at all: the request is served either way
//! and whatever the object store then answers about the write becomes the task's own outcome
//! ([`super::write_stored_ami_object`]), which is the rule every cross-service hop of this crate
//! follows ([`super::flow_log_destination_existence`]).
//!
//! Call these with NO guard of this service's store held: they await.
//!
//! The SHARED half of this read is the client it is made over — `service_common::s3_client`,
//! the tree's one construction of the in-process Amazon S3 hop, which this module and the
//! deployment-package reader of the Lambda service
//! (`service-com-amazonaws-lambda-awsgirapiservice`'s `state::s3_source`, which refuses a
//! cross-Region package the same way) both go through. What is NOT shared is WHAT each service
//! does with the answer: that service reports the redirect inside its own `S3 Error Code:` /
//! `S3 Error Message:` sentence under `InvalidParameterValueException`, and EC2 reports it as
//! the SDK-rendered exception of the relayed call under `InvalidRequest` — each the wording its
//! own recorded refusal carries. Hoisting the two lines of location reading into
//! `services/common` would therefore share the part that is already one constructor call and
//! leave both per-service sentences where they are.

use crate::scaffolded::Scaffolded;

use super::invalid_request;

/// The Amazon S3 error code for a request addressed to a Region the bucket is not in: Amazon S3
/// serves a bucket through the endpoint of the Region the bucket is in and redirects a request
/// addressed to any other one PERMANENTLY, because where a bucket lives never changes.
pub const PERMANENT_REDIRECT_CODE: &str = "PermanentRedirect";

/// The HTTP status Amazon S3 answers that redirect with.
pub const PERMANENT_REDIRECT_STATUS: u16 = 301;

/// The service name the SDK layer that relayed the Amazon S3 call states in its envelope.
const AMAZON_S3_SERVICE_NAME: &str = "Amazon S3";

/// How that rendering states a field the answer did not carry — the proxy above all, there being
/// no proxy in front of an in-process call.
const ABSENT_FIELD: &str = "null";

/// The Region "buckets in Region us-east-1" are in, which is the one Amazon S3 answers NO
/// location constraint for: "buckets in Region `us-east-1` have a `LocationConstraint` of
/// `null`" (`GetBucketLocationOutput$LocationConstraint`).
const UNSPECIFIED_LOCATION_CONSTRAINT_REGION: &str = "us-east-1";

/// The two identifiers one relayed Amazon S3 answer is named by, as that answer carried them.
///
/// "`x-amz-request-id`: A value created by Amazon S3 that uniquely identifies the request" and
/// "`x-amz-id-2`: A special token that helps Amazon Web Services troubleshoot problems" (Amazon
/// S3 API Reference, *Common Response Headers*): every S3 response carries both, and the
/// exception an S3 SDK raises states both in its envelope. They belong to the relayed CALL, so
/// they are read off the answer that call gave rather than derived from anything in the request.
#[derive(Debug, Clone, Default)]
struct AnsweredIds {
    /// The `x-amz-request-id` of that answer, where it carried one.
    request_id: Option<String>,
    /// Its `x-amz-id-2`, where it carried one.
    extended_request_id: Option<String>,
}

/// What Amazon S3 answered about ONE bucket: where it is, and the identifiers of the answer that
/// said so.
#[derive(Debug, Clone)]
pub struct LocatedBucket {
    /// The Region the bucket resides in.
    region: String,
    /// The identifiers of the Amazon S3 answer that located it.
    answered: AnsweredIds,
}

/// WHERE the bucket `bucket` is, as Amazon S3 answers for the bucket itself, read in `region` —
/// `None` when Amazon S3 showed nothing about it, which establishes no Region at all.
///
/// Asked of Amazon S3 rather than assumed: "returns the Region the bucket resides in"
/// (`GetBucketLocation`) is the bucket's own location, and the one Region it answers NO location
/// for is the one the unspecified location constraint stands for
/// ([`UNSPECIFIED_LOCATION_CONSTRAINT_REGION`]).
///
/// A READ of Amazon S3: it reads, and changes nothing there.
pub async fn located_bucket(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> Option<LocatedBucket> {
    use ::aws_sdk_s3::operation::RequestId;

    let located = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .get_bucket_location()
        .bucket(bucket)
        .send()
        .await
        .ok()?;
    let answered = AnsweredIds {
        request_id: RequestId::request_id(&located).map(str::to_string),
        extended_request_id: ::aws_sdk_s3::operation::RequestIdExt::extended_request_id(&located)
            .map(str::to_string),
    };
    let constraint = located
        .location_constraint()
        .map(|constraint| constraint.as_str().trim().to_string())
        .unwrap_or_default();
    let region = match constraint.is_empty() {
        true => UNSPECIFIED_LOCATION_CONSTRAINT_REGION.to_string(),
        false => constraint,
    };
    Some(LocatedBucket { region, answered })
}

/// Refuse a request whose bucket is in another Region than the one it was signed for: EC2's HTTP
/// 400 [`super::INVALID_REQUEST`], reporting the answer Amazon S3 gives a request addressed to
/// the wrong Region.
///
/// EC2 does not re-word that answer: the message carries Amazon S3's own sentence — fixed text
/// around the one thing it varies in, the Region the bucket IS in, which is the Region the
/// request has to be made in instead — followed by the clause the SDK layer that relayed the
/// call states around a failed one: the service that answered, the status and the code it
/// answered under, and the pair of correlation ids that one call is named by. Those ids belong
/// to the relayed CALL, so they are the ones Amazon S3's own answer carried
/// ([`AnsweredIds`]), and a field that answer did not carry is stated as the rendering's own
/// absent value rather than invented.
pub fn bucket_in_another_region<E>(located: &LocatedBucket) -> Scaffolded<E> {
    let request_id = located
        .answered
        .request_id
        .as_deref()
        .unwrap_or(ABSENT_FIELD);
    let extended_request_id = located
        .answered
        .extended_request_id
        .as_deref()
        .unwrap_or(ABSENT_FIELD);
    invalid_request(format!(
        "The bucket is in this region: {}. Please use this region to retry the request \
         (Service: {AMAZON_S3_SERVICE_NAME}; Status Code: {PERMANENT_REDIRECT_STATUS}; Error \
         Code: {PERMANENT_REDIRECT_CODE}; Request ID: {request_id}; S3 Extended Request ID: \
         {extended_request_id}; Proxy: {ABSENT_FIELD})",
        located.region
    ))
}

/// The refusal a request storing an AMI object into `bucket` from `region` earns, or `None` when
/// that write is one Amazon S3 would serve from here.
///
/// The ONE place the rule lives, so every operation of this crate that writes an AMI object into
/// a caller-named bucket asks it the same way: the bucket's Region is asked of Amazon S3
/// ([`located_bucket`]) and only a Region that DIFFERS from the one the request was signed for
/// is a refusal ([`bucket_in_another_region`]). A bucket whose Region Amazon S3 established
/// nothing about is not refused here at all.
///
/// Call it with NO guard of this service's store held — it awaits.
pub async fn store_image_bucket_region_refusal<E>(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> Option<Scaffolded<E>> {
    let located = located_bucket(ctx, region, bucket).await?;
    (located.region != region).then(|| bucket_in_another_region(&located))
}
