// SPDX-License-Identifier: CC0-1.0

//! Firehose resolves the IAM roles a Firehose stream is configured with.
//!
//! The rule under test: Firehose assumes every `RoleARN` a stream's configuration names,
//! so it resolves each of them against IAM when the stream is WRITTEN — not when a record
//! is delivered — and refuses the request with HTTP 400 `InvalidArgumentException`,
//! persisting nothing, unless that role exists in this account and its trust policy lets
//! the Firehose service principal (`firehose.amazonaws.com`) assume it. A request naming
//! roles that do exist and do trust Firehose is served normally.
//!
//! The rows span what the rule generalises over: the trust policy's shape (a single
//! `Action`/`Service` string, each as a list, a `Deny` statement, a policy naming another
//! service only), where the role lives (the default path and a path), which account the ARN
//! names, whether the role was ever created, WHICH member of the configuration carries the
//! role (the destination's own, the nested S3 configuration's, a source's), and both
//! operations that take a configuration (`CreateDeliveryStream` and `UpdateDestination`).
//!
//! IAM, Amazon S3 and Kinesis Data Streams are all dependencies of this crate — Firehose
//! reaches IAM through the in-process callback for exactly this question, resolves a
//! destination's bucket against Amazon S3 and a source against Kinesis Data Streams — so this
//! crate's own test target mounts the four services the rule spans on ONE engine, the way
//! `core/router/src/lib.rs` mounts them. It was driven in
//! `core/router/tests/all/firehose_destination_role.rs` until that target's link budget needed
//! the room; every row and every assertion came here with it.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use crate::destination_delivery_errors::form_encode;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// How long the one stream this suite updates is given to report itself usable, and how often
/// it is asked. A generous wall-clock deadline whose only job is that the wait TERMINATES: an
/// `UpdateDestination` lands only on a settled stream, and the span Firehose chooses for that
/// takes the time it takes.
const ACTIVE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
const LOOK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(50);

/// The Firehose service principal a destination role must trust.
const FIREHOSE_PRINCIPAL: &str = "\"firehose.amazonaws.com\"";

/// An S3 bucket ARN satisfying `BucketARN`'s modelled pattern, naming the bucket the setup
/// creates: Firehose resolves a destination's bucket against Amazon S3 when the stream is
/// written, so the bucket is there for every row below and what a row varies is the ROLE.
const BUCKET: &str = "destination-role-bucket";
const BUCKET_ARN: &str = "arn:aws:s3:::destination-role-bucket";

/// The Kinesis data stream the source rows read, and the read their source role has to be
/// allowed to make for the row about a trusted source role to be about the trust.
const SOURCE_ARN: &str = "arn:aws:kinesis:us-west-2:000000000000:stream/destination-role-source";
const SOURCE_READ_POLICY: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"#,
    r#"["kinesis:DescribeStream","kinesis:GetShardIterator","kinesis:GetRecords"],"#,
    r#""Resource":"arn:aws:kinesis:us-west-2:000000000000:stream/destination-role-source"}]}"#
);

/// Firehose, IAM, Amazon S3 and Kinesis Data Streams on ONE engine, exactly as the router
/// mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    // The role a stream's configuration names is IAM's to answer about, which is the whole
    // question this suite puts.
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    // The destination bucket a create resolves before it registers anything.
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    // The data stream a `KinesisStreamAsSource` create resolves, for the rows about a source
    // role.
    router.register_service(
        service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`. The
/// signature is never checked: this router runs with authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// A trust policy with one statement, built from the pieces that vary between rows: the
/// effect, the action(s) and the service principal(s).
///
/// Written compactly and with no `&`, `=`, `+` or `%`, so it travels in an `awsQuery` form
/// body as written.
fn trust_policy(effect: &str, action: &str, service: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"{effect}\",\
         \"Principal\":{{\"Service\":{service}}},\"Action\":{action}}}]}}"
    )
}

/// A trust policy with TWO statements about the same principal and action: one `Allow` and
/// one explicit `Deny`. IAM's explicit deny wins, so a role carrying this policy cannot be
/// assumed.
fn allow_then_deny_policy(service: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[\
         {{\"Effect\":\"Allow\",\"Principal\":{{\"Service\":{service}}},\
         \"Action\":\"sts:AssumeRole\"}},\
         {{\"Effect\":\"Deny\",\"Principal\":{{\"Service\":{service}}},\
         \"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// One IAM role the table needs, as `CreateRole` parameters.
struct RoleFixture {
    role_name: &'static str,
    path: Option<&'static str>,
    policy: String,
}

/// The roles the rows below name. Each trust policy differs in the shape AWS accepts for
/// `Action` and `Principal.Service` (one string, or a list), in its effect, or in the
/// principal it names.
fn role_fixtures() -> Vec<RoleFixture> {
    vec![
        RoleFixture {
            role_name: "firehose-delivery",
            path: None,
            policy: trust_policy("Allow", "\"sts:AssumeRole\"", FIREHOSE_PRINCIPAL),
        },
        RoleFixture {
            role_name: "firehose-delivery-lists",
            path: None,
            policy: trust_policy(
                "Allow",
                "[\"sts:TagSession\",\"sts:AssumeRole\"]",
                "[\"events.amazonaws.com\",\"firehose.amazonaws.com\"]",
            ),
        },
        RoleFixture {
            role_name: "firehose-delivery-wildcard",
            path: None,
            policy: trust_policy("Allow", "\"sts:*\"", FIREHOSE_PRINCIPAL),
        },
        RoleFixture {
            role_name: "path-scoped-role",
            path: Some("/service-role/"),
            policy: trust_policy("Allow", "\"sts:AssumeRole\"", FIREHOSE_PRINCIPAL),
        },
        RoleFixture {
            role_name: "lambda-only-role",
            path: None,
            policy: trust_policy("Allow", "\"sts:AssumeRole\"", "\"lambda.amazonaws.com\""),
        },
        RoleFixture {
            role_name: "denied-role",
            path: None,
            policy: trust_policy("Deny", "\"sts:AssumeRole\"", FIREHOSE_PRINCIPAL),
        },
        RoleFixture {
            role_name: "allow-then-deny-role",
            path: None,
            policy: allow_then_deny_policy(FIREHOSE_PRINCIPAL),
        },
    ]
}

/// The role ARN of a role this account holds, under the default path.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// One row: the stream a `CreateDeliveryStream` writes, the configuration it carries, and
/// whether the stream must be created.
struct RoleCase {
    case: &'static str,
    /// The stream's name, so each row writes its own resource.
    stream: &'static str,
    /// The create's destination and source members, beside `DeliveryStreamName`.
    configuration: serde_json::Value,
    /// The role ARN the refusal must name, for a row that is refused.
    refused_role: Option<String>,
}

/// An `S3DestinationConfiguration` naming `role_arn`.
fn s3_configuration(role_arn: &str) -> serde_json::Value {
    serde_json::json!({ "RoleARN": role_arn, "BucketARN": BUCKET_ARN, "Prefix": "raw/" })
}

fn role_cases() -> Vec<RoleCase> {
    let trusted = role_arn("firehose-delivery");
    vec![
        RoleCase {
            case: "a role that exists and trusts Firehose",
            stream: "trusted",
            configuration: serde_json::json!({
                "S3DestinationConfiguration": s3_configuration(&trusted),
            }),
            refused_role: None,
        },
        RoleCase {
            case: "a trust policy whose Action and Service are lists",
            stream: "trusted-lists",
            configuration: serde_json::json!({
                "S3DestinationConfiguration":
                    s3_configuration(&role_arn("firehose-delivery-lists")),
            }),
            refused_role: None,
        },
        RoleCase {
            case: "a trust policy allowing the whole sts namespace",
            stream: "trusted-wildcard",
            configuration: serde_json::json!({
                "S3DestinationConfiguration":
                    s3_configuration(&role_arn("firehose-delivery-wildcard")),
            }),
            refused_role: None,
        },
        RoleCase {
            case: "a role under a path",
            stream: "path-scoped",
            configuration: serde_json::json!({
                "S3DestinationConfiguration": s3_configuration(&format!(
                    "arn:aws:iam::{}:role/service-role/path-scoped-role",
                    engine::emulator_account_id()
                )),
            }),
            refused_role: None,
        },
        RoleCase {
            case: "a role that was never created",
            stream: "absent-role",
            configuration: serde_json::json!({
                "S3DestinationConfiguration": s3_configuration(&role_arn("never-created-role")),
            }),
            refused_role: Some(role_arn("never-created-role")),
        },
        RoleCase {
            case: "a role that trusts another service only",
            stream: "lambda-role",
            configuration: serde_json::json!({
                "S3DestinationConfiguration": s3_configuration(&role_arn("lambda-only-role")),
            }),
            refused_role: Some(role_arn("lambda-only-role")),
        },
        RoleCase {
            case: "a role whose statement denies the assume",
            stream: "denied-role",
            configuration: serde_json::json!({
                "S3DestinationConfiguration": s3_configuration(&role_arn("denied-role")),
            }),
            refused_role: Some(role_arn("denied-role")),
        },
        RoleCase {
            // IAM's explicit deny wins over an Allow for the same principal.
            case: "a role that both allows and explicitly denies the assume",
            stream: "allow-then-deny",
            configuration: serde_json::json!({
                "S3DestinationConfiguration": s3_configuration(&role_arn("allow-then-deny-role")),
            }),
            refused_role: Some(role_arn("allow-then-deny-role")),
        },
        RoleCase {
            case: "a role of another account",
            stream: "foreign-role",
            configuration: serde_json::json!({
                "S3DestinationConfiguration":
                    s3_configuration("arn:aws:iam::123456789012:role/firehose-delivery"),
            }),
            refused_role: Some("arn:aws:iam::123456789012:role/firehose-delivery".to_string()),
        },
        RoleCase {
            // Not the member the issue cited: the role of the NESTED S3 configuration is
            // a role Firehose assumes too, so an absent one is refused even though the
            // destination's own role is fine.
            case: "a trusted destination role beside an absent nested S3 role",
            stream: "nested-absent-role",
            configuration: serde_json::json!({
                "SplunkDestinationConfiguration": {
                    "HECEndpoint": "https://splunk.example.com:8088",
                    "HECEndpointType": "Raw",
                    "S3Configuration": s3_configuration(&role_arn("never-created-role")),
                },
            }),
            refused_role: Some(role_arn("never-created-role")),
        },
        RoleCase {
            // Nor is a source role: the same gate covers the role a Kinesis-sourced
            // stream reads its source with.
            case: "a trusted destination role beside an absent source role",
            stream: "source-absent-role",
            configuration: serde_json::json!({
                "DeliveryStreamType": "KinesisStreamAsSource",
                "KinesisStreamSourceConfiguration": {
                    "KinesisStreamARN": SOURCE_ARN,
                    "RoleARN": role_arn("never-created-role"),
                },
                "S3DestinationConfiguration": s3_configuration(&trusted),
            }),
            refused_role: Some(role_arn("never-created-role")),
        },
        RoleCase {
            case: "a Kinesis source whose role is trusted",
            stream: "source-trusted-role",
            configuration: serde_json::json!({
                "DeliveryStreamType": "KinesisStreamAsSource",
                "KinesisStreamSourceConfiguration": {
                    "KinesisStreamARN": SOURCE_ARN,
                    "RoleARN": role_arn("firehose-delivery-lists"),
                },
                "S3DestinationConfiguration": s3_configuration(&trusted),
            }),
            refused_role: None,
        },
    ]
}

/// Send a request and return the status with the body as text.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    content_type: &str,
    target: Option<&str>,
    body: String,
) -> (u16, String) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header("content-type", content_type);
    if let Some(target) = target {
        request = request.header("x-amz-target", target);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Drive one `awsQuery` IAM action: `POST /` with the parameters in the form body.
async fn iam(
    router: &MultiServiceRouter,
    action: &str,
    parameters: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (key, value) in parameters {
        body.push_str(&format!("&{key}={}", form_encode(value)));
    }
    send(
        router,
        "iam",
        "application/x-www-form-urlencoded",
        None,
        body,
    )
    .await
}

/// Drive one firehose operation (`awsJson1_1`), returning the status and the parsed body.
async fn firehose(
    router: &MultiServiceRouter,
    operation: &str,
    body: &serde_json::Value,
) -> (u16, serde_json::Value) {
    let (status, text) = send(
        router,
        "firehose",
        "application/x-amz-json-1.1",
        Some(&format!("Firehose_20150804.{operation}")),
        body.to_string(),
    )
    .await;
    let parsed = if text.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(serde_json::Value::Null)
    };
    (status, parsed)
}

/// The wire error code, without its namespace.
fn error_code(body: &serde_json::Value) -> String {
    body.get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or("")
        .to_string()
}

/// The error message, whichever casing the envelope carries it under.
fn error_message(body: &serde_json::Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// The sentence Firehose states for a role it cannot assume.
fn unassumable(role_arn: &str) -> String {
    format!("Firehose is unable to assume role {role_arn}. Please check the role provided.")
}

/// Wait until `stream` reports itself `ACTIVE` — the status an `UpdateDestination` lands on.
///
/// A poll on that CONDITION under a generous deadline, so how fast the host runs decides
/// nothing: the span the service chooses takes the time it takes.
async fn await_active(router: &MultiServiceRouter, stream: &str) {
    let giving_up_at = std::time::Instant::now() + ACTIVE_DEADLINE;
    loop {
        let (status, described) = firehose(
            router,
            "DescribeDeliveryStream",
            &serde_json::json!({ "DeliveryStreamName": stream }),
        )
        .await;
        if described["DeliveryStreamDescription"]["DeliveryStreamStatus"]
            == serde_json::json!("ACTIVE")
        {
            return;
        }
        assert!(
            std::time::Instant::now() < giving_up_at,
            "{stream} must report itself ACTIVE, got {status} {described}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Create the bucket every row's destination names: `PUT /<bucket>` on Amazon S3's own wire.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://{host}/{bucket}"))
        .header("host", host)
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::from(format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
             </CreateBucketConfiguration>"
        )))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "setup: the destination bucket {bucket} must be created, got {}",
        String::from_utf8_lossy(response.body())
    );
}

/// Create the Kinesis data stream [`SOURCE_ARN`] names, on Kinesis Data Streams' own wire: the
/// source a `KinesisStreamAsSource` create resolves before it registers anything.
async fn create_source_stream(router: &MultiServiceRouter) {
    let name = SOURCE_ARN
        .rsplit('/')
        .next()
        .expect("the source ARN names a stream");
    let (status, body) = send(
        router,
        "kinesis",
        "application/x-amz-json-1.1",
        Some("Kinesis_20131202.CreateStream"),
        serde_json::json!({ "StreamName": name, "ShardCount": 1 }).to_string(),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the source data stream {name} must be created, got {status} {body}"
    );
}

#[tokio::test]
async fn a_stream_is_written_only_for_roles_iam_holds_and_firehose_may_assume() {
    let router = emulator();

    for fixture in role_fixtures() {
        let mut parameters = vec![
            ("RoleName", fixture.role_name),
            ("AssumeRolePolicyDocument", fixture.policy.as_str()),
        ];
        if let Some(path) = fixture.path {
            parameters.push(("Path", path));
        }
        let (status, body) = iam(&router, "CreateRole", &parameters).await;
        assert_eq!(
            status, 200,
            "setup: CreateRole {}: got {status} {body}",
            fixture.role_name
        );
    }

    // The resources every row's configuration depends on and this suite does not vary:
    // the destination bucket, the Kinesis data stream the Kinesis-source row reads, and
    // the source read the role of that row makes. Firehose resolves all three when the
    // stream is written, so without them a row would be answered for its bucket, its
    // source or its permissions instead of its trust.
    create_bucket(&router, BUCKET).await;
    create_source_stream(&router).await;
    let (status, body) = iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", "firehose-delivery-lists"),
            ("PolicyName", "source-read"),
            ("PolicyDocument", SOURCE_READ_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the source role's read policy must be stated, got {status} {body}"
    );

    for case in role_cases() {
        let mut request = case.configuration.clone();
        request["DeliveryStreamName"] = serde_json::json!(case.stream);
        let (status, body) = firehose(&router, "CreateDeliveryStream", &request).await;
        let read = firehose(
            &router,
            "DescribeDeliveryStream",
            &serde_json::json!({ "DeliveryStreamName": case.stream }),
        )
        .await;
        match &case.refused_role {
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: the create must succeed, got {status} {body}",
                    case.case
                );
                // The round trip: the stream the create wrote is readable.
                assert_eq!(
                    read.0, 200,
                    "case {:?}: the stream must be persisted, got {} {}",
                    case.case, read.0, read.1
                );
                assert_eq!(
                    read.1["DeliveryStreamDescription"]["DeliveryStreamARN"],
                    serde_json::json!(format!(
                        "arn:aws:firehose:{REGION}:{}:deliverystream/{}",
                        engine::emulator_account_id(),
                        case.stream
                    )),
                    "case {:?}: got {}",
                    case.case,
                    read.1
                );
            }
            Some(refused_role) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "InvalidArgumentException"),
                    "case {:?}: a role Firehose cannot assume must be refused 400 \
                     InvalidArgumentException, got {status} {body}",
                    case.case
                );
                assert_eq!(
                    error_message(&body),
                    unassumable(refused_role),
                    "case {:?}: expected the unassumable-role refusal, got {body}",
                    case.case
                );
                assert_eq!(
                    (read.0, error_code(&read.1).as_str()),
                    (400, "ResourceNotFoundException"),
                    "case {:?}: a refused create must persist nothing, got {} {}",
                    case.case,
                    read.0,
                    read.1
                );
            }
        }
    }

    // `UpdateDestination` applies the same gate, and a refused update leaves the
    // stored destination exactly as it was.
    let trusted = role_arn("firehose-delivery");
    let absent = role_arn("never-created-role");
    let update = |role: &str| {
        serde_json::json!({
            "DeliveryStreamName": "trusted",
            "CurrentDeliveryStreamVersionId": "1",
            "DestinationId": "destinationId-000000000001",
            "S3DestinationUpdate": { "RoleARN": role, "Prefix": "updated/" },
        })
    };
    let (status, body) = firehose(&router, "UpdateDestination", &update(&absent)).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidArgumentException"),
        "UpdateDestination onto an absent role must be refused, got {status} {body}"
    );
    assert_eq!(
        error_message(&body),
        unassumable(&absent),
        "UpdateDestination: expected the unassumable-role refusal, got {body}"
    );
    let (status, described) = firehose(
        &router,
        "DescribeDeliveryStream",
        &serde_json::json!({ "DeliveryStreamName": "trusted" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the stream must survive a refused update, got {status} {described}"
    );
    let destination =
        &described["DeliveryStreamDescription"]["Destinations"][0]["S3DestinationDescription"];
    assert_eq!(
        destination["RoleARN"],
        serde_json::json!(trusted),
        "a refused update must leave the stored role unchanged, got {described}"
    );
    assert_eq!(
        destination["Prefix"],
        serde_json::json!("raw/"),
        "a refused update must leave the stored destination unchanged, got {described}"
    );

    // The same update onto a role IAM does hold succeeds, so the gate is the role
    // and not the operation. (An update lands only on a settled stream, so this waits
    // for the CONDITION — the status the stream reports — rather than for a span.)
    await_active(&router, "trusted").await;
    let (status, body) = firehose(
        &router,
        "UpdateDestination",
        &update(&role_arn("firehose-delivery-lists")),
    )
    .await;
    assert_eq!(
        status, 200,
        "UpdateDestination onto a trusted role must succeed, got {status} {body}"
    );
}
