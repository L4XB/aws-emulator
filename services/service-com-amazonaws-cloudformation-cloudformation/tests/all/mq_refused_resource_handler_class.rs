// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::AmazonMQ::*` resource AMAZON MQ refused reports on its `CREATE_FAILED` event,
//! end to end: the CloudFormation calls over its awsQuery wire, the refused creates over Amazon
//! MQ's own `restJson1` wire, with that service mounted beside CloudFormation on one engine.
//!
//! RULE under test: **the `HandlerErrorCode` a failed resource is reported under is the class
//! that resource TYPE's own provider files the refusal under — a provider that maps none of the
//! owning service's exceptions has the refusal reported under the plugin's class for a service
//! that failed, whatever class the service's own error code would fall in — and the message
//! quoted beside it is that service's own sentence followed by the diagnostic its SDK appends to
//! the refused call.** The two types of this one service are the two sides of it: the
//! `AWS::AmazonMQ::Configuration` provider maps none of Amazon MQ's refusals, so one reaches the
//! reason as `GeneralServiceException`, while the `AWS::AmazonMQ::Broker` provider maps the very
//! same refusal and reports it under the class its code falls in, `InvalidRequest`.
//!
//! Why it matters: a client that branches on `HandlerErrorCode` — a deploy pipeline that retries
//! the transient classes, a report that groups failures by class — acts on that class, and a
//! reason whose quoted message stops at the service's sentence tells an operator neither the
//! HTTP status of the refusal nor the id to correlate it with.
//!
//! The rows differ along what the rule generalises over: which `AWS::AmazonMQ::*` type the stack
//! declares, which engine it declares (`ACTIVEMQ`, `RABBITMQ`) and which version outside the list
//! that engine offers, so neither the type's class nor the sentence is keyed to one declaration.
//! The offered list every expectation is built from is read from the mq crate's own catalog
//! (`published_engine_versions`, the list `DescribeBrokerEngineTypes` serves), never from the
//! answer being checked; the status is the `httpError` of the fault both creates model
//! (`smithy_query(query="operation",operation="CreateBroker,CreateConfiguration")` on that
//! service's model: `BadRequestException` is 400).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_mq_mq::state::published_engine_versions;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, failed_resource_reason, quoted_and_class,
    settled_stack, xml_text, REGION,
};

/// The SDK's own name for Amazon MQ, as the exception its SDK raises states it: that model's
/// `sdkId` with its initial capitalised.
const MQ_SERVICE: &str = "Mq";

/// The status Amazon MQ answers a create it will not carry out, from the `httpError` of the
/// fault both creates model (`BadRequestException`, 400).
const BAD_REQUEST_STATUS: u16 = 400;

/// The status a resource its provider could not create records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The `HandlerErrorCode` classes these refusals are filed under, both values of the model's own
/// `HandlerErrorCode` enum.
const SERVICE_FAILED: &str = "GeneralServiceException";
const INVALID_REQUEST: &str = "InvalidRequest";

/// The two engines Amazon MQ runs, as a create names them.
const ACTIVEMQ: &str = "ACTIVEMQ";
const RABBITMQ: &str = "RABBITMQ";

/// The logical id of the single `AWS::AmazonMQ::*` resource every row declares.
const LOGICAL_ID: &str = "Resource";

/// A minimal ActiveMQ document, base64-encoded as `AWS::AmazonMQ::Configuration`'s `Data`
/// carries it. Never read by these rows: the engine version is refused ahead of the revision the
/// document would travel on.
const CONFIGURATION_DATA: &str = "PGJyb2tlci8+";

/// One row: the type to declare, the engine and the version Amazon MQ does not offer for it, and
/// the class that type's provider files the refusal under.
struct Row {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    engine: &'static str,
    /// A version outside the list `engine` offers, which the row itself checks.
    version: &'static str,
    class: &'static str,
}

const CONFIGURATION_ROWS: &[Row] = &[
    Row {
        case: "an ActiveMQ configuration at a version that engine does not offer",
        stack: "mq-class-cfg-activemq",
        resource_type: "AWS::AmazonMQ::Configuration",
        engine: ACTIVEMQ,
        version: "99.99",
        class: SERVICE_FAILED,
    },
    Row {
        case: "a RabbitMQ configuration at a version that engine does not offer",
        stack: "mq-class-cfg-rabbitmq",
        resource_type: "AWS::AmazonMQ::Configuration",
        engine: RABBITMQ,
        version: "0.1",
        class: SERVICE_FAILED,
    },
];

const BROKER_ROWS: &[Row] = &[
    Row {
        case: "an ActiveMQ broker at a version that engine does not offer",
        stack: "mq-class-broker-activemq",
        resource_type: "AWS::AmazonMQ::Broker",
        engine: ACTIVEMQ,
        version: "99.99",
        class: INVALID_REQUEST,
    },
    Row {
        case: "a RabbitMQ broker at a version that engine does not offer",
        stack: "mq-class-broker-rabbitmq",
        resource_type: "AWS::AmazonMQ::Broker",
        engine: RABBITMQ,
        version: "0.1",
        class: INVALID_REQUEST,
    },
];

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation makes the create, Amazon MQ refuses it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_mq_mq::EmulatedService::new(engine));
    router
}

/// The single resource a row declares, with the properties its type needs beside the engine and
/// the version under test.
fn resources(row: &Row) -> Value {
    let properties = if row.resource_type == "AWS::AmazonMQ::Configuration" {
        json!({
            "Name": row.stack,
            "EngineType": row.engine,
            "EngineVersion": row.version,
            "Data": CONFIGURATION_DATA,
        })
    } else {
        json!({
            "BrokerName": row.stack,
            "EngineType": row.engine,
            "EngineVersion": row.version,
            "DeploymentMode": "SINGLE_INSTANCE",
            "HostInstanceType": "mq.t3.micro",
            "PubliclyAccessible": false,
            "Users": [{ "Username": "stackadmin", "Password": "Str0ngEnough-passw0rd" }],
        })
    };
    json!({ LOGICAL_ID: { "Type": row.resource_type, "Properties": properties } })
}

/// Amazon MQ's own sentence for a version it does not offer, built from the catalog that service
/// publishes rather than from the answer under test: the offered versions newest first, which is
/// the order the refusal quotes them back in.
fn expected_sentence(row: &Row) -> String {
    let offered: Vec<&str> = published_engine_versions(row.engine)
        .iter()
        .rev()
        .copied()
        .collect();
    format!(
        "Broker engine version [{}] is invalid for broker engine type [{}]. Valid values: [{}].",
        row.version,
        row.engine,
        offered.join(", ")
    )
}

/// Deploy one row and hold its failed resource's reason to the rule.
async fn assert_row(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    assert!(
        !published_engine_versions(row.engine).contains(&row.version),
        "case {case:?}: {:?} must be outside the versions {} offers, which are {:?}",
        row.version,
        row.engine,
        published_engine_versions(row.engine)
    );
    let template =
        json!({ "AWSTemplateFormatVersion": "2010-09-09", "Resources": resources(row) })
            .to_string();
    let (code, body) = create_stack(router, row.stack, &template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {body}"
    );
    let described = settled_stack(case, router, REGION, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::ROLLBACK_COMPLETE),
        "case {case:?}: expected the refused create to roll back, got {described}"
    );
    let reason =
        failed_resource_reason(case, router, REGION, row.stack, LOGICAL_ID, CREATE_FAILED).await;
    let (quoted, class) = quoted_and_class(case, &reason);
    let sentence = expected_sentence(row);
    assert!(
        quoted.starts_with(&sentence),
        "case {case:?}: expected the quoted message to open with Amazon MQ's own sentence \
         {sentence:?}, got {quoted:?}"
    );
    assert_eq!(
        class, row.class,
        "case {case:?}: expected the {} class this type's provider files the refusal under, got \
         {class:?} in {reason:?}",
        row.class
    );
    assert_sdk_diagnostic_with_attempts(case, &quoted, MQ_SERVICE, BAD_REQUEST_STATUS);
}

#[tokio::test]
async fn a_refused_configuration_is_reported_as_a_service_that_failed() {
    let router = build_router();
    for row in CONFIGURATION_ROWS {
        assert_row(&router, row).await;
    }
}

#[tokio::test]
async fn a_refused_broker_is_reported_as_an_invalid_request() {
    let router = build_router();
    for row in BROKER_ROWS {
        assert_row(&router, row).await;
    }
}
