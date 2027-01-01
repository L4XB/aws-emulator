// SPDX-License-Identifier: CC0-1.0

//! A proactive resource evaluation is started only for a resource definition that IS an
//! instance of the named resource type's CloudFormation schema, end to end over the wire.
//!
//! `StartResourceEvaluation` evaluates `ResourceDetails$ResourceConfiguration` "as per the
//! resource configuration schema type", whose only published value is a CloudFormation
//! resource schema; such a schema states WHICH properties the type has and the JSON type of
//! each of their values, so a definition carrying a member the schema states no property for,
//! or a value of another JSON type under a property, is no resource of the type at all. This
//! suite pins that rule over a TABLE whose rows differ along the JSON type
//! the schema states and the type the definition wrote, across resource types and across the
//! properties of one type — and pins what a refusal does to the evaluation context it named:
//! the refused request starts nothing, so nothing is listed under that context, and the same
//! context accepts the definition once the value is of the type the schema states.
//!
//! The harness (`Emulator`) is the one `config_setup_and_rule_loop` already builds.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::Emulator;

/// The only `EvaluationMode` `StartResourceEvaluation` runs, from
/// `smithy_query(query="shape", shape="EvaluationMode")`.
const PROACTIVE: &str = "PROACTIVE";

/// The only published `ResourceConfigurationSchemaType` value, from
/// `smithy_query(query="shape", shape="ResourceConfigurationSchemaType")`.
const CFN_RESOURCE_SCHEMA: &str = "CFN_RESOURCE_SCHEMA";

/// The published maximum of `ListResourceEvaluationsPageItemLimit` (range 0..100), so one
/// page holds every evaluation a row started.
const LIMIT_MAX: i64 = 100;

/// One row of the schema table: a resource definition submitted for `resource_type`, and
/// whether it is an instance of that type's schema.
struct SchemaCase {
    name: &'static str,
    resource_type: &'static str,
    configuration: Value,
    matches: bool,
}

/// The `StartResourceEvaluation` body for `case`, grouped under `context`.
fn start_body(case: &SchemaCase, context: &str) -> Value {
    json!({
        "EvaluationMode": PROACTIVE,
        "EvaluationContext": { "EvaluationContextIdentifier": context },
        "ResourceDetails": {
            "ResourceId": "schema-row",
            "ResourceType": case.resource_type,
            "ResourceConfiguration": case.configuration.to_string(),
            "ResourceConfigurationSchemaType": CFN_RESOURCE_SCHEMA,
        },
    })
}

/// Every evaluation `ListResourceEvaluations` reports under `context`.
async fn listed_under(case: &str, emulator: &Emulator, context: &str) -> Vec<Value> {
    let response = emulator
        .ok(
            "ListResourceEvaluations",
            &json!({
                "Limit": LIMIT_MAX,
                "Filters": { "EvaluationContextIdentifier": context },
            }),
        )
        .await;
    response["ResourceEvaluations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ResourceEvaluations list, got {response}"))
        .clone()
}

/// The sentence Config answers for a definition that is not an instance of the schema of
/// `resource_type`, which names that type and nothing else.
fn mismatch_message(resource_type: &str) -> String {
    format!(
        "The provided resource configuration doesn't match the CloudFormation Schema for \
         {resource_type} resource type."
    )
}

#[tokio::test]
async fn a_definition_of_another_json_type_than_the_schema_states_is_refused() {
    // Rows differ along the JSON type the property's schema states (boolean, string,
    // integer, array, object), the type the definition wrote instead, and the resource
    // type whose schema is read — plus a definition carrying members the type's schema
    // states no property for, the definitions that ARE instances, and a resource type this
    // emulator records no schema for at all.
    let cases = [
        SchemaCase {
            // The one the recorded flow sends: a subnet's `MapPublicIpOnLaunch` boolean
            // written as the JSON text of one.
            name: "a boolean property carrying the text of a boolean",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({
                "VpcId": "vpc-0123456789abcdef0",
                "CidrBlock": "10.42.1.0/24",
                "MapPublicIpOnLaunch": "false",
            }),
            matches: false,
        },
        SchemaCase {
            name: "a boolean property carrying a number",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({ "EnableDns64": 1 }),
            matches: false,
        },
        SchemaCase {
            name: "a string property carrying a boolean",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({ "CidrBlock": true }),
            matches: false,
        },
        SchemaCase {
            name: "an integer property carrying the text of a number",
            resource_type: "AWS::EC2::Volume",
            configuration: json!({ "Size": "8", "Encrypted": true }),
            matches: false,
        },
        SchemaCase {
            name: "an integer property carrying a fraction",
            resource_type: "AWS::IAM::Role",
            configuration: json!({ "RoleName": "schema-row", "MaxSessionDuration": 3600.5 }),
            matches: false,
        },
        SchemaCase {
            name: "an array property carrying an object",
            resource_type: "AWS::S3::Bucket",
            configuration: json!({ "BucketName": "schema-row", "Tags": { "Key": "owner" } }),
            matches: false,
        },
        SchemaCase {
            name: "an object property carrying an array",
            resource_type: "AWS::DynamoDB::Table",
            configuration: json!({
                "TableName": "schema-row",
                "ProvisionedThroughput": [5, 5],
            }),
            matches: false,
        },
        SchemaCase {
            name: "every property of the type its schema states",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({
                "VpcId": "vpc-0123456789abcdef0",
                "CidrBlock": "10.42.1.0/24",
                "AvailabilityZone": "eu-west-1a",
                "MapPublicIpOnLaunch": false,
                "EnableDns64": false,
                "Ipv6Native": false,
                "Tags": [{ "Key": "owner", "Value": "platform" }],
                "PrivateDnsNameOptionsOnLaunch": { "HostnameType": "ip-name" },
            }),
            matches: true,
        },
        SchemaCase {
            // A resource's own description carries members no CloudFormation schema states a
            // property for; a definition holding one is no instance of the type.
            name: "members the type's schema states no property for",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({
                "SubnetId": "subnet-0123456789abcdef0",
                "State": "available",
                "AvailableIpAddressCount": 251,
                "DefaultForAz": false,
            }),
            matches: false,
        },
        SchemaCase {
            name: "a resource type this emulator records no schema for",
            resource_type: "MyOrg::MyService::MyResource",
            configuration: json!({ "MapPublicIpOnLaunch": "false", "Size": "8" }),
            matches: true,
        },
        SchemaCase {
            name: "an empty definition",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({}),
            matches: true,
        },
    ];

    for (row, case) in cases.iter().enumerate() {
        let name = case.name;
        // One account per row, and one context per row, so what a row started — or did
        // not — is the whole of what its context holds.
        let emulator = Emulator::new();
        let context = format!("cfn-stack/schema-row-{row}");
        let body = start_body(case, &context);

        if case.matches {
            let started = emulator.ok("StartResourceEvaluation", &body).await;
            let id = started["ResourceEvaluationId"].as_str().unwrap_or_else(|| {
                panic!("case {name:?}: a start must answer a ResourceEvaluationId, got {started}")
            });
            // The evaluation is readable under the id it was given, and reports the
            // definition it evaluates.
            let summary = emulator
                .ok(
                    "GetResourceEvaluationSummary",
                    &json!({ "ResourceEvaluationId": id }),
                )
                .await;
            assert_eq!(
                summary["ResourceDetails"]["ResourceConfiguration"].as_str(),
                Some(case.configuration.to_string().as_str()),
                "case {name:?}: the summary must report the definition evaluated, got {summary}"
            );
            let listed = listed_under(name, &emulator, &context).await;
            assert_eq!(
                listed
                    .iter()
                    .filter_map(|evaluation| evaluation["ResourceEvaluationId"].as_str())
                    .collect::<Vec<&str>>(),
                vec![id],
                "case {name:?}: the started evaluation must be listed under its context, \
                 got {listed:?}"
            );
        } else {
            let (status, parsed) = emulator.call("StartResourceEvaluation", &body).await;
            let code = parsed
                .get("__type")
                .and_then(Value::as_str)
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire))
                .unwrap_or_default();
            assert_eq!(
                (status, code),
                (400, "InvalidParameterValueException"),
                "case {name:?}: expected 400 InvalidParameterValueException, got \
                 {status} {parsed}"
            );
            assert_eq!(
                parsed["message"].as_str(),
                Some(mismatch_message(case.resource_type).as_str()),
                "case {name:?}: expected Config's schema-mismatch sentence for \
                 {:?}, got {parsed}",
                case.resource_type
            );
            let listed = listed_under(name, &emulator, &context).await;
            assert!(
                listed.is_empty(),
                "case {name:?}: a refused start must record nothing under its context, \
                 got {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_same_context_accepts_the_definition_once_its_value_is_of_the_stated_type() {
    let emulator = Emulator::new();
    let context = "cfn-stack/restored-boolean";
    let mismatched = SchemaCase {
        name: "the boolean sent as text",
        resource_type: "AWS::EC2::Subnet",
        configuration: json!({
            "VpcId": "vpc-0123456789abcdef0",
            "CidrBlock": "10.42.1.0/24",
            "MapPublicIpOnLaunch": "false",
        }),
        matches: false,
    };
    let (status, parsed) = emulator
        .call("StartResourceEvaluation", &start_body(&mismatched, context))
        .await;
    assert_eq!(
        (status, parsed["message"].as_str()),
        (400, Some(mismatch_message(mismatched.resource_type).as_str())),
        "case \"the boolean sent as text\": expected the schema-mismatch refusal, got \
         {status} {parsed}"
    );
    assert!(
        listed_under("the boolean sent as text", &emulator, context)
            .await
            .is_empty(),
        "case \"the boolean sent as text\": the refused start must leave the context empty"
    );

    let restored = SchemaCase {
        name: "the boolean restored",
        resource_type: "AWS::EC2::Subnet",
        configuration: json!({
            "VpcId": "vpc-0123456789abcdef0",
            "CidrBlock": "10.42.1.0/24",
            "MapPublicIpOnLaunch": false,
        }),
        matches: true,
    };
    let started = emulator
        .ok("StartResourceEvaluation", &start_body(&restored, context))
        .await;
    let id = started["ResourceEvaluationId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case \"the boolean restored\": expected an id, got {started}")
        });
    let listed = listed_under("the boolean restored", &emulator, context).await;
    assert_eq!(
        listed
            .iter()
            .filter_map(|evaluation| evaluation["ResourceEvaluationId"].as_str())
            .collect::<Vec<&str>>(),
        vec![id],
        "case \"the boolean restored\": the accepted evaluation is the one the context \
         holds, got {listed:?}"
    );
}
