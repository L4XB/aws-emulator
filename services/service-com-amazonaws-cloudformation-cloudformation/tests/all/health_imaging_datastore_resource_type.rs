// SPDX-License-Identifier: CC0-1.0

//! `AWS::HealthImaging::Datastore` is a resource type a template may DECLARE, and a declaration
//! whose `DatastoreName` lies outside the spelling its registry schema states fails INSIDE the
//! stack rather than at the operation that submitted it.
//!
//! RULE: a resource type Amazon Web Services publishes belongs to the catalogue a submitted
//! template is held to, so a body declaring it is ADMITTED and the type reports the identity and
//! the return values its own "Return values" section publishes; a property value outside the
//! PATTERN that type's schema states is then refused by the pre-deployment validation, which
//! fails the stack and records that stage's own sentence about the property — never the
//! `Template format error: Unrecognized resource types: [<types>]` a type CloudFormation does
//! not know is refused with, which no row here may ever see.
//!
//! What the stack then DOES with an admitted declaration — the call to AWS HealthImaging's own
//! `CreateDatastore`, the `DatastoreId` that service mints, the tags it records and the store's
//! removal with the stack — needs that service mounted beside this one, so it lives in the
//! router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_health_imaging_datastore.rs`). This suite
//! asserts admission, the catalogue entries behind it, and the in-stack property refusal, which
//! is what a client sees before any resource is attempted.
//!
//! The admission rows differ along the declared properties (none, a name alone, a name with the
//! type's own `Tags`, a name with the key its content is encrypted under), the template spelling
//! (JSON and YAML), how many resources one body declares, and whether the declaration stands
//! beside a resource of another type. The refusal rows differ along WHERE the offending
//! character sits in the name (leading, interior, trailing), which character outside the stated
//! class it is (the space, the asterisk, the colon), the logical id the declaration is made
//! under — and against names the class admits, every member of it included, which are deployed.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
};

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, REGION,
};

/// The type under test, as a template declares it.
const DATASTORE: &str = "AWS::HealthImaging::Datastore";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationFailureMode` for a validation whose failure was handled by FAILING
/// the operation, and the `ValidationStatus` of one the declaration did not pass.
const FAIL: &str = "FAIL";
const FAILED: &str = "FAILED";

/// The spelling `AWS::HealthImaging::Datastore`'s schema states for `DatastoreName`, which is
/// the text a refusal of a name quotes. Source: that property's owning member,
/// `CreateDatastore$datastoreName` (`smithy_query(query="operation",
/// operation="CreateDatastore", model_path="services/\
/// service-com-amazonaws-medicalimaging-ahigatewayservice/smithy-model/\
/// com-amazonaws-medicalimaging-ahigatewayservice.json")`), whose `@pattern` this type's schema
/// states verbatim.
const DATASTORE_NAME_PATTERN: &str = "^[A-Za-z0-9._/#-]+$";

/// The property that pattern is stated on.
const DATASTORE_NAME: &str = "DatastoreName";

/// How the validation reports a value outside the spelling its property's schema states.
/// Source: `state::property_validation::patterned_properties::pattern_failure_reason`.
fn does_not_match_pattern(value: &str) -> String {
    format!("Property value [{value}] does not match pattern: {DATASTORE_NAME_PATTERN}")
}

/// One admission row: a template body declaring the type, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own stack: a named data store with both return values read back through
        // `Outputs`.
        Row {
            case: "a named data store, read back through Ref and Fn::GetAtt",
            stack_name: "health-imaging-datastore-admitted",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {"Store": {
                    "Type": DATASTORE,
                    "Properties": {"DatastoreName": "my-datastore"},
                }},
                "Outputs": {
                    "Id": {"Value": {"Ref": "Store"}},
                    "Arn": {"Value": {"Fn::GetAtt": ["Store", "DatastoreArn"]}},
                },
            })
            .to_string(),
        },
        // A store the declaration does not NAME at all — the type requires no property — with
        // every published return value read back.
        Row {
            case: "an unnamed data store with every published return value read back",
            stack_name: "health-imaging-datastore-unnamed",
            template: json!({
                "Resources": {"Store": {"Type": DATASTORE}},
                "Outputs": {
                    "Id": {"Value": {"Fn::GetAtt": ["Store", "DatastoreId"]}},
                    "Arn": {"Value": {"Fn::GetAtt": ["Store", "DatastoreArn"]}},
                    "Status": {"Value": {"Fn::GetAtt": ["Store", "DatastoreStatus"]}},
                    "CreatedAt": {"Value": {"Fn::GetAtt": ["Store", "CreatedAt"]}},
                    "UpdatedAt": {"Value": {"Fn::GetAtt": ["Store", "UpdatedAt"]}},
                },
            })
            .to_string(),
        },
        // The type's own `Tags` beside the name, which is what the propagated set travels
        // with.
        Row {
            case: "a data store carrying the type's own tags",
            stack_name: "health-imaging-datastore-tagged",
            template: json!({
                "Resources": {"Store": {
                    "Type": DATASTORE,
                    "Properties": {
                        "DatastoreName": "tagged-datastore",
                        "Tags": [{"Key": "team", "Value": "imaging"}],
                    },
                }},
            })
            .to_string(),
        },
        // Two data stores in one body, beside a resource of another type.
        Row {
            case: "two data stores beside a resource of another type",
            stack_name: "health-imaging-datastore-pair",
            template: json!({
                "Resources": {
                    "First": {
                        "Type": DATASTORE,
                        "Properties": {"DatastoreName": "first-datastore"},
                    },
                    "Second": {
                        "Type": DATASTORE,
                        "Properties": {"DatastoreName": "second-datastore"},
                    },
                    "Topic": {"Type": "AWS::SNS::Topic"},
                },
            })
            .to_string(),
        },
        // The YAML spelling with the short-form intrinsics, with the key the store's content is
        // encrypted under.
        Row {
            case: "the YAML spelling with an encryption key",
            stack_name: "health-imaging-datastore-yaml",
            template: "\
Resources:
  Store:
    Type: AWS::HealthImaging::Datastore
    Properties:
      DatastoreName: yaml-datastore
      KmsKeyArn: arn:aws:kms:us-east-1:000000000000:key/00000000-0000-4000-8000-000000000000
Outputs:
  Id:
    Value: !Ref Store
  Arn:
    Value: !GetAtt Store.DatastoreArn
"
            .to_string(),
        },
    ]
}

/// Every admission row: the submitted body is ACCEPTED with a stack id, and never refused as a
/// template declaring a type CloudFormation does not know.
#[tokio::test]
async fn a_template_declaring_a_health_imaging_datastore_is_admitted() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (code, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert!(
            !message.starts_with(UNRECOGNIZED_PREFIX),
            "case {case:?}: a published resource type must never be refused as unrecognized, \
             got {message:?}"
        );
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 for a template declaring {DATASTORE:?}, \
             got {code} {body}"
        );
        assert!(
            xml_text(&body, "StackId")
                .unwrap_or_default()
                .contains(":stack/"),
            "case {case:?}: expected CreateStack to answer a stack id, got {body}"
        );
    }
}

/// The catalogue entries the admission above rests on, and the contract the type publishes: the
/// type is one AWS publishes, a misspelling of it is not, its five read-only values are what
/// `Fn::GetAtt` reads, its create-only properties are the two no call of the owning service can
/// change, and its identity is the owning service's to assign.
#[tokio::test]
async fn the_catalogue_carries_the_health_imaging_datastore_type() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&DATASTORE),
        "expected the catalogue to carry {DATASTORE:?}"
    );
    assert!(
        is_published(DATASTORE) && is_recognized(DATASTORE),
        "expected {DATASTORE:?} to be a published, recognised type"
    );
    for misspelled in [
        "AWS::HealthImaging::DataStore",
        "AWS::HealthImaging::Datastores",
        "AWS::HealthImaging::ImageSet",
        "AWS::Healthimaging::Datastore",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
    assert_eq!(
        published_attribute_names(DATASTORE),
        &[
            "CreatedAt",
            "DatastoreArn",
            "DatastoreId",
            "DatastoreStatus",
            "UpdatedAt"
        ],
        "expected the data store's five published return values, got {:?}",
        published_attribute_names(DATASTORE)
    );
    // The owning service publishes no call that changes a data store at all, so both of the
    // type's writable properties are create-only.
    assert_eq!(
        replacement_properties(DATASTORE),
        &["DatastoreName", "KmsKeyArn"],
        "expected the data store's create-only properties, got {:?}",
        replacement_properties(DATASTORE)
    );
    assert!(
        identity_is_service_assigned(DATASTORE),
        "expected the DatastoreId the owning service mints to be the identity in force"
    );
}

/// One judged row: the logical id the declaration is made under, the `DatastoreName` it carries
/// and whether the stated pattern refuses it.
struct Judged {
    case: &'static str,
    stack: &'static str,
    logical_id: &'static str,
    declared: &'static str,
    refused: bool,
}

fn judged_rows() -> Vec<Judged> {
    vec![
        // The reported case: a name ending in a space.
        Judged {
            case: "a name with a trailing space",
            stack: "health-imaging-name-trailing-space",
            logical_id: "Store",
            declared: "my-datastore ",
            refused: true,
        },
        // The same character, at the other end of the name.
        Judged {
            case: "a name with a leading space",
            stack: "health-imaging-name-leading-space",
            logical_id: "Datastore",
            declared: " my-datastore",
            refused: true,
        },
        // ...and inside it.
        Judged {
            case: "a name with an interior space",
            stack: "health-imaging-name-interior-space",
            logical_id: "ImagingStore",
            declared: "my datastore",
            refused: true,
        },
        // A character the class does not carry at all: the asterisk, which a wildcard carries.
        Judged {
            case: "a name carrying an asterisk",
            stack: "health-imaging-name-asterisk",
            logical_id: "Store",
            declared: "my*datastore",
            refused: true,
        },
        // ...and the colon, which an ARN carries.
        Judged {
            case: "a name carrying a colon",
            stack: "health-imaging-name-colon",
            logical_id: "Store",
            declared: "my:datastore",
            refused: true,
        },
        // The issue's own admitted name.
        Judged {
            case: "a name over the stated alphabet",
            stack: "health-imaging-name-admitted",
            logical_id: "Store",
            declared: "my-datastore",
            refused: false,
        },
        // ...and one exercising every other member of that class the report did not cite: the
        // dot, the underscore, the slash, the hash, digits and both letter cases.
        Judged {
            case: "a name using every other character the class admits",
            stack: "health-imaging-name-whole-class",
            logical_id: "Store",
            declared: "Data.Store_2024/Ward#7",
            refused: false,
        },
    ]
}

/// The template one judged row submits.
fn judged_template(row: &Judged) -> String {
    json!({
        "Resources": {row.logical_id: {
            "Type": DATASTORE,
            "Properties": {DATASTORE_NAME: row.declared},
        }},
    })
    .to_string()
}

/// The validation RESULTS `DescribeEvents` reports for `stack`: one tuple per event carrying a
/// `ValidationName`, in the order the operation's events are reported.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String, String)> {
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
                xml_text(event, "EventType").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// How many resources `ListStackResources` reports for `stack`, which is how a declaration
/// refused before provisioning is told from one that was deployed: the refused operation asks
/// nothing of any owning service, so the stack holds no resource at all.
async fn listed_resources(router: &MultiServiceRouter, case: &str, stack: &str) -> usize {
    let (code, body) = call(router, "ListStackResources", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's resources must be readable, got {code} {body}"
    );
    xml_blocks(&body, "StackResourceSummaries")
        .first()
        .map(|summaries| xml_blocks(summaries, "member").len())
        .unwrap_or_default()
}

/// How many events `stack` recorded ABOUT its declared resource, which is how a declaration
/// refused before provisioning is told from one that was admitted into deployment: the refused
/// operation asks nothing of any owning service, so the resource reports no event at all, while
/// an admitted one is attempted and reports its own.
async fn resource_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> usize {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(logical_id))
        .count()
}

/// Every judged row: a `DatastoreName` outside the spelling its type's registry schema states
/// fails the stack at the pre-deployment stage — `CreateStack` is ACCEPTED, the stack rolls
/// back, the one validation result names the resource, the rejected value, the pattern and the
/// property's own path, and the stack holds no resource — while a name the pattern admits is
/// admitted into deployment instead of being refused there.
#[tokio::test]
async fn a_datastore_name_outside_its_stated_pattern_fails_inside_the_stack() {
    for row in judged_rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();

        let (code, created) = create_stack(&router, row.stack, &judged_template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the template declares a type \
             CloudFormation publishes — got {code} {created}"
        );
        let message = xml_text(&created, "Message").unwrap_or_default();
        assert!(
            !message.starts_with(UNRECOGNIZED_PREFIX),
            "case {case:?}: a published type must never be refused as unrecognized, got \
             {message:?}"
        );

        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        let results = validation_results(&router, case, row.stack).await;
        if row.refused {
            assert_eq!(
                settled,
                status::ROLLBACK_COMPLETE,
                "case {case:?}: expected the refused declaration to roll the stack back, got \
                 {settled:?}"
            );
            let expected = vec![(
                row.logical_id.to_string(),
                VALIDATION_ERROR.to_string(),
                PROPERTY_VALIDATION.to_string(),
                FAILED.to_string(),
                FAIL.to_string(),
                does_not_match_pattern(row.declared),
                format!("/Resources/{}/Properties/{DATASTORE_NAME}", row.logical_id),
            )];
            assert_eq!(
                results, expected,
                "case {case:?}: expected the validation results {expected:?}, got {results:?}"
            );
            let held = listed_resources(&router, case, row.stack).await;
            assert_eq!(
                held, 0,
                "case {case:?}: a refusal before provisioning must leave the stack holding no \
                 resource, got {held}"
            );
            let attempted = resource_events(&router, case, row.stack, row.logical_id).await;
            assert_eq!(
                attempted, 0,
                "case {case:?}: a refusal before provisioning must ask nothing of the owning \
                 service, so the resource must report no event, got {attempted}"
            );
        } else {
            assert!(
                results.is_empty(),
                "case {case:?}: a name the pattern admits must record no validation result, got \
                 {results:?}"
            );
            // A name the pattern admits is ADMITTED into deployment, which is what the
            // resource's own events say: this suite mounts AWS HealthImaging nowhere, so the
            // declaration is then attempted and fails at the owning service rather than at this
            // stage — the stack rolls back carrying no validation result, and the resource
            // reports the events of an attempt. (The deployed path itself is the router's
            // cross-service suite.)
            let attempted = resource_events(&router, case, row.stack, row.logical_id).await;
            assert!(
                attempted > 0,
                "case {case:?}: a name the pattern admits must reach provisioning, so the \
                 resource must report its own events, got {attempted}"
            );
            assert_eq!(
                settled,
                status::ROLLBACK_COMPLETE,
                "case {case:?}: expected the admitted declaration to be attempted and fail at \
                 the owning service, which is mounted nowhere here, got {settled:?}"
            );
        }
    }
}

/// The declaration a refused row submits is left UNDEPLOYED in every way a client can read: the
/// logical resource has no record at all, so a read of it is refused with the sentence
/// CloudFormation words for a resource a stack does not hold.
#[tokio::test]
async fn a_refused_datastore_declaration_leaves_no_resource_to_read() {
    let stack = "health-imaging-name-no-resource";
    let logical_id = "Store";
    let router = router();
    let template = json!({
        "Resources": {logical_id: {
            "Type": DATASTORE,
            "Properties": {DATASTORE_NAME: "refused name"},
        }},
    })
    .to_string();
    let (code, created) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        code, 200,
        "expected CreateStack to be accepted, got {code} {created}"
    );
    let settled = settled_stack_status("no resource to read", &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "expected the refused declaration to roll the stack back, got {settled:?}"
    );
    let (code, body) = call(
        &router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 400,
        "expected the resource read to be refused, got {code} {body}"
    );
    assert_eq!(
        xml_text(&body, "Message").unwrap_or_default(),
        format!("Resource {logical_id} does not exist for stack {stack}"),
        "expected the absent-resource refusal, got {body}"
    );
}

/// The one property the stage judges is the NAME: a declaration whose other property carries a
/// value the type's own schema states no pattern for is left to the service that owns the
/// resource rather than refused here.
#[tokio::test]
async fn only_the_stated_property_is_judged_by_the_pattern() {
    let router = router();
    let stack = "health-imaging-unjudged-property";
    let template = json!({
        "Resources": {"Store": {
            "Type": DATASTORE,
            "Properties": {
                DATASTORE_NAME: "unjudged-property",
                "KmsKeyArn": "not an arn at all",
            },
        }},
    })
    .to_string();
    let (code, created) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        code, 200,
        "expected CreateStack to be accepted, got {code} {created}"
    );
    settled_stack_status("an unjudged property", &router, REGION, stack).await;
    let results = validation_results(&router, "an unjudged property", stack).await;
    assert!(
        results.is_empty(),
        "expected a property the schema states no pattern for to record no validation result, \
         got {results:?}"
    );
}

/// A template whose body declares the type but spells it differently is still refused as a type
/// CloudFormation does not know, which is what admission above is told apart from.
#[tokio::test]
async fn a_misspelled_health_imaging_type_is_still_refused() {
    let router = router();
    let misspelled = "AWS::HealthImaging::DataStore";
    let template = json!({
        "Resources": {"Store": {
            "Type": misspelled,
            "Properties": {DATASTORE_NAME: "my-datastore"},
        }},
    })
    .to_string();
    let (code, body) = create_stack(&router, "health-imaging-misspelled", &template, &[]).await;
    assert_eq!(
        code, 400,
        "expected a type CloudFormation does not know to be refused, got {code} {body}"
    );
    assert_eq!(
        xml_text(&body, "Message").unwrap_or_default(),
        format!("{UNRECOGNIZED_PREFIX}{misspelled}]"),
        "expected the unrecognized-types refusal, got {body}"
    );
}

/// The judged property's path reads the DECLARATION rather than anything this stage invents:
/// two data stores of one body, one refused and one admitted, record exactly one validation
/// result, at the refused declaration's own logical id.
#[tokio::test]
async fn the_reported_path_names_the_declaration_that_failed() {
    let router = router();
    let stack = "health-imaging-one-of-two-refused";
    let template = json!({
        "Resources": {
            "Good": {"Type": DATASTORE, "Properties": {DATASTORE_NAME: "good-datastore"}},
            "Bad": {"Type": DATASTORE, "Properties": {DATASTORE_NAME: "bad datastore"}},
        },
    })
    .to_string();
    let (code, created) = create_stack(&router, stack, &template, &[]).await;
    assert_eq!(
        code, 200,
        "expected CreateStack to be accepted, got {code} {created}"
    );
    let settled = settled_stack_status("one of two refused", &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "expected the refused declaration to roll the stack back, got {settled:?}"
    );
    let results = validation_results(&router, "one of two refused", stack).await;
    let expected = vec![(
        "Bad".to_string(),
        VALIDATION_ERROR.to_string(),
        PROPERTY_VALIDATION.to_string(),
        FAILED.to_string(),
        FAIL.to_string(),
        does_not_match_pattern("bad datastore"),
        format!("/Resources/Bad/Properties/{DATASTORE_NAME}"),
    )];
    assert_eq!(
        results, expected,
        "expected one validation result at the refused declaration, got {results:?}"
    );
    let held = listed_resources(&router, "one of two refused", stack).await;
    assert_eq!(
        held, 0,
        "expected a refusal before provisioning to leave the stack holding no resource, got \
         {held}"
    );
}

/// The declared name travels as text whatever the template spells it as: a `DatastoreName` an
/// intrinsic produced is judged on the value it RESOLVED to, so a reference to a parameter
/// carrying a name outside the pattern fails exactly as a literal one does.
#[tokio::test]
async fn a_name_a_parameter_carries_is_judged_on_its_resolved_value() {
    let router = router();
    let stack = "health-imaging-parameterised-name";
    let template = json!({
        "Parameters": {"Name": {"Type": "String"}},
        "Resources": {"Store": {
            "Type": DATASTORE,
            "Properties": {DATASTORE_NAME: {"Ref": "Name"}},
        }},
    })
    .to_string();
    let (code, created) = create_stack(
        &router,
        stack,
        &template,
        &[
            member("Parameters.member.1.ParameterKey", "Name"),
            member("Parameters.member.1.ParameterValue", "parameterised name"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "expected CreateStack to be accepted, got {code} {created}"
    );
    let settled = settled_stack_status("a parameterised name", &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "expected the refused declaration to roll the stack back, got {settled:?}"
    );
    let results = validation_results(&router, "a parameterised name", stack).await;
    let expected = vec![(
        "Store".to_string(),
        VALIDATION_ERROR.to_string(),
        PROPERTY_VALIDATION.to_string(),
        FAILED.to_string(),
        FAIL.to_string(),
        does_not_match_pattern("parameterised name"),
        format!("/Resources/Store/Properties/{DATASTORE_NAME}"),
    )];
    assert_eq!(
        results, expected,
        "expected the resolved value to be what the refusal quotes, got {results:?}"
    );
}
