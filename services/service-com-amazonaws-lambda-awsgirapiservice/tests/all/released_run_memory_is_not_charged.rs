// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH memory a run's `MemorySize` bounds: the memory the handler still
//! HOLDS, and never the total it has allocated and given back over its life.
//!
//! The rule under test: `MemorySize` is "the amount of memory available to the function at
//! runtime" (`smithy_query(query="shape", shape="MemorySize")`: `@range(min: 128, max: 32768)`),
//! so it is a ceiling on what one run holds AT AN INSTANT. A handler that streams a payload
//! through a few buffers it keeps giving back — which is what every library that moves bytes in
//! chunks does, the AWS SDK's managed transfers among them ([`crate::handler_sdk_managed_transfer`]
//! drives one end to end) — therefore runs to completion however many times the total it moved
//! exceeds that ceiling, and only a run still holding more than its function configures is ended
//! and reported as the platform's out-of-memory failure.
//!
//! Both halves are read, because together they are the rule: a run that gives each block back as
//! it goes is answered by its handler, and a run that KEEPS its blocks past the ceiling is
//! answered `Runtime.OutOfMemory`.
//!
//! The rows differ along what the rule generalises over: the size of the block the handler takes,
//! how many of them it holds at one instant (one, four, sixteen), whether the blocks are all of
//! one size or each longer than the last, and how many it moves in all — so, the total it
//! allocated and released, from one and a half to four times the ceiling — and the `MemorySize`
//! that ceiling comes from. The recorded transfer's own chunk size is one row's block, not this
//! table's subject.

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::python_frame_source_lines::poll_until_active;
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`.
/// Nothing in it is verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The module the handler of every package below lives in.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The header `Invoke$FunctionError` is bound to.
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";

/// The `FunctionError` an invocation whose run failed reports (`Invoke$FunctionError`).
const FUNCTION_ERROR_UNHANDLED: &str = "Unhandled";

/// The `errorType` the platform reports for a run it ended at its function's memory ceiling.
const RUNTIME_OUT_OF_MEMORY: &str = "Runtime.OutOfMemory";

/// The `Timeout` every function here carries, in seconds.
///
/// Generous, and well inside the range the model allows the member
/// (`smithy_query(query="shape", shape="Timeout")`: `@range(min: 1, max: 5400)`): every row is
/// about which memory a bound counts and never about how fast this host runs, and the suites of
/// this target share the emulator's run slots — so a run may sit mid-flight while another suite
/// holds the CPU without any row being answered by a deadline.
const FUNCTION_TIMEOUT_SECONDS: u32 = 120;

/// One mebibyte, the unit the rows state their blocks in.
const MEBIBYTE: u64 = 1024 * 1024;

/// The smallest `MemorySize` the model allows, and a larger one, so the ceiling a row is judged
/// against varies with the row.
const SMALLEST_MEMORY_SIZE_MB: u32 = 128;
/// See [`SMALLEST_MEMORY_SIZE_MB`].
const LARGER_MEMORY_SIZE_MB: u32 = 256;

/// A handler that moves `rounds` blocks through a RING of `held` buffers, each block
/// `block_bytes` long plus `growth` for every block before it: a block is released as soon as
/// the ring comes round to its slot, so what the handler holds at an instant is the ring and
/// what it has moved is the sum of every block it took.
///
/// The growth is what makes a row's blocks DIFFERENT sizes, so nothing about the rule rests on
/// a run reusing one buffer of one size.
const MOVES_BLOCKS_THROUGH_A_RING: &str = "def lambda_handler(event, context):\n    \
     block = int(event['block_bytes'])\n    \
     rounds = int(event['rounds'])\n    \
     held = int(event['held'])\n    \
     growth = int(event['growth'])\n    \
     ring = [None] * held\n    \
     moved = 0\n    \
     for index in range(rounds):\n        \
         chunk = bytearray(block + index * growth)\n        \
         chunk[0] = 1\n        \
         moved += len(chunk)\n        \
         ring[index % held] = chunk\n        \
         del chunk\n    \
     return {'moved': moved}\n";

/// A handler that takes the same blocks and KEEPS every one of them, so what it holds grows
/// until its function's own `MemorySize` ends the run.
const KEEPS_EVERY_BLOCK: &str = "def lambda_handler(event, context):\n    \
     block = int(event['block_bytes'])\n    \
     kept = []\n    \
     while True:\n        \
         kept.append(bytearray(block))\n";

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// Create a function whose code is `source` and whose `MemorySize` is `memory_size` MB, and wait
/// out the provisioning window the create documents by POLLING for the `Active` state it owes
/// ([`poll_until_active`]), so no row waits a fixed time.
async fn create_function(router: &MultiServiceRouter, name: &str, source: &str, memory_size: u32) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "MemorySize": memory_size,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(source)),
            },
        }))
        .expect("the create body serializes"),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must succeed, got {} {}",
        created.status,
        created.text()
    );
    poll_until_active(router, name).await;
}
/// `Invoke` on `name`, asking its handler for the blocks `row` describes.
async fn invoke(router: &MultiServiceRouter, name: &str, row: &Row) -> Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        &serde_json::to_vec(&json!({
            "block_bytes": row.block_mib * MEBIBYTE,
            "rounds": row.rounds,
            "held": row.held,
            "growth": row.growth,
        }))
        .expect("the event serializes"),
    )
    .await
}

/// One row: the case, the `MemorySize` the run is judged against, the block the handler takes,
/// how many blocks it takes in all, how many of them it holds at one instant, and how much
/// larger each block is than the one before it.
struct Row {
    case: &'static str,
    memory_size_mb: u32,
    block_mib: u64,
    rounds: u64,
    held: u64,
    growth: u64,
}

impl Row {
    /// The bytes the handler of this row moves in all: `rounds` blocks, each `growth` longer
    /// than the one before it.
    fn moved(&self) -> u64 {
        self.rounds * self.block_mib * MEBIBYTE
            + self.growth * self.rounds * self.rounds.saturating_sub(1) / 2
    }

    /// What the handler of this row HOLDS at an instant, at most: the blocks of its ring, each
    /// as long as the last one it takes, and the one it is filling beside them.
    fn held_mib(&self) -> u64 {
        (self.held + 1) * (self.block_mib * MEBIBYTE + self.growth * self.rounds) / MEBIBYTE
    }
}

/// RULE: a run is ended at its `MemorySize` for the memory it still HOLDS, so a handler that
/// gives each block back as it goes completes however far the total it moved exceeds that
/// ceiling — and the same handler keeping its blocks is ended `Runtime.OutOfMemory`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_releases_each_block_is_not_charged_what_it_gave_back() {
    let _stream = one_invocation_stream_at_a_time().await;
    let rows: &[Row] = &[
        Row {
            case: "small blocks, one at a time, one and a half times the smallest MemorySize \
                   moved",
            memory_size_mb: SMALLEST_MEMORY_SIZE_MB,
            block_mib: 2,
            rounds: 96,
            held: 1,
            growth: 0,
        },
        Row {
            case: "the managed-transfer chunk, one at a time, three times the smallest \
                   MemorySize moved",
            memory_size_mb: SMALLEST_MEMORY_SIZE_MB,
            block_mib: 8,
            rounds: 48,
            held: 1,
            growth: 0,
        },
        Row {
            case: "large blocks, one at a time, four times a larger MemorySize moved",
            memory_size_mb: LARGER_MEMORY_SIZE_MB,
            block_mib: 16,
            rounds: 64,
            held: 1,
            growth: 0,
        },
        Row {
            case: "four chunks of growing size held at a time",
            memory_size_mb: SMALLEST_MEMORY_SIZE_MB,
            block_mib: 8,
            rounds: 48,
            held: 4,
            growth: 4096,
        },
        Row {
            case: "sixteen small blocks of growing size held at a time",
            memory_size_mb: SMALLEST_MEMORY_SIZE_MB,
            block_mib: 1,
            rounds: 128,
            held: 16,
            growth: 8192,
        },
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let mut created: Vec<u32> = Vec::new();
    for row in rows {
        let name = releasing_function(row.memory_size_mb);
        if !created.contains(&row.memory_size_mb) {
            create_function(
                &router,
                &name,
                MOVES_BLOCKS_THROUGH_A_RING,
                row.memory_size_mb,
            )
            .await;
            created.push(row.memory_size_mb);
        }
        let answered = invoke(&router, &name, row).await;
        let document = answered.text();
        assert_eq!(
            answered.status, 200,
            "case {:?}: an invocation Lambda admits is answered with what the run came to, got \
             {} {document}",
            row.case, answered.status
        );
        let failure = answered.header(FUNCTION_ERROR_HEADER);
        assert_eq!(
            failure, None,
            "case {:?}: this run held at most {} MiB of blocks at a time, well inside its {} MB \
             MemorySize, so no bound of its own was breached, got {failure:?} with {document}",
            row.case,
            row.held_mib(),
            row.memory_size_mb
        );
        assert_eq!(
            answered.json(),
            json!({ "moved": row.moved() }),
            "case {:?}: expected the handler's own report of the bytes it moved, got {document}",
            row.case
        );
    }
}

/// The other half of the same rule: a run that KEEPS the blocks it takes is ended at its own
/// `MemorySize` and reported as the platform's out-of-memory failure, whatever the size of the
/// block it grows by.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_keeps_every_block_is_ended_at_its_memory_size() {
    let _stream = one_invocation_stream_at_a_time().await;
    let rows: &[Row] = &[
        Row {
            case: "a megabyte at a time at the smallest MemorySize",
            memory_size_mb: SMALLEST_MEMORY_SIZE_MB,
            block_mib: 1,
            rounds: 0,
            held: 0,
            growth: 0,
        },
        Row {
            case: "the managed-transfer chunk at a larger MemorySize",
            memory_size_mb: LARGER_MEMORY_SIZE_MB,
            block_mib: 8,
            rounds: 0,
            held: 0,
            growth: 0,
        },
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let mut created: Vec<u32> = Vec::new();
    for row in rows {
        let name = keeping_function(row.memory_size_mb);
        if !created.contains(&row.memory_size_mb) {
            create_function(&router, &name, KEEPS_EVERY_BLOCK, row.memory_size_mb).await;
            created.push(row.memory_size_mb);
        }
        let answered = invoke(&router, &name, row).await;
        let document = answered.text();
        assert_eq!(
            answered.status, 200,
            "case {:?}: a run the platform ended is still answered to its caller, got {} \
             {document}",
            row.case, answered.status
        );
        let failure = answered.header(FUNCTION_ERROR_HEADER);
        assert_eq!(
            failure.as_deref(),
            Some(FUNCTION_ERROR_UNHANDLED),
            "case {:?}: a run that passed its own MemorySize is reported as a failed \
             invocation, got {failure:?} with {document}",
            row.case
        );
        assert!(
            document.contains(RUNTIME_OUT_OF_MEMORY),
            "case {:?}: expected the platform's {RUNTIME_OUT_OF_MEMORY} class, got {document}",
            row.case
        );
    }
}

/// The function that moves its blocks through a ring, at `memory_size` MB: one per `MemorySize`
/// a row needs, because the ceiling a run is judged against is the one its own function
/// configures.
fn releasing_function(memory_size: u32) -> String {
    format!("probe-releases-blocks-{memory_size}")
}

/// The function that keeps every block, named the same way.
fn keeping_function(memory_size: u32) -> String {
    format!("probe-keeps-blocks-{memory_size}")
}
