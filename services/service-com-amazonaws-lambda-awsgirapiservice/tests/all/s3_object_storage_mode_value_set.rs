// SPDX-License-Identifier: CC0-1.0

//! How this service states the VALUE SET of `S3ObjectStorageMode` when a request names a
//! storage mode the type does not admit.
//!
//! RULE: a value outside an enumerated type's set is refused with the modelled
//! `ValidationException` (HTTP 400) naming the rejected value, the member path and the whole
//! set that type admits — and the set is listed in the order AWS states it in, which is
//! neither the order the model declares the enum in nor ascending order. For
//! `S3ObjectStorageMode` (`COPY | REFERENCE` as the model declares it,
//! `smithy_query(query="shape", shape="S3ObjectStorageMode")`) that order is
//! `[REFERENCE, COPY]`, and the order is a property of the enum SHAPE: every member targeting
//! it is stated alike, whichever operation carries it.
//!
//! The rows differ along what the rule generalises over: WHICH member carries the mode — the
//! `Code` of a function create, the top-level member of a code update, the `Content` of a layer
//! publish, each of which the model declares `S3ObjectStorageMode` on
//! (`smithy_query(query="shape", shape="FunctionCode,LayerVersionContentInput")` and
//! `smithy_query(query="operation", operation="UpdateFunctionCode")`) — and WHICH value is
//! rejected (another word for the same idea, a declared value in the wrong case, one carrying
//! trailing space, a prefix of a declared one, the empty value). The two values the type does
//! admit are the control: the rule states no clause about them, whatever else the request is
//! answered.
//!
//! Every row drives a real request through the production router, so a refused row proves
//! nothing was written and a control row proves this rule let the request through.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{package_bytes, zip_file, ROLE};

/// Where `CreateFunction` and `UpdateFunctionCode` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`,
/// which is what routes a request here. Nothing in it is verified: the harness turns request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The runtime every function below is created with, and the handler it names.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The modelled error a value outside an enumerated type's set is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The order AWS lists `S3ObjectStorageMode`'s value set in.
const STATED_SET: &str = "[REFERENCE, COPY]";

/// The whole refusal a storage mode outside the type's set is answered with: the envelope, the
/// rejected value as the request sent it, the member path in the lowerCamel spelling the wire
/// uses, and the set in the order AWS states it.
fn enum_refusal(value: &str, member_path: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: Member must satisfy enum value set: {STATED_SET}"
    )
}

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    /// The body as JSON, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "expected a JSON body, got {error}: {}",
                String::from_utf8_lossy(&self.body)
            )
        })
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
            .or_else(|| {
                self.headers
                    .get("x-amzn-errortype")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string)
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

    /// The body text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one JSON request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// WHICH member of WHICH operation carries the storage mode a row states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carrier {
    /// `CreateFunction`'s `Code`.
    FunctionCode,
    /// `UpdateFunctionCode`'s own top-level member.
    CodeUpdate,
    /// `PublishLayerVersion`'s `Content`.
    LayerContent,
}

impl Carrier {
    /// The member path the clause names for this carrier, in the lowerCamel spelling the wire
    /// uses for it.
    fn member_path(self) -> &'static str {
        match self {
            Self::FunctionCode => "code.s3ObjectStorageMode",
            Self::CodeUpdate => "s3ObjectStorageMode",
            Self::LayerContent => "content.s3ObjectStorageMode",
        }
    }
}

/// One request naming `mode` as the storage mode of `carrier`, against resources named after
/// `name`.
async fn stating(
    router: &MultiServiceRouter,
    carrier: Carrier,
    name: &str,
    mode: &str,
) -> Answer {
    let archive = zip_file(&package_bytes(64));
    match carrier {
        Carrier::FunctionCode => {
            call(
                router,
                "POST",
                FUNCTIONS_URI,
                &json!({
                    "FunctionName": name,
                    "Role": ROLE,
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Code": { "ZipFile": archive, "S3ObjectStorageMode": mode },
                }),
            )
            .await
        }
        Carrier::CodeUpdate => {
            call(
                router,
                "PUT",
                &format!("{FUNCTIONS_URI}/{name}/code"),
                &json!({ "ZipFile": archive, "S3ObjectStorageMode": mode }),
            )
            .await
        }
        Carrier::LayerContent => {
            call(
                router,
                "POST",
                &format!("{LAYERS_URI}/{name}/versions"),
                &json!({ "Content": { "ZipFile": archive, "S3ObjectStorageMode": mode } }),
            )
            .await
        }
    }
}

/// A function the code update of a row can be made against, named after the row.
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction {name:?} answered {} {}",
        created.status,
        created.text()
    );
}

/// RULE: a storage mode outside `S3ObjectStorageMode`'s value set is refused with the whole set
/// in the order AWS states it, wherever the member is carried; the two values the type admits
/// are accepted there.
#[tokio::test]
async fn a_storage_mode_outside_the_set_is_refused_with_awss_own_ordering() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // (case, the value the request states, whether the type admits it)
    let values: &[(&str, &str, bool)] = &[
        ("another word for the same idea", "MOVE", false),
        ("a declared value in the wrong case", "Copy", false),
        ("a declared value carrying trailing space", "COPY ", false),
        ("a prefix of a declared value", "REF", false),
        ("a declared value with another appended", "COPYREFERENCE", false),
        ("the empty value", "", false),
        ("the mode that uploads a copy", "COPY", true),
        ("the mode that leaves the archive where it is", "REFERENCE", true),
    ];
    let carriers: &[(&str, Carrier)] = &[
        ("a function create's code", Carrier::FunctionCode),
        ("a code update", Carrier::CodeUpdate),
        ("a layer publish's content", Carrier::LayerContent),
    ];

    for (carrier_case, carrier) in carriers {
        for (index, (value_case, mode, admitted)) in values.iter().enumerate() {
            let case = format!("{carrier_case}, {value_case}");
            // One resource per row, named after it, so no row depends on another's writes.
            let name = format!("storage-mode-{}-{index}", match carrier {
                Carrier::FunctionCode => "create",
                Carrier::CodeUpdate => "update",
                Carrier::LayerContent => "layer",
            });
            if *carrier == Carrier::CodeUpdate {
                given_function(&router, &case, &name).await;
            }

            let answer = stating(&router, *carrier, &name, mode).await;

            if *admitted {
                // A value the type admits is not refused BY THIS RULE: whatever else the
                // request goes on to be answered, no clause about this member's value set is
                // stated for it. (Each row here uploads the archive inline, which is a
                // different rule's refusal — `create_function.rs`'s — and not this one's.)
                assert_ne!(
                    answer.error_code(),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: a value the type admits must not be refused as one outside \
                     its set, got {} {}",
                    answer.status,
                    answer.text()
                );
                assert!(
                    !answer.message().contains("enum value set"),
                    "case {case:?}: a value the type admits must earn no clause about that set, \
                     got {:?}",
                    answer.message()
                );
                continue;
            }

            assert_eq!(
                answer.status,
                400,
                "case {case:?}: expected HTTP 400, got {} {}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.error_code(),
                VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {}",
                answer.error_code()
            );
            let expected = enum_refusal(mode, carrier.member_path());
            let message = answer.message();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
