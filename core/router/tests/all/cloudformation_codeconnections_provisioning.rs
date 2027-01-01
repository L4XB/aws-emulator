// SPDX-License-Identifier: CC0-1.0

//! The two `AWS::CodeConnections::*` resources a CloudFormation template declares are DEPLOYED:
//! the stack is accepted, the connection and the host are created in AWS CodeConnections itself,
//! the identifiers the stack publishes are the ARNs that service minted, deleting the stack takes
//! both away there, and a declaration that service refuses fails the RESOURCE and rolls the stack
//! back. The connection of that API's EARLIER endpoint, which CloudFormation publishes a resource
//! type of its own for (`AWS::CodeStarConnections::Connection`), is held to the same rule at the
//! end of this file — over that endpoint, which holds its own connections.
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

// ---------------------------------------------------------------------------------------------
// The EARLIER endpoint of the same API, whose connection CloudFormation publishes a resource type
// of its own for.
// ---------------------------------------------------------------------------------------------

/// That endpoint's signing name, which is also its ARN namespace (that model's own `sigv4Name` and
/// `awsService.arnNamespace`), and the `X-Amz-Target` prefix of its awsJson1_0 operations (its
/// service shape's own name).
const CODESTARCONNECTIONS: &str = "codestar-connections";
const CODESTARCONNECTIONS_TARGET_PREFIX: &str = "CodeStar_connections_20191201";

/// The resource type the templates below declare for it.
const CODESTARCONNECTIONS_CONNECTION: &str = "AWS::CodeStarConnections::Connection";

/// The emulator with CloudFormation and BOTH endpoints of this API mounted on ONE engine: the
/// second endpoint is here so a row can assert that each endpoint holds its OWN connections, which
/// is why the two types exist at all.
fn build_both_endpoints_router() -> MultiServiceRouter {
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
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_codestarconnections_codestar_connections_20191201::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Call one operation of that earlier endpoint over its awsJson1_0 wire.
async fn codestarconnections(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header(
            "host",
            format!("{CODESTARCONNECTIONS}.{REGION}.amazonaws.com"),
        )
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("{CODESTARCONNECTIONS_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization(CODESTARCONNECTIONS))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Every connection that endpoint reports out of its own `ListConnections`.
async fn legacy_connections(router: &MultiServiceRouter) -> Vec<Value> {
    let (status, answered) =
        codestarconnections(router, "ListConnections", &json!({ "MaxResults": 100 })).await;
    assert_eq!(
        status, 200,
        "ListConnections must answer 200, got {status} with {answered}"
    );
    answered
        .get("Connections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// One connection a row's template declares: the logical id it is declared under, the name it is
/// created with and the provider it talks to.
struct DeclaredConnection {
    logical_id: &'static str,
    connection_name: &'static str,
    provider: &'static str,
}

/// One row: a template declaring one or more connections at that endpoint, in one spelling.
struct LegacyRow {
    case: &'static str,
    stack: &'static str,
    declared: &'static [DeclaredConnection],
    /// Whether the body is written in YAML with short-form intrinsics rather than JSON with the
    /// long-form ones, and whether each declaration carries the type's own `Tags`.
    yaml: bool,
    tagged: bool,
}

/// The output keys a declaration's return values are published under: `Ref`, and each of the
/// three `Fn::GetAtt` attributes the type carries.
fn output_keys(logical_id: &str) -> [String; 4] {
    [
        format!("{logical_id}Ref"),
        format!("{logical_id}Arn"),
        format!("{logical_id}Status"),
        format!("{logical_id}Owner"),
    ]
}

/// A template declaring every connection of `declared`, publishing every return value each one
/// carries, in the spelling the row asks for.
fn legacy_template(declared: &[DeclaredConnection], yaml: bool, tagged: bool) -> String {
    if yaml {
        let mut body = String::from("Resources:\n");
        for connection in declared {
            body.push_str(&format!(
                "  {}:\n    Type: {CODESTARCONNECTIONS_CONNECTION}\n    Properties:\n      \
                 ConnectionName: {}\n      ProviderType: {}\n",
                connection.logical_id, connection.connection_name, connection.provider
            ));
            if tagged {
                body.push_str("      Tags:\n        - Key: team\n          Value: sre\n");
            }
        }
        body.push_str("Outputs:\n");
        for connection in declared {
            let [reference, arn, status, owner] = output_keys(connection.logical_id);
            let logical_id = connection.logical_id;
            body.push_str(&format!(
                "  {reference}:\n    Value: !Ref {logical_id}\n  {arn}:\n    Value: !GetAtt \
                 {logical_id}.ConnectionArn\n  {status}:\n    Value: !GetAtt \
                 {logical_id}.ConnectionStatus\n  {owner}:\n    Value: !GetAtt \
                 {logical_id}.OwnerAccountId\n"
            ));
        }
        return body;
    }
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    for connection in declared {
        let mut properties = json!({
            "ConnectionName": connection.connection_name,
            "ProviderType": connection.provider,
        });
        if tagged {
            properties["Tags"] = json!([{ "Key": "team", "Value": "sre" }]);
        }
        resources.insert(
            connection.logical_id.to_string(),
            json!({ "Type": CODESTARCONNECTIONS_CONNECTION, "Properties": properties }),
        );
        let [reference, arn, status, owner] = output_keys(connection.logical_id);
        let logical_id = connection.logical_id;
        outputs.insert(reference, json!({ "Value": { "Ref": logical_id } }));
        outputs.insert(
            arn,
            json!({ "Value": { "Fn::GetAtt": [logical_id, "ConnectionArn"] } }),
        );
        outputs.insert(
            status,
            json!({ "Value": { "Fn::GetAtt": [logical_id, "ConnectionStatus"] } }),
        );
        outputs.insert(
            owner,
            json!({ "Value": { "Fn::GetAtt": [logical_id, "OwnerAccountId"] } }),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// The rows: the reported declaration, another provider in the YAML spelling with the type's own
/// tags, and two connections of different providers in one body.
const LEGACY_ROWS: &[LegacyRow] = &[
    LegacyRow {
        case: "the reported declaration: one connection on GitHub, in JSON",
        stack: "cfn-codestarconnections-round-trip",
        declared: &[DeclaredConnection {
            logical_id: "Conn",
            connection_name: "round-trip-connection",
            provider: "GitHub",
        }],
        yaml: false,
        tagged: false,
    },
    LegacyRow {
        case: "another provider, in YAML, with the type's own tags",
        stack: "cfn-codestarconnections-yaml",
        declared: &[DeclaredConnection {
            logical_id: "SourceConnection",
            connection_name: "yaml-connection",
            provider: "Bitbucket",
        }],
        yaml: true,
        tagged: true,
    },
    LegacyRow {
        case: "two connections of different providers in one body",
        stack: "cfn-codestarconnections-pair",
        declared: &[
            DeclaredConnection {
                logical_id: "First",
                connection_name: "first-connection",
                provider: "GitLab",
            },
            DeclaredConnection {
                logical_id: "Second",
                connection_name: "second-connection",
                provider: "GitHubEnterpriseServer",
            },
        ],
        yaml: false,
        tagged: false,
    },
];

/// A stack declaring a connection of that earlier endpoint deploys it THERE: the submission is
/// accepted, the stack settles on `CREATE_COMPLETE`, every reader of the resource's identity (the
/// resource's physical id, its `Ref`, its own `ConnectionArn` attribute) carries the ARN that
/// endpoint minted, that endpoint's own `GetConnection` and `ListConnections` resolve it, the
/// RENAMED endpoint holds nothing for it, and deleting the stack takes it away so `GetConnection`
/// answers that endpoint's own absence.
#[tokio::test]
async fn a_declared_legacy_connection_round_trips_and_is_deleted_with_the_stack() {
    for row in LEGACY_ROWS {
        let router = build_both_endpoints_router();
        let template = legacy_template(row.declared, row.yaml, row.tagged);
        deploy(&router, row.stack, &template, "CREATE_COMPLETE").await;
        let outputs = stack_outputs(&router, row.stack).await;

        for connection in row.declared {
            let [reference, arn_attribute, status, owner] = output_keys(connection.logical_id);
            let connection_arn = outputs.get(&arn_attribute).cloned().unwrap_or_default();
            let prefix =
                format!("arn:aws:{CODESTARCONNECTIONS}:{REGION}:{ACCOUNT}:connection/");
            assert!(
                connection_arn.starts_with(&prefix)
                    && connection_arn.len() > prefix.len(),
                "case {:?}: expected {} to carry an ARN under {prefix:?} with an id after it, \
                 got {connection_arn:?}",
                row.case,
                connection.logical_id
            );
            assert_eq!(
                outputs.get(&reference),
                Some(&connection_arn),
                "case {:?}: expected Ref to return the connection ARN {connection_arn:?}, got {:?}",
                row.case,
                outputs.get(&reference)
            );
            assert_eq!(
                outputs.get(&status).map(String::as_str),
                Some(PENDING),
                "case {:?}: expected the status attribute to be {PENDING}, got {:?}",
                row.case,
                outputs.get(&status)
            );
            assert_eq!(
                outputs.get(&owner).map(String::as_str),
                Some(ACCOUNT),
                "case {:?}: expected the owner attribute to be the caller's account, got {:?}",
                row.case,
                outputs.get(&owner)
            );

            // The stack reports the same ARN as the resource's physical id.
            let (describe_status, described) = cloudformation(
                &router,
                "DescribeStackResource",
                &[
                    ("StackName", row.stack),
                    ("LogicalResourceId", connection.logical_id),
                ],
            )
            .await;
            assert_eq!(
                describe_status, 200,
                "case {:?}: DescribeStackResource must answer 200, got {describe_status} with \
                 body {described}",
                row.case
            );
            assert_eq!(
                element(&described, "PhysicalResourceId"),
                connection_arn,
                "case {:?}: expected the physical id to be the minted ARN, got {described}",
                row.case
            );

            // That endpoint itself holds the connection, with the name, provider, status and
            // owning account it reports for one.
            let (read_status, read) = codestarconnections(
                &router,
                "GetConnection",
                &json!({ "ConnectionArn": connection_arn }),
            )
            .await;
            assert_eq!(
                read_status, 200,
                "case {:?}: GetConnection({connection_arn}) must answer 200, got {read_status} \
                 with {read}",
                row.case
            );
            let listed = legacy_connections(&router)
                .await
                .into_iter()
                .find(|held| {
                    held.get("ConnectionArn").and_then(Value::as_str)
                        == Some(connection_arn.as_str())
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected ListConnections to report {connection_arn:?}, it \
                         does not",
                        row.case
                    )
                });
            for reported in [&read["Connection"], &listed] {
                for (member, expected) in [
                    ("ConnectionName", connection.connection_name),
                    ("ProviderType", connection.provider),
                    ("ConnectionStatus", PENDING),
                    ("OwnerAccountId", ACCOUNT),
                ] {
                    assert_eq!(
                        reported.get(member).and_then(Value::as_str),
                        Some(expected),
                        "case {:?}: expected the connection's {member} to be {expected:?}, got \
                         {reported}",
                        row.case
                    );
                }
            }

            // The two endpoints hold their own resources: the renamed one knows nothing of a
            // connection declared under the earlier one's type.
            assert!(
                listed_connection(&router, connection.provider, &connection_arn)
                    .await
                    .is_none(),
                "case {:?}: expected the renamed endpoint to hold no connection \
                 {connection_arn:?}, it reports one",
                row.case
            );
        }

        // Deleting the stack takes every connection away IN THAT ENDPOINT: each read of one now
        // refuses with the sentence it answers for an ARN that resolves to nothing.
        let arns: Vec<String> = row
            .declared
            .iter()
            .map(|connection| {
                let [_, arn_attribute, _, _] = output_keys(connection.logical_id);
                outputs.get(&arn_attribute).cloned().unwrap_or_default()
            })
            .collect();
        let (status, body) =
            cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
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
        for connection_arn in arns {
            let (status, answered) = codestarconnections(
                &router,
                "GetConnection",
                &json!({ "ConnectionArn": connection_arn }),
            )
            .await;
            assert!(
                (400..500).contains(&status),
                "case {:?}: expected a client refusal for the deleted connection, got {status} \
                 with {answered}",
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
                // The legacy endpoint's absence sentence is fixed text naming no ARN
                // (`service-com-amazonaws-codestarconnections-…/src/state.rs`'s
                // `CONNECTION_NOT_FOUND_MESSAGE`), unlike the current endpoint's above.
                "No connection exists with the ARN",
                "case {:?}: expected the sentence that endpoint answers for an absent \
                 connection, got {answered}",
                row.case
            );
        }
        assert!(
            legacy_connections(&router).await.is_empty(),
            "case {:?}: expected the deleted stack to leave no connection behind",
            row.case
        );
    }
}

/// The provider types a declaration may state that this endpoint's value set does not admit, each
/// a row of the class the recorded value ("NotARealProvider") belongs to: a word of no provider at
/// all, a near-miss of a value the set holds, a listed value in another casing, and the empty
/// string.
const REFUSED_PROVIDER_TYPES: &[(&str, &str)] = &[
    ("the recorded value, a word naming no provider", "NotARealProvider"),
    ("a near-miss of a value the set holds", "GitHubEnterprise"),
    ("a listed value in another casing", "github"),
    ("the empty string", ""),
];

/// A `ProviderType` the earlier endpoint refuses fails the CONNECTION and rolls the stack back:
/// the submission is still ACCEPTED — the type is one CloudFormation publishes, so the body is
/// never refused as an unrecognised type — the stack settles rolled back with one `CREATE_FAILED`
/// row for the connection's logical id, whose reason is the registry handler's own envelope around
/// that endpoint's refusal, and the refused name is left in no listing, while a control stack
/// whose provider IS admitted reaches `CREATE_COMPLETE` and reads back.
#[tokio::test]
async fn a_refused_provider_type_fails_the_connection_and_rolls_the_stack_back() {
    let router = build_both_endpoints_router();

    // The control: a connection whose provider the set admits deploys and reads back, so what the
    // rows below assert is the provider and not the type.
    let control = [DeclaredConnection {
        logical_id: "Conn",
        connection_name: "control-connection",
        provider: "GitHub",
    }];
    deploy(
        &router,
        "cfn-codestarconnections-control",
        &legacy_template(&control, false, false),
        "CREATE_COMPLETE",
    )
    .await;

    for (index, (case, provider)) in REFUSED_PROVIDER_TYPES.iter().enumerate() {
        let stack = format!("cfn-codestarconnections-bad-provider-{index}");
        let connection_name = format!("rejected-connection-{index}");
        let template = json!({
            "Resources": {
                "Conn": {
                    "Type": CODESTARCONNECTIONS_CONNECTION,
                    "Properties": {
                        "ConnectionName": connection_name,
                        "ProviderType": provider,
                    },
                },
            },
        })
        .to_string();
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

        // Exactly one CREATE_FAILED row, for the connection's logical id, carrying the reason the
        // registry handler words around that endpoint's refusal.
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
                    && opt_element(event, "LogicalResourceId").as_deref() == Some("Conn")
            })
            .filter_map(|event| opt_element(event, "ResourceStatusReason"))
            .map(|reason| unescape(&reason))
            .collect();
        assert_eq!(
            failures.len(),
            1,
            "case {case:?}: expected exactly one CREATE_FAILED row for the connection, got \
             {failures:?} out of {events}"
        );
        let reason = &failures[0];
        let opening = format!(
            "Resource handler returned message: \"1 validation error detected: Value '{provider}' \
             at 'providerType' failed to satisfy constraint: Member must be one of: \
             [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket] (Service: \
             CodeStarConnections, Status Code: 400, Request ID: "
        );
        assert!(
            reason.starts_with(&opening),
            "case {case:?}: expected the reason to open with {opening:?}, got {reason:?}"
        );
        assert!(
            reason.ends_with(", HandlerErrorCode: GeneralServiceException)"),
            "case {case:?}: expected the reason to close on the handler error class, got \
             {reason:?}"
        );

        // Nothing of the refused connection is left behind, while the control connection is still
        // there.
        let names: Vec<String> = legacy_connections(&router)
            .await
            .iter()
            .filter_map(|held| {
                held.get("ConnectionName")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert!(
            !names.contains(&connection_name),
            "case {case:?}: expected no connection named {connection_name:?} after the rollback, \
             got {names:?}"
        );
        assert!(
            names.contains(&"control-connection".to_string()),
            "case {case:?}: expected the control connection to be listed still, got {names:?}"
        );
    }
}
