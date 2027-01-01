// SPDX-License-Identifier: CC0-1.0

//! The whole life of an Amazon MQ for RabbitMQ consumer estate deployed as ONE CloudFormation
//! stack, whose event source mapping names a queue nobody declared on the broker.
//!
//! RULE: a mapping that reports `Enabled` on an Amazon MQ broker polls the one queue its
//! `Queues` names with no client action at all, so the reading of its last pass
//! (`LastProcessingResult`, "the result of the event source mapping's last processing
//! attempt") is the durable record of whether it reached that source: while the broker holds
//! no queue of that name it reaches nothing, delivers nothing and keeps `State` `Enabled`,
//! and the moment the queue is declared on the broker the same mapping consumes it and hands
//! what is published there to its function.
//!
//! Six crates have to agree for that to hold — CloudFormation drives the deployment, Secrets
//! Manager holds the credential the broker's user and the mapping authenticate with, Amazon MQ
//! owns the broker, its management API and its queues, IAM owns the consumer's role and the
//! published policy that role attaches for the grant the poller's reads need, AWS Lambda
//! owns the function and the mapping's poller, and CloudWatch Logs holds what the handler's run
//! wrote — so this is the only target that can ask it, and it asks it the way a client does:
//! every identifier comes out of the stack's own outputs, the queue is declared and fed over the
//! address the broker's control plane published for its console, and the evidence of delivery is
//! the line the function's own run left in its log group.
//!
//! Nothing here is decided by how fast the host runs: every span the chain takes is waited for
//! as the CONDITION it ends in, on a budget far longer than the spans themselves, and nothing is
//! asserted about elapsed time.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::time::Instant;

use super::query_wire::{element, elements, form_encode, outputs_of, pairs_of};

/// The Region every request here is signed for, and so the Region the estate belongs to.
const REGION: &str = "us-east-1";

/// How long one look waits before the next, and the budget every wait shares.
const LOOK_AGAIN: Duration = Duration::from_millis(25);
/// See [`LOOK_AGAIN`].
const BUDGET: Duration = Duration::from_secs(60);

/// The `StackStatus` a create reports while it runs, the one a completed create reports, and
/// the two a delete reports.
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The logical ids the template declares its five resources under.
const SECRET: &str = "BrokerSecret";
const BROKER: &str = "RabbitMqBroker";
const ROLE: &str = "ConsumerRole";
const FUNCTION: &str = "RabbitMqConsumer";
const MAPPING: &str = "RabbitMQEventSource";

/// The names the template asks for, one per resource that takes one.
const SECRET_NAME: &str = "rmq-lifecycle-secret";
const BROKER_NAME: &str = "rmq-lifecycle-broker";
const ROLE_NAME: &str = "rmq-lifecycle-role";
const FUNCTION_NAME: &str = "rmq-lifecycle-consumer";

/// The broker's initial user, and the queue the mapping names — one the broker carries no
/// declaration for when the stack deploys it.
const USERNAME: &str = "admin";
const QUEUE: &str = "testQueue";

/// The AWS-managed execution-role policy published for a Lambda function whose event source
/// is an Amazon MQ broker, which the consumer's role attaches by the ARN AWS publishes it
/// under — the grant AWS's own documentation of that source tells a deployment to carry.
const MQ_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaAMQExecutionRole";

/// How many characters the generated password is asked for, and the characters the generation
/// must leave out: an Amazon MQ user's password "must not contain commas, colons, or equal
/// signs (,:=)" (that service's modelled documentation of `User$Password`).
const PASSWORD_LENGTH: u64 = 24;
const EXCLUDED_CHARACTERS: &str = ",:=";

/// The one virtual host a broker of this emulator holds, and its spelling as ONE path segment:
/// `/` is the separator, so a management client addresses it percent-encoded.
const VIRTUAL_HOST: &str = "/";
const ENCODED_VIRTUAL_HOST: &str = "%2F";

/// The `BrokerState` Amazon MQ reports a broker in once it has finished coming up.
const BROKER_RUNNING: &str = "RUNNING";

/// The `EngineType` a broker is DECLARED with, from the model's own enum
/// (`smithy_query(query="shape",shape="EngineType")` answers `ACTIVEMQ | RABBITMQ`), and the
/// spelling Amazon MQ REPORTS for such a broker, which is the engine's own name.
const ENGINE_DECLARED: &str = "RABBITMQ";
const ENGINE_REPORTED: &str = "RabbitMQ";

/// The `State` AWS Lambda reports a mapping in once it is polling.
const MAPPING_ENABLED: &str = "Enabled";

/// `LastProcessingResult` after a pass that could not consume the mapping's event source: the
/// sentence AWS Lambda words a broker source's failure to be connected to in, which is fixed
/// text whole.
const CONNECT_FAILED: &str = "PROBLEM: Failed to connect with event source.";
/// `LastProcessingResult` after a pass that handed its batch over, and after one that found the
/// queue there and empty — the two readings a pass over a queue it REACHED leaves.
const RESULTS_OF_A_REACHED_QUEUE: [&str; 2] = ["OK", "No records processed"];

/// The body published to the declared queue, which the handler writes into its log.
const MARKER: &str = "declared-after-the-stack";

/// The address the core binds its listeners on by default, which is the address a broker of
/// this emulator answers at and the only one this suite dials.
const LOOPBACK: &str = "127.0.0.1";

/// How long one dial of the broker's published console waits for an answer. Generous: it fails
/// only when the address answered nothing at all.
const DIAL_DEADLINE: Duration = Duration::from_secs(30);

/// The `Timeout` the function runs inside, in seconds. Generous, because nothing here is
/// asserted about the span one run takes.
const FUNCTION_TIMEOUT: i64 = 60;

/// The handler the consumer runs, in the language its `nodejs20.x` runtime promises: it writes
/// one line per record it was handed, naming the key the batch arrived under and the message's
/// own body, so a line in the log group is evidence that this mapping delivered that message.
const CONSUMER_HANDLER: &str = r#"
exports.handler = async (event) => {
  if (event.eventSource !== 'aws:rmq') {
    throw new Error(`eventSource is ${JSON.stringify(event.eventSource)}`);
  }
  let delivered = 0;
  for (const [queue, records] of Object.entries(event.rmqMessagesByQueue || {})) {
    for (const record of records) {
      const body = Buffer.from(record.data, 'base64').toString('utf-8');
      console.log(`Queue: ${queue} Message: ${body}`);
      delivered += 1;
    }
  }
  if (delivered === 0) {
    throw new Error('a batch was handed over holding no record');
  }
  return { delivered };
};
"#;

/// The line the handler writes for the message published to the declared queue: the key a
/// RabbitMQ batch arrives under is the queue and the broker's virtual host.
fn expected_line() -> String {
    format!("Queue: {QUEUE}::{VIRTUAL_HOST} Message: {MARKER}")
}

/// The whole emulator as it is ASSEMBLED, on one engine
/// (`aws_emulator_router::build_router`), so every in-process call the deployment and the
/// poller make is served by the same services this suite reads.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The signature is never checked here, as in every other suite of this crate; the
    // credential scope is what routes a request.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
/// request and what each handler reads its Region from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One CloudFormation call over its awsQuery wire, as its status and its body verbatim.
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
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One REST-JSON call of `signing_name`, by method and URI.
async fn rest_json(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// One `X-Amz-Target` RPC call of `signing_name`, as its status and parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    json_version: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header(
            "content-type",
            format!("application/x-amz-json-{json_version}"),
        )
        .header("x-amz-target", target)
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One CloudWatch Logs call, as its status and parsed body. A group no invocation has created
/// yet is answered as the refusal that service gives for a group it does not hold, which is
/// exactly what a client polling for output that has not arrived sees.
async fn logs(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    rpc(
        router,
        "logs",
        &format!("Logs_20140328.{operation}"),
        "1.1",
        body,
    )
    .await
}

/// Every message `FilterLogEvents` reports for `group`, and none while CloudWatch Logs holds no
/// such group at all.
async fn logged_lines(router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (status, answered) = logs(router, "FilterLogEvents", &json!({ "logGroupName": group })).await;
    if status != 200 {
        return Vec::new();
    }
    answered["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| event["message"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Whether CloudWatch Logs reports a group of exactly this name, through the call a client
/// lists groups with.
async fn group_exists(router: &MultiServiceRouter, group: &str) -> bool {
    let (status, listed) = logs(
        router,
        "DescribeLogGroups",
        &json!({ "logGroupNamePrefix": group }),
    )
    .await;
    if status != 200 {
        return false;
    }
    listed["logGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .any(|held| held["logGroupName"].as_str() == Some(group))
}

/// The template the estate is deployed from: the five resources a RabbitMQ consumer is written
/// as, each named by a stack PARAMETER the deployment passes, and the outputs a client reads
/// the estate's identifiers out of.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "BrokerName": { "Type": "String" },
            "SecretName": { "Type": "String" },
            "FunctionName": { "Type": "String" },
            "RoleName": { "Type": "String" },
        },
        "Resources": {
            SECRET: {
                "Type": "AWS::SecretsManager::Secret",
                "Properties": {
                    "Name": { "Ref": "SecretName" },
                    "GenerateSecretString": {
                        "SecretStringTemplate": format!("{{\"username\":\"{USERNAME}\"}}"),
                        "GenerateStringKey": "password",
                        "PasswordLength": PASSWORD_LENGTH,
                        "ExcludeCharacters": EXCLUDED_CHARACTERS,
                    },
                },
            },
            BROKER: {
                "Type": "AWS::AmazonMQ::Broker",
                "Properties": {
                    "BrokerName": { "Ref": "BrokerName" },
                    "EngineType": ENGINE_DECLARED,
                    "EngineVersion": "3.13",
                    "HostInstanceType": "mq.m5.large",
                    "DeploymentMode": "SINGLE_INSTANCE",
                    "PubliclyAccessible": true,
                    "Logs": { "General": true },
                    "Users": [{
                        "Username": USERNAME,
                        "Password": {
                            "Fn::Sub": format!("{{{{resolve:secretsmanager:${{{SECRET}}}:SecretString:password}}}}"),
                        },
                    }],
                },
            },
            ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": { "Ref": "RoleName" },
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    // What AWS Lambda requires of a mapping onto an Amazon MQ broker, as the
                    // role AWS's own documentation of that source prescribes carries it: the
                    // execution-role policy AWS publishes for an Amazon MQ event source,
                    // attached by the ARN it is published under, which grants the broker read
                    // the poller makes before it can connect at all, the read of the secret
                    // the mapping authenticates with, and the log writes the function's own
                    // output needs.
                    "ManagedPolicyArns": [MQ_EXECUTION_POLICY],
                },
            },
            FUNCTION: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": { "Ref": "FunctionName" },
                    "Runtime": "nodejs20.x",
                    "Handler": "index.handler",
                    "Timeout": FUNCTION_TIMEOUT,
                    "Role": { "Fn::GetAtt": [ROLE, "Arn"] },
                    "Code": { "ZipFile": CONSUMER_HANDLER },
                },
            },
            MAPPING: {
                "Type": "AWS::Lambda::EventSourceMapping",
                "DependsOn": [BROKER, ROLE],
                "Properties": {
                    "FunctionName": { "Ref": FUNCTION },
                    "EventSourceArn": { "Fn::GetAtt": [BROKER, "Arn"] },
                    "Queues": [QUEUE],
                    "BatchSize": 1,
                    "SourceAccessConfigurations": [
                        { "Type": "BASIC_AUTH", "URI": { "Ref": SECRET } },
                        { "Type": "VIRTUAL_HOST", "URI": VIRTUAL_HOST },
                    ],
                },
            },
        },
        "Outputs": {
            "SecretArn": { "Value": { "Ref": SECRET } },
            "BrokerId": { "Value": { "Ref": BROKER } },
            "BrokerArn": { "Value": { "Fn::GetAtt": [BROKER, "Arn"] } },
            "FunctionArn": { "Value": { "Fn::GetAtt": [FUNCTION, "Arn"] } },
            "FunctionName": { "Value": { "Ref": FUNCTION } },
            "EventSourceMappingId": { "Value": { "Ref": MAPPING } },
            "QueueName": { "Value": QUEUE },
        },
    })
    .to_string()
}

/// The `StackStatus` the stack reports now, with the answer it was read from. A read that was
/// refused reports no status, which is what a caller addressing a stack that is not there sees.
async fn stack_status(router: &MultiServiceRouter, stack: &str) -> (String, String) {
    let (_, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
    (
        super::query_wire::opt_element(&body, "StackStatus").unwrap_or_default(),
        body,
    )
}

/// Poll `stack` until it has left `running`, in whatever status it finished in: the transitions
/// on the way are owed on the stack's own clock, so this waits for the condition.
async fn wait_past(router: &MultiServiceRouter, stack: &str, running: &str) -> (String, String) {
    let deadline = Instant::now() + BUDGET;
    let mut last = stack_status(router, stack).await;
    while last.0 == running && Instant::now() < deadline {
        tokio::time::sleep(LOOK_AGAIN).await;
        last = stack_status(router, stack).await;
    }
    last
}

/// Every `ResourceStatusReason` the stack has recorded, so a deployment that did not reach the
/// status the rule states reports WHY rather than only that it did not.
async fn failure_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, events) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    elements(&events, "ResourceStatusReason")
}

/// One output of the completed stack.
fn output(described: &str, key: &str) -> String {
    outputs_of(described)
        .remove(key)
        .unwrap_or_else(|| panic!("no {key:?} output in {described}"))
}

/// The broker Amazon MQ holds for `broker_id`, read again until that service reports it has
/// finished coming up — the state owed on the broker's own clock, which the stack reaching its
/// terminal status does not imply. Answers the LAST reading either way.
async fn broker_once_running(router: &MultiServiceRouter, broker_id: &str) -> (u16, Value) {
    let uri = format!("/v1/brokers/{}", form_encode(broker_id));
    let deadline = Instant::now() + BUDGET;
    let mut last = rest_json(router, "mq", "GET", &uri).await;
    while last.0 == 200
        && last.1.get("brokerState").and_then(Value::as_str) != Some(BROKER_RUNNING)
        && Instant::now() < deadline
    {
        tokio::time::sleep(LOOK_AGAIN).await;
        last = rest_json(router, "mq", "GET", &uri).await;
    }
    last
}

/// The host and port a published `https://host:port` URL names.
fn authority_of(case: &str, url: &str) -> (String, u16) {
    let authority = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: expected an https URL, got {url:?}"));
    let (host, port) = authority
        .trim_end_matches('/')
        .split_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: expected a host and a port, got {url:?}"));
    (
        host.to_string(),
        port.parse::<u16>()
            .unwrap_or_else(|_| panic!("case {case:?}: expected a port, got {url:?}")),
    )
}

/// One answer off the broker's published console: the status and the body as text.
struct Answered {
    status: u16,
    body: String,
}

impl Answered {
    /// The body as the JSON document it states, and `Null` for a body that is not JSON.
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// Dial the ADDRESS the broker's control plane published and make one management request on it,
/// signed in as the broker's own user — the request a management client writes, over a stock
/// HTTPS client, so what is asserted is that the published address answers it.
///
/// The certificate is the self-signed one the core generated for its own listeners and the
/// address dialled is this machine's loopback, which is asserted before anything is dialled, so
/// this client can only ever reach a port THIS process opened.
async fn management(
    case: &str,
    port: u16,
    password: &str,
    method: &str,
    target: &str,
    body: Option<Value>,
) -> Answered {
    let url = format!("https://{LOOPBACK}:{port}{target}");
    let credentials =
        ::aws_smithy_types::base64::encode(format!("{USERNAME}:{password}").as_bytes());
    let verb = method.to_string();
    let named = case.to_string();
    let dialled = url.clone();
    ::tokio::task::spawn_blocking(move || {
        let client = ::reqwest::blocking::Client::builder()
            .danger_accept_invalid_certs(true)
            .timeout(DIAL_DEADLINE)
            .build()
            .expect("a TLS client");
        let verb = ::reqwest::Method::from_bytes(verb.as_bytes()).expect("a known HTTP method");
        let mut request = client
            .request(verb, &dialled)
            .header("authorization", format!("Basic {credentials}"))
            .header("content-type", "application/json");
        if let Some(body) = &body {
            request = request.body(body.to_string());
        }
        let answered = request.send().unwrap_or_else(|error| {
            panic!("case {named:?}: the published console {dialled} answered nothing: {error}")
        });
        Answered {
            status: answered.status().as_u16(),
            body: answered.text().unwrap_or_default(),
        }
    })
    .await
    .unwrap_or_else(|error| panic!("case {case:?}: the dial of {url} did not finish: {error}"))
}

/// Look at the mapping `uuid` names until its `LastProcessingResult` satisfies `settled`,
/// answering the whole reading it was last answered.
async fn mapping_until(
    router: &MultiServiceRouter,
    uuid: &str,
    settled: impl Fn(Option<&str>) -> bool,
) -> Value {
    let uri = format!("/2015-03-31/event-source-mappings/{}", form_encode(uuid));
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, read) = rest_json(router, "lambda", "GET", &uri).await;
        let reached = status == 200
            && settled(read.get("LastProcessingResult").and_then(Value::as_str));
        if reached || Instant::now() >= deadline {
            return read;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: the mapping of a deployed RabbitMQ consumer estate polls the queue its `Queues` names
/// with no client action at all — so while the broker holds no such queue it records that it
/// could not reach its source and keeps `State` `Enabled`, and once the queue is declared on
/// that broker the same mapping delivers what is published there to its function.
#[tokio::test]
async fn a_stack_deployed_mapping_records_its_connect_failure_until_the_queue_is_declared() {
    let case = "a RabbitMQ consumer estate whose queue nobody declared";
    let router = build_router();
    let stack = "rmq-lifecycle-estate";

    // ---- Deploy. ----
    let body = template();
    let (status, answered) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &body),
            // The template names its own role, which is what this acknowledgement is for.
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
            ("Parameters.member.1.ParameterKey", "BrokerName"),
            ("Parameters.member.1.ParameterValue", BROKER_NAME),
            ("Parameters.member.2.ParameterKey", "SecretName"),
            ("Parameters.member.2.ParameterValue", SECRET_NAME),
            ("Parameters.member.3.ParameterKey", "FunctionName"),
            ("Parameters.member.3.ParameterValue", FUNCTION_NAME),
            ("Parameters.member.4.ParameterKey", "RoleName"),
            ("Parameters.member.4.ParameterValue", ROLE_NAME),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {answered}"
    );
    let stack_id = element(&answered, "StackId");
    let (status, described) = wait_past(&router, stack, CREATE_IN_PROGRESS).await;
    assert_eq!(
        status, CREATE_COMPLETE,
        "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {described} with \
         resource failures {:?}",
        failure_reasons(&router, stack).await
    );
    let (status, created) =
        cloudformation(&router, "DescribeStackResources", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with {created}"
    );
    let statuses = pairs_of(&created, "LogicalResourceId", "ResourceStatus");
    let all_created: std::collections::BTreeMap<String, String> =
        [SECRET, BROKER, ROLE, FUNCTION, MAPPING]
            .into_iter()
            .map(|logical_id| (logical_id.to_string(), CREATE_COMPLETE.to_string()))
            .collect();
    assert_eq!(
        statuses, all_created,
        "case {case:?}: expected every declared resource {CREATE_COMPLETE}, got {statuses:?} in \
         {created}"
    );

    let broker_id = output(&described, "BrokerId");
    let broker_arn = output(&described, "BrokerArn");
    let function_arn = output(&described, "FunctionArn");
    let secret_arn = output(&described, "SecretArn");
    let mapping_id = output(&described, "EventSourceMappingId");
    assert_eq!(
        output(&described, "QueueName"),
        QUEUE,
        "case {case:?}: expected the stack to publish the declared queue name, got {described}"
    );
    assert_eq!(
        pairs_of(&created, "LogicalResourceId", "PhysicalResourceId")
            .get(MAPPING)
            .map(String::as_str),
        Some(mapping_id.as_str()),
        "case {case:?}: expected the mapping's physical id to be the UUID the output publishes, \
         got {created}"
    );

    // ---- The mapping records that it could not reach its source, and keeps polling. ----
    let waiting = mapping_until(&router, &mapping_id, |result| {
        result.is_some_and(|result| result.starts_with("PROBLEM"))
    })
    .await;
    assert_eq!(
        waiting.get("LastProcessingResult").and_then(Value::as_str),
        Some(CONNECT_FAILED),
        "case {case:?}: a mapping whose broker holds no queue {QUEUE:?} must record that it \
         could not reach its source, got {waiting}"
    );
    assert_eq!(
        waiting.get("State").and_then(Value::as_str),
        Some(MAPPING_ENABLED),
        "case {case:?}: nothing disables a mapping that cannot reach its source, got {waiting}"
    );
    for (member, wanted) in [
        ("UUID", json!(mapping_id)),
        ("EventSourceArn", json!(broker_arn)),
        ("FunctionArn", json!(function_arn)),
        ("Queues", json!([QUEUE])),
        ("BatchSize", json!(1)),
    ] {
        let read = waiting.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            read, wanted,
            "case {case:?}: expected the mapping's {member} {wanted}, got {read} in {waiting}"
        );
    }

    // The same mapping is the one AWS Lambda reports under the broker it was wired to, and the
    // only one.
    let (status, listed) = rest_json(
        &router,
        "lambda",
        "GET",
        &format!(
            "/2015-03-31/event-source-mappings?EventSourceArn={}",
            form_encode(&broker_arn)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListEventSourceMappings, got {status} with {listed}"
    );
    let reported: Vec<Value> = listed["EventSourceMappings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected exactly one mapping on {broker_arn:?}, got {listed}"
    );
    assert_eq!(
        reported[0].get("UUID").and_then(Value::as_str),
        Some(mapping_id.as_str()),
        "case {case:?}: expected the stack's own mapping under its source, got {listed}"
    );

    // ---- The broker: running, of the engine it was declared with, and reachable where its
    // control plane says it is. ----
    let (status, broker) = broker_once_running(&router, &broker_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon MQ to resolve the broker {broker_id:?}, got {status} \
         with {broker}"
    );
    for (member, wanted) in [
        ("brokerState", BROKER_RUNNING),
        ("engineType", ENGINE_REPORTED),
        ("brokerArn", broker_arn.as_str()),
    ] {
        let read = broker.get(member).and_then(Value::as_str);
        assert_eq!(
            read,
            Some(wanted),
            "case {case:?}: expected the broker's {member} {wanted:?}, got {read:?} in {broker}"
        );
    }
    let console = broker
        .pointer("/brokerInstances/0/consoleURL")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (host, port) = authority_of(case, &console);
    // The published host names the interface this emulator answers on — by an address of it, or
    // by the name the certificate those sockets present carries for it, which is what a client
    // that verifies the identity of the host it dialled needs. The spellings of that one
    // interface are the reading
    // `service_common::data_plane_addressing::names_the_loopback_interface` holds; this suite
    // names them here because the router's tests link no such crate.
    let names_this_machine = host == LOOPBACK
        || host.eq_ignore_ascii_case("localhost")
        || host == "[::1]"
        || host == "::1"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    assert!(
        names_this_machine,
        "case {case:?}: the published console must name the interface this emulator answers on, \
         got {console:?}"
    );

    // The credential the broker's user was configured from, which is what a management client
    // signs in with.
    let (status, secret) = rpc(
        &router,
        "secretsmanager",
        "secretsmanager.GetSecretValue",
        "1.1",
        &json!({ "SecretId": secret_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetSecretValue, got {status} with {secret}"
    );
    let held: Value = serde_json::from_str(
        secret
            .get("SecretString")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )
    .unwrap_or(Value::Null);
    let password = held
        .get("password")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !password.is_empty(),
        "case {case:?}: the stack's secret must hold the generated password, got {secret}"
    );

    // ---- What the broker reports of itself while nothing declared the queue. ----
    let queues = management(
        case,
        port,
        &password,
        "GET",
        &format!("/api/queues/{ENCODED_VIRTUAL_HOST}"),
        None,
    )
    .await;
    assert_eq!(
        (queues.status, queues.json()),
        (200, json!([])),
        "case {case:?}: {console} must report the queues the broker holds, which is none, got \
         {} {:?}",
        queues.status,
        queues.body
    );
    let absent = management(
        case,
        port,
        &password,
        "GET",
        &format!("/api/queues/{ENCODED_VIRTUAL_HOST}/{QUEUE}"),
        None,
    )
    .await;
    assert_eq!(
        absent.status, 404,
        "case {case:?}: a queue the broker does not hold is not there, got {} {:?}",
        absent.status, absent.body
    );
    let connections = management(case, port, &password, "GET", "/api/connections", None).await;
    assert_eq!(
        (connections.status, connections.json()),
        (200, json!([])),
        "case {case:?}: no consumer can bind, so nothing is connected to the broker's wire, got \
         {} {:?}",
        connections.status,
        connections.body
    );
    // Nothing was delivered while the queue did not exist: the function never ran, so it has no
    // log group at all.
    let group = format!("/aws/lambda/{FUNCTION_NAME}");
    assert!(
        !group_exists(&router, &group).await,
        "case {case:?}: a function nothing invoked has no log group {group:?} yet"
    );
    let lines = logged_lines(&router, &group).await;
    assert!(
        lines.is_empty(),
        "case {case:?}: a mapping that reached no queue delivers nothing, got {lines:?}"
    );

    // ---- The queue is declared and fed over the broker's own management API. ----
    let declared = management(
        case,
        port,
        &password,
        "PUT",
        &format!("/api/queues/{ENCODED_VIRTUAL_HOST}/{QUEUE}"),
        Some(json!({ "durable": true })),
    )
    .await;
    assert_eq!(
        declared.status, 201,
        "case {case:?}: declaring the queue must create it, got {} {:?}",
        declared.status, declared.body
    );
    let published = management(
        case,
        port,
        &password,
        "POST",
        &format!("/api/exchanges/{ENCODED_VIRTUAL_HOST}/amq.default/publish"),
        Some(json!({
            "routing_key": QUEUE,
            "payload": MARKER,
            "payload_encoding": "string",
            "properties": { "content_type": "text/plain" },
        })),
    )
    .await;
    assert_eq!(
        (published.status, published.json()),
        (200, json!({ "routed": true })),
        "case {case:?}: a publish under the declared queue's own name must reach it, got {} {:?}",
        published.status,
        published.body
    );

    // ---- The waiting mapping consumes it: the handler's own run says so. ----
    let wanted = expected_line();
    let deadline = Instant::now() + BUDGET;
    let mut delivered: Vec<String> = Vec::new();
    while !delivered.iter().any(|line| line.contains(&wanted)) && Instant::now() < deadline {
        delivered = logged_lines(&router, &group).await;
        if delivered.iter().any(|line| line.contains(&wanted)) {
            break;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    assert!(
        delivered.iter().any(|line| line.contains(&wanted)),
        "case {case:?}: expected the consumer's log group to hold {wanted:?}, got {delivered:?}"
    );

    // And the reading of a pass over the queue it reached replaces the connect failure, on the
    // same still-`Enabled` mapping.
    let settled = mapping_until(&router, &mapping_id, |result| {
        result.is_some_and(|result| RESULTS_OF_A_REACHED_QUEUE.contains(&result))
    })
    .await;
    let reading = settled
        .get("LastProcessingResult")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        RESULTS_OF_A_REACHED_QUEUE.contains(&reading.as_str()),
        "case {case:?}: expected one of {RESULTS_OF_A_REACHED_QUEUE:?} once the queue is there, \
         got {settled}"
    );
    assert_eq!(
        settled.get("State").and_then(Value::as_str),
        Some(MAPPING_ENABLED),
        "case {case:?}: the mapping keeps polling once its queue is there, got {settled}"
    );

    // ---- Cleanup: the queue the client declared is the client's to remove. ----
    let removed = management(
        case,
        port,
        &password,
        "DELETE",
        &format!("/api/queues/{ENCODED_VIRTUAL_HOST}/{QUEUE}"),
        None,
    )
    .await;
    assert_eq!(
        removed.status, 204,
        "case {case:?}: deleting the declared queue must remove it, got {} {:?}",
        removed.status, removed.body
    );
    let gone = mapping_until(&router, &mapping_id, |result| {
        result == Some(CONNECT_FAILED)
    })
    .await;
    assert_eq!(
        gone.get("LastProcessingResult").and_then(Value::as_str),
        Some(CONNECT_FAILED),
        "case {case:?}: a mapping whose queue was removed again records that it cannot reach \
         its source, got {gone}"
    );

    // ---- Destroy: the whole estate goes with the stack, and the stack it names is gone. ----
    let (status, deleting) =
        cloudformation(&router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {deleting}"
    );
    // A deleted stack is addressable by its ID — a client reads the outcome of a delete there,
    // its NAME having stopped resolving — so that is what this waits on.
    let (status, after) = wait_past(&router, &stack_id, DELETE_IN_PROGRESS).await;
    assert_eq!(
        status, DELETE_COMPLETE,
        "case {case:?}: expected the stack {stack_id:?} to reach {DELETE_COMPLETE}, got \
         {status:?} with {after} and resource failures {:?}",
        failure_reasons(&router, &stack_id).await
    );
    let (status, resources) =
        cloudformation(&router, "DescribeStackResources", &[("StackName", &stack_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResources on the deleted stack's \
         id, got {status} with {resources}"
    );
    let reported = pairs_of(&resources, "LogicalResourceId", "ResourceStatus");
    let wanted: std::collections::BTreeMap<String, String> =
        [SECRET, BROKER, ROLE, FUNCTION, MAPPING]
            .into_iter()
            .map(|logical_id| (logical_id.to_string(), DELETE_COMPLETE.to_string()))
            .collect();
    assert_eq!(
        reported, wanted,
        "case {case:?}: expected every resource of the destroyed estate {DELETE_COMPLETE}, got \
         {reported:?} in {resources}"
    );
    // And the stack's NAME resolves nothing once the delete is done, which is the refusal a
    // client that reads the destroyed estate by name is answered with.
    let (status, refused) =
        cloudformation(&router, "DescribeStackResources", &[("StackName", stack)]).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the deleted stack's name to resolve nothing, got {status} with \
         {refused}"
    );
    assert_eq!(
        (
            super::query_wire::opt_element(&refused, "Code"),
            super::query_wire::opt_element(&refused, "Message"),
        ),
        (
            Some("ValidationError".to_string()),
            Some(format!("Stack with id {stack} does not exist")),
        ),
        "case {case:?}: expected the refusal of a stack that is not there, got {refused}"
    );
}
