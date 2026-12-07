// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the invocation RECORD an asynchronous event earns when the
//! destination its configuration names is an Amazon S3 BUCKET — Lambda and Amazon S3 on ONE
//! engine, so the object the delivery wrote is listed and read off the bucket where a client
//! reads it.
//!
//! RULE: a destination is a resource Lambda writes to with THAT SERVICE's own write, so the
//! invocation record of a completed asynchronous event — "a destination for events after they
//! have been sent to a function for processing", whose `OnFailure` is "the destination
//! configuration for failed invocations" (the one slot a bucket is admitted in: "S3 buckets
//! are supported only for on-failure destinations") — reaches a BUCKET destination as one
//! OBJECT of it. An S3 bucket's ARN names the bucket in its resource field and anything after
//! a `/` is a key prefix inside it, so the object appears under exactly that prefix, keyed
//! below it by the published layout for these records —
//! `aws/lambda/async/<function name>/YYYY/MM/DD/…` — and its body is the same invocation
//! record every other destination kind is handed. The slot decides WHICH completion is written
//! there, so an event whose handler returned leaves nothing at a failure destination.
//!
//! The rows differ along what the rule generalises over: how the destination ARN states the
//! place inside the bucket (the bucket alone, a one-segment prefix, a nested prefix spelled
//! with a trailing separator) and what the handler did with the event.
//!
//! Every verdict is a consequence of the handler having been invoked: whether the record is
//! owed at all is decided by what the run did with the event, inside the handler.
//!
//! Nothing here waits a span of its own: every wait looks again until what it waits for is
//! there or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    AsyncInvocationOutcome, ComAmazonawsLambdaAwsgirapiserviceState,
};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::make_activation_due;
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PutFunctionEventInvokeConfig` is bound.
const EVENT_INVOKE_CONFIG_URI: &str = "/2019-09-25/functions";

/// The Region every call below is made in.
const REGION: &str = "us-east-1";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern. No IAM is
/// mounted here, so nothing is known about it and nothing is refused for it.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime every function below is created with, and the handler its package exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The request header `Invoke$InvocationType` is bound to, and the value that queues the event
/// instead of waiting for the run.
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";
/// See [`INVOCATION_TYPE_HEADER`].
const EVENT_TYPE: &str = "Event";

/// The values the invocation record carries on the WIRE, written out here rather than imported
/// from the emulator so a change to either side of them fails a row.
///
/// Source: AWS's published invocation record for an asynchronous invocation — the condition it
/// reports for an event whose attempts are spent, and the `FunctionError` an invocation whose
/// handler raised answers.
const CONDITION_RETRIES_EXHAUSTED: &str = "RetriesExhausted";
/// See [`CONDITION_RETRIES_EXHAUSTED`].
const FUNCTION_ERROR_UNHANDLED: &str = "Unhandled";

/// The fixed path the key of such an object begins with, below whatever prefix the
/// destination's own ARN states.
const RECORD_KEY_ROOT: &str = "aws/lambda/async";

/// The media type a JSON document is stored under, which Amazon S3 reports back on a read of
/// the object the record was written as.
const JSON_MEDIA_TYPE: &str = "application/json";

/// How long a row waits for work the CLOCK owes: the attempt the event has, and the record
/// that follows it.
///
/// A ceiling on PATIENCE, never a span anything counts on: every wait below looks again until
/// what it waits for is there or this deadline passes.
const BUDGET: Duration = Duration::from_secs(120);

/// How long between two looks while waiting.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long a row keeps looking at a destination that is owed NOTHING before it accepts that
/// nothing was written there.
///
/// Generous on purpose: it is far longer than a delivery that WAS owed takes on any host — the
/// failing row's own record has already arrived by the time this window opens.
const QUIET_WINDOW: Duration = Duration::from_secs(3);

/// What the handler does with the event a row queues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ran {
    /// It raises, so the event's attempts are spent and the event FAILED.
    Raised,
    /// It returns, so the event is a success and a failure destination is owed nothing.
    Returned,
}

impl Ran {
    /// The handler source of a function whose run ends this way.
    fn source(self) -> &'static str {
        match self {
            Self::Raised => {
                "def lambda_handler(event, context):\n    \
                     raise RuntimeError('the handler refused this event')\n"
            }
            Self::Returned => {
                "def lambda_handler(event, context):\n    return {'handled': event}\n"
            }
        }
    }

    /// What the queue entry of such an event settles as.
    fn outcome(self) -> AsyncInvocationOutcome {
        AsyncInvocationOutcome::Delivered {
            function_error: match self {
                Self::Raised => Some(FUNCTION_ERROR_UNHANDLED.to_string()),
                Self::Returned => None,
            },
        }
    }
}

/// One row: the function it drives, what its handler does with the event, what its destination
/// ARN carries after the bucket name and the prefix a caller then LISTS to find the record.
struct Row {
    case: &'static str,
    /// A name no other row uses, for every resource the row creates.
    function: &'static str,
    ran: Ran,
    /// What the destination ARN carries after the bucket name, exactly as a caller spells it:
    /// the empty string for an ARN naming the bucket alone.
    stated_prefix: &'static str,
    /// Whether a record is owed at that destination at all.
    expects_record: bool,
}

impl Row {
    /// The bucket this row's destination names.
    fn bucket(&self) -> String {
        format!("sink-{}", self.function)
    }

    /// The destination ARN this row's configuration is written with: an Amazon S3 bucket ARN,
    /// which names no Region and no account, with whatever the row states inside the bucket
    /// after it.
    fn destination(&self) -> String {
        format!("arn:aws:s3:::{}{}", self.bucket(), self.stated_prefix)
    }

    /// The prefix a client lists to find this row's record: the place the ARN states, then the
    /// path Lambda's own records sit under, then the function the records are of.
    fn listed_prefix(&self) -> String {
        let stated: Vec<&str> = self
            .stated_prefix
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect();
        let inside = if stated.is_empty() {
            String::new()
        } else {
            format!("{}/", stated.join("/"))
        };
        format!("{inside}{RECORD_KEY_ROOT}/{}/", self.function)
    }

}

/// Lambda and Amazon S3 on ONE engine: the bucket the record is written to is a bucket of this
/// emulator — the shape `core/router/src/lib.rs` mounts them in.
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

/// What a dispatched request answered.
struct Answer {
    status: u16,
    body: String,
    media_type: Option<String>,
}

/// One Lambda call, over its own restJson1 routes.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &Value,
    headers: &[(&str, &str)],
) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the request body serializes")
    };
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("lambda"));
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(
            builder
                .body(bytes::Bytes::from(payload))
                .expect("a well-formed request"),
        )
        .await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
        media_type: None,
    }
}

/// One PATH-STYLE Amazon S3 request, which is how the emulated object store is addressed (its
/// operations are bound under a `{Bucket}` path label).
async fn s3(router: &MultiServiceRouter, method: &str, uri: &str, body: &str) -> Answer {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host.clone())
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
        media_type: parts
            .headers
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
    }
}

/// A bucket of this account, created through Amazon S3's own `CreateBucket`.
async fn given_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let answered = s3(router, "PUT", &format!("/{bucket}"), "").await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: CreateBucket {bucket:?} answered {} {}",
        answered.status, answered.body
    );
}

/// The text every `<name>` element of an XML document carries, in the order they appear.
fn elements(document: &str, name: &str) -> Vec<String> {
    let opening = format!("<{name}>");
    let closing = format!("</{name}>");
    let mut found = Vec::new();
    let mut rest = document;
    while let Some(from) = rest.find(&opening) {
        let rest_of = &rest[from + opening.len()..];
        let Some(to) = rest_of.find(&closing) else {
            break;
        };
        found.push(rest_of[..to].to_string());
        rest = &rest_of[to + closing.len()..];
    }
    found
}

/// Every key the bucket holds under `prefix` right now, as `ListObjectsV2` reports them.
async fn listed_keys(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    prefix: &str,
) -> Vec<String> {
    let answered = s3(
        router,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={prefix}"),
        "",
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: ListObjectsV2 of {bucket:?} under {prefix:?} answered {} {}",
        answered.status, answered.body
    );
    elements(&answered.body, "Key")
}

/// A function whose package RUNS the handler the row's outcome names, brought to `Active`.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) {
    let created = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": row.function,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 10,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(row.ran.source())),
            },
        }),
        &[],
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateFunction {name:?} answered {} {}",
        created.status,
        created.body,
        case = row.case,
        name = row.function
    );
    make_activation_due(engine);
}

/// `PutFunctionEventInvokeConfig` on the function's unpublished version: no retries, and the
/// bucket its failed invocations' records go to.
async fn given_event_invoke_config(router: &MultiServiceRouter, row: &Row) {
    let answered = lambda(
        router,
        "PUT",
        &format!(
            "{EVENT_INVOKE_CONFIG_URI}/{}/event-invoke-config",
            row.function
        ),
        &json!({
            "MaximumRetryAttempts": 0,
            "DestinationConfig": { "OnFailure": { "Destination": row.destination() } },
        }),
        &[],
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: PutFunctionEventInvokeConfig answered {} {}",
        answered.status,
        answered.body,
        case = row.case
    );
}

/// Queue one event for the row's function, which the accepting call answers `202` for.
async fn invoked_asynchronously(router: &MultiServiceRouter, row: &Row, event: &Value) {
    let answered = lambda(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{}/invocations", row.function),
        event,
        &[(INVOCATION_TYPE_HEADER, EVENT_TYPE)],
    )
    .await;
    assert_eq!(
        answered.status, 202,
        "case {case:?}: an asynchronous Invoke answered {} {}",
        answered.status,
        answered.body,
        case = row.case
    );
}

/// Wait until every event accepted for the row's function has SETTLED and answer what each one
/// came to.
async fn settled(
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
) -> Vec<AsyncInvocationOutcome> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let entries: Vec<AsyncInvocationOutcome> = {
            let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
            let store = state.lock();
            store
                .functions
                .get(row.function)
                .map(|held| {
                    held.async_invocations
                        .iter()
                        .map(|entry| entry.outcome.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        let waiting = entries.iter().any(|outcome| {
            matches!(
                outcome,
                AsyncInvocationOutcome::Queued | AsyncInvocationOutcome::Delivering
            )
        });
        if !entries.is_empty() && !waiting {
            return entries;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: every event accepted for {name:?} must settle within {BUDGET:?}, \
             got {entries:?}",
            case = row.case,
            name = row.function
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The keys the row's destination holds once there is at least one, looked for again until they
/// are there or the patience above runs out.
async fn awaited_keys(router: &MultiServiceRouter, row: &Row) -> Vec<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = listed_keys(router, row.case, &row.bucket(), &row.listed_prefix()).await;
        if !held.is_empty() {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected one invocation record under {prefix:?} of {bucket:?} \
             within {BUDGET:?}, got none",
            case = row.case,
            prefix = row.listed_prefix(),
            bucket = row.bucket()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Keep looking at the row's destination until [`QUIET_WINDOW`] has passed, failing the moment
/// anything is written there at all.
async fn stayed_empty(router: &MultiServiceRouter, row: &Row) {
    let deadline = Instant::now() + QUIET_WINDOW;
    while Instant::now() < deadline {
        let held = listed_keys(router, row.case, &row.bucket(), "").await;
        assert!(
            held.is_empty(),
            "case {case:?}: expected nothing in {bucket:?}, got {held:?}",
            case = row.case,
            bucket = row.bucket()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the invocation record of a completed asynchronous event reaches a BUCKET destination
/// as one object of it, under the prefix the destination names and keyed by the published
/// layout — and an event the slot is not about leaves nothing there.
#[tokio::test]
async fn an_asynchronous_invocation_record_reaches_its_bucket_destination_as_one_object() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    let rows: &[Row] = &[
        Row {
            case: "a destination naming the bucket alone",
            function: "async-bucket-root",
            ran: Ran::Raised,
            stated_prefix: "",
            expects_record: true,
        },
        Row {
            case: "a destination naming a prefix inside the bucket",
            function: "async-bucket-prefix",
            ran: Ran::Raised,
            stated_prefix: "/records",
            expects_record: true,
        },
        Row {
            case: "a destination naming a nested prefix with a trailing separator",
            function: "async-bucket-nested",
            ran: Ran::Raised,
            stated_prefix: "/records/failed/",
            expects_record: true,
        },
        Row {
            case: "an event the handler returned for",
            function: "async-bucket-quiet",
            ran: Ran::Returned,
            stated_prefix: "",
            expects_record: false,
        },
    ];

    // Every row is wired and its event queued first, so the runs happen alongside one another
    // rather than one suite-length wait per row.
    for row in rows {
        given_bucket(&router, row.case, &row.bucket()).await;
        given_function(&router, &engine, row).await;
        given_event_invoke_config(&router, row).await;
        invoked_asynchronously(&router, row, &json!({ "probe": row.function })).await;
    }

    for row in rows {
        let case = row.case;
        let outcomes = settled(&engine, row).await;
        assert_eq!(
            outcomes,
            vec![row.ran.outcome()],
            "case {case:?}: expected the one accepted event to have been delivered to the \
             function and its handler to have ended as the row states, got {outcomes:?}"
        );

        if !row.expects_record {
            stayed_empty(&router, row).await;
            continue;
        }

        let keys = awaited_keys(&router, row).await;
        assert_eq!(
            keys.len(),
            1,
            "case {case:?}: expected exactly one invocation record, got {keys:?}"
        );
        let key = &keys[0];
        let prefix = row.listed_prefix();
        assert!(
            key.starts_with(&prefix),
            "case {case:?}: expected a key under {prefix:?}, got {key:?}"
        );
        // The segments below the function are the date path and the second the record was
        // made at, each ending in an id of the object's own — so the key is one write's.
        let below: Vec<&str> = key[prefix.len()..].split('/').collect();
        assert_eq!(
            below.len(),
            4,
            "case {case:?}: expected the published layout YYYY/MM/DD/<record> below \
             {prefix:?}, got {key:?}"
        );
        assert!(
            below[3].len() > "YYYY-MM-DDTHH.MM.SS-".len(),
            "case {case:?}: the last segment names the second and an id of its own, got {key:?}"
        );

        let read = s3(&router, "GET", &format!("/{}/{key}", row.bucket()), "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetObject {key:?} answered {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.media_type.as_deref(),
            Some(JSON_MEDIA_TYPE),
            "case {case:?}: the record is a JSON document, got {:?}",
            read.media_type
        );
        let record: Value = serde_json::from_str(&read.body).unwrap_or_else(|error| {
            panic!("case {case:?}: the object holds no record document: {error}: {}", read.body)
        });
        // (the member the record carries, the value it must carry)
        let stated: &[(&str, Value)] = &[
            (
                "/requestContext/functionArn",
                json!(format!(
                    "arn:aws:lambda:{REGION}:{ACCOUNT}:function:{}:$LATEST",
                    row.function
                )),
            ),
            ("/requestContext/condition", json!(CONDITION_RETRIES_EXHAUSTED)),
            ("/requestContext/approximateInvokeCount", json!(1)),
            ("/requestPayload", json!({ "probe": row.function })),
        ];
        for (pointer, expected) in stated {
            let held = record.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                held, *expected,
                "case {case:?}: expected {pointer} to be {expected}, got {held} in {record}"
            );
        }
        assert!(
            record
                .pointer("/requestContext/requestId")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty()),
            "case {case:?}: the record must name the invocation's request id, got {record}"
        );
        let function_error = record
            .pointer("/responseContext/functionError")
            .and_then(Value::as_str);
        match row.ran {
            Ran::Raised => assert_eq!(
                function_error,
                Some(FUNCTION_ERROR_UNHANDLED),
                "case {case:?}: a failed event's record names the function error, got {record}"
            ),
            Ran::Returned => assert_eq!(
                function_error, None,
                "case {case:?}: a successful event's record names no function error, got \
                 {record}"
            ),
        }
    }
}
