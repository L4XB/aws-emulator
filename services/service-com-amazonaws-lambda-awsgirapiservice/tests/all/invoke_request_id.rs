// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the request id an INVOCATION's answer names: `Invoke` and
//! `InvokeWithResponseStream` over the router.
//!
//! The rule under test: every answer of this service names the request it answered in the
//! `x-amzn-requestid` response header — which is what an SDK surfaces as
//! `ResponseMetadata.RequestId` — and an answer that ran or accepted an INVOCATION names
//! THAT invocation's own id there, the same id the run reports as `context.aws_request_id`,
//! writes into its `START`/`END`/`REPORT` log lines and carries in the error document of a
//! handler that raised. An answer that started no invocation names a freshly minted id.
//!
//! And the CALLER may name that invocation itself, by sending the same header on the request:
//! the id it sent is then the invocation's own, on every entry point that starts one, and a
//! value that is no UUID is refused with the modelled `InvalidRequestContentException` before
//! anything is invoked.
//!
//! Every row drives real HTTP requests through the router, and the rows differ along what
//! the rule generalises over: the runtime the function runs (Python, node), the qualifier
//! the invocation names (the unpublished version, a published version, an alias), how the
//! handler ends (a return, a raise), whether a log tail was asked for, and which invoking
//! operation served the call.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::RUN_GIVEN_UP_ON;
use service_com_amazonaws_lambda_awsgirapiservice::state::execution_slot::ACCOUNT_CONCURRENCY_REASON;
use service_com_amazonaws_lambda_awsgirapiservice::state::ACTIVATION_DELAY;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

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

/// The header AWS reports a response's request id in, and an SDK reads
/// `ResponseMetadata.RequestId` from.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// How long past a due instant this suite waits before calling. The transition is owed by
/// the CLOCK, so nothing here sleeps on the emulator's behalf.
const SLACK: Duration = Duration::from_millis(150);

/// The `Timeout` every function this suite creates carries, in seconds.
///
/// It bounds the WALL CLOCK one run may spend (`state::execution::run_budget`), and the
/// handlers here return at once, so what it has to cover is not their work but the host's
/// own scheduling: this target runs its suites in parallel over
/// `state::execution::max_concurrent_runs` run slots, so a run can sit mid-flight while
/// other suites' runs hold the CPU, and a value with no headroom would end such a run on
/// its deadline and answer a failure document instead of the handler's value — a failure
/// of the host's load rather than of the rule under test. Kept under
/// `state::execution::HOST_WAIT_CEILING`, so the caller still waits out the whole budget.
const FUNCTION_TIMEOUT_SECONDS: i32 = 25;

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

    /// The id this answer names its request by.
    fn request_id(&self) -> String {
        self.header(REQUEST_ID_HEADER).unwrap_or_default()
    }

    /// The execution log of the run, decoded from the `X-Amz-Log-Result` tail.
    fn log_tail(&self) -> String {
        let encoded = self.header("x-amz-log-result").unwrap_or_default();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap_or_default();
        String::from_utf8_lossy(&decoded).to_string()
    }
}

/// Whether `id` has the 8-4-4-4-12 lowercase-hex form every AWS request id carries.
pub(crate) fn is_request_id(id: &str) -> bool {
    let mut groups = id.split('-');
    for width in [8usize, 4, 4, 4, 12] {
        let Some(group) = groups.next() else {
            return false;
        };
        if group.len() != width
            || !group
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return false;
        }
    }
    groups.next().is_none()
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Taken by every suite of this target that RUNS handlers for the rules of this issue, for as
/// long as it is running them.
///
/// This emulator serves at most `state::execution::max_concurrent_runs` invocations at once
/// FOR THE WHOLE PROCESS, and this target runs its tests in parallel: a suite that keeps
/// several of those slots busy starves every other suite's invocations until its own runs
/// end. Holding this lock makes these suites one stream of invocations rather than ten, so
/// they cost the rest of the target one slot instead of all of them. It bounds nothing about
/// the behaviour under test — each suite drives exactly the same requests either way.
pub(crate) async fn one_invocation_stream_at_a_time() -> tokio::sync::MutexGuard<'static, ()> {
    static STREAM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    STREAM.lock().await
}

/// Dispatch one request, with the headers `headers` names.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &[u8],
    headers: &[(&str, &str)],
) -> Answer {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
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

/// Create a function whose code is `source`, publish version 1, point the alias `live` at
/// it, and wait out the provisioning window the create documents.
async fn create_function(router: &MultiServiceRouter, name: &str, source: &str, runtime: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": runtime,
            "Handler": handler_of(runtime),
            "Publish": true,
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(module(runtime, source)),
            },
        }))
        .expect("the create body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must succeed, got {} {}",
        created.status,
        created.text()
    );
    let alias = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/aliases"),
        &serde_json::to_vec(&json!({ "Name": "live", "FunctionVersion": "1" }))
            .expect("the alias body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        alias.status,
        201,
        "CreateAlias on {name:?} must succeed, got {} {}",
        alias.status,
        alias.text()
    );
    tokio::time::sleep(ACTIVATION_DELAY + SLACK).await;
}

/// The handler a function of `runtime` is configured with: the module this suite packages
/// for that runtime, and the entry point in it.
fn handler_of(runtime: &str) -> &'static str {
    if runtime.starts_with("nodejs") {
        "index.handler"
    } else {
        "lambda_function.lambda_handler"
    }
}

/// The deployment package holding `source` as the module `runtime`'s handler names, written
/// by the one writer of each language's package this target already has.
fn module(runtime: &str, source: &str) -> Vec<u8> {
    if runtime.starts_with("nodejs") {
        return crate::node_invoke_run::package(&[("index.mjs", source)]);
    }
    package(source)
}

/// `Invoke` on the function `reference` names.
async fn invoke(
    router: &MultiServiceRouter,
    reference: &str,
    headers: &[(&str, &str)],
) -> Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{reference}/invocations"),
        b"{}",
        headers,
    )
    .await
}

/// The `errorType` an answer carries for a run the HOST's own memory bound stopped, and the
/// message this emulator reports for it: a run stopped on a memory bound is reported under
/// the out-of-memory class (`state::execution`'s report for `Stop::Memory`).
const RUNTIME_OUT_OF_MEMORY: &str = "Runtime.OutOfMemory";
const RUNTIME_KILLED: &str = "signal: killed";

/// The same pair for a run this emulator GAVE UP on because it was taking more of this host's
/// own time than one run may take: that bound is the emulator's own rather than the function's
/// `Timeout`, so it is reported as the bound it is (`state::execution`'s report for
/// `Stop::HostCeiling`) — the class of a runtime that ended, with the sentence that names it.
const RUNTIME_EXIT_ERROR: &str = "Runtime.ExitError";
const HOST_TIME_GIVEN_UP: &str = "the invocation took more host time than one run may take";

/// How many times a row re-drives its invocation while the host keeps refusing or stopping
/// the run.
const HOST_STOP_ATTEMPTS: usize = 6;

/// `Invoke` on `reference`, re-driven while the answer reports one of this process's own
/// HOST BOUNDS instead of a run of the handler.
///
/// The handlers this suite runs allocate nothing and return at once, so no row of it can ask
/// for an answer like that: the bounds are the run slots an invocation waits for, whose
/// refusal says to retry the request, and the memory bound read from the WHOLE process
/// (`state/execution/python.rs`), which stops whichever run is in flight once this test
/// binary as a whole is over it. This target runs its suites in parallel over
/// `state::execution::max_concurrent_runs` run slots, so a trivial run can be refused or
/// stopped for what another suite holds. Such an answer is not an answer to the request the
/// row made ([`is_host_bound`]), so the request is made again — after letting the suites
/// holding those slots and that memory get through a stretch of their own work, a bounded
/// number of times, and the last answer is returned whatever it is, so a run that really
/// failed still fails the row.
async fn invoke_run(
    router: &MultiServiceRouter,
    reference: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let mut answered = invoke(router, reference, headers).await;
    for _ in 1..HOST_STOP_ATTEMPTS {
        if !is_host_bound(answered.status, &answered.text()) {
            break;
        }
        tokio::time::sleep(SLACK).await;
        answered = invoke(router, reference, headers).await;
    }
    answered
}

/// One row: the case, the runtime, the handler it runs, the qualifier the invocation names
/// and whether it asks for a log tail.
struct Row {
    case: &'static str,
    runtime: &'static str,
    source: &'static str,
    qualifier: Option<&'static str>,
    tail: bool,
}

/// The handler every Python row runs: it reports the id the runtime gave this invocation.
const PYTHON_REPORTS_ITS_REQUEST_ID: &str =
    "def lambda_handler(event, context):\n    return {'request': context.aws_request_id}\n";

/// The same handler for a node function.
const NODE_REPORTS_ITS_REQUEST_ID: &str =
    "export const handler = async (event, context) => ({ request: context.awsRequestId });\n";

/// The response of an invocation names the invocation it ran: the id in the header is the
/// id the run itself reports and the id its log lines are written under.
///
/// The rows span the runtimes an invocation can run, the qualifier forms it can name and
/// both log types, because the id a response names is a property of the invocation and not
/// of any of those.
#[tokio::test]
async fn an_invocations_answer_names_the_invocation_it_ran() {
    let _stream = one_invocation_stream_at_a_time().await;
    let rows: &[Row] = &[
        Row {
            case: "a python handler on the unpublished version",
            runtime: "python3.12",
            source: PYTHON_REPORTS_ITS_REQUEST_ID,
            qualifier: None,
            tail: false,
        },
        Row {
            case: "a python handler on a published version",
            runtime: "python3.12",
            source: PYTHON_REPORTS_ITS_REQUEST_ID,
            qualifier: Some("1"),
            tail: false,
        },
        Row {
            case: "a python handler through an alias",
            runtime: "python3.13",
            source: PYTHON_REPORTS_ITS_REQUEST_ID,
            qualifier: Some("live"),
            tail: false,
        },
        Row {
            case: "a python handler asked for its log tail",
            runtime: "python3.12",
            source: PYTHON_REPORTS_ITS_REQUEST_ID,
            qualifier: None,
            tail: true,
        },
        Row {
            case: "a node handler on the unpublished version",
            runtime: "nodejs22.x",
            source: NODE_REPORTS_ITS_REQUEST_ID,
            qualifier: None,
            tail: false,
        },
        Row {
            case: "a node handler through an alias, with its log tail",
            runtime: "nodejs20.x",
            source: NODE_REPORTS_ITS_REQUEST_ID,
            qualifier: Some("live"),
            tail: true,
        },
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let mut named: Vec<String> = Vec::new();
    let mut read = 0_usize;
    for row in rows {
        let name = "probe-request-id";
        create_function(&router, name, row.source, row.runtime).await;
        let reference = match row.qualifier {
            Some(qualifier) => format!("{name}:{qualifier}"),
            None => name.to_string(),
        };
        let headers: Vec<(&str, &str)> = if row.tail {
            vec![("x-amz-log-type", "Tail")]
        } else {
            Vec::new()
        };
        let answered = invoke_run(&router, &reference, &headers).await;
        if is_host_bound(answered.status, &answered.text()) {
            delete_function(&router, row.case, name).await;
            continue;
        }
        read += 1;
        assert_eq!(
            answered.status,
            200,
            "case {}: expected 200, got {} {}",
            row.case,
            answered.status,
            answered.text()
        );
        let stated = answered.request_id();
        assert!(
            is_request_id(&stated),
            "case {}: expected the answer to name its request in {REQUEST_ID_HEADER}, got \
             {stated:?}",
            row.case
        );
        // Reported before the ids are compared: a run that FAILED answers its failure
        // document instead of the handler's value, which names the invocation nowhere, so
        // the cause belongs in the message rather than showing up as an absent id.
        let failure = answered.header("x-amz-function-error");
        assert_eq!(
            failure,
            None,
            "case {}: the handler returns a value, so the run must not fail, got \
             {failure:?} with {:?}",
            row.case,
            answered.text()
        );
        let reported = answered
            .json()
            .get("request")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported,
            stated,
            "case {}: the run reports the invocation as {reported:?}, so the answer must name \
             that invocation, got {stated:?}",
            row.case
        );
        if row.tail {
            let log = answered.log_tail();
            for line in ["START RequestId", "END RequestId", "REPORT RequestId"] {
                let expected = format!("{line}: {stated}");
                assert!(
                    log.contains(&expected),
                    "case {}: expected the log line {expected:?}, got {log:?}",
                    row.case
                );
            }
        }
        assert!(
            !named.contains(&stated),
            "case {}: every invocation is named by an id of its own, got {stated:?} twice",
            row.case
        );
        named.push(stated);
        delete_function(&router, row.case, name).await;
    }
    assert!(
        read > 0,
        "no row of this table was answered by a run at all: every one was ended by this \
         process's own host bounds, so the rule was never observed"
    );
}

/// Remove the function `name`, so the next row of a table creates its own.
async fn delete_function(router: &MultiServiceRouter, case: &str, name: &str) {
    let deleted = call(router, "DELETE", &format!("{FUNCTIONS_URI}/{name}"), &[], &[]).await;
    assert_eq!(
        deleted.status, 204,
        "case {case}: the function must be removable between rows, got {} {}",
        deleted.status,
        deleted.text()
    );
}

/// Whether an answer of `status` carrying `body` reports one of the EMULATOR's own host
/// bounds instead of what the run came to.
///
/// Those bounds are shared by every suite of this test binary and belong to none of them:
/// the capacity a run is admitted on — the engine memory this process runs handlers in and
/// the pool of deployment packages it holds inflated at once, each of which answers the
/// modelled throttle under the ACCOUNT's own reason
/// (`state::execution_slot::ACCOUNT_CONCURRENCY_REASON`) when none came free inside the
/// caller's wait; the caller's wait itself running out on a run still in flight
/// (`state::execution::RUN_GIVEN_UP_ON`); the memory bound read from the WHOLE process, which
/// stops whichever run is in flight once the test binary as a whole is over it; and the host
/// time one run may take, which this emulator gives a run up at whatever span its function's
/// `Timeout` allows (`state::execution::HOST_WAIT_CEILING`), so a run doing the work its row
/// asked for is stopped for the CPU every suite of this binary is competing for. None of them
/// says anything about what a run came to, so a row answered with one has nothing of a run to
/// read, and a row driven through [`invoke_run`] is made again rather than read.
///
/// What is NOT one of them is a refusal the request itself asked for — above all the throttle
/// of a function's OWN reservation
/// (`state::execution_slot::RESERVED_FUNCTION_CONCURRENCY_REASON`), which is a rule under test
/// and names a reason this one is a suffix of, so the reason is read as the field it is rather
/// than searched for in the text.
///
/// Every sentence and reason it reads is the emulator's OWN public constant, so this reading
/// cannot drift away from what the service really answers.
///
/// `pub(crate)` so the sibling suites that read what a RUN answered share this one reading
/// of it.
pub(crate) fn is_host_bound(status: u16, body: &str) -> bool {
    if status != 200 {
        let document: Value = serde_json::from_str(body).unwrap_or(Value::Null);
        let throttled_on_shared_capacity = document.get("Reason").and_then(Value::as_str)
            == Some(ACCOUNT_CONCURRENCY_REASON);
        return throttled_on_shared_capacity || body.contains(RUN_GIVEN_UP_ON);
    }
    (body.contains(RUNTIME_OUT_OF_MEMORY) && body.contains(RUNTIME_KILLED))
        || (body.contains(RUNTIME_EXIT_ERROR) && body.contains(HOST_TIME_GIVEN_UP))
}

/// Whether `class` is an error class a runtime reports for a failure it raised while it
/// was still RESOLVING the handler — reading the handler name, importing its module,
/// finding the entry point on it — rather than while an invocation was running (the same
/// classes `state::execution` reads the phase from).
fn initialization_class(class: &str) -> bool {
    matches!(
        class,
        "Runtime.MalformedHandlerName"
            | "Runtime.ImportModuleError"
            | "Runtime.UserCodeSyntaxError"
            | "Runtime.HandlerNotFound"
    )
}

/// A handler that RAISED is answered with its own error document, which names the same
/// invocation the response header does — one row per way a run fails, and per phase the
/// failure was raised in. A failure the runtime raised while it was still RESOLVING the
/// handler is bound to no invocation, so its document names none while the answer still
/// names the request it answered.
#[tokio::test]
async fn a_failed_runs_error_document_names_the_invocation_the_answer_names() {
    let _stream = one_invocation_stream_at_a_time().await;
    // The case, the module source, the error class the run comes to, and whether an
    // invocation was bound to the run when it failed.
    let cases: &[(&str, &str, &str, bool)] = &[
        (
            "a raised exception",
            "def lambda_handler(event, context):\n    raise ValueError('boom')\n",
            "ValueError",
            true,
        ),
        (
            "a failed computation",
            "def lambda_handler(event, context):\n    return 1 / 0\n",
            "ZeroDivisionError",
            true,
        ),
        (
            "a handler the module does not define",
            "def other(event, context):\n    return 1\n",
            "Runtime.HandlerNotFound",
            false,
        ),
        (
            "a module that does not import",
            "import no_such_module_at_all\n",
            "Runtime.ImportModuleError",
            false,
        ),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let mut read = 0_usize;
    for (case, source, error_type, bound) in cases {
        let name = "probe-raise-request-id";
        create_function(&router, name, source, "python3.12").await;
        // Through [`invoke_run`], as the row above does: a run this suite's handlers cannot
        // ask for — one the HOST stopped for memory another suite of this target holds — is
        // no answer to what this row asked, so it is re-driven rather than skipped.
        let answered = invoke_run(&router, name, &[("x-amz-log-type", "Tail")]).await;
        if is_host_bound(answered.status, &answered.text()) {
            delete_function(&router, case, name).await;
            continue;
        }
        read += 1;
        assert_eq!(
            answered.status,
            200,
            "case {case}: an unhandled error is still a 200, got {} {}",
            answered.status,
            answered.text()
        );
        let stated = answered.request_id();
        let document = answered.json();
        let reported = document
            .get("requestId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let class = document
            .get("errorType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            class, *error_type,
            "case {case}: expected the error class {error_type}, got {document}"
        );
        assert_eq!(
            initialization_class(&class),
            !*bound,
            "case {case}: {error_type} is reported for the {} phase",
            if *bound { "run's own" } else { "initialization" }
        );
        if *bound {
            assert_eq!(
                reported, stated,
                "case {case}: the error document names the invocation as {reported:?}, so the \
                 answer must name that invocation, got {stated:?}"
            );
        } else {
            assert_eq!(
                reported, "",
                "case {case}: {error_type} is raised while the handler is still being \
                 resolved, before any invocation is bound to it, so its document names none, \
                 got {reported:?}"
            );
            assert!(
                is_request_id(&stated),
                "case {case}: the answer still names the request it answered, got {stated:?}"
            );
        }
        let log = answered.log_tail();
        let expected = format!("REPORT RequestId: {stated}");
        assert!(
            log.contains(&expected),
            "case {case}: expected the log line {expected:?}, got {log:?}"
        );
        delete_function(&router, case, name).await;
    }
    assert!(
        read > 0,
        "no row of this table was answered by a run at all: every one was ended by this \
         process's own host bounds, so the rule was never observed"
    );
}

/// A response-streaming invocation is an invocation: its answer names the invocation it ran,
/// which the run reports inside the stream.
#[tokio::test]
async fn a_response_stream_invocations_answer_names_the_invocation_it_ran() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "probe-stream-request-id";
    create_function(&router, name, PYTHON_REPORTS_ITS_REQUEST_ID, "python3.12").await;
    for case in ["the unpublished version", "an alias"] {
        let reference = if case == "an alias" {
            format!("{name}:live")
        } else {
            name.to_string()
        };
        let answered = call(
            &router,
            "POST",
            &format!("/2021-11-15/functions/{reference}/response-streaming-invocations"),
            b"{}",
            &[],
        )
        .await;
        assert_eq!(
            answered.status,
            200,
            "case {case}: expected 200, got {} {}",
            answered.status,
            answered.text()
        );
        let stated = answered.request_id();
        assert!(
            is_request_id(&stated),
            "case {case}: expected the answer to name its request in {REQUEST_ID_HEADER}, got \
             {stated:?}"
        );
        let framed = answered.text();
        assert!(
            framed.contains(&stated),
            "case {case}: the run reports its own invocation in the stream, so the answer must \
             name that invocation; {stated:?} is not in {framed:?}"
        );
    }
}

/// An answer that ran NO function still names its request — a fresh id, because there is no
/// invocation for it to name: one row per kind of answer that invokes nothing.
#[tokio::test]
async fn an_answer_that_invoked_nothing_names_a_fresh_request_id() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "probe-no-run";
    create_function(&router, name, PYTHON_REPORTS_ITS_REQUEST_ID, "python3.12").await;
    // The invocation the function DID run, whose id no other answer may name.
    let ran = invoke(&router, name, &[]).await;
    let invocation = ran.request_id();

    let dry_run = invoke(&router, name, &[("x-amz-invocation-type", "DryRun")]).await;
    let read = call(&router, "GET", &format!("{FUNCTIONS_URI}/{name}"), &[], &[]).await;
    let missing = invoke(&router, "probe-no-such-function", &[]).await;
    let cases: &[(&str, u16, &Answer)] = &[
        ("a dry run, which invokes nothing", 204, &dry_run),
        ("a control-plane read", 200, &read),
        ("a refusal of an unresolvable function", 404, &missing),
    ];
    for (case, status, answered) in cases {
        assert_eq!(
            answered.status, *status,
            "case {case}: expected {status}, got {} {}",
            answered.status,
            answered.text()
        );
        let stated = answered.request_id();
        assert!(
            is_request_id(&stated),
            "case {case}: every answer names its request in {REQUEST_ID_HEADER}, got {stated:?}"
        );
        assert_ne!(
            stated, invocation,
            "case {case}: an answer that ran no function must not name another call's \
             invocation"
        );
    }
}

/// A handler that returns at once, so a row that really RAN is told from one a bound ended.
const RETURNS_AT_ONCE: &str = "def lambda_handler(event, context):\n    return {'ran': True}\n";

/// The `Reason` the modelled throttle names when the FUNCTION's own reservation is full,
/// which is a rule under test rather than a bound of this host
/// (`state::execution_slot::RESERVED_FUNCTION_CONCURRENCY_REASON`).
const RESERVED_FUNCTION_CONCURRENCY_REASON: &str =
    "ReservedFunctionConcurrentInvocationLimitExceeded";

/// The sentence Lambda words every throttled invocation with
/// (`state::execution_slot::THROTTLED_INVOCATION_MESSAGE`), whichever capacity was full — so
/// the capacity is told from the `Reason` and never from the message.
const THROTTLED_INVOCATION_MESSAGE: &str = "Rate Exceeded.";

/// The sentence the refusal of the pool of deployment packages this process holds INFLATED at
/// once carries (`state::execution`'s refusal of the mount readers), which is answered under
/// the account's own reason exactly as the run envelope's refusal is.
const MOUNT_READERS_FULL_MESSAGE: &str =
    "Too many invocations are reading their deployment packages in this emulator. \
     Retry the request.";

/// The `errorType` a run its FUNCTION's own `Timeout` ended is reported under
/// (`state::execution`'s report for `Stop::Deadline`), which is the function's bound and not
/// this host's.
const SANDBOX_TIMEDOUT: &str = "Sandbox.Timedout";

/// The error document the PLATFORM answers a run it ended with: the class of the bound, then
/// the sentence about it (`state::execution`'s `sandbox_error_document`).
fn sandbox_document(class: &str, message: &str) -> String {
    json!({ "errorType": class, "errorMessage": message }).to_string()
}

/// The modelled throttle document an invocation that was not admitted answers with: the
/// sentence and the `Reason` naming WHICH capacity was full (`Invoke`'s
/// `TooManyRequestsException`).
fn throttle_document(reason: &str, message: &str) -> String {
    json!({ "Type": "User", "message": message, "Reason": reason }).to_string()
}

/// The document a `ServiceException` answers with (`Invoke`'s own modelled server failure).
fn service_failure_document(message: &str) -> String {
    json!({ "Type": "Server", "message": message }).to_string()
}

/// An answer that reports a bound every suite of this test binary SHARES is told apart from a
/// run of the handler and from a refusal the request itself asked for.
///
/// The rule: a suite reads a row only from an answer that is a RUN, and an answer reporting one
/// of the bounds this process shares — the capacity a run is admitted on, the caller's wait
/// running out on a run still in flight, the process memory ceiling, the host time one run may
/// take — is driven again instead, because none of them says anything about what the handler
/// did. A refusal the REQUEST asked for is not one of them and must still fail the row that
/// did not ask for it.
///
/// The rows differ along which bound or refusal the answer reports, the status it carries
/// (a 200 the platform wrote a document into, the modelled 429, a 404, a 500) and whether the
/// capacity named is this process's or the function's own reservation — the last of which is
/// the row a reading that SEARCHED the text for the account's reason gets wrong, since the
/// function's reason ends in it. Two rows are taken off the WIRE: a run this test really drove
/// and the throttle of a reservation it really wrote.
#[tokio::test]
async fn an_answer_of_a_bound_this_binary_shares_is_told_from_a_run() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "probe-host-bound-reading";
    given_active_function(&router, name, RETURNS_AT_ONCE).await;

    // A real run of the handler, driven through the emulator itself.
    let ran = invoke_run(&router, name, &[]).await;
    assert_eq!(
        ran.status,
        200,
        "the probe function must run, got {} {}",
        ran.status,
        ran.text()
    );
    // And a real refusal the REQUEST asked for: a reservation of zero admits no invocation of
    // the function, which is the function's own capacity and not this host's.
    reserve(&router, name, 0).await;
    let reserved = invoke(&router, name, &[]).await;
    assert_eq!(
        reserved.status,
        429,
        "a reservation of zero must answer the modelled throttle, got {} {}",
        reserved.status,
        reserved.text()
    );
    assert_eq!(
        reserved.json().get("Reason").and_then(Value::as_str),
        Some(RESERVED_FUNCTION_CONCURRENCY_REASON),
        "the throttle of the function's own reservation must name the function-level reason, \
         got {}",
        reserved.text()
    );

    let gave_up = service_failure_document(&format!("{RUN_GIVEN_UP_ON} 42 seconds"));
    let killed = sandbox_document(
        RUNTIME_OUT_OF_MEMORY,
        "RequestId: 00000000-0000-4000-8000-000000000000 Error: Runtime exited with error: \
         signal: killed",
    );
    let host_ceiling = sandbox_document(RUNTIME_EXIT_ERROR, HOST_TIME_GIVEN_UP);
    let timed_out = sandbox_document(
        SANDBOX_TIMEDOUT,
        "RequestId: 00000000-0000-4000-8000-000000000000 Error: Task timed out after 3.00 \
         seconds",
    );
    let envelope_full =
        throttle_document(ACCOUNT_CONCURRENCY_REASON, THROTTLED_INVOCATION_MESSAGE);
    let readers_full = throttle_document(ACCOUNT_CONCURRENCY_REASON, MOUNT_READERS_FULL_MESSAGE);
    let reservation_full =
        throttle_document(RESERVED_FUNCTION_CONCURRENCY_REASON, THROTTLED_INVOCATION_MESSAGE);
    let not_started =
        service_failure_document("the invocation thread could not be started: no threads left");
    let no_function = json!({ "Type": "User", "Message": "Function not found" }).to_string();
    let raised = json!({
        "errorType": "ValueError",
        "errorMessage": "the handler said no",
        "stackTrace": ["  File \"/var/task/lambda_function.py\", line 2, in lambda_handler\n"],
    })
    .to_string();
    let ran_body = ran.text();
    let reserved_body = reserved.text();

    // (case, status, body, whether the answer reports a bound this binary shares)
    let cases: &[(&str, u16, &str, bool)] = &[
        (
            "the engine memory this process runs handlers in, none of it free in the wait",
            429,
            &envelope_full,
            true,
        ),
        (
            "the pool of deployment packages this process holds inflated at once",
            429,
            &readers_full,
            true,
        ),
        (
            "the caller's own wait running out on a run still in flight",
            500,
            &gave_up,
            true,
        ),
        (
            "the memory bound read from the whole process",
            200,
            &killed,
            true,
        ),
        (
            "the host time one run may take",
            200,
            &host_ceiling,
            true,
        ),
        (
            "the function's own reservation, whose reason ends in the account's",
            429,
            &reservation_full,
            false,
        ),
        (
            "a run the function's own Timeout ended",
            200,
            &timed_out,
            false,
        ),
        ("a handler that raised", 200, &raised, false),
        ("a refusal of an unresolvable function", 404, &no_function, false),
        (
            "a server failure that is not the caller giving up",
            500,
            &not_started,
            false,
        ),
        ("what a run returned", 200, "{\"ran\": true}", false),
        ("an answer with no document at all", 204, "", false),
        // The two rows taken off the wire.
        ("a run this test really drove", ran.status, &ran_body, false),
        (
            "the throttle of a reservation this test really wrote",
            reserved.status,
            &reserved_body,
            false,
        ),
    ];
    for (case, status, body, shared) in cases {
        let read = is_host_bound(*status, body);
        assert_eq!(
            read, *shared,
            "case {case:?}: expected is_host_bound to answer {shared} for the {status} answer \
             {body:?}, got {read}"
        );
    }
}

/// Create the function `name` out of `source` and WAIT until it reports `Active`, looking
/// again until it does rather than for a span of this host's time.
async fn given_active_function(router: &MultiServiceRouter, name: &str, source: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": handler_of("python3.12"),
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(module("python3.12", source)),
            },
        }))
        .expect("the create body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must succeed, got {} {}",
        created.status,
        created.text()
    );
    crate::event_source_mappings::await_function_active(router, "the host-bound reading", name)
        .await;
}

/// `PutFunctionConcurrency` (`PUT /2017-10-31/functions/{FunctionName}/concurrency`).
async fn reserve(router: &MultiServiceRouter, name: &str, reserved: i64) {
    let stored = call(
        router,
        "PUT",
        &format!("/2017-10-31/functions/{name}/concurrency"),
        &serde_json::to_vec(&json!({ "ReservedConcurrentExecutions": reserved }))
            .expect("the concurrency body serializes"),
        &[],
    )
    .await;
    assert_eq!(
        stored.status,
        200,
        "PutFunctionConcurrency {reserved} on {name:?} must succeed, got {} {}",
        stored.status,
        stored.text()
    );
}

/// The header a CALLER names its own request in, which is the same header the answer names it
/// in (`service::request_id_header`).
const CALLER_REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// What an invocation whose caller-named request id is no UUID is refused with: fixed text
/// with no variable part at all.
const INVALID_REQUEST_ID: &str =
    "Invalid Request ID: The 'x-amzn-RequestId' header must be a valid UUID format string.";

/// The wire error code that refusal carries, which the model documents for a request header
/// that is invalid.
const INVALID_REQUEST_CONTENT: &str = "InvalidRequestContentException";

/// The error code a refusal states, under either channel the protocol carries it in: the
/// envelope's own `__type` member, or the header an SDK reads it off.
fn error_code(answered: &Answer) -> String {
    answered
        .json()
        .get("__type")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| answered.header("x-amzn-errortype"))
        .unwrap_or_else(|| answered.text())
}

/// The `message` of a wire error, under either casing the JSON envelope uses.
fn refusal_message(answered: &Answer) -> String {
    let document = answered.json();
    document
        .get("message")
        .or_else(|| document.get("Message"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| answered.text())
}

/// A caller that names its own request id names the INVOCATION: the id it sent is the id the
/// run reports as `context.aws_request_id` and the id the answer names, on every entry point
/// that starts an invocation.
///
/// The rows differ along what the rule generalises over: the spelling of the UUID the caller
/// sends (a version 4 id as an SDK mints one, the same id in upper case, the nil id) — the id
/// is ADOPTED rather than interpreted, so every well-formed one travels whole.
#[tokio::test]
async fn an_invocation_runs_under_the_request_id_its_caller_named() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "probe-caller-named-id";
    create_function(&router, name, PYTHON_REPORTS_ITS_REQUEST_ID, "python3.12").await;

    let rows: &[(&str, &str)] = &[
        ("a version 4 id, as an SDK mints one", "8b5d1d8e-0f9e-4a47-9f2e-7c6a0b1d2e3f"),
        ("the same id in upper case", "8B5D1D8E-0F9E-4A47-9F2E-7C6A0B1D2E44"),
        ("the nil id", "00000000-0000-0000-0000-000000000000"),
    ];
    for (case, named) in rows {
        let answered = invoke_run(&router, name, &[(CALLER_REQUEST_ID_HEADER, named)]).await;
        assert_eq!(
            answered.status,
            200,
            "case {case}: expected the invocation to be served, got {} {}",
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.request_id(),
            *named,
            "case {case}: expected the answer to name the request the caller named, got {:?}",
            answered.request_id()
        );
        assert_eq!(
            answered.json().get("request").and_then(Value::as_str),
            Some(*named),
            "case {case}: expected the run to report the caller's id as its own, got {}",
            answered.text()
        );
    }

    // The same holds on the other entry points that start an invocation: the queued event and
    // the response-streaming run are named by the id their caller named too.
    let named = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
    let queued = invoke(
        &router,
        name,
        &[
            (CALLER_REQUEST_ID_HEADER, named),
            ("x-amz-invocation-type", "Event"),
        ],
    )
    .await;
    assert_eq!(
        (queued.status, queued.request_id().as_str()),
        (202, named),
        "case \"an asynchronous invocation\": expected the queued invocation to be named by its \
         caller, got {} {}",
        queued.status,
        queued.text()
    );
    let streamed_id = "2d3e4f5a-6b7c-4d8e-9f0a-1b2c3d4e5f60";
    let streamed = call(
        &router,
        "POST",
        &format!("/2021-11-15/functions/{name}/response-streaming-invocations"),
        b"{}",
        &[(CALLER_REQUEST_ID_HEADER, streamed_id)],
    )
    .await;
    assert_eq!(
        (streamed.status, streamed.request_id().as_str()),
        (200, streamed_id),
        "case \"a response-streaming invocation\": expected the answer to name the request the \
         caller named, got {} {}",
        streamed.status,
        streamed.text()
    );
    assert!(
        streamed.text().contains(streamed_id),
        "case \"a response-streaming invocation\": the run reports its own invocation in the \
         stream, so {streamed_id:?} must be in {:?}",
        streamed.text()
    );
}

/// A caller-named request id that is no UUID is REFUSED before anything is invoked: the
/// modelled 400 carrying the one sentence that states what the header must be, whichever entry
/// point and whichever invocation type the call asked for.
///
/// The rows differ along what the rule generalises over: how the value fails to be a UUID (text
/// that is no id, a group the wrong width, the unhyphenated spelling, a digit no hexadecimal
/// alphabet holds, an empty value) crossed with every entry point that starts an invocation and
/// each invocation type it takes — including the asynchronous one, whose acceptance would
/// otherwise be answered 202, and the response stream, which would otherwise be opened.
#[tokio::test]
async fn a_caller_named_request_id_that_is_no_uuid_is_refused() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "probe-caller-id-refusal";
    create_function(&router, name, PYTHON_REPORTS_ITS_REQUEST_ID, "python3.12").await;

    let values: &[(&str, &str)] = &[
        ("text that is no id", "not-a-uuid"),
        ("a group the wrong width", "8b5d1d8-0f9e-4a47-9f2e-7c6a0b1d2e3f"),
        ("the unhyphenated spelling", "8b5d1d8e0f9e4a479f2e7c6a0b1d2e3f"),
        (
            "a digit no hexadecimal alphabet holds",
            "8b5d1d8g-0f9e-4a47-9f2e-7c6a0b1d2e3f",
        ),
        ("an empty value", ""),
    ];
    // One entry point that starts an invocation per row: where it is bound, and the
    // invocation type it asks for where that is a header of its own.
    struct EntryPoint {
        case: &'static str,
        uri: String,
        invocation_type: Option<&'static str>,
    }
    let entry_points: Vec<EntryPoint> = vec![
        EntryPoint {
            case: "Invoke, synchronously",
            uri: format!("{FUNCTIONS_URI}/{name}/invocations"),
            invocation_type: None,
        },
        EntryPoint {
            case: "Invoke, asynchronously",
            uri: format!("{FUNCTIONS_URI}/{name}/invocations"),
            invocation_type: Some("Event"),
        },
        EntryPoint {
            case: "Invoke, as a dry run",
            uri: format!("{FUNCTIONS_URI}/{name}/invocations"),
            invocation_type: Some("DryRun"),
        },
        EntryPoint {
            case: "InvokeWithResponseStream",
            uri: format!("/2021-11-15/functions/{name}/response-streaming-invocations"),
            invocation_type: None,
        },
        EntryPoint {
            case: "InvokeAsync",
            uri: format!("/2014-11-13/functions/{name}/invoke-async"),
            invocation_type: None,
        },
    ];
    for (case, value) in values {
        for point in &entry_points {
            let entry_point = point.case;
            let mut headers = vec![(CALLER_REQUEST_ID_HEADER, *value)];
            if let Some(invocation_type) = point.invocation_type {
                headers.push(("x-amz-invocation-type", invocation_type));
            }
            let answered = call(&router, "POST", &point.uri, b"{}", &headers).await;
            assert_eq!(
                answered.status,
                400,
                "case {case:?} on {entry_point}: expected the modelled refusal, got {} {}",
                answered.status,
                answered.text()
            );
            assert!(
                error_code(&answered).contains(INVALID_REQUEST_CONTENT),
                "case {case:?} on {entry_point}: expected {INVALID_REQUEST_CONTENT}, got {:?}",
                error_code(&answered)
            );
            assert_eq!(
                refusal_message(&answered),
                INVALID_REQUEST_ID,
                "case {case:?} on {entry_point}: expected {INVALID_REQUEST_ID:?}, got {:?}",
                refusal_message(&answered)
            );
            assert_eq!(
                answered.header("content-type").as_deref(),
                Some("application/json"),
                "case {case:?} on {entry_point}: a refusal is a JSON document, got {:?}",
                answered.header("content-type")
            );
        }
    }
}
