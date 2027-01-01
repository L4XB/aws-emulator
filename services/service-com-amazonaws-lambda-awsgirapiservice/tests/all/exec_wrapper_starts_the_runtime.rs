// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RUNTIME of an execution environment being started THROUGH a
//! program the deployment ships: `PublishLayerVersion` (`POST
//! /2018-10-31/layers/{LayerName}/versions`), then `CreateFunction` naming that layer and
//! `AWS_LAMBDA_EXEC_WRAPPER`, then `Invoke` (`POST
//! /2015-03-31/functions/{FunctionName}/invocations`) over the router.
//!
//! RULE: when a function's environment names a program in `AWS_LAMBDA_EXEC_WRAPPER`, the
//! initialization of its execution environment starts the managed runtime THROUGH that program
//! — handing it the runtime's own command as its operands — so the environment the runtime
//! runs with is the one that program started it with, and a variable the program exported is
//! one the handler reads. An invocation whose wrapper starts NO runtime ran nothing: a value
//! naming a file the deployment does not hold is answered as the entrypoint that could not be
//! started, and a wrapper that ends without starting the runtime as a runtime that exited —
//! both as the platform's own failure of the invocation (a 200 carrying `FunctionError:
//! Unhandled` and the platform's document), never as a handler's answer.
//!
//! The cases differ along what the rule generalises over: whether a wrapper is named at all,
//! how many variables it exports, whether it replaces one the function itself configured,
//! whether the file is one the deployment holds, and how a wrapper that never starts the
//! runtime ended.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ACTIVATION_DELAY;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};
use crate::node_invoke_run::package;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `PublishLayerVersion` is bound.
const LAYERS_URI: &str = "/2018-10-31/layers";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`.
/// Nothing in it is verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` the functions of this suite are configured with.
const RUNTIME: &str = "python3.12";

/// How long past a due instant this suite waits before calling. The transition is owed by the
/// CLOCK, so nothing here sleeps on the emulator's behalf.
const SLACK: Duration = Duration::from_millis(150);

/// The `Timeout` the functions this suite creates carry, in seconds. Sized the way the sibling
/// suites that RUN handlers size theirs: it has to cover this test binary's own scheduling, not
/// the handler's work, which is immediate.
const FUNCTION_TIMEOUT_SECONDS: i32 = 25;

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// The response header the invocation's own id is reported in.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The response header a failed invocation is signalled in, and the one value it carries here.
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";

/// See [`FUNCTION_ERROR_HEADER`].
const UNHANDLED: &str = "Unhandled";

/// The handler of every function in this suite: it reports the variables the wrapper is
/// expected to have set, read out of the environment the runtime was started with.
const HANDLER_SOURCE: &str = "import os\n\
                              \n\
                              def handler(event, context):\n\
                              \x20   return {\n\
                              \x20       \"wrapped\": os.environ.get(\"WRAPPED\"),\n\
                              \x20       \"agent\": os.environ.get(\"AGENT\"),\n\
                              \x20       \"configured\": os.environ.get(\"CONFIGURED\"),\n\
                              \x20   }\n";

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

/// Publish one layer version holding `entries`, answering its version ARN.
async fn publish_layer(
    router: &MultiServiceRouter,
    name: &str,
    entries: &[(&str, &str)],
) -> String {
    let published = call(
        router,
        "POST",
        &format!("{LAYERS_URI}/{name}/versions"),
        &serde_json::to_vec(&json!({
            "Content": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(entries)),
            },
            "CompatibleRuntimes": [RUNTIME],
        }))
        .expect("the publish body serializes"),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "PublishLayerVersion {name:?} must succeed, got {} {}",
        published.status,
        published.text()
    );
    published.json()["LayerVersionArn"]
        .as_str()
        .expect("the published version's ARN")
        .to_string()
}

/// Create a function holding this suite's handler, mounting `layers`, and carrying `wrapper` as
/// its `AWS_LAMBDA_EXEC_WRAPPER` where the row names one; then wait out the provisioning window
/// the create documents.
async fn create_function(
    router: &MultiServiceRouter,
    name: &str,
    layers: &[String],
    wrapper: Option<&str>,
) {
    create_function_running(router, name, layers, wrapper, HANDLER_SOURCE).await;
}

/// [`create_function`] for a row whose HANDLER is not this suite's default one: the same
/// function in every other respect, running `handler_source` instead.
async fn create_function_running(
    router: &MultiServiceRouter,
    name: &str,
    layers: &[String],
    wrapper: Option<&str>,
    handler_source: &str,
) {
    let mut variables = json!({ "CONFIGURED": "from-the-function" });
    if let Some(wrapper) = wrapper {
        variables["AWS_LAMBDA_EXEC_WRAPPER"] = json!(wrapper);
    }
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": "index.handler",
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "MemorySize": 256,
            "Layers": layers,
            "Environment": { "Variables": variables },
            "Code": { "ZipFile": base64::engine::general_purpose::STANDARD
                .encode(package(&[("index.py", handler_source)])) },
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
    tokio::time::sleep(ACTIVATION_DELAY + SLACK).await;
}

/// One `Invoke` request on the function `name` names, re-driven while the answer reports a
/// bound this whole test binary shares rather than a run — `None` when every attempt did.
async fn invoked(router: &MultiServiceRouter, name: &str) -> Option<Answer> {
    let mut answer = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        b"{}",
    )
    .await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answer.status, &answer.text()) {
            break;
        }
        answer = call(
            router,
            "POST",
            &format!("{FUNCTIONS_URI}/{name}/invocations"),
            b"{}",
        )
        .await;
    }
    (!is_host_bound(answer.status, &answer.text())).then_some(answer)
}

/// A wrapper that exports one variable and then starts the runtime it was handed.
const ONE_EXPORT: &str = "#!/bin/bash\nexport WRAPPED=set-by-wrapper\nexec \"$@\"\n";

/// One that exports two, one of them replacing a variable the function itself configured.
const TWO_EXPORTS: &str = "#!/bin/bash\n\
                           export AGENT=on\n\
                           export CONFIGURED=set-by-wrapper\n\
                           exec \"$@\"\n";

/// RULE, end to end: the variables the wrapper exported before it started the runtime are the
/// ones the HANDLER reads, and a function naming no wrapper reads none of them.
#[tokio::test]
async fn the_handler_reads_the_environment_the_wrapper_started_the_runtime_with() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let layer = publish_layer(
        &router,
        "exec-wrapper-programs",
        &[("wrapper", ONE_EXPORT), ("agent/instrument", TWO_EXPORTS)],
    )
    .await;

    // (case, the wrapper the function names, what the handler must then report)
    let rows: [(&str, Option<&str>, Value); 3] = [
        (
            "no wrapper at all",
            None,
            json!({ "wrapped": null, "agent": null, "configured": "from-the-function" }),
        ),
        (
            "a wrapper exporting one variable",
            Some("/opt/wrapper"),
            json!({
                "wrapped": "set-by-wrapper",
                "agent": null,
                "configured": "from-the-function",
            }),
        ),
        (
            "a wrapper exporting two, one of them the function's own",
            Some("/opt/agent/instrument"),
            json!({ "wrapped": null, "agent": "on", "configured": "set-by-wrapper" }),
        ),
    ];

    for (index, (case, wrapper, expected)) in rows.into_iter().enumerate() {
        let name = format!("exec-wrapper-row-{index}");
        create_function(&router, &name, std::slice::from_ref(&layer), wrapper).await;
        let Some(answer) = invoked(&router, &name).await else {
            panic!(
                "case {case}: every invocation reported a bound this whole test binary shares, \
                 so nothing of the rule was read"
            );
        };
        assert_eq!(
            answer.status,
            200,
            "case {case}: expected 200 from Invoke, got {} {}",
            answer.status,
            answer.text()
        );
        let failure = answer.header(FUNCTION_ERROR_HEADER);
        assert_eq!(
            failure, None,
            "case {case}: the handler answered, so the invocation carries no function error, \
             got {failure:?} with {}",
            answer.text()
        );
        assert_eq!(
            answer.json(),
            expected,
            "case {case}: expected the handler to read {expected}, got {}",
            answer.text()
        );
    }
}

/// The handler of the rows below: it reports what it can read out of the one WRITABLE directory
/// of its execution environment, at the paths the wrappers of this suite write to.
const EPHEMERAL_READER_SOURCE: &str = "def handler(event, context):\n\
                                       \x20   held = {}\n\
                                       \x20   for name in (\
                                       \"/tmp/wrapper-argv\", \"/tmp/agent/state\"):\n\
                                       \x20       try:\n\
                                       \x20           with open(name) as opened:\n\
                                       \x20               held[name] = opened.read()\n\
                                       \x20       except OSError:\n\
                                       \x20           held[name] = None\n\
                                       \x20   return held\n";

/// A wrapper that records the command it was handed in a file of `/tmp` and then starts it.
const RECORDS_ITS_ARGUMENTS: &str =
    "#!/bin/bash\necho \"$@\" > /tmp/wrapper-argv\nexec \"$@\"\n";

/// One that writes into a directory of `/tmp` it made itself.
const WRITES_A_DIRECTORY: &str =
    "#!/bin/bash\nmkdir -p /tmp/agent\necho ready > /tmp/agent/state\nexec \"$@\"\n";

/// One that writes nothing there at all.
const WRITES_NOTHING: &str = "#!/bin/bash\nexec \"$@\"\n";

/// RULE, end to end: `/tmp` belongs to the EXECUTION ENVIRONMENT rather than to one program of
/// it, so a file the program that started the runtime left there is a file the HANDLER reads —
/// which is the documented way of handing something from a wrapper to the handler other than
/// through the environment — and a path no program of the environment wrote is one the handler
/// finds nothing at.
///
/// The rows differ along what the rule generalises over: whether the wrapper wrote there at
/// all, where under the writable root it wrote, and whether the directory it wrote into was one
/// it had to make first.
#[tokio::test]
async fn the_handler_reads_what_the_wrapper_left_in_the_environments_tmp() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let layer = publish_layer(
        &router,
        "exec-wrapper-ephemeral",
        &[
            ("records", RECORDS_ITS_ARGUMENTS),
            ("deep", WRITES_A_DIRECTORY),
            ("quiet", WRITES_NOTHING),
        ],
    )
    .await;

    // (case, the wrapper the function names, whether the handler reads the argument record,
    // what it reads at the deeper path)
    let rows: [(&str, Option<&str>, bool, Option<&str>); 4] = [
        (
            "a wrapper that recorded its own arguments",
            Some("/opt/records"),
            true,
            None,
        ),
        (
            "one that wrote into a directory it made",
            Some("/opt/deep"),
            false,
            Some("ready\n"),
        ),
        ("one that wrote nothing there", Some("/opt/quiet"), false, None),
        ("no wrapper at all", None, false, None),
    ];

    for (index, (case, wrapper, records, deeper)) in rows.into_iter().enumerate() {
        let name = format!("exec-wrapper-ephemeral-{index}");
        create_function_running(
            &router,
            &name,
            std::slice::from_ref(&layer),
            wrapper,
            EPHEMERAL_READER_SOURCE,
        )
        .await;
        let Some(answer) = invoked(&router, &name).await else {
            panic!(
                "case {case}: every invocation reported a bound this whole test binary shares, \
                 so nothing of the rule was read"
            );
        };
        assert_eq!(
            answer.status,
            200,
            "case {case}: expected 200 from Invoke, got {} {}",
            answer.status,
            answer.text()
        );
        let held = answer.json();
        let argv = held["/tmp/wrapper-argv"].as_str().map(str::to_string);
        if records {
            // The record is the COMMAND the wrapper was handed, which is the interpreter of the
            // environment's own language installation and the runtime's own entry module — so
            // it names that module and carries more than one word.
            let written = argv.clone().unwrap_or_default();
            assert!(
                written.split_whitespace().count() >= 2
                    && written.contains("/var/runtime/bootstrap.py"),
                "case {case}: expected the handler to read the command the wrapper recorded, \
                 got {argv:?}"
            );
        } else {
            assert_eq!(
                argv, None,
                "case {case}: no program of this environment wrote that file, so the handler \
                 must find nothing there, got {argv:?}"
            );
        }
        let state = held["/tmp/agent/state"].as_str().map(str::to_string);
        assert_eq!(
            state.as_deref(),
            deeper,
            "case {case}: expected the handler to read {deeper:?} at the deeper path, got \
             {state:?} with {}",
            answer.text()
        );
    }
}
/// RULE, end to end: an invocation whose wrapper started NO runtime ran nothing, and is
/// answered the platform's own document for that end — a 200 carrying `Unhandled`, the class
/// of the failure and the sentence that states it, with the invocation's own id in it.
///
/// The rows differ along WHY no runtime started: a value naming a file the deployment does not
/// hold (an absolute path, and one relative to the function's own code), and a wrapper that
/// ended — with a failing status and with none — without ever starting the runtime it was
/// handed.
#[tokio::test]
async fn an_invocation_whose_wrapper_starts_no_runtime_fails_as_the_platform_states_it() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let layer = publish_layer(
        &router,
        "exec-wrapper-unstarted",
        &[
            ("exits", "#!/bin/sh\nexit 9\n"),
            ("returns", "#!/bin/sh\nexport WRAPPED=set-by-wrapper\n"),
        ],
    )
    .await;

    // (case, the wrapper the function names, the class the answer states, the sentence after
    // the invocation's own id)
    let rows: [(&str, &str, &str, String); 4] = [
        (
            "a file no layer holds",
            "/opt/absent",
            "Runtime.InvalidEntrypoint",
            "fork/exec /opt/absent: no such file or directory".to_string(),
        ),
        (
            "a file the package does not hold either",
            "instrument.sh",
            "Runtime.InvalidEntrypoint",
            "fork/exec instrument.sh: no such file or directory".to_string(),
        ),
        (
            "a wrapper that exited instead of starting the runtime",
            "/opt/exits",
            "Runtime.ExitError",
            "Runtime exited with error: exit status 9".to_string(),
        ),
        (
            "a wrapper that ended with no error status and started nothing",
            "/opt/returns",
            "Runtime.ExitError",
            "Runtime exited without providing a reason".to_string(),
        ),
    ];

    for (index, (case, wrapper, class, detail)) in rows.into_iter().enumerate() {
        let name = format!("exec-wrapper-unstarted-{index}");
        create_function(&router, &name, std::slice::from_ref(&layer), Some(wrapper)).await;
        let Some(answer) = invoked(&router, &name).await else {
            panic!(
                "case {case}: every invocation reported a bound this whole test binary shares, \
                 so nothing of the rule was read"
            );
        };
        assert_eq!(
            answer.status,
            200,
            "case {case}: expected 200 from Invoke, got {} {}",
            answer.status,
            answer.text()
        );
        let failure = answer.header(FUNCTION_ERROR_HEADER);
        assert_eq!(
            failure.as_deref(),
            Some(UNHANDLED),
            "case {case}: expected the invocation to be reported as failed, got {failure:?} \
             with {}",
            answer.text()
        );
        let request_id = answer
            .header(REQUEST_ID_HEADER)
            .unwrap_or_else(|| panic!("case {case}: the answer must report its request id"));
        assert_eq!(
            answer.json(),
            json!({
                "errorType": class,
                "errorMessage": format!("RequestId: {request_id} Error: {detail}"),
            }),
            "case {case}: expected the platform's own document for a runtime that never \
             started, got {}",
            answer.text()
        );
    }
}
