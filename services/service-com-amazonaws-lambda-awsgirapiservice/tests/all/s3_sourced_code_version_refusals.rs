// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a write that stores a package from an Amazon S3 LOCATION reports
//! when the location's `S3ObjectVersion` is no version id at all — Lambda and Amazon S3 on ONE
//! engine, so the read Lambda makes of the location is a read of the bucket a client wrote.
//!
//! RULE: Lambda FOLLOWS a .zip package's Amazon S3 location, and what Amazon S3 ANSWERED about
//! that read is what the write reports: a location Amazon S3 would not serve is refused
//! `400 InvalidParameterValueException` relaying the Amazon S3 API the read was made with, the
//! code Amazon S3 classified the refusal under and the sentence it worded it with, and nothing
//! is stored. So the CLASS of the answer follows the class of the condition Amazon S3 hit: a
//! `versionId` that is no version id of any object — one at or past the published ceiling on a
//! version id, which S3 answers `InvalidArgument` / `Invalid version id specified` for — is
//! relayed as the malformed ARGUMENT it is, where a well-formed token the bucket holds no
//! version for is relayed as the absent version (`NoSuchVersion`).
//!
//! The rows differ along what the rule generalises over: WHICH write stores the package (a
//! function's code update, a layer version's publish, each of which carries its own Amazon S3
//! location member) and WHICH Amazon S3 condition the location hits (a token at the published
//! ceiling, a token of the width Amazon S3 issues, and a token between the two — the last two
//! naming no stored version). The ceiling is the widest token a location can state at all: a
//! value past it breaks the member's own `@length` and is the modelled `ValidationException`
//! before any read is made (`smithy_query(query="shape", shape="FunctionCode")` reports
//! `S3ObjectVersion` with `length 1..1024`), which is another rule's refusal and not this
//! one's. Each row asserts the whole sentence, and that the write stored nothing.
//!
//! What the message is BUILT from is `state::s3_source`'s; this suite is about the condition a
//! location's version id reaches and the answer the write relays for it.

use std::io::Write as _;
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{make_update_due, ROLE};
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction`, `UpdateFunctionCode` and `GetFunction` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` and `ListLayerVersions` are bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// The Region every call below is made in, which is the Region the package is written in and
/// so the Region the bucket has to be in.
const REGION: &str = "us-east-1";

/// The runtime the function is created with, and the handler its package exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The bucket both writes read their location out of, and the key the archive sits at.
const BUCKET: &str = "code-source";
/// See [`BUCKET`].
const OBJECT_KEY: &str = "package.zip";

/// The modelled error a write that followed a location Amazon S3 would not serve is refused
/// with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The Amazon S3 API a read of a location that PINS a version performs, which the refusal
/// names ("To retrieve a specific version, you must […] use the versionId subresource",
/// `GetObject`).
const VERSIONED_READ_CALL: &str = "GetObjectVersion";

/// The WIDTH the published ceiling on a version id states: "Version IDs are […] no more than
/// 1,024 bytes long" (Amazon S3 User Guide, *Using versioning in S3 buckets*). A token has to
/// be SHORTER than it, so the ceiling itself is over it.
const VERSION_ID_WIDTH_CEILING: usize = 1_024;

/// How wide a version id Amazon S3 issues is, which is the shortest a token may be: the width
/// of the opaque token S3's own published example carries
/// (`3HL4kqtJlcpXroDTDmJ_RGrmHJ1PyFCY`).
const ISSUED_VERSION_ID_CHARS: usize = 32;

/// What a dispatched request answered.
struct Answer {
    status: u16,
    body: bytes::Bytes,
}

impl Answer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The wire error class of an error response.
    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .map(|value| {
                value
                    .rsplit_once('#')
                    .map_or(value, |(_, name)| name)
                    .to_string()
            })
            .unwrap_or_default()
    }

    /// The `message` of a wire error, however the protocol spells the member.
    fn message(&self) -> String {
        let body = self.json();
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// Lambda and Amazon S3 on ONE engine: the location a write follows is a location of this
/// emulator's own object store — the shape `core/router/src/lib.rs` mounts them in.
fn emulator(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(engine),
    ));
    router
}

/// A SigV4 credential scope naming `signing_name`. Nothing in it is verified: the harness turns
/// request authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// One Lambda call, over its own restJson1 routes.
async fn lambda(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the request body serializes")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("lambda"))
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// One PATH-STYLE Amazon S3 request, which is how the emulated object store is addressed.
async fn s3(router: &MultiServiceRouter, method: &str, uri: &str, body: Vec<u8>) -> Answer {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host.clone())
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// A bucket of this account holding one real .zip archive at [`OBJECT_KEY`], so every row below
/// fails on the VERSION its location pins and not on the bucket or the key.
async fn given_bucket_holding_an_archive(router: &MultiServiceRouter) {
    let created = s3(router, "PUT", &format!("/{BUCKET}"), Vec::new()).await;
    assert_eq!(
        created.status,
        200,
        "CreateBucket {BUCKET:?} answered {} {}",
        created.status,
        created.text()
    );
    let archive = package("def lambda_handler(event, context):\n    return {}\n");
    let written = s3(
        router,
        "PUT",
        &format!("/{BUCKET}/{OBJECT_KEY}"),
        archive,
    )
    .await;
    assert_eq!(
        written.status,
        200,
        "PutObject {OBJECT_KEY:?} answered {} {}",
        written.status,
        written.text()
    );
}

/// A function whose code is an inline archive, so a refused update has something to leave
/// alone; answers the `CodeSha256` the create reported for it.
async fn given_function(router: &MultiServiceRouter, name: &str) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(b"def lambda_handler(event, context):\n    return {'held': True}\n")
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    let created = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(buffer.into_inner()),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} answered {} {}",
        created.status,
        created.text()
    );
    created
        .json()
        .get("CodeSha256")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateFunction must report a CodeSha256, got {}", created.text()))
        .to_string()
}

/// Bring the provisioning the create owes FORWARD, so the next write is made against a
/// function that has settled rather than this suite sleeping through the window.
fn settled(engine: &Arc<engine::InMemoryEngine>) {
    make_update_due(engine);
}

/// The `CodeSha256` a read of the function reports right now.
async fn held_code_sha256(router: &MultiServiceRouter, name: &str) -> String {
    let read = lambda(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "GetFunction {name:?} answered {} {}",
        read.status,
        read.text()
    );
    read.json()
        .pointer("/Configuration/CodeSha256")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("GetFunction must report a CodeSha256, got {}", read.text()))
        .to_string()
}

/// How many versions the layer `name` holds right now.
async fn held_layer_versions(router: &MultiServiceRouter, name: &str) -> usize {
    let listed = lambda(
        router,
        "GET",
        &format!("{LAYERS_URI}/{name}/versions"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        listed.status,
        200,
        "ListLayerVersions {name:?} answered {} {}",
        listed.status,
        listed.text()
    );
    listed
        .json()
        .get("LayerVersions")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// WHICH write stores the package a row's location names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    /// `UpdateFunctionCode`, whose location members are its own.
    FunctionCode,
    /// `PublishLayerVersion`, whose location is its `Content`.
    LayerContent,
}

/// The whole sentence a write that followed a location Amazon S3 refused is answered with.
fn relayed(code: &str, message: &str) -> String {
    format!(
        "Error occurred while {VERSIONED_READ_CALL}. S3 Error Code: {code}. S3 Error Message: \
         {message}"
    )
}

/// RULE: the write relays the condition Amazon S3 answered about the location it followed, so a
/// version id that is no version id is the malformed argument and a well-formed one naming
/// nothing is the absent version — and nothing is stored either way.
#[tokio::test]
async fn a_code_location_relays_the_condition_amazon_s3_answered_for_its_version() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    given_bucket_holding_an_archive(&router).await;
    let function = "s3-sourced-code";
    let created_sha = given_function(&router, function).await;
    let layer = "s3-sourced-layer";

    // (case, the version id the location pins, the Amazon S3 error code the write relays, the
    // sentence Amazon S3 worded it with)
    let conditions: Vec<(String, String, &str, &str)> = vec![
        (
            "a token at the published ceiling".to_string(),
            "v".repeat(VERSION_ID_WIDTH_CEILING),
            "InvalidArgument",
            "Invalid version id specified",
        ),
        (
            "a token of the width Amazon S3 issues, naming no stored version".to_string(),
            "v".repeat(ISSUED_VERSION_ID_CHARS),
            "NoSuchVersion",
            "The specified version does not exist.",
        ),
        (
            "a token between the published widths, naming no stored version".to_string(),
            "v".repeat(VERSION_ID_WIDTH_CEILING / 2),
            "NoSuchVersion",
            "The specified version does not exist.",
        ),
    ];

    for write in [Write::FunctionCode, Write::LayerContent] {
        for (condition, version_id, code, message) in &conditions {
            let case = format!("{write:?}, {condition}");
            settled(&engine);
            let answer = match write {
                Write::FunctionCode => {
                    lambda(
                        &router,
                        "PUT",
                        &format!("{FUNCTIONS_URI}/{function}/code"),
                        &json!({
                            "S3Bucket": BUCKET,
                            "S3Key": OBJECT_KEY,
                            "S3ObjectVersion": version_id,
                        }),
                    )
                    .await
                }
                Write::LayerContent => {
                    lambda(
                        &router,
                        "POST",
                        &format!("{LAYERS_URI}/{layer}/versions"),
                        &json!({
                            "Content": {
                                "S3Bucket": BUCKET,
                                "S3Key": OBJECT_KEY,
                                "S3ObjectVersion": version_id,
                            },
                        }),
                    )
                    .await
                }
            };
            assert_eq!(
                answer.status,
                400,
                "case {case:?}: expected HTTP 400, got {} {}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.error_code(),
                INVALID_PARAMETER_VALUE,
                "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {} {}",
                answer.error_code(),
                answer.text()
            );
            let expected = relayed(code, message);
            let said = answer.message();
            assert_eq!(
                said, expected,
                "case {case:?}: expected {expected:?}, got {said:?}"
            );
        }
    }

    // Nothing was stored by any of the refused writes: the function still serves the code the
    // create stored, and the layer holds no version at all.
    settled(&engine);
    let held = held_code_sha256(&router, function).await;
    assert_eq!(
        held, created_sha,
        "a refused code update must leave the stored package alone: expected \
         {created_sha:?}, got {held:?}"
    );
    let versions = held_layer_versions(&router, layer).await;
    assert_eq!(
        versions, 0,
        "a refused layer publish must mint no version, got {versions}"
    );
}
