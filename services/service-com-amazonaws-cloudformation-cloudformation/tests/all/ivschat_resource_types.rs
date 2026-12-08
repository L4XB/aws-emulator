// SPDX-License-Identifier: CC0-1.0

//! The two `AWS::IVSChat::*` resource types are types a template may DECLARE, and the catalogue
//! entries that decide what a stack then does with such a declaration are the ones each type's
//! own contract publishes — end to end over the awsQuery wire.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the declaration is
//! judged by that type's own published contract instead.** It is the mirror of
//! `unrecognized_resource_types.rs`, which pins the other direction: a type CloudFormation does
//! NOT know is refused `Template format error: Unrecognized resource types: [<types>]`, and that
//! refusal must never be the answer for a type AWS publishes.
//!
//! What a stack then DOES with an admitted declaration — the call to that service's own
//! `CreateRoom` and `CreateLoggingConfiguration`, the ARNs it mints, the resources' removal with
//! the stack and the refusals it answers — needs that service mounted beside this one, so it
//! lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_ivschat_resources.rs`). This suite asserts
//! admission, the catalogue an admitted declaration is read through, and the one pre-deployment
//! stage CloudFormation decides WITHOUT asking any owning service: the numeric bounds the
//! `AWS::IVSChat::Room` schema states for its two message limits.
//!
//! The admission rows differ along what the rule generalises over: which of the two types the
//! body declares, which of each type's properties the declaration states, which log destination
//! a logging configuration names, the template spelling (JSON and YAML), how many resources one
//! body declares, and whether the declaration stands beside a resource of another type.
//!
//! The range rows differ along which property states the bound, which end of the range is
//! broken, by how much, and the published bounds themselves — each bound read from the catalogue
//! the stage judges against rather than restated here.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::ranged_properties::{
    maximum_failure_reason, minimum_failure_reason, RANGED_PROPERTIES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::PROPERTY_VALIDATION;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_is_create_only, published_attribute_names,
    replacement_properties, IMPLEMENTED_RESOURCE_TYPES, IVSCHAT_LOGGING_CONFIGURATION,
    IVSCHAT_ROOM,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, REGION,
};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The `EventType` a validation result is reported under, from the model's own `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationStatus` for a validation the declaration did not pass, and
/// `OperationEvent$ValidationFailureMode` for one whose failure was handled by FAILING the
/// operation.
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// A logging-configuration ARN of this account and Region, as an `AWS::IVSChat::Room`
/// declaration states a configuration it is attached to. The catalogue stage never resolves it.
fn logging_configuration_arn() -> String {
    format!(
        "arn:aws:ivschat:{REGION}:{}:logging-configuration/abcdef123456",
        engine::emulator_account_id()
    )
}

/// One admission row: a template body declaring one or more of the types, and the name of the
/// stack it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own body: both types in one template, with the room attached to the
        // logging configuration beside it.
        Row {
            case: "a room logging into the configuration declared beside it",
            stack_name: "ivschat-estate",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Logs": {{"Type": "{IVSCHAT_LOGGING_CONFIGURATION}",
                         "Properties": {{"Name": "ivschat-logs",
                           "DestinationConfiguration": {{
                             "CloudWatchLogs": {{"LogGroupName": "ivschat-group"}}}}}}}},
                       "Room": {{"Type": "{IVSCHAT_ROOM}",
                         "Properties": {{"Name": "ivschat-room",
                           "MaximumMessageLength": 200,
                           "MaximumMessageRatePerSecond": 5,
                           "MessageReviewHandler": {{"FallbackResult": "DENY",
                             "Uri": "arn:aws:lambda:{REGION}:{}:function:review"}},
                           "LoggingConfigurationIdentifiers": [
                             {{"Fn::GetAtt": ["Logs", "Arn"]}}]}}}}}},
                     "Outputs": {{
                       "RoomRef": {{"Value": {{"Ref": "Room"}}}},
                       "RoomId": {{"Value": {{"Fn::GetAtt": ["Room", "Id"]}}}},
                       "LogsArn": {{"Value": {{"Fn::GetAtt": ["Logs", "Arn"]}}}},
                       "LogsState": {{"Value": {{"Fn::GetAtt": ["Logs", "State"]}}}}}}}}"#,
                engine::emulator_account_id()
            ),
        },
        // One room stating NO property at all: every property of the type is optional, so a
        // declaration that leaves the limits to that service's own documented defaults is still
        // a body the catalogue admits.
        Row {
            case: "a room declaring no property at all",
            stack_name: "ivschat-room-bare",
            template: format!(r#"{{"Resources": {{"Room": {{"Type": "{IVSCHAT_ROOM}"}}}}}}"#),
        },
        // The YAML spelling, with a short-form intrinsic, a FIREHOSE destination and each
        // type's own `Tags`.
        Row {
            case: "the YAML spelling, a Firehose destination and each type's Tags",
            stack_name: "ivschat-yaml-tags",
            template: format!(
                "\
Resources:
  Logs:
    Type: {IVSCHAT_LOGGING_CONFIGURATION}
    Properties:
      Name: ivschat-yaml-logs
      DestinationConfiguration:
        Firehose:
          DeliveryStreamName: ivschat-yaml-stream
      Tags:
        - Key: team
          Value: chat
  Room:
    Type: {IVSCHAT_ROOM}
    Properties:
      Name: ivschat-yaml-room
      Tags:
        - Key: team
          Value: chat
Outputs:
  LogsArn:
    Value: !GetAtt Logs.Arn
  RoomArn:
    Value: !GetAtt Room.Arn
"
            ),
        },
        // Two rooms in one body, beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "two rooms beside a resource of another type",
            stack_name: "ivschat-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{IVSCHAT_ROOM}",
                       "Properties": {{"Name": "ivschat-first"}}}},
                     "Second": {{"Type": "{IVSCHAT_ROOM}",
                       "Properties": {{"Name": "ivschat-second"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "ivschat-topic"}}}}}}}}"#
            ),
        },
        // A room naming a logging configuration that is no resource of this stack, and a
        // logging configuration writing to Amazon S3: the third destination the type publishes.
        Row {
            case: "a room naming an existing configuration, beside an S3 destination",
            stack_name: "ivschat-s3",
            template: format!(
                r#"{{"Resources": {{
                     "Logs": {{"Type": "{IVSCHAT_LOGGING_CONFIGURATION}",
                       "Properties": {{"DestinationConfiguration": {{
                         "S3": {{"BucketName": "ivschat-chat-logs"}}}}}}}},
                     "Room": {{"Type": "{IVSCHAT_ROOM}",
                       "Properties": {{"Name": "ivschat-attached",
                         "LoggingConfigurationIdentifiers": ["{}"]}}}}}},
                     "Outputs": {{"LogsId": {{"Value": {{"Fn::GetAtt": ["Logs", "Id"]}}}}}}}}"#,
                logging_configuration_arn()
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring the types, and
/// so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_ivschat_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: both types are published and recognised, a near-miss
/// spelling of one still is not, and each type reports the identity and the return values its
/// own "Return values" section publishes.
#[test]
fn the_catalogue_publishes_the_two_ivschat_types_and_what_they_return() {
    // (type, the attributes it publishes, its create-only properties, whether its name is fixed
    // when the resource is created).
    let expected: &[(&str, &[&str], &[&str], bool)] = &[
        // `UpdateRoom` takes the room's ARN together with every other property the type
        // publishes, so a room is renamed and reconfigured in place and nothing is create-only.
        (IVSCHAT_ROOM, &["Arn", "Id"], &[], false),
        // `UpdateLoggingConfiguration` is in exactly that position for a configuration's name
        // and its destination.
        (
            IVSCHAT_LOGGING_CONFIGURATION,
            &["Arn", "Id", "State"],
            &[],
            false,
        ),
    ];
    for (resource_type, attributes, create_only, name_fixed) in expected {
        assert!(
            AWS_RESOURCE_TYPES.contains(resource_type),
            "expected {resource_type:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "expected {resource_type:?} to be a type a template may declare, it is not"
        );
        assert!(
            IMPLEMENTED_RESOURCE_TYPES.contains(resource_type),
            "expected {resource_type:?} among the types whose return values are carried, it is \
             absent"
        );
        // That service mints the ARN either resource is addressed by, so the identifier in
        // force is the one it answered rather than a name computed here.
        assert!(
            identity_is_service_assigned(resource_type),
            "expected {resource_type:?} to take the identity that service assigns, it does not"
        );
        assert_eq!(
            primary_identifier::properties(resource_type),
            vec!["Arn".to_string()],
            "expected the ARN to be {resource_type:?}'s primary identifier, got {:?}",
            primary_identifier::properties(resource_type)
        );
        assert_eq!(
            published_attribute_names(resource_type),
            *attributes,
            "expected {resource_type:?} to publish {attributes:?}, got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            replacement_properties(resource_type),
            *create_only,
            "expected {resource_type:?}'s create-only properties {create_only:?}, got {:?}",
            replacement_properties(resource_type)
        );
        assert_eq!(
            name_is_create_only(resource_type),
            *name_fixed,
            "expected {resource_type:?}'s name to be create-only: {name_fixed}, it is not"
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::IVSChat::Rooms",
        "AWS::IVSChat::LoggingConfigurations",
        "AWS::IVSChat::ChatToken",
        "AWS::IVSChat::Message",
        "AWS::IVS::Room",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}

/// The bounds the `AWS::IVSChat::Room` schema states for one property, read from the catalogue
/// the stage judges against rather than restated here.
fn published_range(property: &str) -> (i64, i64) {
    let row = RANGED_PROPERTIES
        .iter()
        .find(|row| row.resource_type == IVSCHAT_ROOM && row.property == [property])
        .unwrap_or_else(|| panic!("the schema's {property} range is catalogued"));
    (
        row.minimum.expect("a published minimum"),
        row.maximum.expect("a published maximum"),
    )
}

/// What the stage must make of one declared number: the verdict the schema's range owes it.
enum Verdict {
    /// The range admits the value.
    Admitted,
    /// The value is above the property's published `maximum`, which is that bound.
    AboveMaximum(i64),
    /// ...and below its published `minimum`.
    BelowMinimum(i64),
}

/// One range row: which property the declaration states, the number it states for it, and the
/// verdict the published range owes that number.
struct RangeRow {
    case: &'static str,
    stack_name: &'static str,
    property: &'static str,
    value: i64,
    verdict: Verdict,
}

fn range_rows() -> Vec<RangeRow> {
    let (min_length, max_length) = published_range("MaximumMessageLength");
    let (min_rate, max_rate) = published_range("MaximumMessageRatePerSecond");
    vec![
        // The issue's own row: a message length above the maximum the schema states.
        RangeRow {
            case: "a message length far above the ceiling the schema states",
            stack_name: "ivschat-length-far-above",
            property: "MaximumMessageLength",
            value: max_length * 2,
            verdict: Verdict::AboveMaximum(max_length),
        },
        RangeRow {
            case: "a message length one past that ceiling",
            stack_name: "ivschat-length-one-above",
            property: "MaximumMessageLength",
            value: max_length + 1,
            verdict: Verdict::AboveMaximum(max_length),
        },
        RangeRow {
            case: "a message length that IS the ceiling",
            stack_name: "ivschat-length-at-ceiling",
            property: "MaximumMessageLength",
            value: max_length,
            verdict: Verdict::Admitted,
        },
        RangeRow {
            case: "a message length below the floor the schema states",
            stack_name: "ivschat-length-below",
            property: "MaximumMessageLength",
            value: min_length - 1,
            verdict: Verdict::BelowMinimum(min_length),
        },
        RangeRow {
            case: "a message length that IS the floor",
            stack_name: "ivschat-length-at-floor",
            property: "MaximumMessageLength",
            value: min_length,
            verdict: Verdict::Admitted,
        },
        // The OTHER bounded property of the same type, which the report that led here did not
        // cite: judged at its own property and against its own bounds.
        RangeRow {
            case: "a message rate one past its own ceiling",
            stack_name: "ivschat-rate-above",
            property: "MaximumMessageRatePerSecond",
            value: max_rate + 1,
            verdict: Verdict::AboveMaximum(max_rate),
        },
        RangeRow {
            case: "a message rate that IS its own ceiling",
            stack_name: "ivschat-rate-at-ceiling",
            property: "MaximumMessageRatePerSecond",
            value: max_rate,
            verdict: Verdict::Admitted,
        },
        RangeRow {
            case: "a message rate below its own floor",
            stack_name: "ivschat-rate-below",
            property: "MaximumMessageRatePerSecond",
            value: min_rate - 1,
            verdict: Verdict::BelowMinimum(min_rate),
        },
        RangeRow {
            case: "a message rate that IS its own floor",
            stack_name: "ivschat-rate-at-floor",
            property: "MaximumMessageRatePerSecond",
            value: min_rate,
            verdict: Verdict::Admitted,
        },
    ]
}

/// The validation RESULTS the operation's own events report for `stack`: one tuple per event
/// carrying a validation, in the order they are reported.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// RULE: a property carrying a number outside the closed range its type's schema states fails
/// the create at the pre-deployment stage — the stack rolls back and the validation result names
/// the property, the number and the bound it broke — while a number the range admits — each
/// published bound included — reaches no validation failure at all.
///
/// The owning service is NOT mounted here: this stage runs before any provider is invoked, so
/// which verdict it reaches cannot depend on that service at all, and a row whose number the
/// range admits is asserted to produce no validation result rather than a completed stack.
#[tokio::test]
async fn a_room_number_outside_its_schemas_range_fails_the_create() {
    /// The logical id every range row declares its room under.
    const ROOM: &str = "Room";

    for row in range_rows() {
        let case = row.case;
        let router = router();
        let template = format!(
            r#"{{"Resources": {{"{ROOM}": {{"Type": "{IVSCHAT_ROOM}",
                 "Properties": {{"Name": "ivschat-range", "{}": {}}}}}}}}}"#,
            row.property, row.value
        );
        let (code, created) = create_stack(&router, row.stack_name, &template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} with body {created}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack_name).await;
        let results = validation_results(&router, case, row.stack_name).await;
        let reason = match row.verdict {
            Verdict::Admitted => {
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected no validation failure for a number the range \
                     admits, got {results:?}"
                );
                continue;
            }
            Verdict::AboveMaximum(maximum) => {
                maximum_failure_reason(&[row.property], &row.value.to_string(), maximum)
            }
            Verdict::BelowMinimum(minimum) => {
                minimum_failure_reason(&[row.property], &row.value.to_string(), minimum)
            }
        };
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected a number outside the schema's range to roll the create \
             back, got {settled:?}"
        );
        assert_eq!(
            results,
            vec![(
                ROOM.to_string(),
                PROPERTY_VALIDATION.to_string(),
                FAILED.to_string(),
                FAIL.to_string(),
                reason.clone(),
                format!("/Resources/{ROOM}/Properties/{}", row.property),
            )],
            "case {case:?}: expected one validation result carrying {reason:?}, got {results:?}"
        );
    }
}
