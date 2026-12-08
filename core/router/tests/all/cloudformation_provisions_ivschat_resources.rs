// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the Amazon IVS Chat resource types deploys: each
//! resource is created in that service's own control plane, the stack publishes the ARN, the id
//! and the state that service answered, a changed declaration reaches the resource that service
//! holds, deleting the stack takes the resources away — and a declaration that service REFUSES
//! fails the resource with its own refusal and rolls the stack back.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and what that service refuses is a FAILED RESOURCE
//! rather than a template-format error.** Three crates have to agree for that to hold
//! (CloudFormation submits the template and makes the calls, Amazon IVS Chat serves them, and
//! CloudWatch Logs owns the destination a logging configuration writes to), so the suite lives
//! here: a crate-local test can only ever see one side of it.
//!
//! The rows of the deploy table differ along what the rule generalises over: which of the two
//! types the body declares, which of each type's properties the declaration states (every one it
//! publishes, the required one alone, and none at all — so that service's own documented
//! defaults are what the resource comes up with), which log destination the configuration names,
//! whether one declaration READS another's published value, which published return value the
//! output reads (`Ref`, each `Fn::GetAtt` attribute), the template spelling (JSON with long-form
//! intrinsics, YAML with short-form tags), and whether the declaration carries the type's own
//! `Tags`.
//!
//! The refusal rows differ along the CLASS of declaration that is refused and WHERE it is
//! refused: a number outside the closed range the type's SCHEMA states, which CloudFormation
//! refuses before any provider is invoked, against two refusals of the OWNING service — a room
//! name outside the pattern that service admits, and a logging destination no owning service
//! holds. None of them is ever the `Template format error: Unrecognized resource types` a type
//! CloudFormation does not know is refused with, which no row of either table may see.
//!
//! Nothing here waits out a span: every stack is polled until it rests in a terminal status or a
//! generous deadline passes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`): "Nothing new should write another one — call this module."
use super::query_wire::{elements, form_encode, members_of, opt_element, outputs_of};

/// The Region every row deploys in, which is the Region the resources are created in and the one
/// their ARNs carry.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a wait for a stack to reach a terminal status may run before the suite calls it a
/// failure. Generous by design: what the rows are about is WHICH status the stack rests in, not
/// how fast the host reached it.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait before looking at the stack again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The terminal `StackStatus` values the rows expect, from the model's own `StackStatus` enum.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The error code Amazon IVS Chat answers for a resource it does not hold, the modelled 404 of
/// every read it publishes.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The only state `CreateLoggingConfiguration` answers for a configuration it just made, from
/// that model's own `CreateLoggingConfigurationState` enum.
const ACTIVE: &str = "ACTIVE";

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ivschat_amazoninteractivevideoservicechat::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which is
/// what routes the request and what each handler reads its Region from. The signature is never
/// checked: this router runs with request authentication off.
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

/// Call one Amazon IVS Chat operation over its restJson1 wire: `POST /<Operation>`, which is the
/// binding every operation of that service but its tagging calls declares.
async fn ivschat(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    send_to_ivschat(router, "POST", &format!("/{operation}"), Some(body)).await
}

/// The tags the resource's own read reports: both `GetRoom` and `GetLoggingConfiguration`
/// answer the set attached to the resource as a `tags` map of their own.
fn reported_tags(answered: &Value) -> BTreeMap<String, String> {
    answered
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The tags Amazon IVS Chat's own TAGGING surface reports for one resource, by the ARN the
/// stack published: `ListTagsForResource`, which is bound to `GET /tags/{resourceArn}` with the
/// ARN as ONE path segment — so the `/` inside it is escaped, as an SDK sends it.
async fn ivschat_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (code, answered) =
        send_to_ivschat(router, "GET", &format!("/tags/{}", form_encode(arn)), None).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected ListTagsForResource to report {arn}'s tags, got {code} \
         {answered}"
    );
    reported_tags(&answered)
}

/// The one request writer both of the two above are.
async fn send_to_ivschat(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = match body {
        Some(document) => Bytes::from(serde_json::to_vec(document).expect("the body serializes")),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("ivschat.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("ivschat"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, answered)
}

/// Whether `arn` has the form the modelled ARN of a chat resource under `path` publishes
/// (`^arn:aws:ivschat:[a-z0-9-]+:[0-9]+:<path>/[a-zA-Z0-9-]+$`, within the modelled
/// 128-character bound).
fn is_chat_arn(arn: &str, path: &str) -> bool {
    let prefix = format!("arn:aws:ivschat:{REGION}:{ACCOUNT}:{path}/");
    let Some(id) = arn.strip_prefix(&prefix) else {
        return false;
    };
    arn.len() <= 128
        && !id.is_empty()
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The stack as `DescribeStacks` answers it once its operation has reached a terminal status —
/// looked at again until it rests there or [`TERMINAL_DEADLINE`] passes, so what the suite
/// asserts never turns on how fast the host ran.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (code, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200, got {code} {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to rest in a terminal status within \
             {TERMINAL_DEADLINE:?}, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a stack, assert the body was ADMITTED, and answer the settled `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let (code, created) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — both AWS::IVSChat::* types are ones \
         a template may declare — got {code} with body {created}"
    );
    assert!(
        !created.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the types to be recognised, got {created}"
    );
    settled_stack(router, case, stack).await
}

/// The log group every row that writes chat activity to CloudWatch Logs declares, so the
/// destination the logging configuration names is one the OWNING service really holds.
fn log_group_resource(name: &str) -> Value {
    json!({"Type": "AWS::Logs::LogGroup", "Properties": {"LogGroupName": name}})
}

/// What one declared resource must be read back as: the output keys the stack publishes its
/// values under, the ARN path its type's ARN carries, and the operation that reads it.
struct Declared {
    /// The output key whose value is the ARN that service minted.
    arn_output: &'static str,
    /// The output key whose value is the id inside that ARN, where the row reads one.
    id_output: Option<&'static str>,
    /// The segment the ARN carries before the id.
    arn_path: &'static str,
    /// The operation that reads ONE resource of the type.
    read: &'static str,
    /// The `name` the resource must report, where the declaration states one.
    name: Option<&'static str>,
    /// `(output key, reported member)` pairs the stack's output and that service's own report
    /// must agree on, member for member.
    agreed: &'static [(&'static str, &'static str)],
    /// The tag the declaration asks for, where it carries `Tags`.
    tag: Option<(&'static str, &'static str)>,
}

/// One deploy row: a template and the resources it declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    declared: Vec<Declared>,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own estate: both types in one stack, the room reading the logging
        // configuration's published ARN, with every return value read back through `Outputs`.
        Row {
            case: "a room logging into the configuration beside it, every return value read back",
            stack: "ivschat-estate",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Group": log_group_resource("/aws/ivschat/estate"),
                    "Logs": {
                        "Type": "AWS::IVSChat::LoggingConfiguration",
                        "Properties": {
                            "Name": "ivschat-estate-logs",
                            "DestinationConfiguration": {
                                "CloudWatchLogs": {"LogGroupName": {"Ref": "Group"}},
                            },
                            "Tags": [{"Key": "team", "Value": "chat"}],
                        },
                    },
                    "Room": {
                        "Type": "AWS::IVSChat::Room",
                        "Properties": {
                            "Name": "ivschat-estate-room",
                            "MaximumMessageLength": 200,
                            "MaximumMessageRatePerSecond": 5,
                            "MessageReviewHandler": {
                                "FallbackResult": "DENY",
                                "Uri": format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:review"),
                            },
                            "LoggingConfigurationIdentifiers": [
                                {"Fn::GetAtt": ["Logs", "Arn"]},
                            ],
                            "Tags": [{"Key": "team", "Value": "chat"}],
                        },
                    },
                },
                "Outputs": {
                    "LogsArn": {"Value": {"Ref": "Logs"}},
                    "LogsId": {"Value": {"Fn::GetAtt": ["Logs", "Id"]}},
                    "LogsState": {"Value": {"Fn::GetAtt": ["Logs", "State"]}},
                    "RoomArn": {"Value": {"Ref": "Room"}},
                    "RoomId": {"Value": {"Fn::GetAtt": ["Room", "Id"]}},
                },
            })
            .to_string(),
            declared: vec![
                Declared {
                    arn_output: "LogsArn",
                    id_output: Some("LogsId"),
                    arn_path: "logging-configuration",
                    read: "GetLoggingConfiguration",
                    name: Some("ivschat-estate-logs"),
                    agreed: &[("LogsState", "state")],
                    tag: Some(("team", "chat")),
                },
                Declared {
                    arn_output: "RoomArn",
                    id_output: Some("RoomId"),
                    arn_path: "room",
                    read: "GetRoom",
                    name: Some("ivschat-estate-room"),
                    agreed: &[],
                    tag: Some(("team", "chat")),
                },
            ],
        },
        // A room stating NO property at all: every property of the type is optional, so what the
        // resource comes up with is that service's own documented defaults.
        Row {
            case: "a room declaring no property at all",
            stack: "ivschat-bare",
            template: json!({
                "Resources": {"Room": {"Type": "AWS::IVSChat::Room"}},
                "Outputs": {"RoomArn": {"Value": {"Fn::GetAtt": ["Room", "Arn"]}}},
            })
            .to_string(),
            declared: vec![Declared {
                arn_output: "RoomArn",
                id_output: None,
                arn_path: "room",
                read: "GetRoom",
                name: None,
                agreed: &[],
                tag: None,
            }],
        },
        // The YAML spelling with short-form intrinsics and a FIREHOSE destination — the second
        // of the three destinations the type's `DestinationConfiguration` publishes — on a
        // configuration stating only that one required property.
        Row {
            case: "a logging configuration writing to Firehose, YAML spelling",
            stack: "ivschat-yaml",
            template: "\
Resources:
  Logs:
    Type: AWS::IVSChat::LoggingConfiguration
    Properties:
      DestinationConfiguration:
        Firehose:
          DeliveryStreamName: ivschat-yaml-stream
Outputs:
  LogsArn:
    Value: !Ref Logs
  LogsState:
    Value: !GetAtt Logs.State
"
            .to_string(),
            declared: vec![Declared {
                arn_output: "LogsArn",
                id_output: None,
                arn_path: "logging-configuration",
                read: "GetLoggingConfiguration",
                name: None,
                agreed: &[("LogsState", "state")],
                tag: None,
            }],
        },
        // Two rooms in one stack, each with its own name and the third destination's
        // configuration beside them: one body declaring several resources of one type.
        Row {
            case: "two rooms beside a configuration writing to Amazon S3",
            stack: "ivschat-pair",
            template: json!({
                "Resources": {
                    "Logs": {
                        "Type": "AWS::IVSChat::LoggingConfiguration",
                        "Properties": {
                            "Name": "ivschat-pair-logs",
                            "DestinationConfiguration": {
                                "S3": {"BucketName": "ivschat-pair-bucket"},
                            },
                        },
                    },
                    "First": {
                        "Type": "AWS::IVSChat::Room",
                        "Properties": {"Name": "ivschat-pair-first"},
                    },
                    "Second": {
                        "Type": "AWS::IVSChat::Room",
                        "Properties": {
                            "Name": "ivschat-pair-second",
                            "MaximumMessageLength": 500,
                        },
                    },
                },
                "Outputs": {
                    "LogsArn": {"Value": {"Fn::GetAtt": ["Logs", "Arn"]}},
                    "FirstArn": {"Value": {"Ref": "First"}},
                    "SecondArn": {"Value": {"Ref": "Second"}},
                },
            })
            .to_string(),
            declared: vec![
                Declared {
                    arn_output: "LogsArn",
                    id_output: None,
                    arn_path: "logging-configuration",
                    read: "GetLoggingConfiguration",
                    name: Some("ivschat-pair-logs"),
                    agreed: &[],
                    tag: None,
                },
                Declared {
                    arn_output: "FirstArn",
                    id_output: None,
                    arn_path: "room",
                    read: "GetRoom",
                    name: Some("ivschat-pair-first"),
                    agreed: &[],
                    tag: None,
                },
                Declared {
                    arn_output: "SecondArn",
                    id_output: None,
                    arn_path: "room",
                    read: "GetRoom",
                    name: Some("ivschat-pair-second"),
                    agreed: &[],
                    tag: None,
                },
            ],
        },
    ]
}

/// Every deploy row: the stack completes, and every value it published is one the OWNING service
/// answers for a resource it really holds.
#[tokio::test]
async fn a_stack_declaring_the_ivschat_types_creates_them_in_that_service() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let described = create_and_settle(&router, case, row.stack, &row.template).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {described}"
        );
        let outputs: BTreeMap<String, String> = outputs_of(&described);

        for declared in &row.declared {
            let arn = outputs
                .get(declared.arn_output)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the stack to publish {}",
                        declared.arn_output
                    )
                })
                .clone();
            assert!(
                is_chat_arn(&arn, declared.arn_path),
                "case {case:?}: expected {} to be an Amazon IVS Chat {} ARN, got {arn:?}",
                declared.arn_output,
                declared.arn_path
            );

            // The ARN the stack published is one that service resolves, and the resource it
            // reports is the one the declaration asked for.
            let (code, answered) =
                ivschat(&router, declared.read, &json!({"identifier": arn.clone()})).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected {} to report the resource the stack published, got \
                 {code} {answered}",
                declared.read
            );
            assert_eq!(
                answered.get("arn").and_then(Value::as_str),
                Some(arn.as_str()),
                "case {case:?}: expected {} to report {arn:?}, got {answered}",
                declared.read
            );
            if let Some(name) = declared.name {
                assert_eq!(
                    answered.get("name").and_then(Value::as_str),
                    Some(name),
                    "case {case:?}: expected the resource to be named {name:?}, got {answered}"
                );
            }
            // The id the stack publishes is the one inside the ARN that service minted, read off
            // its own report rather than composed by CloudFormation.
            let reported_id = answered
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                arn.ends_with(&format!("/{reported_id}")) && !reported_id.is_empty(),
                "case {case:?}: expected the reported id {reported_id:?} inside {arn:?}"
            );
            if let Some(id_output) = declared.id_output {
                assert_eq!(
                    outputs.get(id_output),
                    Some(&reported_id),
                    "case {case:?}: expected {id_output} to be the id that service minted, got \
                     {outputs:?}"
                );
            }
            for (output, member) in declared.agreed {
                assert_eq!(
                    outputs.get(*output).map(String::as_str),
                    answered.get(*member).and_then(Value::as_str),
                    "case {case:?}: expected {output} to be the {member} that service reports, \
                     got {outputs:?} against {answered}"
                );
            }
            if let Some((key, value)) = declared.tag {
                // Read off that service's own report of the resource, which is where the set
                // attached to it lives.
                let tags = reported_tags(&answered);
                assert_eq!(
                    tags.get(key).map(String::as_str),
                    Some(value),
                    "case {case:?}: expected the declaration's own tag on the resource, got \
                     {tags:?}"
                );
                // CloudFormation's own tags travel beside it, which is what makes a stack's
                // resources findable by the stack that made them.
                assert!(
                    tags.keys().any(|key| key == "aws:cloudformation:stack-name"),
                    "case {case:?}: expected the stack's own tags on the resource, got {tags:?}"
                );
            }
        }
    }
}

/// The estate row's logging configuration is reported ACTIVE by the owning service, and the room
/// is attached to exactly the configuration the stack created — so the identifier the stack
/// published resolves on both sides.
#[tokio::test]
async fn the_room_is_attached_to_the_configuration_the_same_stack_created() {
    let router = build_router();
    let case = "a room reading its configuration's published ARN";
    let row = rows().into_iter().next().expect("the estate row");
    let described = create_and_settle(&router, case, row.stack, &row.template).await;
    let outputs = outputs_of(&described);
    let logs_arn = outputs.get("LogsArn").expect("the configuration's ARN").clone();
    let room_arn = outputs.get("RoomArn").expect("the room's ARN").clone();

    assert_eq!(
        outputs.get("LogsState").map(String::as_str),
        Some(ACTIVE),
        "case {case:?}: expected the created configuration to be reported {ACTIVE}, got {outputs:?}"
    );
    let (_, answered) = ivschat(&router, "GetRoom", &json!({"identifier": room_arn.clone()})).await;
    assert_eq!(
        answered
            .get("loggingConfigurationIdentifiers")
            .and_then(Value::as_array)
            .map(|carried| carried
                .iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect::<Vec<String>>())
            .unwrap_or_default(),
        vec![logs_arn.clone()],
        "case {case:?}: expected the room to log into the declared configuration, got {answered}"
    );
    // The stack's tags are on the resource as that service's own TAGGING surface reports them,
    // not only as its read of the room carries them.
    let tags = ivschat_tags(&router, case, &room_arn).await;
    assert_eq!(
        tags.get("team").map(String::as_str),
        Some("chat"),
        "case {case:?}: expected the declaration's own tag through ListTagsForResource, got \
         {tags:?}"
    );
    // ...and the configuration the stack published is one that service lists.
    let (_, listed) = ivschat(&router, "ListLoggingConfigurations", &json!({})).await;
    let listed_arns: Vec<String> = listed
        .get("loggingConfigurations")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("arn").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed_arns,
        vec![logs_arn],
        "case {case:?}: expected the one configuration the stack created to be listed, got \
         {listed}"
    );
}

/// A stack update applies a changed declaration to the resources the OWNING service holds,
/// through the calls that service publishes for changing them — each resource keeps the identity
/// it was created under.
#[tokio::test]
async fn a_stack_update_applies_the_change_to_the_resources_that_service_holds() {
    let router = build_router();
    let stack = "ivschat-updated";
    let template = |name: &str, length: i64| {
        json!({
            "Resources": {
                "Logs": {
                    "Type": "AWS::IVSChat::LoggingConfiguration",
                    "Properties": {
                        "Name": format!("{name}-logs"),
                        "DestinationConfiguration": {
                            "S3": {"BucketName": "ivschat-updated-bucket"},
                        },
                    },
                },
                "Room": {
                    "Type": "AWS::IVSChat::Room",
                    "Properties": {"Name": name, "MaximumMessageLength": length},
                },
            },
            "Outputs": {
                "LogsArn": {"Value": {"Ref": "Logs"}},
                "RoomArn": {"Value": {"Ref": "Room"}},
            },
        })
        .to_string()
    };

    let described = create_and_settle(
        &router,
        "the first deployment",
        stack,
        &template("ivschat-before", 100),
    )
    .await;
    let outputs = outputs_of(&described);
    let logs_arn = outputs.get("LogsArn").expect("the configuration's ARN").clone();
    let room_arn = outputs.get("RoomArn").expect("the room's ARN").clone();

    for (case, name, length) in [
        ("reconfigured once", "ivschat-after", 250),
        ("reconfigured again", "ivschat-after-again", 500),
    ] {
        let (code, body) = cloudformation(
            &router,
            "UpdateStack",
            &[("StackName", stack), ("TemplateBody", &template(name, length))],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {code} with body {body}"
        );
        let described = settled_stack(&router, case, stack).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(UPDATE_COMPLETE),
            "case {case:?}: expected the update to complete, got {described}"
        );
        let outputs = outputs_of(&described);
        assert_eq!(
            (outputs.get("RoomArn"), outputs.get("LogsArn")),
            (Some(&room_arn), Some(&logs_arn)),
            "case {case:?}: expected both resources to keep the identity that service minted, \
             got {described}"
        );

        // The change reached the resources THAT service holds, not just the stack's record.
        let (_, answered) =
            ivschat(&router, "GetRoom", &json!({"identifier": room_arn.clone()})).await;
        assert_eq!(
            (
                answered.get("name").and_then(Value::as_str),
                answered.get("maximumMessageLength").and_then(Value::as_i64),
            ),
            (Some(name), Some(length)),
            "case {case:?}: expected the room to report {name:?} and {length}, got {answered}"
        );
        let (_, answered) = ivschat(
            &router,
            "GetLoggingConfiguration",
            &json!({"identifier": logs_arn.clone()}),
        )
        .await;
        assert_eq!(
            answered.get("name").and_then(Value::as_str),
            Some(format!("{name}-logs").as_str()),
            "case {case:?}: expected the renamed configuration to report its new name, got \
             {answered}"
        );
        assert_eq!(
            held(&router, "ListRooms", "rooms").await,
            1,
            "case {case:?}: expected the one room to be reconfigured rather than a second one \
             created"
        );
    }
}

/// How many resources of one kind Amazon IVS Chat holds, read through its own listing.
async fn held(router: &MultiServiceRouter, list: &str, member: &str) -> usize {
    let (_, listed) = ivschat(router, list, &json!({})).await;
    listed
        .get(member)
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// Deleting the stack takes every chat resource it created away from the owning service.
#[tokio::test]
async fn deleting_the_stack_deletes_the_chat_resources_it_created() {
    let router = build_router();
    let case = "an estate deleted with its stack";
    let row = rows().into_iter().next().expect("the estate row");
    let described = create_and_settle(&router, case, row.stack, &row.template).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {described}"
    );
    let outputs: BTreeMap<String, String> = outputs_of(&described);
    let addressed: Vec<(&str, String)> = row
        .declared
        .iter()
        .map(|declared| {
            (
                declared.read,
                outputs
                    .get(declared.arn_output)
                    .expect("a published ARN")
                    .clone(),
            )
        })
        .collect();

    let (code, deleted) = cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with body {deleted}"
    );
    // The stack's own deletion is what the suite waits on: once it no longer reports the stack,
    // every resource it created has been handed to its owning service's delete.
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (_, described) =
            cloudformation(&router, "DescribeStacks", &[("StackName", row.stack)]).await;
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if reported.is_empty() || reported == "DELETE_COMPLETE" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {} to finish deleting within {TERMINAL_DEADLINE:?}, last \
             read {described}",
            row.stack
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    for (read, arn) in &addressed {
        let (code, answered) = ivschat(&router, read, &json!({"identifier": arn})).await;
        assert_eq!(
            code, 404,
            "case {case:?}: expected {read} to hold nothing for {arn} after the stack was \
             deleted, got {code} {answered}"
        );
        assert_eq!(
            answered.get("__type").and_then(Value::as_str),
            Some(RESOURCE_NOT_FOUND),
            "case {case:?}: expected {RESOURCE_NOT_FOUND} for {arn}, got {answered}"
        );
    }
    for (list, member) in [
        ("ListRooms", "rooms"),
        ("ListLoggingConfigurations", "loggingConfigurations"),
    ] {
        assert_eq!(
            held(&router, list, member).await,
            0,
            "case {case:?}: expected {list} to report nothing after the stack was deleted"
        );
    }
}

/// Where a refused declaration is refused, which decides what the stack reports about it.
enum RefusedAt {
    /// CloudFormation's own pre-deployment schema validation, which runs before any provider is
    /// invoked: the stack carries the summary over the stage's errors, and the owning service is
    /// asked for nothing at all.
    TheSchema {
        /// The sentence the schema validator words the refusal in.
        reason: &'static str,
    },
    /// The OWNING service, which refused the call the provider made: the resource fails with
    /// that service's own sentence, quoted in the provider's envelope.
    TheOwningService {
        /// The FIXED text of the sentence that service words that class of refusal with.
        sentence: &'static str,
    },
}

/// One refusal row: a declaration that is refused, and where.
struct Refused {
    case: &'static str,
    stack: &'static str,
    resources: Value,
    refused_at: RefusedAt,
}

fn refused_rows() -> Vec<Refused> {
    vec![
        // The issue's own refusal: a message length above the maximum the type's SCHEMA states,
        // which CloudFormation refuses before any provider is invoked.
        Refused {
            case: "a message length above the maximum the schema states",
            stack: "ivschat-bad-length",
            resources: json!({
                "Room": {
                    "Type": "AWS::IVSChat::Room",
                    "Properties": {"Name": "ivschat-bad-length", "MaximumMessageLength": 1_000},
                },
            }),
            refused_at: RefusedAt::TheSchema {
                reason: "#/MaximumMessageLength: 1000 is not less or equal to 500",
            },
        },
        // The other bounded property of the same type, below its own floor.
        Refused {
            case: "a message rate below the minimum the schema states",
            stack: "ivschat-bad-rate",
            resources: json!({
                "Room": {
                    "Type": "AWS::IVSChat::Room",
                    "Properties": {"MaximumMessageRatePerSecond": 0},
                },
            }),
            refused_at: RefusedAt::TheSchema {
                reason: "#/MaximumMessageRatePerSecond: 0 is not greater or equal to 1",
            },
        },
        // A review handler that is no Lambda function ARN: a pattern the OWNING service states
        // on the member, which no schema range can express.
        Refused {
            case: "a review handler the owning service will not accept",
            stack: "ivschat-bad-handler",
            resources: json!({
                "Room": {
                    "Type": "AWS::IVSChat::Room",
                    "Properties": {
                        "Name": "ivschat-bad-handler",
                        "MessageReviewHandler": {"Uri": "not-a-function"},
                    },
                },
            }),
            refused_at: RefusedAt::TheOwningService {
                sentence: "CreateRoom.messageReviewHandler.uri does not match the required pattern",
            },
        },
        // A log destination no owning service holds: the name is well-formed, so the declaration
        // reaches that service, which resolves nothing for it.
        Refused {
            case: "a logging configuration naming a log group that is not there",
            stack: "ivschat-dangling-group",
            resources: json!({
                "Logs": {
                    "Type": "AWS::IVSChat::LoggingConfiguration",
                    "Properties": {
                        "DestinationConfiguration": {
                            "CloudWatchLogs": {"LogGroupName": "/aws/ivschat/absent"},
                        },
                    },
                },
            }),
            refused_at: RefusedAt::TheOwningService {
                sentence: "/aws/ivschat/absent",
            },
        },
    ]
}

/// What a stack reports for a failure of any of CloudFormation's pre-deployment validations: the
/// count of errors the stage found and where their detail is read.
fn validation_summary(errors: usize) -> String {
    format!(
        "Validation failed with {errors} error(s). Call DescribeEvents to retrieve the full \
         list of issues with resource and property details, resolve each error, then retry \
         the operation."
    )
}

/// Every refusal row: the stack rolls back, the refusal is reported where it was decided, and the
/// owning service holds nothing the declaration asked for.
#[tokio::test]
async fn a_refused_declaration_rolls_the_stack_back_and_creates_nothing() {
    for row in refused_rows() {
        let router = build_router();
        let case = row.case;
        let template = json!({"Resources": row.resources}).to_string();
        let described = create_and_settle(&router, case, row.stack, &template).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(ROLLBACK_COMPLETE),
            "case {case:?}: expected the failed create to be rolled back rather than publish an \
             ARN nothing minted, got {described}"
        );
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", row.stack)]).await;
        assert!(
            !events.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        match &row.refused_at {
            // Decided by CloudFormation itself: the stack's own failure event carries the
            // summary over the stage's one error, and the detail is the validator's sentence on
            // an operation event of its own.
            RefusedAt::TheSchema { reason } => {
                let summary = validation_summary(1);
                let stack_failures: Vec<String> = members_of(&events)
                    .into_iter()
                    .filter(|event| {
                        opt_element(event, "LogicalResourceId").as_deref() == Some(row.stack)
                            && opt_element(event, "ResourceStatus").as_deref()
                                == Some("CREATE_FAILED")
                    })
                    .map(|event| opt_element(event, "ResourceStatusReason").unwrap_or_default())
                    .collect();
                assert_eq!(
                    stack_failures,
                    vec![summary.clone()],
                    "case {case:?}: expected the stack's failure event to carry {summary:?}, got \
                     {stack_failures:?}"
                );
                let (_, operation_events) =
                    cloudformation(&router, "DescribeEvents", &[("StackName", row.stack)]).await;
                let reasons = elements(&operation_events, "ValidationStatusReason");
                assert!(
                    reasons.iter().any(|carried| carried == reason),
                    "case {case:?}: expected a validation result carrying {reason:?}, got \
                     {reasons:?}"
                );
            }
            // Decided by the OWNING service: the resource that failed reports that service's own
            // sentence, quoted in the provider's envelope — and never a refusal of the template.
            RefusedAt::TheOwningService { sentence } => {
                let reasons = elements(&events, "ResourceStatusReason");
                assert!(
                    reasons.iter().any(|reason| reason.contains(sentence)),
                    "case {case:?}: expected a failure reason carrying {sentence:?}, got \
                     {reasons:?}"
                );
            }
        }

        // And nothing was created: that service holds no resource of either kind.
        for (list, member) in [
            ("ListRooms", "rooms"),
            ("ListLoggingConfigurations", "loggingConfigurations"),
        ] {
            assert_eq!(
                held(&router, list, member).await,
                0,
                "case {case:?}: expected {list} to report nothing for a refused declaration"
            );
        }
    }
}
