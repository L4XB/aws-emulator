// SPDX-License-Identifier: CC0-1.0

//! The address `CreateFunctionUrlConfig` PUBLISHES for a function, DIALLED from outside the
//! emulator process, and the `AWS/Lambda` series the invocations that address carries raise —
//! on the emulator a client STARTS: the built binary, on its own port, with request
//! authentication on.
//!
//! RULE: **`FunctionUrlConfig$FunctionUrl` is "the HTTP URL endpoint for your function", so the
//! value this emulator publishes is an address IT answers on — dialable as given by a client
//! that holds nothing but that value and no credential at all — and a request made there
//! INVOKES the function behind it. Lambda meters that invocation on the invoked function's own
//! `AWS/Lambda` series exactly as it meters an `Invoke` API call: one `Invocations` count, one
//! `Duration` measurement and one `Errors` indicator per run, under the same `FunctionName`
//! dimension — so `GetMetricData` over a function driven only through its published URL and
//! over one driven only through `Invoke` reports the same datapoints for the same traffic.**
//!
//! Only a STARTED emulator can pin the first half of that: an address is served or not served
//! by a listening process, and a client that was handed one has that string and nothing else. A
//! published value naming a host no resolver on this machine maps back to the emulator, or a
//! port nothing accepts a connection on, is indistinguishable — to the client holding it — from
//! a function URL that serves nothing, and no metric can be observed for traffic that never
//! left the client. So every request below is sent by DIALLING the published value verbatim
//! (`dialled`), over the certificate that start published; a value that is not served fails
//! this suite at the dial.
//!
//! The owning crate's own suites span what the metering rule generalises over in process —
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/function_url_invocation_series.rs`
//! over the handler's outcome, the addressings and the request's shape, and
//! `.../function_url_signed_request_metering.rs` over a signed `AWS_IAM` URL. What only this
//! suite reaches is the published value being an address a client OUTSIDE this process can
//! reach, and the comparison of the two surfaces' series as a monitoring client makes it:
//! CloudWatch's own `GetMetricData`, the call a dashboard resolves a series with.
//!
//! The rows differ along what the rule generalises over: the method the client sends, the path
//! WITHIN the URL (its root, a flat one and a nested one), whether a query string and a request
//! body travel with it, and what the run comes to (a handler that describes a response, and one
//! that raises — which this plane answers as a bad gateway while `Invoke` answers the error
//! payload, and which both surfaces meter as one failed invocation). Each row drives the same
//! traffic through both surfaces, so the two series are compared on every row rather than once
//! at the end.
//!
//! The started binary is the harness [`Started`] the sibling started-emulator suites share;
//! nothing here starts the binary, signs a call or trusts a certificate a second time.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};

/// The stack that declares the execution role and the two functions, and the names it gives
/// them: one driven only through its published function URL, one only through `Invoke`.
const STACK: &str = "lambda-url-metering-legs";
const URL_LEG_FUNCTION: &str = "url-leg-metered";
const INVOKE_LEG_FUNCTION: &str = "invoke-leg-metered";

/// The runtime both functions are created with, and the handler their package exposes.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.handler";

/// The `Timeout` both functions carry, in seconds. Generous on purpose: nothing here measures
/// how fast the host gets through the handler, and a run stopped at this deadline would be
/// reported as a failure no handler raised. Well inside the range the model allows the member
/// (`smithy_query(query="shape", shape="Timeout")`: 1 to 5400).
const GENEROUS_TIMEOUT_SECS: u64 = 300;

/// The `AuthType` the published URL carries: "set to NONE if you want to bypass IAM
/// authentication to create a public endpoint" (`CreateFunctionUrlConfig$AuthType`), so the
/// function's own resource-based policy is what admits the anonymous caller the dials below are.
const PUBLIC_AUTH_TYPE: &str = "NONE";

/// The `State` a function serves invocations in: "the function is ready to be invoked".
const ACTIVE: &str = "Active";

/// The namespace Lambda's own metrics live in, the names the AWS Lambda metric reference gives
/// the three series under test, and the dimension it reports them per. Written as literals from
/// that reference rather than read from the crate's constants, so a series published under a
/// name no AWS reader would ask for fails here instead of agreeing with itself.
const NAMESPACE: &str = "AWS/Lambda";
const INVOCATIONS_SERIES: &str = "Invocations";
const DURATION_SERIES: &str = "Duration";
const ERRORS_SERIES: &str = "Errors";
const FUNCTION_DIMENSION: &str = "FunctionName";

/// The `Period` every query reads at, in seconds: the one-minute granularity Lambda's own
/// series are stored at.
const PERIOD_SECS: i64 = 60;

/// How far either side of now a query's window reaches, in seconds. Wide on purpose, and summed
/// across its periods: a run of requests can straddle a minute boundary, and no assertion here
/// is about where in the window a measurement landed.
const WINDOW_SECS: f64 = 900.0;

/// CloudWatch's `X-Amz-Target` prefix, its signing name (`sigv4Name: monitoring`) and the
/// content type its `awsJson1_0` wire carries.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";
const CLOUDWATCH_CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// The bounds the model puts on the published value
/// (`smithy_query(query="shape", shape="FunctionUrl")`: `@length(min: 40, max: 100)`).
const FUNCTION_URL_MIN_LEN: usize = 40;
const FUNCTION_URL_MAX_LEN: usize = 100;

/// Where the function operations of the 2015-03-31 API date are bound, and where the function
/// URL operations of the 2021-10-31 one are.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";
const FUNCTION_URL_URI: &str = "/2021-10-31/functions";

/// How long a condition another service owes is waited for — the stack settling, a function
/// reaching `Active`, a series holding what the traffic already answered owes it — and how
/// often this suite looks meanwhile. Every wait is on a CONDITION and leaves as soon as it
/// holds; the deadline is generous, so a loaded host spends none of it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// The member the handler reports the path it served under, and the status it describes for a
/// request it answers.
const SERVED_MEMBER: &str = "served";
const SERVED_STATUS: u16 = 200;

/// The status this plane answers for a run that described no response at all.
const BAD_GATEWAY: u16 = 502;

/// The handler both functions run. It branches on the path the request arrived under, which is
/// `rawPath` in the payload-format-2.0 event a function URL hands it and the member an `Invoke`
/// payload below carries — so ONE package serves both surfaces and a row's traffic is the same
/// work whichever surface started it.
const HANDLER_SOURCE: &str = r#"import json


def handler(event, context):
    path = event.get("rawPath") or "/"
    if path.endswith("/raise"):
        raise RuntimeError("this invocation failed on purpose")
    return {"statusCode": 200, "body": json.dumps({"served": path})}
"#;

/// Now, in the epoch seconds a stored datapoint is stamped with.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// One Lambda `restJson1` call on the started emulator, as its status and its parsed body.
fn lambda(emulator: &Started, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let (status, text) = emulator.call(
        "lambda",
        method,
        path,
        &[("content-type", "application/json")],
        payload.into_bytes(),
    );
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// One CloudWatch call, which must answer 200.
fn cloudwatch(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, text) = emulator.rpc(
        CLOUDWATCH_SIGNING_NAME,
        &format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
        CLOUDWATCH_CONTENT_TYPE,
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CloudWatch {operation} must answer 200, got {status} with {text}; the \
         log:\n{}",
        emulator.log()
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The stack both legs are deployed by: the execution role, and the two functions running as
/// it. The inline source is archived into a deployment package by CloudFormation, which is how a
/// function whose handler is written here comes to exist at all.
fn wiring() -> Value {
    let function = |name: &str| {
        json!({
            "Type": "AWS::Lambda::Function",
            "Properties": {
                "FunctionName": name,
                "Runtime": RUNTIME,
                "Handler": HANDLER,
                "Role": { "Fn::GetAtt": ["HandlerRole", "Arn"] },
                "Timeout": GENEROUS_TIMEOUT_SECS,
                "Code": { "ZipFile": HANDLER_SOURCE },
            },
        })
    };
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "HandlerRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    // The log delivery of AWS's own basic execution policy and nothing else:
                    // neither handler calls any service.
                    "Policies": [{
                        "PolicyName": "basic-execution",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "logs:CreateLogGroup",
                                    "logs:CreateLogStream",
                                    "logs:PutLogEvents",
                                ],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "UrlLeg": function(URL_LEG_FUNCTION),
            "InvokeLeg": function(INVOKE_LEG_FUNCTION),
        },
        "Outputs": {
            // "Ref returns the function name", which is the id every call below is made with.
            "UrlLegFunction": { "Value": { "Ref": "UrlLeg" } },
            "InvokeLegFunction": { "Value": { "Ref": "InvokeLeg" } },
        },
    })
}

/// Wait until Lambda reports `function` invocable — a span that service owes, polled for rather
/// than slept through.
fn wait_until_active(emulator: &Started, case: &str, function: &str) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < giving_up_at {
        let (_, configuration) = lambda(
            emulator,
            "GET",
            &format!("{FUNCTIONS_URI}/{function}/configuration"),
            None,
        );
        if configuration["State"].as_str() == Some(ACTIVE) {
            return;
        }
        last = configuration;
        std::thread::sleep(LOOK_INTERVAL);
    }
    panic!(
        "case {case:?}: {function} never reached {ACTIVE}, last read {last}; the log:\n{}",
        emulator.log()
    );
}

/// Give `function` a public function URL and answer the address it PUBLISHED, once the grants a
/// request carrying no credential needs are in place.
fn given_published_url(emulator: &Started, case: &str, function: &str) -> String {
    let (status, created) = lambda(
        emulator,
        "POST",
        &format!("{FUNCTION_URL_URI}/{function}/url"),
        Some(&json!({ "AuthType": PUBLIC_AUTH_TYPE })),
    );
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFunctionUrlConfig must answer 201, got {status} with {created}; \
         the log:\n{}",
        emulator.log()
    );
    // `AuthType=NONE` leaves IAM out of it, so the function's own policy is what admits the
    // anonymous caller — for both actions such a request is performed under, the endpoint's own
    // and the invocation behind it.
    for (sid, action) in [
        ("public-url", "lambda:InvokeFunctionUrl"),
        ("public-invoke", "lambda:InvokeFunction"),
    ] {
        let (status, granted) = lambda(
            emulator,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/policy"),
            Some(&json!({
                "StatementId": sid,
                "Action": action,
                "Principal": "*",
                "FunctionUrlAuthType": PUBLIC_AUTH_TYPE,
            })),
        );
        assert_eq!(
            status, 201,
            "case {case:?}: AddPermission({action}) must answer 201, got {status} with \
             {granted}; the log:\n{}",
            emulator.log()
        );
    }

    let published = created["FunctionUrl"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateFunctionUrlConfig published no FunctionUrl: {created}")
        })
        .to_string();
    assert!(
        published.starts_with("https://"),
        "case {case:?}: a function URL is an HTTPS endpoint, so the published {published:?} must \
         be one"
    );
    assert!(
        (FUNCTION_URL_MIN_LEN..=FUNCTION_URL_MAX_LEN).contains(&published.len()),
        "case {case:?}: the published {published:?} is {} characters, outside the \
         {FUNCTION_URL_MIN_LEN}..{FUNCTION_URL_MAX_LEN} the model allows FunctionUrl",
        published.len()
    );

    // Every later read of the same function URL reports the same address: a consumer that
    // stored the value and one that reads it back cannot be handed two different endpoints.
    let (status, read) = lambda(
        emulator,
        "GET",
        &format!("{FUNCTION_URL_URI}/{function}/url"),
        None,
    );
    assert_eq!(
        (status, read["FunctionUrl"].as_str()),
        (200, Some(published.as_str())),
        "case {case:?}: GetFunctionUrlConfig must report the published {published:?}, got \
         {status} with {read}"
    );
    published
}

/// What a client holding the published value SENDS: the value itself, with the path within the
/// URL and the query string of the row appended, which is what a consumer of such an endpoint
/// appends to it.
fn target(published: &str, path: &str, query: &str) -> String {
    format!("{}{path}{query}", published.trim_end_matches('/'))
}

/// One request made by DIALLING the published address verbatim, carrying no credential of any
/// kind — the position a client handed a function URL is in. It goes over the client that
/// trusts the certificate this start published, so an answer means the EMULATOR answered at the
/// address it published; a value no listener of this process is reachable at fails here, which
/// is the whole of the first half of the rule.
fn dialled(emulator: &Started, case: &str, url: &str, made: &Request) -> (u16, String) {
    let method = reqwest::Method::from_bytes(made.method.as_bytes()).expect("a usable method");
    let mut request = emulator.client().request(method, url);
    if !made.body.is_empty() {
        request = request
            .header("content-type", "application/json")
            .body(made.body.to_string());
    }
    let answered = request.send().unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the emulator published an address nothing answered at: {url} \
             ({error}); the log:\n{}",
            emulator.log()
        )
    });
    let status = answered.status().as_u16();
    (status, answered.text().unwrap_or_default())
}

/// What the three series report for one function: the `Invocations` they counted, how many
/// `Duration` measurements they hold and what `Errors` sums to.
///
/// Only the quantities the two surfaces must AGREE on are here. The milliseconds a run took are
/// each run's own, so they are not a value one surface owes another; what the rule says about
/// `Duration` is that a measurement of every run is published, which is its sample count.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Reading {
    invocations: f64,
    duration_samples: f64,
    errors: f64,
}

/// What `GetMetricData` — the call a dashboard resolves a series with — answers for the three
/// series of `function`, summed across the periods of the window.
fn series(emulator: &Started, case: &str, function: &str) -> Reading {
    let now = now_secs();
    let query = |id: &str, metric: &str, stat: &str| {
        json!({
            "Id": id,
            "MetricStat": {
                "Metric": {
                    "Namespace": NAMESPACE,
                    "MetricName": metric,
                    "Dimensions": [{ "Name": FUNCTION_DIMENSION, "Value": function }],
                },
                "Period": PERIOD_SECS,
                "Stat": stat,
            },
        })
    };
    let answered = cloudwatch(
        emulator,
        case,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [
                query("invocations", INVOCATIONS_SERIES, "Sum"),
                query("durations", DURATION_SERIES, "SampleCount"),
                query("errors", ERRORS_SERIES, "Sum"),
            ],
            "StartTime": now - WINDOW_SECS,
            "EndTime": now + WINDOW_SECS,
        }),
    );
    let results = answered["MetricDataResults"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let total = |id: &str| {
        results
            .iter()
            .filter(|result| result["Id"].as_str() == Some(id))
            .flat_map(|result| result["Values"].as_array().cloned().unwrap_or_default())
            .filter_map(|value| value.as_f64())
            .sum()
    };
    Reading {
        invocations: total("invocations"),
        duration_samples: total("durations"),
        errors: total("errors"),
    }
}

/// The reading of `function`'s series once it holds `expected`, or the last one seen when the
/// deadline passes — which is what then fails the assertion with what it did report.
///
/// Every datapoint waited for is owed by a request that has ALREADY been answered, so what is
/// waited for is a condition rather than anything a clock schedules.
fn settled_series(emulator: &Started, case: &str, function: &str, expected: Reading) -> Reading {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reading = series(emulator, case, function);
        if reading == expected || Instant::now() >= giving_up_at {
            return reading;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// One request a row makes, to the published URL and — as the same work through the other
/// surface — to `Invoke`.
#[derive(Clone, Copy, Debug)]
struct Request {
    method: &'static str,
    /// The path WITHIN the URL, which is what the handler branches on.
    path: &'static str,
    /// The query string the request carries, empty for one that carries none.
    query: &'static str,
    /// The request body, empty for one that carries none.
    body: &'static str,
}

/// One row: the request it makes through both surfaces, the status the published address answers
/// it with, and whether the run it starts comes to a function error.
struct Row {
    case: &'static str,
    request: Request,
    status: u16,
    errored: bool,
}

/// The rows. Each makes ONE request through each surface, so the running totals the assertions
/// are made against are the rows seen so far.
const ROWS: &[Row] = &[
    Row {
        case: "a bare GET of the published address itself",
        request: Request {
            method: "GET",
            path: "/",
            query: "",
            body: "",
        },
        status: SERVED_STATUS,
        errored: false,
    },
    Row {
        case: "a POST carrying a JSON document",
        request: Request {
            method: "POST",
            path: "/orders",
            query: "",
            body: r#"{"order":"a"}"#,
        },
        status: SERVED_STATUS,
        errored: false,
    },
    Row {
        case: "a PUT of a nested path carrying a query string",
        request: Request {
            method: "PUT",
            path: "/orders/42",
            query: "?copies=2&label=the%20first",
            body: r#"{"order":"b"}"#,
        },
        status: SERVED_STATUS,
        errored: false,
    },
    Row {
        case: "a DELETE of a nested path",
        request: Request {
            method: "DELETE",
            path: "/orders/42",
            query: "",
            body: "",
        },
        status: SERVED_STATUS,
        errored: false,
    },
    Row {
        case: "a request whose handler raises",
        request: Request {
            method: "GET",
            path: "/raise",
            query: "",
            body: "",
        },
        status: BAD_GATEWAY,
        errored: true,
    },
];

/// RULE: the published `FunctionUrl` is an address this emulator answers on, a request made
/// there invokes the function, and the `AWS/Lambda` series of a function driven only through
/// its published URL reports the same `Invocations`, `Duration` and `Errors` datapoints as the
/// series of one driven only through the `Invoke` API by the same traffic.
#[test]
fn the_published_function_url_is_served_and_meters_as_the_invoke_api_does() {
    let case = "a function URL published by a started emulator";
    let emulator = Started::start();

    let outputs = deployed(&emulator, case, STACK, &wiring().to_string());
    let url_leg = output(&outputs, case, "UrlLegFunction");
    let invoke_leg = output(&outputs, case, "InvokeLegFunction");
    for function in [&url_leg, &invoke_leg] {
        wait_until_active(&emulator, case, function);
    }
    let published = given_published_url(&emulator, case, &url_leg);

    let mut expected = Reading::default();
    for row in ROWS {
        let case = row.case;

        // The URL leg: the published value, dialled as given with this row's path, query and
        // body appended.
        let url = target(&published, row.request.path, row.request.query);
        let (status, body) = dialled(&emulator, case, &url, &row.request);
        assert_eq!(
            status, row.status,
            "case {case:?}: {url} must be answered {}, got {status} with {body:?}; the log:\n{}",
            row.status,
            emulator.log()
        );
        if !row.errored {
            let served = serde_json::from_str::<Value>(&body)
                .unwrap_or(Value::Null)
                .get(SERVED_MEMBER)
                .and_then(Value::as_str)
                .map(ToString::to_string);
            assert!(
                served
                    .as_deref()
                    .is_some_and(|served| served.ends_with(row.request.path)),
                "case {case:?}: {url} must be answered by the function, which reports the path \
                 it served — expected one ending in {:?}, got {served:?} out of {body:?}",
                row.request.path
            );
        }

        // The INVOKE leg: the same work on the other function, through the API an SDK calls.
        let (status, answered) = lambda(
            &emulator,
            "POST",
            &format!("{FUNCTIONS_URI}/{invoke_leg}/invocations"),
            Some(&json!({ "rawPath": row.request.path })),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: Invoke of {invoke_leg} must answer the run, got {status} with \
             {answered}; the log:\n{}",
            emulator.log()
        );
        assert_eq!(
            answered["errorType"].is_string(),
            row.errored,
            "case {case:?}: Invoke of {invoke_leg} must report {}a function error, got {answered}",
            if row.errored { "" } else { "no " }
        );

        expected = Reading {
            invocations: expected.invocations + 1.0,
            duration_samples: expected.duration_samples + 1.0,
            errors: expected.errors + if row.errored { 1.0 } else { 0.0 },
        };

        let through_the_url = settled_series(&emulator, case, &url_leg, expected);
        assert_eq!(
            through_the_url, expected,
            "case {case:?}: the {NAMESPACE} series of {url_leg} must report {expected:?} for the \
             requests made at its published address, got {through_the_url:?}; the log:\n{}",
            emulator.log()
        );
        let through_invoke = settled_series(&emulator, case, &invoke_leg, expected);
        assert_eq!(
            through_invoke, expected,
            "case {case:?}: the {NAMESPACE} series of {invoke_leg} must report {expected:?} for \
             the same traffic through Invoke, got {through_invoke:?}; the log:\n{}",
            emulator.log()
        );
        assert_eq!(
            through_the_url, through_invoke,
            "case {case:?}: the two surfaces must be metered alike — {url_leg} reports \
             {through_the_url:?} and {invoke_leg} reports {through_invoke:?}"
        );
    }

    // Reading the series changes nothing a later reader sees.
    let again = series(&emulator, case, &url_leg);
    assert_eq!(
        again, expected,
        "case {case:?}: a second read of the {NAMESPACE} series of {url_leg} must report the \
         same {expected:?}, got {again:?}"
    );
}
