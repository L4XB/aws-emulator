// SPDX-License-Identifier: CC0-1.0

//! The REGION the Amazon S3 bucket an AMI object is stored into has to be in.
//!
//! The RULE asserted here, over a table of Regions: **Amazon S3 serves a bucket only through
//! the endpoint of the Region that bucket is in, and `CreateStoreImageTask` writes the AMI
//! object in the Region the request was signed for — so a request naming a bucket in ANY other
//! Region is one that write can never reach, and it is refused `InvalidRequest` (HTTP 400)
//! reporting Amazon S3's `PermanentRedirect` and the sentence naming the Region the bucket IS
//! in, with no store task recorded and no object written.** A bucket in the Region the request
//! was signed for is served, whichever Region that is.
//!
//! Why it matters: a client that staged its archive bucket in the wrong Region is told so by
//! the call AWS refuses, instead of being handed an `ObjectKey` for an object that can never
//! appear.
//!
//! The rows differ along what the rule generalises over: WHICH Region the bucket is in (the one
//! the unspecified location constraint stands for, and three others of different shapes), which
//! Region the EC2 request itself is signed for, and whether the two are the same — so no row is
//! the specification. Every expected value is computed here, from the Region the row creates
//! its bucket in and from the wording Amazon S3 publishes for that refusal, never read back out
//! of the answer being checked.
//!
//! Amazon S3 is mounted beside EC2 on ONE shared engine, exactly as the assembled emulator
//! mounts them, and every bucket is created through Amazon S3's own `CreateBucket`, addressed
//! to the endpoint of the Region its bucket lives in.

use std::sync::Arc;

use bytes::Bytes;
use ec2::state::{INVALID_REQUEST, ImageSpec, STORE_IMAGE_OBJECT_KEY_SUFFIX};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};

/// The Region an Amazon S3 `CreateBucket` with no `CreateBucketConfiguration` places a bucket
/// in: "if you don't specify a Region, the bucket is created in the US East (N. Virginia)
/// Region (us-east-1) by default" (`CreateBucketConfiguration$LocationConstraint`).
const DEFAULT_LOCATION_REGION: &str = "us-east-1";

/// The XML namespace an Amazon S3 request payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The fixed text Amazon S3 words its permanent redirect with, up to the Region it names: the
/// sentence a request addressed to a Region the bucket is not in is answered. Spelled here
/// rather than taken from the emulator's own constants, so this suite pins AWS's wording and
/// not the implementation's.
fn redirect_sentence(bucket_region: &str) -> String {
    format!(
        "The bucket is in this region: {bucket_region}. Please use this region to retry the \
         request (Service: Amazon S3; Status Code: 301; Error Code: PermanentRedirect; Request \
         ID: "
    )
}

/// EC2 and Amazon S3 over ONE shared engine, exactly as the assembled router mounts them.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere.
        router.set_request_authentication(false);
        router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// The SigV4 `Authorization` whose credential scope names `service` and `region`, which is
    /// what routes the request and tells the emulator which Region it was made in. The
    /// signature is never checked.
    fn authorization(service: &str, region: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{region}/{service}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=00"
        )
    }

    /// One Amazon S3 REST call, path style, addressed to the endpoint of `region`.
    async fn s3(&self, region: &str, method: &str, path: &str, body: &str) -> (u16, String) {
        let host = format!("s3.{region}.amazonaws.com");
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host.clone())
            .header("authorization", Self::authorization("s3", region))
            .body(Bytes::copy_from_slice(body.as_bytes()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let answered = String::from_utf8_lossy(response.body()).to_string();
        (status, answered)
    }

    /// Create `bucket` IN `region`, through Amazon S3's own `CreateBucket`: a create naming a
    /// Region other than the one the unspecified constraint stands for carries that Region as
    /// its location constraint and is addressed to that Region's own endpoint.
    async fn given_bucket(&self, case: &str, region: &str, bucket: &str) {
        let payload = match region == DEFAULT_LOCATION_REGION {
            true => String::new(),
            false => format!(
                "<CreateBucketConfiguration xmlns=\"{XMLNS}\">\
                 <LocationConstraint>{region}</LocationConstraint>\
                 </CreateBucketConfiguration>"
            ),
        };
        let (status, body) = self.s3(region, "PUT", &format!("/{bucket}"), &payload).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateBucket({bucket}) in {region} must succeed, got {status} with \
             {body}"
        );
    }

    /// One AMI of the calling account, the way a register operation stores one.
    fn given_image(&self, name: &str) -> String {
        self.engine
            .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
            .lock()
            .insert_image(ImageSpec {
                name: name.to_string(),
                ..ImageSpec::default()
            })
    }

    /// `CreateStoreImageTask` for `image_id` into `bucket`, signed for `region`.
    async fn store(&self, region: &str, image_id: &str, bucket: &str) -> (u16, String) {
        call(
            &self.router,
            region,
            "CreateStoreImageTask",
            &[
                ("ImageId".to_string(), image_id.to_string()),
                ("Bucket".to_string(), bucket.to_string()),
            ],
        )
        .await
    }

    /// How many store image tasks this service holds.
    fn stored_tasks(&self) -> usize {
        self.engine
            .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
            .lock()
            .store_image_tasks
            .len()
    }
}

/// One row: the Region the EC2 request is signed for, the Region the bucket lives in, and the
/// bucket's name.
struct Row {
    case: &'static str,
    signed_for: &'static str,
    bucket_region: &'static str,
    bucket: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // The control: the bucket is in the Region the store is asked for, so the write is
        // served.
        case: "a bucket in the Region the store is asked for",
        signed_for: DEFAULT_LOCATION_REGION,
        bucket_region: DEFAULT_LOCATION_REGION,
        bucket: "ami-archive-home",
    },
    Row {
        case: "a bucket in another Region of the same area",
        signed_for: DEFAULT_LOCATION_REGION,
        bucket_region: "us-west-2",
        bucket: "ami-archive-us-west-2",
    },
    Row {
        case: "a bucket in a Region on another continent",
        signed_for: DEFAULT_LOCATION_REGION,
        bucket_region: "eu-west-1",
        bucket: "ami-archive-eu-west-1",
    },
    Row {
        // The Region the request is signed for is not the default one either: what decides the
        // refusal is the two Regions DIFFERING, not which of them is us-east-1.
        case: "a store asked for outside the default Region, for a bucket in the default one",
        signed_for: "ap-southeast-2",
        bucket_region: DEFAULT_LOCATION_REGION,
        bucket: "ami-archive-default-region",
    },
    Row {
        case: "a store asked for outside the default Region, for a bucket in that same Region",
        signed_for: "ap-southeast-2",
        bucket_region: "ap-southeast-2",
        bucket: "ami-archive-ap-southeast-2",
    },
];

/// RULE: a store task is refused for a bucket that is not in the Region the request was signed
/// for, with Amazon S3's own permanent-redirect sentence naming the Region the bucket IS in —
/// and nothing is recorded or written for it; a bucket in that Region is served.
#[tokio::test]
async fn a_store_into_a_bucket_in_another_region_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();

    // The tasks this service holds, grown by each store that is SERVED — which is what a
    // refused row is judged against.
    let mut served = 0usize;

    for row in ROWS {
        let case = row.case;
        emulator
            .given_bucket(case, row.bucket_region, row.bucket)
            .await;
        let image_id = emulator.given_image(case);

        let (status, body) = emulator.store(row.signed_for, &image_id, row.bucket).await;

        if row.bucket_region == row.signed_for {
            assert_eq!(
                status, 200,
                "case {case:?}: a bucket in this Region must be written, got {status} with {body}"
            );
            let key = element(&body, "objectKey").unwrap_or_default();
            assert_eq!(
                key,
                format!("{image_id}{STORE_IMAGE_OBJECT_KEY_SUFFIX}"),
                "case {case:?}: the served store must answer the object key, got {body}"
            );
            served += 1;
            assert_eq!(
                emulator.stored_tasks(),
                served,
                "case {case:?}: a served store records its task"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST}, got {body}"
        );
        let message = error_message(&body);
        let expected = redirect_sentence(row.bucket_region);
        assert!(
            message.starts_with(&expected),
            "case {case:?}: expected the refusal to read {expected:?}…, got {message:?}"
        );
        assert!(
            message.ends_with("; Proxy: null)"),
            "case {case:?}: expected the refusal to name the relayed call, got {message:?}"
        );
        // The two correlation ids are the relayed Amazon S3 answer's own, so the message states
        // both and neither is empty.
        let correlation = message
            .strip_prefix(&expected)
            .and_then(|rest| rest.strip_suffix("; Proxy: null)"))
            .unwrap_or_default();
        let (request_id, extended) = correlation
            .split_once("; S3 Extended Request ID: ")
            .unwrap_or_default();
        assert!(
            !request_id.is_empty() && !extended.is_empty(),
            "case {case:?}: expected the refusal to name both correlation ids, got {message:?}"
        );

        // Nothing was recorded: the service holds exactly the tasks the served stores made.
        assert_eq!(
            emulator.stored_tasks(),
            served,
            "case {case:?}: a refused store records no task"
        );
        // And nothing was written: the object the key would have named is in no bucket.
        let key = format!("{image_id}{STORE_IMAGE_OBJECT_KEY_SUFFIX}");
        for region in [row.signed_for, row.bucket_region] {
            let (head, head_body) = emulator
                .s3(region, "HEAD", &format!("/{}/{key}", row.bucket), "")
                .await;
            assert_ne!(
                head, 200,
                "case {case:?}: no object was written, so HeadObject in {region} must not answer \
                 200, got {head} with {head_body}"
            );
        }
    }

    assert!(
        served > 0,
        "the table must carry the control that IS served, got {served} served stores"
    );
}

/// The refusal is about the BUCKET, so it is answered before anything about the AMI is
/// resolved — and two refusals of the same request name two different Amazon S3 calls.
#[tokio::test]
async fn the_bucket_region_is_read_before_the_image_and_names_each_call() {
    let emulator = Emulator::new();
    let case = "a cross-Region bucket named with an AMI id the account has no image for";
    let bucket = "ami-archive-elsewhere";
    emulator.given_bucket(case, "us-west-2", bucket).await;

    // An AMI id of the form EC2 issues that no image of this account is stored under: a store
    // naming a bucket in this Region would be refused for the image instead.
    let absent_image = "ami-0ffffffffffffffff";
    let (status, first) = emulator
        .store(DEFAULT_LOCATION_REGION, absent_image, bucket)
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {first}"
    );
    assert_eq!(
        error_code(&first),
        INVALID_REQUEST,
        "case {case:?}: the bucket's Region is read before the AMI is resolved, got {first}"
    );
    assert!(
        error_message(&first).starts_with(&redirect_sentence("us-west-2")),
        "case {case:?}: expected the redirect naming the bucket's Region, got {}",
        error_message(&first)
    );

    let (_, second) = emulator
        .store(DEFAULT_LOCATION_REGION, absent_image, bucket)
        .await;
    assert_ne!(
        error_message(&first),
        error_message(&second),
        "case {case:?}: each refusal names its own relayed call, got {} twice",
        error_message(&first)
    );
    assert_eq!(
        emulator.stored_tasks(),
        0,
        "case {case:?}: a refused store records no task"
    );
}
