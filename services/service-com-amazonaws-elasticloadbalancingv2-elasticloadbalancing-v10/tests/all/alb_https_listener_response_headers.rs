// SPDX-License-Identifier: CC0-1.0

//! The response headers an Application Load Balancer's HTTPS listener sends, observed the way a
//! client observes them: over a real TLS connection to the address the load balancer published,
//! in front of a TARGET of its own whose answer carries headers the listener must leave alone.
//!
//! RULE under test: **a listener applies its `routing.http.response.*` attributes to every
//! answer it sends, whatever produced that answer and whichever transport carried the request.**
//! `ListenerAttribute$Key` documents the two this suite drives — the switch
//! `routing.http.response.server.enabled` ("enables you to allow or remove the HTTP response
//! server header") and `routing.http.response.strict_transport_security.header_value`
//! ("informs browsers that the site should only be accessed using HTTPS") — and the rule is one
//! rule over both: while the switch allows it the load balancer names ITSELF in the `Server`
//! header of the answer, in place of whatever the target said; once a caller removes it the load
//! balancer adds nothing under that name and the target's OWN `Server` header reaches the
//! client unchanged; and a header-value attribute carrying a value adds that header once beside
//! whatever the target already sent, while the empty string — the value the collection reports
//! until a caller writes one — adds nothing.
//!
//! Why it is a suite of its own beside `alb_listener_response_headers.rs`, which tables the
//! whole attribute family: that one drives the plane over the router, in the clear, against the
//! listener's own `fixed-response` action. This one drives the same rule through the socket the
//! load balancer is SERVED on, under TLS the listener terminates with the certificate
//! Certificate Manager holds for it, against an answer a TARGET produced — the three things a
//! client of an HTTPS listener in front of a target does that the first suite does not. So a
//! rewriting that works only for an answer the load balancer produced itself, or only on a
//! connection in the clear, fails here.
//!
//! The rows span what the rule generalises over: the three states the pair of attributes can be
//! in (never written, written, written back to the defaults) against the three kinds of answer a
//! target sends (one carrying no headers of its own, one carrying its own `Server` and its own
//! `Strict-Transport-Security`, and a plain answer), with every leg read off the wire.
//!
//! Nothing here is canned: the attributes are written through `ModifyListenerAttributes` and
//! read back through `DescribeListenerAttributes`, the certificate is one a client really
//! imported, and the answers come from a function Lambda really runs.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::alb_https_listener_tls::{
    handshake, import, is_reachable_authority, make_active, mint, EXCHANGE_TIMEOUT,
};
use crate::alb_lambda_target_published_address::lambda;
use crate::provisioning_loop::{action, call, p};

/// The two attributes this suite drives, as `ListenerAttribute$Key` spells them.
const SERVER_ENABLED: &str = "routing.http.response.server.enabled";
/// See [`SERVER_ENABLED`].
const HSTS_VALUE: &str = "routing.http.response.strict_transport_security.header_value";

/// What an Application Load Balancer names itself in the `Server` header of an answer it sends
/// while the switch allows it.
const LOAD_BALANCER_SERVER: &str = "awselb/2.0";

/// The value a caller configures the listener's `Strict-Transport-Security` header with.
const CONFIGURED_HSTS: &str = "max-age=31536000; includeSubDomains";

/// The headers the TARGET sends on the path that carries its own: a `Server` of its own, which
/// the load balancer must leave alone once its own is removed, and an HSTS value of its own,
/// which the configured value travels BESIDE rather than replacing.
const TARGET_SERVER: &str = "gunicorn/20.1.0";
/// See [`TARGET_SERVER`].
const TARGET_HSTS: &str = "max-age=60";

/// The name the certificate covers and the client asks for, which is also the `Host` of every
/// request below.
const SERVED_NAME: &str = "headers.listener.example.com";

/// The function the load balancer forwards to, and what it is created with.
const FUNCTION: &str = "listener-header-target";
/// See [`FUNCTION`].
const ROLE: &str = "arn:aws:iam::000000000000:role/listener-header-target";
/// See [`FUNCTION`].
const RUNTIME: &str = "python3.12";
/// See [`FUNCTION`].
const HANDLER: &str = "lambda_function.handler";

/// The handler the target runs: the path decides which headers of its OWN the answer carries —
/// none, its own `Server` and `Strict-Transport-Security`, or a plain answer with neither.
const HANDLER_SOURCE: &str = r#"
def handler(event, context):
    path = (event.get("path") or "/").strip("/")
    if path == "own":
        return {
            "statusCode": 200,
            "headers": {
                "content-type": "text/plain",
                "server": "gunicorn/20.1.0",
                "strict-transport-security": "max-age=60",
            },
            "body": "own-headers",
        }
    if path == "bare":
        return {"statusCode": 200, "body": "bare"}
    return {
        "statusCode": 200,
        "headers": {"content-type": "text/plain"},
        "body": "plain",
    }
"#;

/// The paths the legs probe, one per kind of answer the target sends.
const PROBED: [&str; 3] = ["/bare", "/own", "/plain"];

/// This service, Certificate Manager and Lambda over ONE shared engine: the certificate the
/// listener presents is one a client imported into the service that HOLDS certificates, and the
/// answer the listener rewrites is one the function Lambda runs produced.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// A .zip deployment package holding [`HANDLER_SOURCE`], written in memory the way a caller
/// uploads one.
fn package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(HANDLER_SOURCE.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// One answered request, as it came off the TLS connection: the status and every header, in the
/// order the answer carried them.
struct Answered {
    status: u16,
    headers: Vec<(String, String)>,
}

impl Answered {
    /// Every value the answer carries under `name`, in order — a list, because what the rule is
    /// about is how MANY copies of a header travel.
    fn values(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(held, _value)| held.eq_ignore_ascii_case(name))
            .map(|(_held, value)| value.as_str())
            .collect()
    }
}

/// Dial the published address, complete the handshake asking for [`SERVED_NAME`], and exchange
/// one request for `path` on it — one connection per probe, as a client that reads one answer
/// makes.
async fn probe(case: &str, published: &str, path: &str) -> Answered {
    let (mut stream, _leaf) = handshake(case, published, Some(SERVED_NAME)).await;
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: {SERVED_NAME}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case}: the request for {path} was not sent: {error}"));
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_TIMEOUT, stream.read_to_end(&mut answer))
        .await
        .unwrap_or_else(|_| panic!("case {case}: the listener did not answer {path} in time"))
        .unwrap_or_else(|error| panic!("case {case}: the answer to {path} was not read: {error}"));
    let text = String::from_utf8_lossy(&answer).to_string();
    let head = text.split("\r\n\r\n").next().unwrap_or_default().to_string();
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or_default().to_string();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("case {case}: {path} was answered no status: {text:?}"));
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Answered { status, headers }
}

/// Write `attributes` onto the listener through `ModifyListenerAttributes`, and answer the whole
/// collection it reports back.
async fn modify_attributes(
    router: &MultiServiceRouter,
    case: &str,
    listener_arn: &str,
    attributes: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut form = action("ModifyListenerAttributes");
    form.push(p("ListenerArn", listener_arn));
    for (index, (key, value)) in attributes.iter().enumerate() {
        form.push(p(&format!("Attributes.member.{}.Key", index + 1), key));
        form.push(p(&format!("Attributes.member.{}.Value", index + 1), value));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected ModifyListenerAttributes to be served, got {} body {}",
        reply.status, reply.body
    );
    crate::provisioning_loop::attribute_sequence(&reply.body)
}

/// The listener's whole attribute collection as `DescribeListenerAttributes` reports it.
async fn described_attributes(
    router: &MultiServiceRouter,
    case: &str,
    listener_arn: &str,
) -> Vec<(String, String)> {
    let mut form = action("DescribeListenerAttributes");
    form.push(p("ListenerArn", listener_arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected DescribeListenerAttributes to be served, got {} body {}",
        reply.status, reply.body
    );
    crate::provisioning_loop::attribute_sequence(&reply.body)
}

/// The value `key` is reported at in a collection, or the empty string where the collection
/// reports no such attribute at all.
fn reported(collection: &[(String, String)], key: &str) -> String {
    collection
        .iter()
        .find(|(held, _value)| held == key)
        .map(|(_held, value)| value.clone())
        .unwrap_or_default()
}

/// RULE: the listener's response-header attributes decide the headers of every answer it sends
/// over TLS, including the one a target produced — read off the wire in all three states the
/// pair of attributes can be in.
#[tokio::test]
async fn an_https_listener_applies_its_response_header_attributes_to_a_targets_answer() {
    let (router, engine) = emulator();

    // The target: a function of the account, created and run through Lambda's own API.
    let (status, created) = lambda(
        &router,
        "POST",
        "/2015-03-31/functions",
        json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 30,
            "Code": { "ZipFile": aws_smithy_types::base64::encode(package()) },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected 201, got {status} {created}"
    );
    let function_arn = created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup CreateFunction: no FunctionArn in {created}"))
        .to_string();
    {
        // The activation span Lambda owes a freshly created function, placed rather than slept
        // for.
        let state = engine
            .state::<service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState>();
        let mut store = state.lock();
        let past = SystemTime::now() - Duration::from_secs(1);
        for record in store.functions.values_mut() {
            record.active_due = past;
        }
    }

    // The certificate the listener presents, imported by a client into the service that holds
    // certificates.
    let leaf = mint(&[SERVED_NAME]);
    let certificate_arn = import(&router, "the listener's certificate", &leaf).await;

    // The load balancer, the `lambda` target group, the grant that admits the load balancer's
    // invocation, the registration and the HTTPS listener that forwards to the group.
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", "header-https-alb"));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup CreateLoadBalancer: expected 200, got {} body {}",
        reply.status, reply.body
    );
    let lb_arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("setup CreateLoadBalancer: no ARN in {}", reply.body));
    let published = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("setup CreateLoadBalancer: no DNSName in {}", reply.body));
    assert!(
        is_reachable_authority(&published),
        "setup: expected the load balancer to publish an address a client can dial, got \
         {published:?}"
    );

    let mut form = action("CreateTargetGroup");
    form.push(p("Name", "header-https-tg"));
    form.push(p("TargetType", "lambda"));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup CreateTargetGroup: expected 200, got {} body {}",
        reply.status, reply.body
    );
    let tg_arn = reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("setup CreateTargetGroup: no ARN in {}", reply.body));

    let (status, granted) = lambda(
        &router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        json!({
            "StatementId": "elbv2-invoke",
            "Action": "lambda:InvokeFunction",
            "Principal": "elasticloadbalancing.amazonaws.com",
            "SourceArn": tg_arn,
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup AddPermission: expected 201, got {status} {granted}"
    );

    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", &tg_arn));
    form.push(p("Targets.member.1.Id", &function_arn));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup RegisterTargets: expected 200, got {} body {}",
        reply.status, reply.body
    );

    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &lb_arn));
    form.push(p("Protocol", "HTTPS"));
    form.push(p("Port", "443"));
    form.push(p("Certificates.member.1.CertificateArn", &certificate_arn));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", &tg_arn));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup CreateListener: expected 200, got {} body {}",
        reply.status, reply.body
    );
    let listener_arn = reply
        .text("ListenerArn")
        .unwrap_or_else(|| panic!("setup CreateListener: no ListenerArn in {}", reply.body));
    make_active(&engine, &lb_arn);

    // LEG 1 — the defaults: the collection reports the switch on and no HSTS value, so every
    // answer carries the load balancer's own `Server` header and no HSTS of the listener's.
    let collection = described_attributes(&router, "the defaults", &listener_arn).await;
    assert_eq!(
        reported(&collection, SERVER_ENABLED),
        "true",
        "case \"the defaults\": expected {SERVER_ENABLED} to default on, got {collection:?}"
    );
    assert_eq!(
        reported(&collection, HSTS_VALUE),
        "",
        "case \"the defaults\": expected {HSTS_VALUE} to default to no value, got {collection:?}"
    );
    for path in PROBED {
        let case = format!("the defaults, {path}");
        let answered = probe(&case, &published, path).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the target's answer, got {}",
            answered.status
        );
        assert_eq!(
            answered.values("server"),
            vec![LOAD_BALANCER_SERVER],
            "case {case:?}: expected the load balancer's own Server header, got {:?}",
            answered.headers
        );
        let hsts = answered.values("strict-transport-security");
        let expected: Vec<&str> = match path {
            "/own" => vec![TARGET_HSTS],
            _other => Vec::new(),
        };
        assert_eq!(
            hsts, expected,
            "case {case:?}: expected the HSTS headers {expected:?}, got {:?}",
            answered.headers
        );
    }

    // LEG 2 — the switch removed and an HSTS value configured.
    let written = modify_attributes(
        &router,
        "the configured pair",
        &listener_arn,
        &[(SERVER_ENABLED, "false"), (HSTS_VALUE, CONFIGURED_HSTS)],
    )
    .await;
    assert_eq!(
        (
            reported(&written, SERVER_ENABLED),
            reported(&written, HSTS_VALUE)
        ),
        ("false".to_string(), CONFIGURED_HSTS.to_string()),
        "case \"the configured pair\": expected the write to be reported back, got {written:?}"
    );
    for path in PROBED {
        let case = format!("the configured pair, {path}");
        let answered = probe(&case, &published, path).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the target's answer, got {}",
            answered.status
        );
        // The load balancer adds nothing under that name, and what the TARGET said travels.
        let expected_server: Vec<&str> = match path {
            "/own" => vec![TARGET_SERVER],
            _other => Vec::new(),
        };
        assert_eq!(
            answered.values("server"),
            expected_server,
            "case {case:?}: expected the Server headers {expected_server:?}, got {:?}",
            answered.headers
        );
        // The configured value travels ONCE, beside the target's own.
        let expected_hsts: Vec<&str> = match path {
            "/own" => vec![TARGET_HSTS, CONFIGURED_HSTS],
            _other => vec![CONFIGURED_HSTS],
        };
        assert_eq!(
            answered.values("strict-transport-security"),
            expected_hsts,
            "case {case:?}: expected the HSTS headers {expected_hsts:?}, got {:?}",
            answered.headers
        );
    }

    // LEG 3 — both attributes written back to the values the collection carries them at: the
    // defaults return.
    let restored = modify_attributes(
        &router,
        "the restored pair",
        &listener_arn,
        &[(SERVER_ENABLED, "true"), (HSTS_VALUE, "")],
    )
    .await;
    assert_eq!(
        (
            reported(&restored, SERVER_ENABLED),
            reported(&restored, HSTS_VALUE)
        ),
        ("true".to_string(), String::new()),
        "case \"the restored pair\": expected the write to be reported back, got {restored:?}"
    );
    for path in PROBED {
        let case = format!("the restored pair, {path}");
        let answered = probe(&case, &published, path).await;
        assert_eq!(
            answered.values("server"),
            vec![LOAD_BALANCER_SERVER],
            "case {case:?}: expected the load balancer's own Server header again, got {:?}",
            answered.headers
        );
        let expected_hsts: Vec<&str> = match path {
            "/own" => vec![TARGET_HSTS],
            _other => Vec::new(),
        };
        assert_eq!(
            answered.values("strict-transport-security"),
            expected_hsts,
            "case {case:?}: expected the HSTS headers {expected_hsts:?}, got {:?}",
            answered.headers
        );
    }
}
