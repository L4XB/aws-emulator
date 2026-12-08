// SPDX-License-Identifier: CC0-1.0

//! A BROWSER FORM upload publishes its creation onto the bus of the BUCKET's own Region, at
//! every address the form can be submitted at — over the WHOLE assembled router, with request
//! authentication ON, which is the configuration the emulator serves traffic in.
//!
//! The RULE under test: **a bucket whose notification configuration carries an
//! `EventBridgeConfiguration` ("enables delivery of events to Amazon EventBridge",
//! `smithy_query(query="shape",shape="NotificationConfiguration")` on
//! `EventBridgeConfiguration`) publishes every object creation onto the default bus OF THE
//! REGION THE BUCKET LIVES IN — as `source` `aws.s3` / `detail-type` `Object Created`, naming
//! the bucket in `detail.bucket.name`, the raw key in `detail.object.key` and the API that
//! created the object in `detail.reason`, which is the literal `POST Object` for a browser
//! form upload and `PutObject` for a `PUT` (Amazon S3 User Guide, *Using EventBridge*; Amazon
//! S3 API Reference, *POST Object*). Where the event goes is a property of the BUCKET, not of
//! the request: a browser form carries no `Authorization` header, so its credential scope
//! names no Region at all, and the creation it makes still reaches the rules of the bucket's
//! own Region and no other Region's.**
//!
//! Why only a cross-service suite on the ASSEMBLED router can state this: the form POST is not
//! a modelled operation (no `Authorization` header, no `X-Amz-Target`, a `multipart/form-data`
//! payload addressed to the bucket), so which service claims it — and which Region it is
//! served in — is the whole router's attribution; the publication is Amazon S3's, the match
//! and the handover EventBridge's, and what arrived is Amazon SQS's. The sibling suite
//! `s3_form_post_upload_routes_by_event_bridge_reason.rs` pins the reason split itself in one
//! Region; this one pins the REGION the split happens in, and the addresses it survives.
//!
//! The rows are the three addresses one bucket's form upload can be submitted at: the
//! emulator's own endpoint host (which names neither a Region nor the bucket — the address a
//! client of this emulator really posts to), the path-style regional endpoint, and the
//! virtual-hosted host that names the bucket. Each row posts its own key and is judged against
//! three destinations at once: the `POST Object`-scoped rule of the bucket's Region (which must
//! receive it), the `PutObject`-scoped rule of that same Region (which must not), and a
//! SENTINEL — the same `POST Object`-scoped rule and queue on ANOTHER Region's bus, the Region
//! a request carrying no credential scope resolves to — which must stay empty throughout.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on an explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_credential_types::Credentials;
use aws_emulator_router::{build_router, InMemoryEngine};
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region the bucket LIVES in — named by the create's own `LocationConstraint`, and not
/// the Region a request carrying no credential scope resolves to.
const BUCKET_REGION: &str = "us-west-2";

/// The Region the SENTINEL rule and queue live in: the one a request naming no Region in a
/// credential scope is served in, which is what makes it the Region a misrouted publication
/// would land in.
const OTHER_REGION: &str = "us-east-1";

/// The `source` and `detail-type` Amazon S3 publishes an object creation under, and the
/// `reason` each creating API stamps on it — spelled out here rather than imported, so a wrong
/// constant in the implementation cannot make this suite pass.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";
const PUT_REASON: &str = "PutObject";
const POST_REASON: &str = "POST Object";

/// The bus an Amazon Web Services service's own events go to.
const DEFAULT_BUS: &str = "default";

/// The service principal EventBridge hands a queue target over as, which is what the queue's
/// resource policy admits ("for Amazon SQS queues, EventBridge relies on resource-based
/// policies").
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The XML namespace a client puts on an S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The boundary the forms below delimit their parts with.
const BOUNDARY: &str = "----------emulator-router-region-form";

/// The bytes each form uploads, and the name the browser states for the attached file.
const FILE_BYTES: &[u8] = b"browser,form,upload\n4,5,6\n";
const FILE_NAME: &str = "regional.csv";

/// The prefix every key this suite writes lives under, which is also the prefix each form's
/// own policy admits.
const KEY_PREFIX: &str = "regions/";

/// How long a wait for a delivery lasts before the suite gives up, and how often it looks.
/// GENEROUS: nothing here asserts on how long anything took.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The assembled emulator, and the credential every signed call below is made with: the pair
/// this process publishes once request authentication is on, which is also what a form's POST
/// policy is signed with.
struct Emulator {
    router: MultiServiceRouter,
    key_id: String,
    secret: String,
}

impl Emulator {
    /// The whole emulator, serving with request authentication ON.
    fn new() -> Self {
        let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
        let mut router = build_router(engine);
        router.set_request_authentication(true);
        let published = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning authentication on publishes this process's keys");
        Self {
            router,
            key_id: published.access_key_id.clone(),
            secret: published.secret_access_key.clone(),
        }
    }

    /// Sign `request` for `signing_name` in `region`, in the `Authorization` header an SDK
    /// request carries.
    fn signed(
        &self,
        mut request: http::Request<Vec<u8>>,
        signing_name: &str,
        region: &str,
    ) -> http::Request<Vec<u8>> {
        let identity = Credentials::new(&self.key_id, &self.secret, None, None, "test").into();
        let params = SigningParams::builder()
            .identity(&identity)
            .region(region)
            .name(signing_name)
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .expect("the signing parameters are complete")
            .into();
        let (method, uri) = (request.method().to_string(), request.uri().to_string());
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().expect("a text header").to_string(),
                )
            })
            .collect();
        let signable = SignableRequest::new(
            &method,
            &uri,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
            SignableBody::Bytes(request.body()),
        )
        .expect("the request is signable");
        let (instructions, _) = sign(signable, &params)
            .expect("the request signs")
            .into_parts();
        instructions.apply_to_request_http1x(&mut request);
        request
    }

    /// Dispatch one request through the router, answering the status and the body as text.
    async fn dispatch(&self, request: http::Request<Vec<u8>>) -> (u16, String) {
        let (parts, payload) = request.into_parts();
        let request = http::Request::from_parts(parts, bytes::Bytes::from(payload));
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(response.body()).to_string();
        (status, body)
    }

    /// One SIGNED RPC call in `region` against the service whose signing name is
    /// `signing_name`, which must answer 200, as its parsed JSON body.
    async fn rpc(
        &self,
        case: &str,
        region: &str,
        signing_name: &str,
        content_type: &str,
        target: &str,
        body: &Value,
    ) -> Value {
        let host = format!("{signing_name}.{region}.amazonaws.com");
        let built = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header("content-type", content_type)
            .header("x-amz-target", target)
            .body(body.to_string().into_bytes())
            .expect("the test request is well formed");
        let (status, answered) = self.dispatch(self.signed(built, signing_name, region)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {target} in {region}, got {status} with \
             {answered}"
        );
        serde_json::from_str(&answered).unwrap_or(Value::Null)
    }

    /// One EventBridge call (`awsJson1_1`) in `region`.
    async fn events(&self, case: &str, region: &str, operation: &str, body: &Value) -> Value {
        self.rpc(
            case,
            region,
            "events",
            "application/x-amz-json-1.1",
            &format!("AWSEvents.{operation}"),
            body,
        )
        .await
    }

    /// One Amazon SQS call (`awsJson1_0`) in `region`.
    async fn sqs(&self, case: &str, region: &str, operation: &str, body: &Value) -> Value {
        self.rpc(
            case,
            region,
            "sqs",
            "application/x-amz-json-1.0",
            &format!("AmazonSQS.{operation}"),
            body,
        )
        .await
    }

    /// One SIGNED S3 request on `region`'s regional endpoint, answering the status and the
    /// body.
    async fn s3(&self, region: &str, method: &str, path: &str, body: &[u8]) -> (u16, String) {
        let host = format!("s3.{region}.amazonaws.com");
        let built = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host)
            .header("content-type", "application/octet-stream")
            .body(body.to_vec())
            .expect("the test request is well formed");
        self.dispatch(self.signed(built, "s3", region)).await
    }

    /// An SQS queue called `name` in `region` whose resource policy admits the deliveries of
    /// that Region's rules and of no other principal; answers its url and the ARN a rule names
    /// it by.
    async fn queue(&self, case: &str, region: &str, name: &str) -> (String, String) {
        let created = self
            .sqs(case, region, "CreateQueue", &json!({"QueueName": name}))
            .await;
        let url = member(case, &created, "/QueueUrl");
        let attributes = self
            .sqs(
                case,
                region,
                "GetQueueAttributes",
                &json!({"QueueUrl": &url, "AttributeNames": ["QueueArn"]}),
            )
            .await;
        let arn = member(case, &attributes, "/Attributes/QueueArn");
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": EVENTS_PRINCIPAL},
                "Action": "sqs:SendMessage",
                "Resource": &arn,
                "Condition": {"ArnLike": {"aws:SourceArn": format!(
                    "arn:aws:events:{region}:{}:rule/*",
                    ::engine::EMULATOR_ACCOUNT_ID
                )}},
            }],
        })
        .to_string();
        self.sqs(
            case,
            region,
            "SetQueueAttributes",
            &json!({"QueueUrl": &url, "Attributes": {"Policy": policy}}),
        )
        .await;
        (url, arn)
    }

    /// An ENABLED rule on `region`'s default bus matching `bucket`'s `Object Created` events
    /// whose `detail.reason` is `reason`, delivering to the queue `queue_arn`.
    async fn reason_scoped_rule(
        &self,
        case: &str,
        region: &str,
        name: &str,
        bucket: &str,
        reason: &str,
        queue_arn: &str,
    ) {
        self.events(
            case,
            region,
            "PutRule",
            &json!({
                "Name": name,
                "EventBusName": DEFAULT_BUS,
                "State": "ENABLED",
                "EventPattern": json!({
                    "source": [S3_SOURCE],
                    "detail-type": [OBJECT_CREATED],
                    "detail": { "bucket": { "name": [bucket] }, "reason": [reason] },
                })
                .to_string(),
            }),
        )
        .await;
        let targeted = self
            .events(
                case,
                region,
                "PutTargets",
                &json!({
                    "Rule": name,
                    "EventBusName": DEFAULT_BUS,
                    "Targets": [{ "Id": "the-queue", "Arn": queue_arn }],
                }),
            )
            .await;
        assert_eq!(
            targeted["FailedEntryCount"],
            json!(0),
            "case {case:?}: every target of {name:?} must be accepted in {region}, got {targeted}"
        );
    }

    /// Every envelope waiting on the queue at `url` in `region` right now, each parsed as the
    /// JSON it carries. The messages are left received, so a wait that looks again counts each
    /// delivery once.
    async fn drain(&self, case: &str, region: &str, url: &str) -> Vec<Value> {
        let received = self
            .sqs(
                case,
                region,
                "ReceiveMessage",
                &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
            )
            .await;
        received["Messages"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|message| {
                let body = message["Body"].as_str().unwrap_or_default();
                serde_json::from_str(body).unwrap_or(Value::Null)
            })
            .collect()
    }

    /// Collect off the queue at `url` in `region` until an envelope names the object `key` or
    /// [`DELIVERY_DEADLINE`] passes, and answer everything that arrived. Waits for the
    /// CONDITION, not for a span of the clock.
    async fn collect_until(&self, case: &str, region: &str, url: &str, key: &str) -> Vec<Value> {
        let deadline = Instant::now() + DELIVERY_DEADLINE;
        let mut arrived: Vec<Value> = Vec::new();
        loop {
            arrived.extend(self.drain(case, region, url).await);
            let found = arrived
                .iter()
                .any(|envelope| envelope.pointer("/detail/object/key") == Some(&json!(key)));
            if found || Instant::now() >= deadline {
                return arrived;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Submit one browser form upload of `key` into `bucket`, addressed at `host` under `path`
    /// — with NO `Authorization` header, as `multipart/form-data`, carrying the `policy` that
    /// authorizes it and the SIGNATURE this process's published credential produces over that
    /// policy: `HMAC-SHA256(derived signing key, base64-encoded policy)`, hex encoded, with
    /// the key derived from the date, the Region and the service of the credential the form
    /// names (Amazon S3 API Reference, *Authenticating requests: browser-based uploads using
    /// POST*). The derivation is the SDK signer's own ([`aws_sigv4::sign::v4`]), so this suite
    /// does not re-derive the key schedule.
    async fn post_form(&self, bucket: &str, host: &str, path: &str, key: &str) -> (u16, String) {
        let signed_at = SystemTime::now();
        let date = ::aws_smithy_types::DateTime::from(signed_at)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .expect("the signing instant renders as an ISO8601 date-time");
        // `YYYYMMDD` and `YYYYMMDDTHHMMSSZ`, the two forms a credential scope and an
        // `x-amz-date` are written in.
        let stamp: String = date.chars().filter(char::is_ascii_alphanumeric).collect();
        let (day, instant) = (&stamp[..8], format!("{}Z", &stamp[..15]));
        let credential = format!("{}/{day}/{BUCKET_REGION}/s3/aws4_request", self.key_id);
        let policy = json!({
            // Far enough ahead that no run of this suite reaches it.
            "expiration": "2999-01-01T00:00:00Z",
            "conditions": [
                { "bucket": bucket },
                ["starts-with", "$key", KEY_PREFIX],
                { "success_action_status": "201" },
                { "x-amz-algorithm": "AWS4-HMAC-SHA256" },
                { "x-amz-credential": &credential },
                { "x-amz-date": &instant },
                ["content-length-range", 0, 1_048_576],
            ],
        });
        let encoded = ::aws_smithy_types::base64::encode(policy.to_string());
        let signing_key = aws_sigv4::sign::v4::generate_signing_key(
            &self.secret,
            signed_at,
            BUCKET_REGION,
            "s3",
        );
        let signature = aws_sigv4::sign::v4::calculate_signature(signing_key, encoded.as_bytes());
        let form = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header(
                "content-type",
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            // The field order a browser submits: the policy fields, then the key, then the
            // file.
            .body(form_document(&[
                ("policy", encoded.as_str()),
                ("x-amz-algorithm", "AWS4-HMAC-SHA256"),
                ("x-amz-credential", credential.as_str()),
                ("x-amz-date", instant.as_str()),
                ("x-amz-signature", signature.as_str()),
                ("success_action_status", "201"),
                ("key", key),
            ]))
            .expect("the test request is well formed");
        self.dispatch(form).await
    }
}

/// A string member of a response, or a panic naming the case and what came back.
fn member(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected {pointer} in {body}"))
        .to_string()
}

/// The one envelope of `arrived` that names the object `key`, or a panic naming the case.
fn envelope_for<'a>(case: &str, arrived: &'a [Value], key: &str) -> &'a Value {
    arrived
        .iter()
        .find(|envelope| envelope.pointer("/detail/object/key") == Some(&json!(key)))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected an 'Object Created' envelope naming {key:?}, got \
                 {arrived:?}"
            )
        })
}

/// The `multipart/form-data` document a browser submits: each field as its own part, and the
/// file as the one part that also states a `filename`.
fn form_document(fields: &[(&str, &str)]) -> Vec<u8> {
    let mut document = Vec::new();
    for (name, value) in fields {
        document.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        document.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        document.extend_from_slice(value.as_bytes());
        document.extend_from_slice(b"\r\n");
    }
    document.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
    document.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{FILE_NAME}\"\r\n")
            .as_bytes(),
    );
    document.extend_from_slice(b"Content-Type: text/csv\r\n\r\n");
    document.extend_from_slice(FILE_BYTES);
    document.extend_from_slice(b"\r\n");
    document.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    document
}

/// RULE: a form upload's `Object Created` envelope carries `detail.reason` `POST Object` and is
/// published onto the default bus of the BUCKET's own Region — at every address the form is
/// submitted at, including the emulator's own endpoint host, which names no Region at all —
/// while the `PutObject`-scoped rule of that Region and the `POST Object`-scoped rule of
/// another Region's bus receive none of it.
#[test]
fn a_form_uploads_event_reaches_the_rules_of_the_buckets_region() {
    std::thread::Builder::new()
        .name("s3-form-post-region-routing".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The whole chain, on one assembled router.
async fn drive() {
    let emulator = Emulator::new();
    let setup = "the bucket, its rules and its queues";

    // The bucket LIVES in `BUCKET_REGION`, named by the create's own `LocationConstraint`
    // ("specifies the Region where the bucket will be created", `CreateBucketConfiguration`).
    let bucket = "form-post-region-routing";
    let constraint = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\"><LocationConstraint>{BUCKET_REGION}\
         </LocationConstraint></CreateBucketConfiguration>"
    );
    let (created, answered) = emulator
        .s3(
            BUCKET_REGION,
            "PUT",
            &format!("/{bucket}"),
            constraint.as_bytes(),
        )
        .await;
    assert_eq!(
        created, 200,
        "case {setup:?}: creating {bucket} in {BUCKET_REGION} must succeed, got {created} with \
         {answered}"
    );

    // The two reason-scoped rules of the bucket's own Region, and the SENTINEL: the same
    // `POST Object`-scoped rule and queue on the OTHER Region's bus.
    let (post_url, post_queue_arn) = emulator
        .queue(setup, BUCKET_REGION, "region-reason-post")
        .await;
    let (put_url, put_queue_arn) = emulator
        .queue(setup, BUCKET_REGION, "region-reason-put")
        .await;
    let (elsewhere_url, elsewhere_queue_arn) = emulator
        .queue(setup, OTHER_REGION, "region-reason-elsewhere")
        .await;
    for (region, name, reason, queue_arn) in [
        (
            BUCKET_REGION,
            "region-reason-post",
            POST_REASON,
            post_queue_arn.as_str(),
        ),
        (
            BUCKET_REGION,
            "region-reason-put",
            PUT_REASON,
            put_queue_arn.as_str(),
        ),
        (
            OTHER_REGION,
            "region-reason-elsewhere",
            POST_REASON,
            elsewhere_queue_arn.as_str(),
        ),
    ] {
        emulator
            .reason_scoped_rule(setup, region, name, bucket, reason, queue_arn)
            .await;
    }

    // EventBridge delivery enabled on the bucket, and read back: the container's presence IS
    // the state, so the read-back has to report it.
    let document = format!(
        "<NotificationConfiguration xmlns=\"{S3_XMLNS}\">\
         <EventBridgeConfiguration></EventBridgeConfiguration>\
         </NotificationConfiguration>"
    );
    let (configured, answered) = emulator
        .s3(
            BUCKET_REGION,
            "PUT",
            &format!("/{bucket}?notification"),
            document.as_bytes(),
        )
        .await;
    assert_eq!(
        configured, 200,
        "case {setup:?}: enabling EventBridge delivery must succeed, got {configured} with \
         {answered}"
    );
    let (read, reported) = emulator
        .s3(BUCKET_REGION, "GET", &format!("/{bucket}?notification"), b"")
        .await;
    assert_eq!(
        read, 200,
        "case {setup:?}: reading the configuration back must succeed, got {read} with {reported}"
    );
    assert!(
        reported.contains("<EventBridgeConfiguration"),
        "case {setup:?}: the read-back must report EventBridgeConfiguration, got {reported}"
    );

    // The CONTROL, which pins the isolation in the other direction: a `PUT` into the same
    // bucket reaches the `PutObject`-scoped rule of the bucket's Region, and the form-scoped
    // rule receives none of it.
    let control = "a PutObject into the same bucket";
    let put_key = "regions/via-put.bin";
    let (written, answered) = emulator
        .s3(
            BUCKET_REGION,
            "PUT",
            &format!("/{bucket}/{put_key}"),
            FILE_BYTES,
        )
        .await;
    assert_eq!(
        written, 200,
        "case {control:?}: writing {put_key:?} must succeed, got {written} with {answered}"
    );
    let on_put = emulator
        .collect_until(control, BUCKET_REGION, &put_url, put_key)
        .await;
    let envelope = envelope_for(control, &on_put, put_key);
    assert_eq!(
        envelope.pointer("/detail/reason").cloned(),
        Some(json!(PUT_REASON)),
        "case {control:?}: expected the PUT's envelope to name the API that created the object, \
         got {envelope}"
    );
    // That envelope has been published and routed, so at this instant the form-scoped rule of
    // either Region has received nothing.
    for (region, url, which) in [
        (BUCKET_REGION, post_url.as_str(), "of the bucket's Region"),
        (OTHER_REGION, elsewhere_url.as_str(), "of another Region"),
    ] {
        let withheld = emulator.drain(control, region, url).await;
        assert!(
            withheld.is_empty(),
            "case {control:?}: the form-scoped rule {which} must receive nothing a PUT \
             produced, got {withheld:?}"
        );
    }

    // The rows: one form upload per ADDRESS a browser form can be submitted at, each with its
    // own key. The first names neither a Region nor the bucket in its host — the endpoint a
    // client of this emulator really posts to — so the request it makes resolves to no Region
    // of its own at all.
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "the emulator's own endpoint host, which names no Region",
            "regions/via-endpoint.bin",
            "127.0.0.1:9297".to_string(),
            format!("/{bucket}/"),
        ),
        (
            "the path-style regional endpoint",
            "regions/via-path-style.bin",
            format!("s3.{BUCKET_REGION}.amazonaws.com"),
            format!("/{bucket}/"),
        ),
        (
            "the virtual-hosted host naming the bucket",
            "regions/via-virtual-host.bin",
            format!("{bucket}.s3.{BUCKET_REGION}.amazonaws.com"),
            "/".to_string(),
        ),
    ];
    for (case, key, host, path) in rows {
        let (posted, answered) = emulator.post_form(bucket, &host, &path, key).await;
        assert_eq!(
            posted, 201,
            "case {case:?}: the form upload must answer the status the form asked for, got \
             {posted} with {answered}"
        );
        // The object the upload really stored, read back through `HEAD` on the bucket's own
        // regional endpoint — so a served answer cannot be a claim about a write nothing made.
        let (head, _) = emulator
            .s3(BUCKET_REGION, "HEAD", &format!("/{bucket}/{key}"), b"")
            .await;
        assert_eq!(
            head, 200,
            "case {case:?}: the posted object must be readable at {key:?}, got {head}"
        );

        // The envelope reaches the form-scoped rule OF THE BUCKET'S REGION, whatever Region
        // the request that made the upload resolved to.
        let arrived = emulator
            .collect_until(case, BUCKET_REGION, &post_url, key)
            .await;
        let envelope = envelope_for(case, &arrived, key);
        for (pointer, expected) in [
            ("/source", json!(S3_SOURCE)),
            ("/detail-type", json!(OBJECT_CREATED)),
            ("/detail/reason", json!(POST_REASON)),
            ("/detail/bucket/name", json!(bucket)),
            ("/detail/object/key", json!(key)),
        ] {
            let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} of the form upload's envelope to be \
                 {expected}, got {actual} in {envelope}"
            );
        }
        // And neither the `PutObject`-scoped rule of that Region nor the form-scoped rule of
        // ANOTHER Region's bus received it, read at the instant the matching rule has already
        // been delivered to.
        for (region, url, which) in [
            (
                BUCKET_REGION,
                put_url.as_str(),
                "the PutObject-scoped rule of the bucket's Region",
            ),
            (
                OTHER_REGION,
                elsewhere_url.as_str(),
                "the form-scoped rule of another Region",
            ),
        ] {
            let unmatched = emulator.drain(case, region, url).await;
            assert!(
                unmatched
                    .iter()
                    .all(|envelope| envelope.pointer("/detail/object/key") != Some(&json!(key))),
                "case {case:?}: {which} must receive nothing a form upload produced, got \
                 {unmatched:?}"
            );
        }
    }
}
