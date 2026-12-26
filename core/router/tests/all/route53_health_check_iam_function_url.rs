// SPDX-License-Identifier: CC0-1.0

//! What Route 53's health checkers report about an HTTPS health check whose endpoint is an AWS
//! Lambda function URL that admits only SIGNED callers — end to end over the assembled router,
//! with request authentication on.
//!
//! RULE: **a health checker's probe is an anonymous HTTP request to the endpoint the
//! configuration names, so what it observes is what that endpoint serves a caller holding no
//! credential: a function URL whose `AuthType` is `AWS_IAM` answers such a request `403
//! Forbidden`. An endpoint of this emulator is published as the `host:port` of the listener the
//! owning service opened, so a configuration naming only that endpoint's HOST — at the port its
//! scheme is served on, which is the port a client holding a host and nothing else dials — names
//! the same endpoint and is probed at the same listener. Every checker of the health check
//! reports the answer that listener served as its `StatusReport$Status` — the status, its reason
//! phrase and the address the checker resolved the endpoint to — which `GetHealthCheckStatus`
//! and `GetHealthCheckLastFailureReason` both report, one observation per health-checking
//! Region, each under that checker's own published address.**
//!
//! Two services have to agree for that to hold (Lambda serves the probed endpoint and refuses
//! the unsigned caller, Route 53 probes it and publishes what its checkers saw), and the refusal
//! only happens on a router that VERIFIES signatures, so the suite lives here: a crate-local
//! suite can only ever see one side of it. The Route 53 crate's own `endpoint_probe` tables pin
//! the description a rejected answer is reported as over every status and endpoint form; what
//! only this suite reaches is a real endpoint of this emulator rejecting a real probe.
//!
//! The companion half of the same scenario is the CALCULATED parent: a health check that
//! aggregates this one has no endpoint and no checkers of its own, so both observation readers
//! refuse it — before and after its child's checkers have reported.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, elements, form_encode, unescape};

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call is signed for and addressed in.
const REGION: &str = "us-east-1";

/// The function the URL below is published for, and the execution role it declares.
const FUNCTION: &str = "iam-guarded-url";
const ROLE: &str = "lambda-exec";

/// The `AuthType` the published URL carries: "set to `AWS_IAM` if you want to restrict access to
/// authenticated users only" (`CreateFunctionUrlConfig$AuthType`), which is what makes the
/// checkers' unsigned probe a request the endpoint does not admit.
const IAM_AUTH_TYPE: &str = "AWS_IAM";

/// The probe cadence and threshold the health check is created with, as the scenario sets them.
const REQUEST_INTERVAL: i64 = 30;
const FAILURE_THRESHOLD: i64 = 1;

/// The status an `AWS_IAM` function URL answers a caller it does not admit.
const FORBIDDEN_STATUS: u16 = 403;

/// How many health-checking Regions have to report before the scenario is satisfied: the
/// recorded behaviour names at least three distinct ones.
const REPORTING_REGIONS: usize = 3;

/// How long the suite waits for the checkers to publish what they observed, and how often it
/// looks meanwhile. Generous on purpose: what is waited for is the emulator's own accelerated
/// probe schedule, and the deadline is only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The credential every call below signs with: the pair this process publishes once request
/// authentication is on.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// Sign `request` for `signing_name` in [`REGION`], in the `Authorization` header an SDK
    /// request carries.
    fn sign(
        &self,
        request: http::Request<Vec<u8>>,
        signing_name: &str,
    ) -> http::Request<Vec<u8>> {
        crate::sigv4_request_signing::signed_request(
            request,
            signing_name,
            REGION,
            &self.key_id,
            &self.secret,
        )
    }
}

/// One signed Lambda `restJson1` call: its status and its parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    signer: &Signer,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let host = format!("lambda.{REGION}.amazonaws.com");
    let payload = body.map(|value| value.to_string().into_bytes()).unwrap_or_default();
    let built = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");
    let (parts, payload) = signer.sign(built, "lambda").into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One signed Route 53 `restXml` call: its status and its body as text.
async fn route53(
    router: &MultiServiceRouter,
    signer: &Signer,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, String) {
    let host = "route53.amazonaws.com";
    let built = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/xml")
        .body(body.as_bytes().to_vec())
        .expect("a well-formed request");
    let (parts, payload) = signer.sign(built, "route53").into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One signed form-encoded (query-protocol) call, as its status and its XML body.
async fn query(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let built = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
        .expect("a well-formed request");
    let (parts, payload) = signer.sign(built, signing_name).into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// The execution role the function declares, created in IAM so Lambda can resolve it: a role
/// Lambda itself may assume, which is what `CreateFunction` holds its `Role` against.
async fn created_role(router: &MultiServiceRouter, signer: &Signer) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "lambda.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = query(
        router,
        signer,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", ROLE),
            ("AssumeRolePolicyDocument", trust.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: creating the execution role must answer 200, got {status} with {created}"
    );
    element(&created, "Arn")
}

/// Create the function the URL is published for, and publish that URL with [`IAM_AUTH_TYPE`];
/// answer the `FunctionUrl` the control plane reports for it.
///
/// The function is waited for until it is `Active`, so what the endpoint serves does not change
/// under the checkers between one read and the next.
async fn published_function_url(router: &MultiServiceRouter, signer: &Signer) -> String {
    let role = created_role(router, signer).await;
    let (status, created) = lambda(
        router,
        signer,
        "POST",
        "/2015-03-31/functions",
        Some(&json!({
            "FunctionName": FUNCTION,
            "Role": role,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            // What the package holds is immaterial: what matters is what the ENDPOINT answers
            // an unsigned caller, which the oracle below reads rather than this suite assuming.
            "Code": {"ZipFile": "UEsDBAoAAAAAAAAAAAA="},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: creating the function must answer 201, got {status} with {created}"
    );
    let (status, url) = lambda(
        router,
        signer,
        "POST",
        &format!("/2021-10-31/functions/{FUNCTION}/url"),
        Some(&json!({ "AuthType": IAM_AUTH_TYPE })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: publishing the function URL must answer 201, got {status} with {url}"
    );
    wait_until_active(router, signer).await;
    url.get("FunctionUrl")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: the created URL must carry a FunctionUrl, got {url}"))
        .to_string()
}

/// Wait until the function reports `State` `Active`, so the answer its URL serves is settled
/// before any checker observes it.
async fn wait_until_active(router: &MultiServiceRouter, signer: &Signer) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, configuration) = lambda(
            router,
            signer,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: reading the function must answer 200, got {status} with {configuration}"
        );
        let state = configuration
            .get("Configuration")
            .and_then(|configuration| configuration.get("State"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if state == "Active" || Instant::now() >= deadline {
            assert_eq!(
                state, "Active",
                "setup: the function must come into service, got {configuration}"
            );
            return;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Where a client that holds nothing but `url` dials it: the host, the port and the path the
/// announced value names — the three members a health check's configuration carries, read off
/// the published endpoint exactly as a client following it does.
fn addressed(url: &str) -> (String, i64, String) {
    let rest = url
        .split_once("://")
        .map(|(_scheme, rest)| rest)
        .unwrap_or(url);
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|digit| digit.is_ascii_digit()) => (
            host.to_string(),
            port.parse::<i64>().expect("a numeric port"),
        ),
        // A published value carrying no port is reached on the port its scheme is served on,
        // which is what a health check of an HTTPS endpoint names.
        _ => (authority.to_string(), HTTPS_PORT),
    };
    (host, port, path)
}

/// The port an HTTPS endpoint's scheme is served on, which is the port a client that holds only
/// the HOST of a published endpoint dials — RFC 9110 fixes it, and AWS serves every endpoint of
/// its own there.
const HTTPS_PORT: i64 = 443;

/// Create the HTTPS health check of `host`/`port`/`path` and answer its id.
async fn created_health_check(
    router: &MultiServiceRouter,
    signer: &Signer,
    reference: &str,
    config: &str,
) -> String {
    let (status, created) = route53(
        router,
        signer,
        "POST",
        "/2013-04-01/healthcheck",
        &format!(
            "<CreateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <CallerReference>{reference}</CallerReference>\
             <HealthCheckConfig>{config}</HealthCheckConfig>\
             </CreateHealthCheckRequest>"
        ),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: creating the health check {reference} must answer 201, got {status} with {created}"
    );
    element(&created, "Id")
}

/// What `GetHealthCheckLastFailureReason` reports for `id`: its status, and the
/// `(Region, IPAddress, Status)` of every observation it carries.
async fn last_failure_reason(
    router: &MultiServiceRouter,
    signer: &Signer,
    id: &str,
) -> (u16, String, Vec<(String, String, String)>) {
    observations_of(router, signer, id, "lastfailurereason").await
}

/// The same, as `GetHealthCheckStatus` reports it — the whole report, of which the last failure
/// reason is the failing part.
async fn health_check_status(
    router: &MultiServiceRouter,
    signer: &Signer,
    id: &str,
) -> (u16, String, Vec<(String, String, String)>) {
    observations_of(router, signer, id, "status").await
}

/// The one reading both observation readers are read with.
async fn observations_of(
    router: &MultiServiceRouter,
    signer: &Signer,
    id: &str,
    reader: &str,
) -> (u16, String, Vec<(String, String, String)>) {
    let (status, body) = route53(
        router,
        signer,
        "GET",
        &format!("/2013-04-01/healthcheck/{id}/{reader}"),
        "",
    )
    .await;
    let observations: Vec<(String, String, String)> = elements(&body, "Region")
        .into_iter()
        .zip(elements(&body, "IPAddress"))
        .zip(elements(&body, "Status"))
        .map(|((region, address), status)| (region, address, status))
        .collect();
    (status, body, observations)
}

/// RULE (above): the checkers of a health check pointed at a function URL report the answer that
/// endpoint serves their unsigned probe, naming the address they reached it at — whether the
/// configuration names the published `host:port` or the endpoint's HOST alone, and whether the
/// `AuthType` refuses an unsigned caller or admits one — while the CALCULATED parent that
/// aggregates the check is refused both readers of per-checker observations, because it has no
/// checkers of its own.
#[test]
fn the_checkers_of_a_function_url_report_the_answer_it_served_them() {
    std::thread::Builder::new()
        .name("route53-health-check-iam-function-url".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

async fn drive() {
    probed_through_a_function_url().await;
}

/// Publish an `AWS_IAM` function URL, then assert that the checkers of a health check naming
/// that endpoint report what the endpoint itself serves their unsigned probe — both when the
/// configuration names the published `host:port` and the path within it, and when it names the
/// endpoint's HOST alone at the port its scheme is served on.
///
/// What the checkers owe is COMPUTED from what the endpoint answered ([`served_unsigned`], read
/// at the address the endpoint answers at), so a row cannot pass on a status this emulator made
/// up in place of the endpoint's.
async fn probed_through_a_function_url() {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    // Request authentication ON, as the emulator serves traffic: every call below carries this
    // process's own signature, and the checkers' probe carries none — which is what the
    // endpoint's `AuthType` decides on.
    router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    let url = published_function_url(&router, &signer).await;
    let (host, port, path) = addressed(&url);

    // The two ways a client names that endpoint in a health check: the published value as a
    // client FOLLOWING it dials it — the `host:port` the owning service opened a listener at,
    // and the path within it — and the value's HOST alone at the port its scheme is served on,
    // which is every member a client that read the endpoint's hostname out of it holds.
    let rows: [(&str, i64, String); 2] = [
        (
            "the published endpoint, as a client following the value dials it",
            port,
            path,
        ),
        (
            "the endpoint's host alone, at the port its scheme is served on",
            HTTPS_PORT,
            "/".to_string(),
        ),
    ];

    let mut children: Vec<String> = Vec::new();
    for (index, (case, at_port, resource_path)) in rows.into_iter().enumerate() {
        let case = case.to_string();
        // The oracle the checkers are compared against: what that endpoint really serves a
        // caller holding no credential, fetched at the address the endpoint ANSWERS at (the
        // published one) and for the path this row's check requests, exactly as a checker's
        // probe fetches it.
        let answered = served_unsigned(&router, &host, port, &resource_path).await;
        assert_eq!(
            answered, FORBIDDEN_STATUS,
            "setup {case:?}: an AWS_IAM function URL must refuse an unsigned caller, got \
             {answered}"
        );
        let child = created_health_check(
            &router,
            &signer,
            &format!("function-url-child-{index}"),
            &format!(
                "<Type>HTTPS</Type><FullyQualifiedDomainName>{host}</FullyQualifiedDomainName>\
                 <Port>{at_port}</Port><ResourcePath>{resource_path}</ResourcePath>\
                 <EnableSNI>true</EnableSNI>\
                 <RequestInterval>{REQUEST_INTERVAL}</RequestInterval>\
                 <FailureThreshold>{FAILURE_THRESHOLD}</FailureThreshold>"
            ),
        )
        .await;
        assert_the_checkers_report(&router, &signer, &child, &host, answered, &case).await;
        children.push(child);
    }

    // The CALCULATED parent aggregating one of those checks has no endpoint and no checkers, so
    // the same reader refuses it — with the sentence the service words that refusal in — while
    // its child is being reported on.
    let child = children.first().expect("a child health check was created");
    let parent = created_health_check(
        &router,
        &signer,
        "function-url-parent",
        &format!(
            "<Type>CALCULATED</Type><HealthThreshold>1</HealthThreshold>\
             <ChildHealthChecks><ChildHealthCheck>{child}</ChildHealthCheck></ChildHealthChecks>"
        ),
    )
    .await;
    let (status, body, observations) = last_failure_reason(&router, &signer, &parent).await;
    assert_eq!(
        status, 400,
        "a calculated health check has no checker observations to report, got {status} with {body}"
    );
    assert_eq!(
        (
            unescape(&element(&body, "Code")).as_str(),
            unescape(&element(&body, "Message")).as_str()
        ),
        (
            "InvalidInput",
            "Invalid parameter : To get the status of a calculated health check, use either the \
             Route 53 console or the CloudWatch console. The GetHealthCheckStatus action can't \
             return the health of calculated health checks."
        ),
        "expected the calculated-health-check refusal, got {body} with {observations:?}"
    );
}

/// The status the endpoint at `host:port` answers a request for `path` that carries no
/// credential at all — the oracle every assertion below is made against, fetched exactly as a
/// checker's probe fetches it.
async fn served_unsigned(
    router: &MultiServiceRouter,
    host: &str,
    port: i64,
    path: &str,
) -> u16 {
    let unsigned = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}:{port}{path}"))
        .header("host", format!("{host}:{port}"))
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    router.dispatch(unsigned).await.status().as_u16()
}

/// Wait for the checkers of `id` to publish what they observed, and assert they all report the
/// answer the endpoint served (`answered`): one observation per checker, each under its own
/// Region and its own published address — never the endpoint's own, `endpoint` — and each
/// `StatusReport$Status` the description Route 53 words that answer as.
///
/// An answer the request types accept ("an HTTP status code of 200 or greater and less than 400")
/// is a PASSING observation, so there the status reader reports the success and the last-failure
/// reader reports no checker at all; every other answer is the failure both readers describe.
async fn assert_the_checkers_report(
    router: &MultiServiceRouter,
    signer: &Signer,
    id: &str,
    endpoint: &str,
    answered: u16,
    case: &str,
) {
    let reason = http::StatusCode::from_u16(answered)
        .ok()
        .and_then(|status| status.canonical_reason())
        .unwrap_or_default();
    let accepted = (LOWEST_ACCEPTED_STATUS..FIRST_REJECTED_STATUS).contains(&answered);
    let expected = match accepted {
        true => format!("Success: HTTP Status Code {answered}, {reason}"),
        false => format!("Failure: HTTP Status Code {answered}, {reason}. Resolved IP: "),
    };
    let deadline = Instant::now() + DEADLINE;
    let observations = loop {
        let (status, body, observations) = health_check_status(router, signer, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the status of an endpoint check must be served, got {status} with \
             {body}"
        );
        let reporting = observations.len() >= REPORTING_REGIONS
            && observations
                .iter()
                .all(|(_region, _address, status)| status.starts_with(&expected));
        if reporting || Instant::now() >= deadline {
            assert!(
                reporting,
                "case {case:?}: expected every checker to report {expected:?}, got \
                 {observations:?}; body {body}"
            );
            break observations;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    };

    // Each observation is one checker's: its own Region, its own published address, and never
    // the endpoint's own.
    let regions: std::collections::BTreeSet<&String> =
        observations.iter().map(|(region, _, _)| region).collect();
    let addresses: std::collections::BTreeSet<&String> =
        observations.iter().map(|(_, address, _)| address).collect();
    assert!(
        regions.len() == observations.len() && addresses.len() == observations.len(),
        "case {case:?}: every observation names a checker of its own, got {observations:?}"
    );
    assert!(
        !addresses.iter().any(|address| *address == endpoint),
        "case {case:?}: a checker's address is never the endpoint's own, got {observations:?}"
    );

    // The last failure reason is the failing part of that same report: every checker for an
    // answer the request types reject, and no checker at all for one they accept.
    let (status, body, failing) = last_failure_reason(router, signer, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the last failure reason of an endpoint check must be served, got \
         {status} with {body}"
    );
    let owed = match accepted {
        true => Vec::new(),
        false => observations,
    };
    assert_eq!(
        failing, owed,
        "case {case:?}: expected the checkers reporting a failure {owed:?}, got {failing:?}"
    );
}

/// The lowest and the first excluded status of an answer the request types accept:
/// `HealthCheckType` — Route 53 "waits for an HTTP status code of 200 or greater and less than
/// 400".
const LOWEST_ACCEPTED_STATUS: u16 = 200;
const FIRST_REJECTED_STATUS: u16 = 400;
