// SPDX-License-Identifier: CC0-1.0

//! The two `AWS::CodeConnections::*` resources a CloudFormation template declares are DEPLOYED:
//! the stack is accepted, the connection and the host are created in AWS CodeConnections itself,
//! the identifiers the stack publishes are the ARNs that service minted, deleting the stack takes
//! both away there, and a declaration that service refuses fails the RESOURCE and rolls the stack
//! back.
//!
//! The rule under test: **a resource type CloudFormation publishes is one a template may declare,
//! and a declared resource of a published type is created in the service that OWNS it — so the
//! submission is accepted, the stack settles on its own terminal status, every reader of the
//! published identifier (`Ref`, the type's own `Fn::GetAtt` ARN attribute, that service's own
//! listings) carries the handle that service answered for, and a property value the owning
//! service refuses fails the resource with the registry-handler's own reason rather than being
//! refused as an unrecognised TYPE.** For these two types the handles are the `ConnectionArn` and
//! the `HostArn` AWS CodeConnections mints, each carrying an id of its own
//! (`^arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+$`,
//! and the same under `host/`).
//!
//! Two crates have to agree for the rule to hold (CloudFormation submits the template, computes
//! the identifier and makes the call; AWS CodeConnections serves it and holds the resources), so
//! the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: the provider types declared, the
//! resources' logical ids and names, whether the connection is installed on the declared host,
//! which readers the template publishes the identifiers through, whether the declaration carries
//! the types' own `Tags`, and the template spelling (JSON with long-form intrinsics, YAML with
//! the short-form tags).
//!
//! Nothing here is asserted about elapsed time: what is waited for is the stack reaching a
//! TERMINAL status, looked at again until it does
//! ([`crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status`]).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::cloudformation_provisions_logs_log_groups::wait_for_stack_gone;
use crate::query_wire::{blocks_of, element, form_encode, opt_element, outputs_of, unescape};

/// The Region every call of this suite is signed for, which is also the Region the ARNs AWS
/// CodeConnections mints for these resources carry.
const REGION: &str = "us-east-1";

/// AWS CodeConnections' signing name, which is also its ARN namespace (that model's own
/// `sigv4Name` and `awsService.arnNamespace`), and the `X-Amz-Target` prefix of its awsJson1_0
/// operations (its service shape's own name).
const CODECONNECTIONS: &str = "codeconnections";
const CODECONNECTIONS_TARGET_PREFIX: &str = "CodeConnections_20231201";

/// The two resource types the templates below declare.
const CODECONNECTIONS_CONNECTION: &str = "AWS::CodeConnections::Connection";
const CODECONNECTIONS_HOST: &str = "AWS::CodeConnections::Host";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The status AWS CodeConnections holds a freshly created connection or host in: "A connection
/// created through CloudFormation, the CLI, or the SDK is in `PENDING` status by default", and
/// "A host created through the CLI or the SDK is in `PENDING` status by default" — the console
/// handshake that moves either is no part of a deployment.
const PENDING: &str = "PENDING";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callbacks CloudFormation makes sign their requests either way (the
/// credential scope is what routes them).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codeconnections_codeconnections_20231201::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which is
/// what routes the request and what each handler reads its Region from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AWS CodeConnections operation over its awsJson1_0 wire.
async fn codeconnections(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{CODECONNECTIONS}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("{CODECONNECTIONS_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization(CODECONNECTIONS))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The error code an awsJson answer carries (`__type`), or the empty string.
fn error_code(body: &Value) -> &str {
    body["__type"]
        .as_str()
        .map(|kind| kind.rsplit('#').next().unwrap_or(kind))
        .unwrap_or_default()
}

/// The message an awsJson refusal carries, under either spelling an error shape's `message`
/// member is serialised with.
fn error_message(body: &Value) -> &str {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
}

/// Submit one template and wait for the stack to reach `wanted`.
async fn deploy(router: &MultiServiceRouter, stack: &str, template: &str, wanted: &str) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateStack({stack}) must be accepted, got {status} with body {body}"
    );
    let (reached, described) = wait_for_stack_status(router, stack, wanted).await;
    assert_eq!(
        reached, wanted,
        "stack {stack:?}: expected {wanted}, got {reached} with body {described}"
    );
    described
}

/// The `Outputs` one settled stack publishes, keyed by output key.
async fn stack_outputs(
    router: &MultiServiceRouter,
    stack: &str,
) -> std::collections::BTreeMap<String, String> {
    let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "DescribeStacks({stack}) must answer 200, got {status} with body {body}"
    );
    outputs_of(&body)
}

/// One row: a template declaring a connection and a host, and what the row says must be read
/// back.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `ConnectionName` the declaration states, which that service holds the connection
    /// under.
    connection_name: &'static str,
    /// The provider the connection talks to, which `ListConnections` must report for it. A
    /// connection that states none takes the provider of the host it is installed on.
    connection_provider: &'static str,
    /// The host's `Name`, its provider and the endpoint it is reached at, each of which
    /// `ListHosts` and `GetHost` must report exactly as templated.
    host_name: &'static str,
    host_provider: &'static str,
    host_endpoint: &'static str,
    /// The template body.
    template: fn() -> String,
    /// The output keys whose value must be the CONNECTION's ARN, and those whose value must be
    /// the HOST's: every reader the template publishes the identifier through.
    connection_arn_outputs: &'static [&'static str],
    host_arn_outputs: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        // The reported stack: both resources side by side, with `Ref` and each type's own
        // `Fn::GetAtt` attributes published — the values the report that led here asked for.
        Row {
            case: "a connection and a host side by side, Ref beside every Fn::GetAtt",
            stack: "cfn-codeconnections-round-trip",
            connection_name: "round-trip-connection",
            connection_provider: "GitHub",
            host_name: "round-trip-host",
            host_provider: "GitHubEnterpriseServer",
            host_endpoint: "https://round-trip-host.example.com",
            template: || {
                json!({
                    "AWSTemplateFormatVersion": "2010-09-09",
                    "Resources": {
                        "Connection": {
                            "Type": CODECONNECTIONS_CONNECTION,
                            "Properties": {
                                "ConnectionName": "round-trip-connection",
                                "ProviderType": "GitHub",
                            },
                        },
                        "Host": {
                            "Type": CODECONNECTIONS_HOST,
                            "Properties": {
                                "Name": "round-trip-host",
                                "ProviderType": "GitHubEnterpriseServer",
                                "ProviderEndpoint": "https://round-trip-host.example.com",
                            },
                        },
                    },
                    "Outputs": {
                        "ConnectionRef": {"Value": {"Ref": "Connection"}},
                        "ConnectionArnAtt": {
                            "Value": {"Fn::GetAtt": ["Connection", "ConnectionArn"]},
                        },
                        "ConnectionStatusAtt": {
                            "Value": {"Fn::GetAtt": ["Connection", "ConnectionStatus"]},
                        },
                        "ConnectionOwnerAtt": {
                            "Value": {"Fn::GetAtt": ["Connection", "OwnerAccountId"]},
                        },
                        "HostArn": {"Value": {"Ref": "Host"}},
                        "HostArnAtt": {"Value": {"Fn::GetAtt": ["Host", "HostArn"]}},
                        "HostIdAtt": {"Value": {"Fn::GetAtt": ["Host", "HostId"]}},
                        "HostStatusAtt": {"Value": {"Fn::GetAtt": ["Host", "Status"]}},
                    },
                })
                .to_string()
            },
            connection_arn_outputs: &["ConnectionRef", "ConnectionArnAtt"],
            host_arn_outputs: &["HostArn", "HostArnAtt"],
        },
        // Another pair of providers, other logical ids, the YAML spelling with short-form
        // intrinsics, the types' own `Tags`, and the connection INSTALLED on the declared host —
        // so the connection's own provider is the one that host runs.
        Row {
            case: "a connection installed on the declared host, in YAML, with tags",
            stack: "cfn-codeconnections-hosted",
            connection_name: "hosted-connection",
            connection_provider: "GitLabSelfManaged",
            host_name: "hosted-host",
            host_provider: "GitLabSelfManaged",
            host_endpoint: "https://hosted-host.example.com:8443/api",
            template: || {
                format!(
                    "\
Resources:
  SourceHost:
    Type: {CODECONNECTIONS_HOST}
    Properties:
      Name: hosted-host
      ProviderType: GitLabSelfManaged
      ProviderEndpoint: https://hosted-host.example.com:8443/api
      Tags:
        - Key: team
          Value: sre
  SourceConnection:
    Type: {CODECONNECTIONS_CONNECTION}
    Properties:
      ConnectionName: hosted-connection
      HostArn: !GetAtt SourceHost.HostArn
      Tags:
        - Key: team
          Value: sre
Outputs:
  ConnectionRef:
    Value: !Ref SourceConnection
  ConnectionArnAtt:
    Value: !GetAtt SourceConnection.ConnectionArn
  ConnectionStatusAtt:
    Value: !GetAtt SourceConnection.ConnectionStatus
  ConnectionOwnerAtt:
    Value: !GetAtt SourceConnection.OwnerAccountId
  HostArn:
    Value: !Ref SourceHost
  HostArnAtt:
    Value: !GetAtt SourceHost.HostArn
  HostIdAtt:
    Value: !GetAtt SourceHost.HostId
  HostStatusAtt:
    Value: !GetAtt SourceHost.Status
"
                )
            },
            connection_arn_outputs: &["ConnectionRef", "ConnectionArnAtt"],
            host_arn_outputs: &["HostArn", "HostArnAtt"],
        },
    ]
}

/// The connection AWS CodeConnections reports under `connection_arn` out of its own
/// `ListConnections`, filtered to one provider, or `None` where that listing holds none.
async fn listed_connection(
    router: &MultiServiceRouter,
    provider: &str,
    connection_arn: &str,
) -> Option<Value> {
    let (status, answered) = codeconnections(
        router,
        "ListConnections",
        &json!({ "ProviderTypeFilter": provider, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListConnections must answer 200, got {status} with {answered}"
    );
    answered
        .get("Connections")
        .and_then(Value::as_array)
        .and_then(|connections| {
            connections
                .iter()
                .find(|connection| {
                    connection.get("ConnectionArn").and_then(Value::as_str) == Some(connection_arn)
                })
                .cloned()
        })
}

/// Every host AWS CodeConnections reports out of its own `ListHosts`.
async fn listed_hosts(router: &MultiServiceRouter) -> Vec<Value> {
    let (status, answered) =
        codeconnections(router, "ListHosts", &json!({ "MaxResults": 100 })).await;
    assert_eq!(
        status, 200,
        "ListHosts must answer 200, got {status} with {answered}"
    );
    answered
        .get("Hosts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The host that listing reports under `host_arn`, or `None` where it holds none.
async fn listed_host(router: &MultiServiceRouter, host_arn: &str) -> Option<Value> {
    listed_hosts(router)
        .await
        .into_iter()
        .find(|host| host.get("HostArn").and_then(Value::as_str) == Some(host_arn))
}

/// Assert `value` is an ARN of that service's own, under `path`, naming this Region and account.
fn assert_minted_arn(case: &str, what: &str, path: &str, value: &str) {
    let prefix = format!("arn:aws:{CODECONNECTIONS}:{REGION}:{ACCOUNT}:{path}/");
    assert!(
        value.starts_with(&prefix),
        "case {case:?}: expected the {what} to be an ARN under {prefix:?}, got {value:?}"
    );
    assert!(
        value.len() > prefix.len(),
        "case {case:?}: expected the {what} to carry an id after {prefix:?}, got {value:?}"
    );
}

/// A stack declaring a connection and a host deploys both in AWS CodeConnections, publishes the
/// ARNs that service minted, reads them back through that service's own listings, and takes both
/// away when the stack is deleted.
#[tokio::test]
async fn a_declared_connection_and_host_round_trip_and_are_deleted_with_the_stack() {
    for row in rows() {
        let router = build_router();
        deploy(&router, row.stack, &(row.template)(), "CREATE_COMPLETE").await;
        let outputs = stack_outputs(&router, row.stack).await;

        // Every reader of the connection's identity carries the one ARN that service minted, and
        // so does every reader of the host's.
        let connection_arn = outputs
            .get(row.connection_arn_outputs[0])
            .cloned()
            .unwrap_or_default();
        assert_minted_arn(row.case, "connection ARN", "connection", &connection_arn);
        for key in row.connection_arn_outputs {
            assert_eq!(
                outputs.get(*key),
                Some(&connection_arn),
                "case {:?}: expected output {key:?} to carry the connection ARN {connection_arn:?}, \
                 got {:?}",
                row.case,
                outputs.get(*key)
            );
        }
        let host_arn = outputs
            .get(row.host_arn_outputs[0])
            .cloned()
            .unwrap_or_default();
        assert_minted_arn(row.case, "host ARN", "host", &host_arn);
        for key in row.host_arn_outputs {
            assert_eq!(
                outputs.get(*key),
                Some(&host_arn),
                "case {:?}: expected output {key:?} to carry the host ARN {host_arn:?}, got {:?}",
                row.case,
                outputs.get(*key)
            );
        }

        // The status attributes are the status that service holds each resource in, and the
        // host's `HostId` is the id its own ARN carries.
        assert_eq!(
            outputs.get("ConnectionStatusAtt").map(String::as_str),
            Some(PENDING),
            "case {:?}: expected the connection's status attribute to be {PENDING}, got {:?}",
            row.case,
            outputs.get("ConnectionStatusAtt")
        );
        assert_eq!(
            outputs.get("HostStatusAtt").map(String::as_str),
            Some(PENDING),
            "case {:?}: expected the host's status attribute to be {PENDING}, got {:?}",
            row.case,
            outputs.get("HostStatusAtt")
        );
        assert_eq!(
            outputs.get("ConnectionOwnerAtt").map(String::as_str),
            Some(ACCOUNT),
            "case {:?}: expected the connection's owner attribute to be the caller's account, \
             got {:?}",
            row.case,
            outputs.get("ConnectionOwnerAtt")
        );
        let host_id = host_arn.rsplit('/').next().unwrap_or_default().to_string();
        assert_eq!(
            outputs.get("HostIdAtt"),
            Some(&host_id),
            "case {:?}: expected the host id attribute to be the ARN's trailing segment \
             {host_id:?}, got {:?}",
            row.case,
            outputs.get("HostIdAtt")
        );

        // AWS CodeConnections itself holds the connection the stack created, with the provider,
        // the status and the owning account it reports for one.
        let listed = listed_connection(&router, row.connection_provider, &connection_arn)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected ListConnections({}) to report {connection_arn:?}, it does \
                     not",
                    row.case, row.connection_provider
                )
            });
        for (member, expected) in [
            ("ConnectionName", row.connection_name),
            ("ProviderType", row.connection_provider),
            ("ConnectionStatus", PENDING),
            ("OwnerAccountId", ACCOUNT),
        ] {
            assert_eq!(
                listed.get(member).and_then(Value::as_str),
                Some(expected),
                "case {:?}: expected the listed connection's {member} to be {expected:?}, got \
                 {listed}",
                row.case
            );
        }

        // ...and the host, with the name, provider and endpoint exactly as templated — which its
        // own read reports too.
        let listed = listed_host(&router, &host_arn).await.unwrap_or_else(|| {
            panic!(
                "case {:?}: expected ListHosts to report {host_arn:?}, it does not",
                row.case
            )
        });
        let (status, read) = codeconnections(&router, "GetHost", &json!({ "HostArn": host_arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: GetHost({host_arn}) must answer 200, got {status} with {read}",
            row.case
        );
        for reported in [&listed, &read] {
            for (member, expected) in [
                ("Name", row.host_name),
                ("ProviderType", row.host_provider),
                ("ProviderEndpoint", row.host_endpoint),
                ("Status", PENDING),
            ] {
                assert_eq!(
                    reported.get(member).and_then(Value::as_str),
                    Some(expected),
                    "case {:?}: expected the host's {member} to be {expected:?}, got {reported}",
                    row.case
                );
            }
        }

        // Deleting the stack takes both resources away IN THAT SERVICE: each read of one now
        // refuses with the sentence it answers for an ARN that resolves to nothing.
        let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", row.stack)])
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: DeleteStack must be accepted, got {status} with body {body}",
            row.case
        );
        let (gone, described) = wait_for_stack_gone(&router, row.stack).await;
        assert!(
            gone,
            "case {:?}: expected the stack's deletion to finish, last read {described}",
            row.case
        );

        let (status, answered) = codeconnections(
            &router,
            "GetConnection",
            &json!({ "ConnectionArn": connection_arn }),
        )
        .await;
        assert!(
            (400..500).contains(&status),
            "case {:?}: expected a client refusal for the deleted connection, got {status} with \
             {answered}",
            row.case
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {:?}: expected ResourceNotFoundException for the deleted connection, got \
             {answered}",
            row.case
        );
        assert_eq!(
            error_message(&answered),
            "No connection exists with the ARN",
            "case {:?}: expected the sentence that service answers for an absent connection, got \
             {answered}",
            row.case
        );

        let (status, answered) =
            codeconnections(&router, "GetHost", &json!({ "HostArn": host_arn })).await;
        assert!(
            (400..500).contains(&status),
            "case {:?}: expected a client refusal for the deleted host, got {status} with \
             {answered}",
            row.case
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {:?}: expected ResourceNotFoundException for the deleted host, got {answered}",
            row.case
        );
        assert_eq!(
            error_message(&answered),
            format!("No host exists with the ARN: {host_arn}"),
            "case {:?}: expected the sentence that service answers for an absent host, naming the \
             ARN, got {answered}",
            row.case
        );
        assert!(
            listed_host(&router, &host_arn).await.is_none(),
            "case {:?}: expected ListHosts to stop reporting the deleted host {host_arn:?}",
            row.case
        );
    }
}

/// The endpoints a host declaration may state that AWS CodeConnections refuses as no URL at all,
/// each a row of the class the recorded case ("not-a-url") belongs to.
const REFUSED_ENDPOINTS: &[(&str, &str)] = &[
    ("the recorded value, a bare word", "not-a-url"),
    ("a host name with no scheme", "enterprise.example.com"),
    ("a scheme with an empty authority", "https://"),
    ("a path, which addresses no host", "/api/v3"),
];

/// A template whose host states `endpoint`, under `logical_id`.
fn host_template(logical_id: &str, host_name: &str, endpoint: &str) -> String {
    json!({
        "Resources": {
            logical_id: {
                "Type": CODECONNECTIONS_HOST,
                "Properties": {
                    "Name": host_name,
                    "ProviderType": "GitHubEnterpriseServer",
                    "ProviderEndpoint": endpoint,
                },
            },
        },
    })
    .to_string()
}

/// A `ProviderEndpoint` AWS CodeConnections refuses fails the HOST and rolls the stack back: the
/// stack settles on `ROLLBACK_COMPLETE` with one `CREATE_FAILED` row for the host's logical id,
/// whose reason is the registry handler's own envelope around that service's refusal, and the
/// refused name is left in no listing — while a control stack whose endpoint IS a URL reaches
/// `CREATE_COMPLETE` and its host reads back.
#[tokio::test]
async fn a_refused_provider_endpoint_fails_the_host_and_rolls_the_stack_back() {
    let router = build_router();

    // The control: a host whose endpoint is a URL deploys and reads back, so what the rows below
    // assert is the endpoint and not the type.
    deploy(
        &router,
        "cfn-codeconnections-control-host",
        &host_template("ControlHost", "control-host", "https://control-host.example.com"),
        "CREATE_COMPLETE",
    )
    .await;
    let control_arn = element(
        &cloudformation(
            &router,
            "DescribeStackResource",
            &[
                ("StackName", "cfn-codeconnections-control-host"),
                ("LogicalResourceId", "ControlHost"),
            ],
        )
        .await
        .1,
        "PhysicalResourceId",
    );
    assert!(
        listed_host(&router, &control_arn).await.is_some(),
        "expected ListHosts to report the control host {control_arn:?}, it does not"
    );

    for (index, (case, endpoint)) in REFUSED_ENDPOINTS.iter().enumerate() {
        let stack = format!("cfn-codeconnections-bad-endpoint-{index}");
        let host_name = format!("rejected-host-{index}");
        let template = host_template("Host", &host_name, endpoint);
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[("StackName", &stack), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the submission names only published types, so it must be accepted; \
             got {status} with body {body}"
        );
        let (reached, described) =
            wait_for_stack_status(&router, &stack, "ROLLBACK_COMPLETE").await;
        assert_eq!(
            reached, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back, got {reached} with body {described}"
        );

        // Exactly one CREATE_FAILED row, for the host's logical id, carrying the reason the
        // registry handler words around that service's refusal.
        let (status, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", &stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStackEvents must answer 200, got {status} with body {events}"
        );
        let failures: Vec<String> = blocks_of(&events, "member")
            .into_iter()
            .filter(|event| {
                opt_element(event, "ResourceStatus").as_deref() == Some("CREATE_FAILED")
                    && opt_element(event, "LogicalResourceId").as_deref() == Some("Host")
            })
            .filter_map(|event| opt_element(event, "ResourceStatusReason"))
            .map(|reason| unescape(&reason))
            .collect();
        assert_eq!(
            failures.len(),
            1,
            "case {case:?}: expected exactly one CREATE_FAILED row for the host, got {failures:?} \
             out of {events}"
        );
        let reason = &failures[0];
        let opening = "Resource handler returned message: \"Provider endpoint is not valid \
                       (Service: CodeConnections; Operation: CreateHost; Status Code: 400; Error \
                       Code: ValidationException; Request ID: ";
        assert!(
            reason.starts_with(opening),
            "case {case:?}: expected the reason to open with {opening:?}, got {reason:?}"
        );
        assert!(
            reason.ends_with(", HandlerErrorCode: InvalidRequest)"),
            "case {case:?}: expected the reason to close on the handler error class, got \
             {reason:?}"
        );

        // Nothing of the refused host is left behind, while the control host is still there.
        let names: Vec<String> = listed_hosts(&router)
            .await
            .iter()
            .filter_map(|host| {
                host.get("Name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert!(
            !names.contains(&host_name),
            "case {case:?}: expected no host named {host_name:?} after the rollback, got {names:?}"
        );
        assert!(
            names.contains(&"control-host".to_string()),
            "case {case:?}: expected the control host to be listed still, got {names:?}"
        );
    }
}
