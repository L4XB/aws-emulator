// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack whose `AWS::AmazonMQ::Broker` declaration Amazon MQ REFUSES is
//! not reported as created: the stack rolls back carrying that service's own refusal, and
//! no broker is left behind in Amazon MQ.
//!
//! The rule under test: **a resource a stack declares is created through the owning
//! service's own API, so that service's refusal of the declaration is what the stack
//! reports — nothing is passed off as created that was never created.** It is the other half
//! of the rule `cloudformation_provisions_mq_brokers.rs` pins (the identifier a stack
//! publishes is the one Amazon MQ minted), and it needs the same two crates to agree, so it
//! lives here too.
//!
//! The rows differ along the CLASS of declaration Amazon MQ refuses — a documented bound on
//! a user's password, the character set a username is held to, the subnet count a deployment
//! mode fixes, a logging switch that does not apply to the declared engine, and an engine
//! version that engine is not offered on — so what is checked is the rule rather than one
//! refusal.
//!
//! Beside that, this suite pins WHAT THE EVENT STREAM SAYS about such a refusal:
//! **a resource whose create the owning service refused records exactly ONE `*_FAILED` event
//! of its own, naming that logical resource, whose `ResourceStatusReason` is the resource
//! handler's envelope around the exception that service's SDK raised — its own sentence, that
//! SDK's diagnostic of the refused call (the SDK's name for the service, the HTTP status, the
//! id of the call and the attempts it made) and the `HandlerErrorCode` class THAT TYPE's own
//! provider files the refusal under** — because that row and that reason are the only place a
//! client reading `DescribeStackEvents` learns WHICH resource failed a deployment and why.
//! Those rows differ along which resource of a multi-resource estate is the refused one (the
//! broker, the configuration) and along what that service refused about it — and therefore
//! along the class too, since which class a refusal is filed under is the TYPE's provider's own
//! and not its service's — and the control beside them deploys the same estate with a version
//! Amazon MQ does offer.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{
    elements, form_encode, is_minted_uuid, members_of, opt_element, outputs_of, unescape,
};

/// How long this suite keeps looking for a condition the emulator's own clock owes before it
/// gives up and asserts on what it last read. Generous on purpose: the deadline bounds a
/// FAILURE rather than timing the emulator, so a loaded host does not decide the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often one poll looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
///
/// Amazon EC2 is among them because the estate a broker is really deployed into is declared
/// in the same template (a VPC, a subnet and a security group the broker is given), and those
/// resources are created in EC2 itself.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_mq_mq::EmulatedService::new(engine));
    router
}

/// Whether `status` is one no further transition of the operation follows.
fn is_terminal(status: &str) -> bool {
    status.ends_with("_COMPLETE") || status.ends_with("_FAILED")
}

/// The stack's status once it is TERMINAL, with the `DescribeStacks` answer it was read from.
///
/// Polled for the CONDITION — a status no further transition follows — rather than waiting a
/// span: the stack's transitions are owed on the emulator's own clock, so a suite that slept a
/// fixed time would pass or fail on how fast the host is.
async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (_, body) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
        let status = opt_element(&body, "StackStatus").unwrap_or_default();
        if is_terminal(&status) || Instant::now() >= deadline {
            return (status, body);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which
/// is what routes the request. The signature is never checked: this router runs with request
/// authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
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
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Read Amazon MQ's broker listing over its restJson1 wire.
async fn listed_brokers(router: &MultiServiceRouter, region: &str) -> Value {
    let request = http::Request::builder()
        .method("GET")
        .uri("/v1/brokers")
        .header("host", format!("mq.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("mq", region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    serde_json::from_slice(response.body()).unwrap_or(Value::Null)
}

/// One row of the table: a declaration Amazon MQ refuses, and the sentence that service
/// words the refusal with.
struct Row {
    case: &'static str,
    /// The `BrokerName` the template declares, which no broker must end up carrying.
    broker_name: &'static str,
    /// The broker's `Properties`, as the template writes them.
    properties: fn(&str) -> Value,
    /// The FIXED text of the rule Amazon MQ refuses the declaration by, which the resource's
    /// failure reason must carry. Its variable parts (the member, the counts) come from the
    /// declaration, so only the rule's own wording is asserted here.
    expected_reason: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a user password under the documented minimum length",
        broker_name: "refused-password",
        properties: |name| {
            json!({
                "BrokerName": name,
                "EngineType": "RABBITMQ",
                "EngineVersion": "3.13",
                "HostInstanceType": "mq.m5.large",
                "DeploymentMode": "SINGLE_INSTANCE",
                "PubliclyAccessible": true,
                "Users": [{ "Username": "orders-app", "Password": "short" }]
            })
        },
        expected_reason: "Password must be at least [12] characters long.",
    },
    Row {
        case: "a username carrying a character the documented set excludes",
        broker_name: "refused-username",
        properties: |name| {
            json!({
                "BrokerName": name,
                "EngineType": "RABBITMQ",
                "EngineVersion": "3.13",
                "HostInstanceType": "mq.m5.large",
                "DeploymentMode": "SINGLE_INSTANCE",
                "PubliclyAccessible": true,
                "Users": [{ "Username": "orders app", "Password": "a-long-enough-secret" }]
            })
        },
        expected_reason:
            "must contain only alphanumeric characters, dashes, periods, underscores and tildes",
    },
    Row {
        case: "more subnets than the declared deployment mode admits",
        broker_name: "refused-subnets",
        properties: |name| {
            json!({
                "BrokerName": name,
                "EngineType": "ACTIVEMQ",
                "EngineVersion": "5.18",
                "HostInstanceType": "mq.t3.micro",
                "DeploymentMode": "SINGLE_INSTANCE",
                "PubliclyAccessible": false,
                "SubnetIds": ["subnet-11111111", "subnet-22222222"],
                "Users": [{ "Username": "orders-app", "Password": "a-long-enough-secret" }]
            })
        },
        expected_reason: "deployment requires 1 subnet(s)",
    },
    Row {
        case: "audit logging asked for on an engine it does not apply to",
        broker_name: "refused-audit-logs",
        properties: |name| {
            json!({
                "BrokerName": name,
                "EngineType": "RABBITMQ",
                "EngineVersion": "3.13",
                "HostInstanceType": "mq.m5.large",
                "DeploymentMode": "SINGLE_INSTANCE",
                "PubliclyAccessible": true,
                "Logs": { "General": true, "Audit": true },
                "Users": [{ "Username": "orders-app", "Password": "a-long-enough-secret" }]
            })
        },
        expected_reason: "audit logging is available on ACTIVEMQ brokers only",
    },
    Row {
        case: "an engine version the declared engine is not offered on",
        broker_name: "refused-engine-version",
        properties: |name| {
            json!({
                "BrokerName": name,
                "EngineType": "ACTIVEMQ",
                // A release of an offered line, which is not itself one of the versions
                // `DescribeBrokerEngineTypes` offers for creation.
                "EngineVersion": "5.18.8",
                "HostInstanceType": "mq.t3.micro",
                "DeploymentMode": "SINGLE_INSTANCE",
                "PubliclyAccessible": false,
                "Users": [{ "Username": "orders-app", "Password": "a-long-enough-secret" }]
            })
        },
        expected_reason: "is invalid for broker engine type",
    },
];

/// Every row: the stack rolls back carrying Amazon MQ's own refusal, that service holds no
/// broker under the name the declaration asked for, and the corrected template then deploys.
#[tokio::test]
async fn a_broker_amazon_mq_refuses_rolls_the_stack_back() {
    let router = build_router();
    let region = "us-east-2";

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stack_name = format!("mq-refused-{index}");
        let template = json!({
            "Resources": {
                "Broker": {
                    "Type": "AWS::AmazonMQ::Broker",
                    "Properties": (row.properties)(row.broker_name)
                }
            },
            "Outputs": { "BrokerId": { "Value": { "Ref": "Broker" } } }
        })
        .to_string();

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", &stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let (stack_status, described) = settled_stack(&router, region, &stack_name).await;
        assert!(
            stack_status.starts_with("ROLLBACK") || stack_status.starts_with("CREATE_FAILED"),
            "case {case:?}: expected the stack to fail rather than report a broker Amazon MQ \
             refused, got {stack_status:?} in {described}"
        );

        // The refusal the stack carries is the owning service's own, on the resource that
        // failed.
        let (_, events) = cloudformation(
            &router,
            region,
            "DescribeStackEvents",
            &[("StackName", &stack_name)],
        )
        .await;
        let reasons = elements(&events, "ResourceStatusReason");
        assert!(
            reasons
                .iter()
                .any(|reason| reason.contains(row.expected_reason)),
            "case {case:?}: expected a failure reason carrying {:?}, got {reasons:?}",
            row.expected_reason
        );

        // And nothing was created: Amazon MQ holds no broker under the declared name.
        let listed = listed_brokers(&router, region).await;
        let matching = listed
            .get("brokerSummaries")
            .and_then(Value::as_array)
            .map(|summaries| {
                summaries
                    .iter()
                    .filter(|summary| {
                        summary.get("brokerName").and_then(Value::as_str) == Some(row.broker_name)
                    })
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(
            matching, 0,
            "case {case:?}: expected no broker named {:?} in Amazon MQ, got {listed}",
            row.broker_name
        );

        // The declared name is therefore still free: a corrected declaration of the same
        // broker is a create rather than a conflict with one the refused stack left behind.
        let corrected = json!({
            "Resources": {
                "Broker": {
                    "Type": "AWS::AmazonMQ::Broker",
                    "Properties": {
                        "BrokerName": row.broker_name,
                        "EngineType": "RABBITMQ",
                        "EngineVersion": "3.13",
                        "HostInstanceType": "mq.m5.large",
                        "DeploymentMode": "SINGLE_INSTANCE",
                        "PubliclyAccessible": true,
                        "Users": [
                            { "Username": "orders-app", "Password": "a-long-enough-secret" }
                        ]
                    }
                }
            },
            "Outputs": { "BrokerId": { "Value": { "Ref": "Broker" } } }
        })
        .to_string();
        let corrected_stack = format!("{stack_name}-corrected");
        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", &corrected_stack), ("TemplateBody", &corrected)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the corrected CreateStack, got {status} \
             with body {body}"
        );
        let (_, redeployed) = settled_stack(&router, region, &corrected_stack).await;
        assert_eq!(
            opt_element(&redeployed, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the corrected template to deploy, got {redeployed}"
        );
        let (status, body) = cloudformation(
            &router,
            region,
            "DeleteStack",
            &[("StackName", &corrected_stack)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// The failing resource's own CREATE_FAILED event
// ---------------------------------------------------------------------------

/// The resource status a resource whose create the owning service refused records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The `HandlerErrorCode` class the `AWS::AmazonMQ::Broker` provider files a refusal of the
/// REQUEST under — a value of CloudFormation's own `HandlerErrorCode` enum
/// (`smithy_query(query="shape",shape="HandlerErrorCode")`).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The class for a called service that would not carry the call out, another value of that same
/// enum: what a provider which maps none of the owning service's exceptions has a refusal
/// reported under, whatever class the service's own error code would fall in. The
/// `AWS::AmazonMQ::Configuration` provider is one of those, where the `AWS::AmazonMQ::Broker`
/// provider of the same service maps the refusal and keeps [`INVALID_REQUEST`].
const SERVICE_FAILED: &str = "GeneralServiceException";

/// The HTTP status Amazon MQ answers a call it will not carry out with.
const REFUSED_STATUS: u16 = 400;

/// The name Amazon MQ's own SDK client reports that service under, which is that model's own
/// `sdkId` (`smithy_query(query="service_info")` on Amazon MQ's model: `sdkId: "mq"`, written
/// as the client name `Mq`).
const MQ_SDK_SERVICE: &str = "Mq";

/// The field an AWS SDK that counts its attempts closes its diagnostic with.
const SDK_ATTEMPT_COUNT: &str = "SDK Attempt Count";

/// One row of the event table: the estate to deploy, which resource of it Amazon MQ refuses,
/// and the fixed text of the rule it refuses the declaration by.
struct EventRow {
    case: &'static str,
    stack: &'static str,
    /// The template body the row deploys.
    template: fn() -> String,
    /// The logical id of the resource whose create that service refuses.
    logical_id: &'static str,
    /// A fragment of that service's own sentence the quoted message must carry — its FIXED
    /// text, the variable parts being the declaration's own.
    sentence: &'static str,
    /// The `HandlerErrorCode` class the refused resource's OWN provider files the refusal
    /// under, which is per type rather than per error code.
    class: &'static str,
}

/// An ActiveMQ `broker.xml` a configuration can be created from.
const ESTATE_DOCUMENT: &str = r#"<broker xmlns="http://activemq.apache.org/schema/core"/>"#;

/// `Data` as a template carries it: "the base64-encoded XML configuration".
fn encoded(document: &str) -> String {
    ::aws_smithy_types::base64::encode(document.as_bytes())
}

/// The estate the rows deploy: the network a broker is placed in (a VPC, one subnet and one
/// security group, all created in Amazon EC2), an `AWS::AmazonMQ::Configuration`, the
/// `AWS::AmazonMQ::Broker` placed in that network, and the
/// `AWS::AmazonMQ::ConfigurationAssociation` that gives the broker that configuration — the
/// shape a deployment of a broker really has, where the refused resource is one of several and
/// is reached part way through the walk.
fn estate_template(broker: Value, configuration_data: &str) -> String {
    estate_template_reporting(broker, configuration_data, Value::Null)
}

/// [`estate_template`] carrying the `Outputs` the caller reads the deployed estate back
/// through; `Value::Null` for a template that declares none.
fn estate_template_reporting(broker: Value, configuration_data: &str, outputs: Value) -> String {
    let mut template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "BrokerPassword": {
                "Type": "String",
                "NoEcho": true,
                "Default": "a-long-enough-secret"
            }
        },
        "Resources": {
            "Vpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": { "CidrBlock": "10.0.0.0/16" }
            },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": { "VpcId": { "Ref": "Vpc" }, "CidrBlock": "10.0.1.0/24" }
            },
            "SecurityGroup": {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "the broker group",
                    "VpcId": { "Ref": "Vpc" }
                }
            },
            "Configuration": {
                "Type": "AWS::AmazonMQ::Configuration",
                "Properties": {
                    "EngineType": "ACTIVEMQ",
                    "EngineVersion": "5.18",
                    "Data": configuration_data
                }
            },
            "Broker": { "Type": "AWS::AmazonMQ::Broker", "Properties": broker },
            "ConfigurationAssociation": {
                "Type": "AWS::AmazonMQ::ConfigurationAssociation",
                "Properties": {
                    "Broker": { "Ref": "Broker" },
                    "Configuration": {
                        "Id": { "Ref": "Configuration" },
                        "Revision": { "Fn::GetAtt": ["Configuration", "Revision"] }
                    }
                }
            }
        }
    });
    if !outputs.is_null() {
        template["Outputs"] = outputs;
    }
    template.to_string()
}

/// The broker the estate declares, in the deployment the whole estate is built for.
fn estate_broker(engine_version: &str, subnets: Value) -> Value {
    json!({
        "EngineType": "ACTIVEMQ",
        "EngineVersion": engine_version,
        "HostInstanceType": "mq.t3.micro",
        "DeploymentMode": "SINGLE_INSTANCE",
        "PubliclyAccessible": false,
        "SubnetIds": subnets,
        "SecurityGroups": [{ "Fn::GetAtt": ["SecurityGroup", "GroupId"] }],
        "Users": [{ "Username": "orders-app", "Password": { "Ref": "BrokerPassword" } }]
    })
}

const EVENT_ROWS: &[EventRow] = &[
    EventRow {
        case: "a broker declaring an engine version ActiveMQ is not offered on",
        stack: "mq-estate-engine-version",
        template: || {
            estate_template(
                estate_broker("99.99", json!([{ "Ref": "Subnet" }])),
                &encoded(ESTATE_DOCUMENT),
            )
        },
        logical_id: "Broker",
        sentence: "is invalid for broker engine type",
        class: INVALID_REQUEST,
    },
    EventRow {
        case: "a broker declaring more subnets than its deployment mode admits",
        stack: "mq-estate-subnet-count",
        template: || {
            estate_template(
                estate_broker("5.18", json!([{ "Ref": "Subnet" }, "subnet-22222222"])),
                &encoded(ESTATE_DOCUMENT),
            )
        },
        logical_id: "Broker",
        sentence: "deployment requires 1 subnet(s)",
        class: INVALID_REQUEST,
    },
    EventRow {
        case: "a configuration whose declared document is not the base64 the member takes",
        stack: "mq-estate-configuration-data",
        template: || {
            estate_template(
                estate_broker("5.18", json!([{ "Ref": "Subnet" }])),
                "not base64 at all",
            )
        },
        logical_id: "Configuration",
        sentence: "configuration data is base64-encoded",
        class: SERVICE_FAILED,
    },
];

/// Every row: the rolled-back stack's event stream carries exactly ONE `CREATE_FAILED` row for
/// the resource whose create Amazon MQ refused, and that row's `ResourceStatusReason` is the
/// resource handler's envelope around that service's own answer — its sentence, the SDK's
/// diagnostic of the refused call (the service, the status and the call's id) and the class
/// that resource type's own provider files the refusal under.
#[tokio::test]
async fn the_resource_amazon_mq_refused_carries_its_own_create_failed_event() {
    let region = "us-east-2";

    for row in EVENT_ROWS {
        let case = row.case;
        let router = build_router();
        let template = (row.template)();
        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", row.stack), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );

        let (stack_status, described) = settled_stack(&router, region, row.stack).await;
        assert_eq!(
            stack_status, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the refused create to roll back, got {described}"
        );

        let stream = event_rows(&router, region, row.stack).await;
        let rows: Vec<&EventRecord> = stream
            .iter()
            .filter(|event| {
                event.logical_id == row.logical_id && event.resource_status == CREATE_FAILED
            })
            .collect();
        assert_eq!(
            rows.len(),
            1,
            "case {case:?}: expected exactly one {CREATE_FAILED} row for {:?}, got {rows:?} in \
             {stream:?}",
            row.logical_id
        );
        let reason = rows[0].reason.clone();
        let quoted = reason
            .strip_prefix("Resource handler returned message: \"")
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the resource handler's envelope, got {reason:?}")
            });
        let (quoted, trailer) = quoted.split_once("\" (RequestToken: ").unwrap_or_else(|| {
            panic!("case {case:?}: expected the envelope's request token, got {reason:?}")
        });
        assert!(
            trailer.ends_with(&format!(", HandlerErrorCode: {})", row.class)),
            "case {case:?}: expected the {} class this type's provider files the refusal under, \
             got {reason:?}",
            row.class
        );
        let (sentence, diagnostic) = quoted.rsplit_once(" (Service: ").unwrap_or_else(|| {
            panic!("case {case:?}: expected the SDK's diagnostic of the call, got {reason:?}")
        });
        assert!(
            sentence.contains(row.sentence),
            "case {case:?}: expected the service's own sentence carrying {:?}, got {sentence:?}",
            row.sentence
        );
        let (envelope, attempts) = diagnostic
            .split_once(&format!(") ({SDK_ATTEMPT_COUNT}: "))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the SDK's attempt count, got {reason:?}")
            });
        let attempts = attempts.strip_suffix(')').unwrap_or(attempts);
        assert!(
            !attempts.is_empty() && attempts.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected a counted number of attempts, got {attempts:?}"
        );
        let fields: Vec<&str> = envelope.split(", ").collect();
        assert_eq!(
            fields.len(),
            3,
            "case {case:?}: expected the service, the status and the call's id and nothing \
             else, got {envelope:?}"
        );
        assert_eq!(
            fields[0], MQ_SDK_SERVICE,
            "case {case:?}: expected the SDK's own name for Amazon MQ, got {:?}",
            fields[0]
        );
        assert_eq!(
            fields[1],
            format!("Status Code: {REFUSED_STATUS}"),
            "case {case:?}: expected the status Amazon MQ answered, got {:?}",
            fields[1]
        );
        let request_id = fields[2]
            .strip_prefix("Request ID: ")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Request ID, got {:?}", fields[2]));
        assert!(
            is_minted_uuid(request_id),
            "case {case:?}: expected the id of the call in the form an answer carries, got \
             {request_id:?}"
        );
    }
}

/// The same estate with an engine version Amazon MQ DOES offer: the control the refusals above
/// are measured against, which deploys rather than rolling back.
///
/// What this pins is that the refusals above are the DECLARATION's and not the estate's — the
/// same template with an offered version reaches `CREATE_COMPLETE`. It is not a claim about the
/// `AWS::AmazonMQ::ConfigurationAssociation` the estate declares: that type has no arm in
/// `provisioner_for`, so the stack records it without anything applying it in Amazon MQ, which
/// is a gap of its own and not this suite's subject.
#[tokio::test]
async fn the_estate_deploys_once_the_declared_engine_version_is_offered() {
    let region = "us-east-2";
    let cases: &[(&str, &str, Value)] = &[
        (
            "the estate on its own",
            "mq-estate-control",
            Value::Null,
        ),
        (
            "the estate reporting every resource it declares",
            "mq-estate-control-outputs",
            json!({
                "BrokerId": { "Value": { "Ref": "Broker" } },
                "BrokerArn": { "Value": { "Fn::GetAtt": ["Broker", "Arn"] } },
                "ConfigurationId": { "Value": { "Ref": "Configuration" } },
                "ConfigurationRevision": {
                    "Value": { "Fn::GetAtt": ["Configuration", "Revision"] }
                },
                "Association": { "Value": { "Ref": "ConfigurationAssociation" } }
            }),
        ),
    ];

    for (case, stack, outputs) in cases {
        let router = build_router();
        let template = estate_template_reporting(
            estate_broker("5.18", json!([{ "Ref": "Subnet" }])),
            &encoded(ESTATE_DOCUMENT),
            outputs.clone(),
        );
        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        let (stack_status, described) = settled_stack(&router, region, stack).await;
        let stream = event_rows(&router, region, stack).await;
        assert_eq!(
            stack_status, "CREATE_COMPLETE",
            "case {case:?}: expected the estate to deploy, got {described} with {stream:?}"
        );
        // ...and what it PUBLISHES for the two resources Amazon MQ minted identifiers for is
        // each of those identifiers, in the form that service publishes it, so the control is a
        // read-back of the estate and not only of its status.
        if outputs.is_null() {
            continue;
        }
        let published = outputs_of(&described);
        let broker_id = published.get("BrokerId").cloned().unwrap_or_default();
        assert!(
            is_broker_id(&broker_id),
            "case {case:?}: expected the broker id Amazon MQ minted, got {broker_id:?} in \
             {published:?}"
        );
        let configuration_id = published
            .get("ConfigurationId")
            .cloned()
            .unwrap_or_default();
        assert!(
            is_configuration_id(&configuration_id),
            "case {case:?}: expected the configuration id Amazon MQ minted, got \
             {configuration_id:?} in {published:?}"
        );
        assert_eq!(
            published.get("ConfigurationRevision").map(String::as_str),
            Some(DECLARED_REVISION),
            "case {case:?}: expected the revision the declared document is stored as, got \
             {published:?}"
        );
        let broker_arn = published.get("BrokerArn").cloned().unwrap_or_default();
        // `arn:aws:mq:<region>:<account>:broker:<name>:<id>` — the name is the one
        // CloudFormation generated for the declaration, so what is checked is the Region, the
        // account and that the ARN closes with the id Amazon MQ minted.
        assert!(
            broker_arn.starts_with(&format!("arn:aws:mq:{region}:{ACCOUNT}:broker:"))
                && broker_arn.ends_with(&format!(":{broker_id}")),
            "case {case:?}: expected the ARN Amazon MQ built around the broker id, got \
             {broker_arn:?} in {published:?}"
        );
    }
}

/// The single account id this emulator mints every ARN under.
const ACCOUNT: &str = "000000000000";

/// The revision a configuration a stack created carries: its SECOND. `CreateConfiguration`
/// "creates a configuration from the engine's default settings" and takes no document, so the
/// declared `Data` reaches the configuration as the revision `UpdateConfiguration` adds.
const DECLARED_REVISION: &str = "2";

/// Whether `id` has the form Amazon MQ publishes for a `BrokerId`: `b-` followed by 128 bits
/// written as lowercase hexadecimal in the 8-4-4-4-12 grouping
/// (`b-1234a5b6-78cd-901e-2fgh-3i45j6k178l9` in that member's own documentation).
fn is_broker_id(id: &str) -> bool {
    id.strip_prefix("b-").is_some_and(is_minted_uuid)
}

/// Whether `id` has the form Amazon MQ publishes for a `ConfigurationId`: `c-` followed by the
/// same grouping a broker id carries.
fn is_configuration_id(id: &str) -> bool {
    id.strip_prefix("c-").is_some_and(is_minted_uuid)
}

/// One row of the stack's event stream, as a client reads it.
#[derive(Debug)]
struct EventRecord {
    logical_id: String,
    resource_status: String,
    reason: String,
}

/// Every event the stack recorded, paginated as a client reads the stream.
async fn event_rows(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<EventRecord> {
    let mut rows = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut members: Vec<(&str, &str)> = vec![("StackName", stack)];
        if let Some(token) = next.as_deref() {
            members.push(("NextToken", token));
        }
        let (status, body) = cloudformation(router, region, "DescribeStackEvents", &members).await;
        assert_eq!(
            status, 200,
            "DescribeStackEvents {stack:?}: expected HTTP 200, got {status} with body {body}"
        );
        for member in members_of(&body) {
            rows.push(EventRecord {
                logical_id: opt_element(member, "LogicalResourceId").unwrap_or_default(),
                resource_status: opt_element(member, "ResourceStatus").unwrap_or_default(),
                reason: unescape(&opt_element(member, "ResourceStatusReason").unwrap_or_default()),
            });
        }
        match opt_element(&body, "NextToken") {
            Some(token) if !token.is_empty() => next = Some(token),
            _ => return rows,
        }
    }
}
