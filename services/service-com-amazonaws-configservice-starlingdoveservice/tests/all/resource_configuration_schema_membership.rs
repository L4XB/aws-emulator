// SPDX-License-Identifier: CC0-1.0

//! A proactive resource evaluation is started only for a definition whose every member is a
//! property the resource type's CloudFormation schema states, end to end over the wire.
//!
//! `StartResourceEvaluation` evaluates `ResourceDetails$ResourceConfiguration` "as per the
//! resource configuration schema type", whose only published value is a CloudFormation
//! resource schema; such a schema's properties are the COMPLETE set of members a definition of
//! that type may carry, so a definition carrying a member the schema states no property for —
//! a field of the owning service's own describe answer, a member of another type's schema, a
//! name no type states — is no resource of the type, and the call is refused with nothing
//! recorded under the evaluation context it named.
//!
//! The sibling suites pin the other half of the same schema question (a property carrying a
//! value of another JSON type than the schema states, over a table and over the recorded
//! catalogue). This one pins membership over a TABLE whose rows differ along the resource
//! type whose schema is read, WHICH member is outside it and how it is carried (beside the
//! type's own properties, alone, or as `null`) — and over the types whose rows this emulator
//! records only part of, where membership is not decidable and nothing is refused for it.
//!
//! The harness (`Emulator`) is the one `config_setup_and_rule_loop` already builds.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::resource_configuration_schema::{
    PropertyType, RESOURCE_SCHEMA_PROPERTIES,
};

use crate::config_setup_and_rule_loop::Emulator;

/// The only `EvaluationMode` `StartResourceEvaluation` runs, from
/// `smithy_query(query="shape", shape="EvaluationMode")`.
const PROACTIVE: &str = "PROACTIVE";

/// The only published `ResourceConfigurationSchemaType` value, from
/// `smithy_query(query="shape", shape="ResourceConfigurationSchemaType")`.
const CFN_RESOURCE_SCHEMA: &str = "CFN_RESOURCE_SCHEMA";

/// The published maximum of `ListResourceEvaluationsPageItemLimit` (range 0..100), so one
/// page holds every evaluation a row could have started.
const LIMIT_MAX: i64 = 100;

/// One row: a definition submitted for `resource_type`, and whether it is an instance of that
/// type's schema as far as this emulator records the schema.
struct MembershipCase {
    name: &'static str,
    resource_type: &'static str,
    configuration: Value,
    matches: bool,
}

/// The `StartResourceEvaluation` body submitting `configuration` for `resource_type` under
/// `context`.
fn start_body(resource_type: &str, configuration: &Value, context: &str) -> Value {
    json!({
        "EvaluationMode": PROACTIVE,
        "EvaluationContext": { "EvaluationContextIdentifier": context },
        "ResourceDetails": {
            "ResourceId": "membership-row",
            "ResourceType": resource_type,
            "ResourceConfiguration": configuration.to_string(),
            "ResourceConfigurationSchemaType": CFN_RESOURCE_SCHEMA,
        },
    })
}

/// Config's sentence for a definition that is not an instance of the schema of
/// `resource_type`, which names that type and nothing else.
fn mismatch_message(resource_type: &str) -> String {
    format!(
        "The provided resource configuration doesn't match the CloudFormation Schema for \
         {resource_type} resource type."
    )
}

/// The error code of a refusal body, as the `awsJson1_1` `__type` carries it.
fn error_code(parsed: &Value) -> String {
    parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"))
}

/// The ids of every evaluation `ListResourceEvaluations` reports under `context`.
async fn listed_under(case: &str, emulator: &Emulator, context: &str) -> Vec<String> {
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
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a ResourceEvaluations list, got {response}")
        })
        .iter()
        .filter_map(|evaluation| {
            evaluation["ResourceEvaluationId"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

/// A value OF the JSON type a schema states for a property — the content is arbitrary,
/// because what is judged of a member outside the schema is its NAME.
fn value_of_type(declared: PropertyType) -> Value {
    match declared {
        PropertyType::Boolean => json!(false),
        PropertyType::Integer => json!(1),
        PropertyType::Number => json!(1.5),
        PropertyType::String => json!("a-value"),
        PropertyType::Array => json!([]),
        PropertyType::Object => json!({}),
    }
}

#[tokio::test]
async fn a_definition_carrying_a_member_outside_the_schema_is_refused() {
    // Rows differ along the resource type whose schema is read, which member is outside it
    // and how the definition carries it — plus the definitions that ARE instances and the
    // rows where membership is not decidable.
    let cases = [
        MembershipCase {
            // The one the recorded flow sends: a subnet's whole describe entry, the four
            // schema properties plus every field only the describe answer carries.
            name: "a describe answer's own fields beside the type's properties",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({
                "VpcId": "vpc-0123456789abcdef0",
                "CidrBlock": "10.62.8.0/24",
                "AvailabilityZone": "us-east-1a",
                "MapPublicIpOnLaunch": false,
                "State": "available",
                "AvailableIpAddressCount": 251,
                "DefaultForAz": false,
                "SubnetArn": "arn:aws:ec2:us-east-1:000000000000:subnet/subnet-0123456789abcdef0",
                "OwnerId": "000000000000",
            }),
            matches: false,
        },
        MembershipCase {
            name: "one describe-only field alone beside the type's properties",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({
                "VpcId": "vpc-0123456789abcdef0",
                "CidrBlock": "10.62.8.0/24",
                "AvailabilityZone": "us-east-1a",
                "MapPublicIpOnLaunch": false,
                "OwnerId": "000000000000",
            }),
            matches: false,
        },
        MembershipCase {
            name: "a member outside the schema carrying no value",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({ "CidrBlock": "10.62.8.0/24", "State": Value::Null }),
            matches: false,
        },
        MembershipCase {
            name: "a member of another resource type's schema",
            resource_type: "AWS::EC2::VPC",
            configuration: json!({ "CidrBlock": "10.62.0.0/16", "MapPublicIpOnLaunch": false }),
            matches: false,
        },
        MembershipCase {
            name: "a member no resource type states",
            resource_type: "AWS::EC2::Volume",
            configuration: json!({ "Size": 8, "Name": "data-volume" }),
            matches: false,
        },
        MembershipCase {
            // A queue's access policy is carried by resource types of its own, so the queue
            // type's schema states no property for it.
            name: "an attribute the type's schema states no property for",
            resource_type: "AWS::SQS::Queue",
            configuration: json!({
                "QueueName": "orders",
                "Policy": { "Version": "2012-10-17", "Statement": [] },
            }),
            matches: false,
        },
        MembershipCase {
            name: "a group description beside a member the type does not have",
            resource_type: "AWS::EC2::SecurityGroup",
            configuration: json!({
                "GroupDescription": "membership row",
                "IpPermissions": [],
            }),
            matches: false,
        },
        // The definitions that ARE instances of the schema.
        MembershipCase {
            name: "every member a property of the type",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({
                "VpcId": "vpc-0123456789abcdef0",
                "CidrBlock": "10.62.8.0/24",
                "AvailabilityZone": "us-east-1a",
                "MapPublicIpOnLaunch": false,
            }),
            matches: true,
        },
        MembershipCase {
            name: "a read-only property of the type, which the schema states",
            resource_type: "AWS::EC2::Subnet",
            configuration: json!({
                "SubnetId": "subnet-0123456789abcdef0",
                "NetworkAclAssociationId": "aclassoc-0123456789abcdef0",
            }),
            matches: true,
        },
        MembershipCase {
            name: "an empty definition",
            resource_type: "AWS::EC2::VPC",
            configuration: json!({}),
            matches: true,
        },
        MembershipCase {
            // The catalogue records only part of this type's property set, so which members
            // the type has is not decided here and nothing is refused for it.
            name: "a type whose recorded schema is only part of its property set",
            resource_type: "AWS::S3::Bucket",
            configuration: json!({
                "BucketName": "membership-bucket",
                "ReplicationConfiguration": { "Role": "arn:aws:iam::000000000000:role/r" },
            }),
            matches: true,
        },
        MembershipCase {
            name: "a resource type this emulator records no schema for",
            resource_type: "MyOrg::MyService::MyResource",
            configuration: json!({ "Property": "value", "State": "available" }),
            matches: true,
        },
    ];

    for (row, case) in cases.iter().enumerate() {
        let name = case.name;
        // One account and one context per row, so what a row started — or did not — is the
        // whole of what its context holds.
        let emulator = Emulator::new();
        let context = format!("cfn-stack/membership-row-{row}");
        let body = start_body(case.resource_type, &case.configuration, &context);

        if case.matches {
            let started = emulator.ok("StartResourceEvaluation", &body).await;
            let id = started["ResourceEvaluationId"].as_str().unwrap_or_else(|| {
                panic!("case {name:?}: a start must answer a ResourceEvaluationId, got {started}")
            });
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
                listed,
                vec![id.to_string()],
                "case {name:?}: the started evaluation is the one its context holds, got \
                 {listed:?}"
            );
        } else {
            let (status, parsed) = emulator.call("StartResourceEvaluation", &body).await;
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, "InvalidParameterValueException"),
                "case {name:?}: expected 400 InvalidParameterValueException, got \
                 {status} {parsed}"
            );
            assert_eq!(
                parsed["message"].as_str(),
                Some(mismatch_message(case.resource_type).as_str()),
                "case {name:?}: expected Config's schema-mismatch sentence naming {:?}, got \
                 {parsed}",
                case.resource_type
            );
            let listed = listed_under(name, &emulator, &context).await;
            assert!(
                listed.is_empty(),
                "case {name:?}: a refused start records nothing under its context, got \
                 {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_same_context_accepts_the_definition_once_the_outside_member_is_gone() {
    // The pre-flight a client runs: the describe answer is refused, the schema-shaped
    // document it re-shapes it into is accepted, and the context holds exactly the one
    // evaluation that was started.
    let emulator = Emulator::new();
    let context = "cfn-stack/membership-reshaped";
    let resource_type = "AWS::EC2::Subnet";
    let described = json!({
        "VpcId": "vpc-0123456789abcdef0",
        "CidrBlock": "10.62.8.0/24",
        "AvailabilityZone": "us-east-1a",
        "MapPublicIpOnLaunch": false,
        "State": "available",
        "AvailableIpAddressCount": 251,
    });
    let (status, parsed) = emulator
        .call(
            "StartResourceEvaluation",
            &start_body(resource_type, &described, context),
        )
        .await;
    assert_eq!(
        (status, parsed["message"].as_str()),
        (400, Some(mismatch_message(resource_type).as_str())),
        "case \"the describe answer\": expected the schema-mismatch refusal, got {status} \
         {parsed}"
    );
    assert!(
        listed_under("the describe answer", &emulator, context)
            .await
            .is_empty(),
        "case \"the describe answer\": the refused start must leave the context empty"
    );

    let reshaped = json!({
        "VpcId": "vpc-0123456789abcdef0",
        "CidrBlock": "10.62.8.0/24",
        "AvailabilityZone": "us-east-1a",
        "MapPublicIpOnLaunch": false,
    });
    let started = emulator
        .ok(
            "StartResourceEvaluation",
            &start_body(resource_type, &reshaped, context),
        )
        .await;
    let id = started["ResourceEvaluationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"the reshaped definition\": expected an id, got {started}"));
    let listed = listed_under("the reshaped definition", &emulator, context).await;
    assert_eq!(
        listed,
        vec![id.to_string()],
        "case \"the reshaped definition\": the accepted evaluation is the one the context \
         holds, got {listed:?}"
    );
}

#[tokio::test]
async fn every_type_whose_whole_property_set_is_recorded_judges_membership() {
    // The rule holds for EVERY row of the catalogue, not only the types a table spells
    // out: a row stating the type's whole property set refuses a member outside it, and a
    // row carrying only part of the set judges membership for no member at all. The member
    // sent is a name no resource type states, so it is outside every schema.
    const OUTSIDE: &str = "NotAPropertyOfAnyType";

    let emulator = Emulator::new();
    for (row, schema) in RESOURCE_SCHEMA_PROPERTIES.iter().enumerate() {
        let resource_type = schema.resource_type;
        let case = format!("{resource_type} carrying {OUTSIDE}");
        let context = format!("cfn-stack/{resource_type}-{row}-membership");
        // Beside the type's own first recorded property, so the definition is otherwise an
        // instance of the schema.
        let mut definition = serde_json::Map::new();
        if let Some((property, declared)) = schema.properties.first() {
            definition.insert((*property).to_string(), value_of_type(*declared));
        }
        definition.insert(OUTSIDE.to_string(), json!("value"));
        let configuration = Value::Object(definition);
        let body = start_body(resource_type, &configuration, &context);

        if schema.states_every_property {
            let (status, parsed) = emulator.call("StartResourceEvaluation", &body).await;
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, "InvalidParameterValueException"),
                "case {case:?}: expected 400 InvalidParameterValueException, got {status} \
                 {parsed}"
            );
            assert_eq!(
                parsed["message"].as_str(),
                Some(mismatch_message(resource_type).as_str()),
                "case {case:?}: expected Config's schema-mismatch sentence naming \
                 {resource_type:?}, got {parsed}"
            );
            let listed = listed_under(&case, &emulator, &context).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: a refused start records nothing under its context, got \
                 {listed:?}"
            );
        } else {
            let started = emulator.ok("StartResourceEvaluation", &body).await;
            let id = started["ResourceEvaluationId"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a start must answer a ResourceEvaluationId, got {started}")
            });
            let listed = listed_under(&case, &emulator, &context).await;
            assert_eq!(
                listed,
                vec![id.to_string()],
                "case {case:?}: the started evaluation is the one its context holds, got \
                 {listed:?}"
            );
        }
    }
}
