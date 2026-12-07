// SPDX-License-Identifier: CC0-1.0

//! The four `AWS::Cases::*` types are resource types a template may DECLARE: every operation
//! that submits a template admits a body declaring them, and the catalogue entries behind that
//! say what a resource of each type reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted and the type
//! reports the identity and the return values its own "Return values" section publishes**. It
//! is the mirror of `unrecognized_resource_types.rs`, which pins the other direction: a type
//! CloudFormation does NOT know is refused `Template format error: Unrecognized resource
//! types: [<types>]`, and that refusal must never be the answer for a type AWS publishes.
//!
//! What a stack then DOES with the declarations — the calls to Amazon Connect Cases' own
//! `CreateDomain`, `CreateTemplate`, `CreateCase` and `CreateRelatedItem`, the identities it
//! reports for them and their removal with the stack — is
//! `core/router/tests/all/cloudformation_cases_estate.rs`, which needs that service mounted
//! beside this one. This suite asserts admission and the catalogue alone, which is what a
//! client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: WHICH of the four types a body
//! declares and how deep in the estate it sits, whether the declaration states the optional
//! properties of a template at all, which related-item content the association carries, the
//! template spelling (JSON and YAML), how many resources of the family one body declares, and
//! whether the declarations stand beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_is_create_only, published_attribute_names,
    replacement_properties, IMPLEMENTED_RESOURCE_TYPES,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which
/// no row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The four resource types under test.
const CASES_DOMAIN: &str = "AWS::Cases::Domain";
const CASES_TEMPLATE: &str = "AWS::Cases::Template";
const CASES_CASE: &str = "AWS::Cases::Case";
const CASES_RELATED_ITEM: &str = "AWS::Cases::RelatedItem";

/// Every `Fn::GetAtt` attribute each type's "Return values" section publishes, in the sorted
/// order a resource's own attribute map holds them in: the ARN Amazon Connect Cases minted for
/// the resource and the identifier that ARN is built around, with a domain's own status beside
/// them (the three members `CreateDomain` answers —
/// `smithy_query(query="operation",operation="CreateDomain,CreateTemplate,CreateCase,\
/// CreateRelatedItem",
/// model_path="services/service-com-amazonaws-connectcases-amazonconnectcases/smithy-model/\
/// com-amazonaws-connectcases-amazonconnectcases.json")`).
const DOMAIN_ATTRIBUTES: &[&str] = &["DomainArn", "DomainId", "DomainStatus"];
const TEMPLATE_ATTRIBUTES: &[&str] = &["TemplateArn", "TemplateId"];
const CASE_ATTRIBUTES: &[&str] = &["CaseArn", "CaseId"];
const RELATED_ITEM_ATTRIBUTES: &[&str] = &["RelatedItemArn", "RelatedItemId"];

/// One catalogue row: a type, the attributes it publishes, and the properties a declaration
/// restating one of them REPLACES the resource over.
struct Catalogued {
    resource_type: &'static str,
    attributes: &'static [&'static str],
    replacement: &'static [&'static str],
    /// Whether the owning service can RENAME the resource in place, which only a type that
    /// declares a name at all can be asked.
    renamable: bool,
}

fn catalogued() -> Vec<Catalogued> {
    vec![
        // A case DOMAIN: Amazon Connect Cases publishes no update of a domain at all, so the
        // only change that can be asked for is a rename, which replaces it.
        Catalogued {
            resource_type: CASES_DOMAIN,
            attributes: DOMAIN_ATTRIBUTES,
            replacement: &[],
            renamable: false,
        },
        // A TEMPLATE: `UpdateTemplate` takes every property of the type but the domain it
        // lives in, its name included.
        Catalogued {
            resource_type: CASES_TEMPLATE,
            attributes: TEMPLATE_ATTRIBUTES,
            replacement: &["DomainId"],
            renamable: true,
        },
        // A CASE: `UpdateCase` takes a case's field values and the entity that performed the
        // edit and nothing else, so the domain it lives in, the template it was created from
        // and the tag set only its create carries are all create-only.
        Catalogued {
            resource_type: CASES_CASE,
            attributes: CASE_ATTRIBUTES,
            replacement: &["DomainId", "Tags", "TemplateId"],
            renamable: false,
        },
        // A RELATED ITEM: that service publishes no call that changes one, so every property
        // of the type is create-only.
        Catalogued {
            resource_type: CASES_RELATED_ITEM,
            attributes: RELATED_ITEM_ATTRIBUTES,
            replacement: &["CaseId", "Content", "DomainId", "PerformedBy", "Type"],
            renamable: false,
        },
    ]
}

/// One row: a template body declaring one or more of the types, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: the case domain, with every published return value read back.
        Row {
            case: "a case domain alone, with every return value read back",
            stack_name: "cases-domain-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"CasesDomain": {{"Type": "{CASES_DOMAIN}",
                       "Properties": {{"Name": "cases-admitted"}}}}}},
                     "Outputs": {{"DomainRef": {{"Value": {{"Ref": "CasesDomain"}}}},
                       "DomainArn": {{"Value": {{"Fn::GetAtt": ["CasesDomain", "DomainArn"]}}}},
                       "DomainId": {{"Value": {{"Fn::GetAtt": ["CasesDomain", "DomainId"]}}}},
                       "DomainStatus": {{"Value": {{"Fn::GetAtt": ["CasesDomain", "DomainStatus"]}}}}}}}}"#
            ),
        },
        // The whole estate in one body: a template with every optional property, a case with
        // two field values, and a `Comment` related item, each referring to the one above it.
        Row {
            case: "the whole estate in one body, every optional property stated",
            stack_name: "cases-estate-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "CasesDomain": {{"Type": "{CASES_DOMAIN}",
                       "Properties": {{"Name": "cases-estate-admitted"}}}},
                     "CaseTemplate": {{"Type": "{CASES_TEMPLATE}",
                       "Properties": {{"DomainId": {{"Fn::GetAtt": ["CasesDomain", "DomainId"]}},
                         "Name": "intake", "Description": "the intake template",
                         "Status": "Active",
                         "RequiredFields": [{{"FieldId": "title"}}]}}}},
                     "Case": {{"Type": "{CASES_CASE}",
                       "Properties": {{"DomainId": {{"Fn::GetAtt": ["CasesDomain", "DomainId"]}},
                         "TemplateId": {{"Fn::GetAtt": ["CaseTemplate", "TemplateId"]}},
                         "Fields": [
                           {{"Id": "title", "Value": {{"StringValue": "an order question"}}}},
                           {{"Id": "customer_id", "Value": {{"StringValue": "a-profile"}}}}]}}}},
                     "Note": {{"Type": "{CASES_RELATED_ITEM}",
                       "Properties": {{"DomainId": {{"Fn::GetAtt": ["CasesDomain", "DomainId"]}},
                         "CaseId": {{"Fn::GetAtt": ["Case", "CaseId"]}},
                         "Type": "Comment",
                         "Content": {{"Comment": {{"Body": "called back",
                           "ContentType": "Text/Plain"}}}}}}}}}},
                     "Outputs": {{
                       "TemplateRef": {{"Value": {{"Ref": "CaseTemplate"}}}},
                       "CaseRef": {{"Value": {{"Ref": "Case"}}}},
                       "NoteRef": {{"Value": {{"Ref": "Note"}}}}}}}}"#
            ),
        },
        // The YAML spelling, nothing optional stated, a `Contact` related item instead of a
        // comment, and a resource of another type beside them: the catalogue admits every type
        // a body declares or none of them.
        Row {
            case: "the YAML spelling, nothing optional stated, beside another type",
            stack_name: "cases-estate-yaml",
            template: format!(
                "\
Resources:
  CasesDomain:
    Type: {CASES_DOMAIN}
    Properties:
      Name: cases-yaml-admitted
  CaseTemplate:
    Type: {CASES_TEMPLATE}
    Properties:
      DomainId: !GetAtt CasesDomain.DomainId
      Name: intake
  Case:
    Type: {CASES_CASE}
    Properties:
      DomainId: !GetAtt CasesDomain.DomainId
      TemplateId: !GetAtt CaseTemplate.TemplateId
      Fields:
        - Id: title
          Value:
            StringValue: a fault report
  Note:
    Type: {CASES_RELATED_ITEM}
    Properties:
      DomainId: !GetAtt CasesDomain.DomainId
      CaseId: !GetAtt Case.CaseId
      Type: Contact
      Content:
        Contact:
          ContactArn: arn:aws:connect:us-east-1:000000000000:instance/i-1/contact/c-1
  Topic:
    Type: AWS::SNS::Topic
    Properties:
      TopicName: cases-estate-topic
Outputs:
  NoteId:
    Value: !GetAtt Note.RelatedItemId
"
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

/// Every operation that submits a template for deployment admits a body declaring the types,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_cases_types() {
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

/// The catalogue entries the rule rests on: each type is published and recognised, a near-miss
/// spelling of one still is not, and each type reports the identity and the return values its
/// own "Return values" section publishes.
#[test]
fn the_catalogue_publishes_the_cases_types_and_what_they_return() {
    for row in catalogued() {
        let resource_type = row.resource_type;
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "case {resource_type:?}: expected it in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
        assert!(
            IMPLEMENTED_RESOURCE_TYPES.contains(&resource_type),
            "case {resource_type:?}: expected the type among the ones this emulator publishes \
             return values for, it is absent"
        );
        // Every identifier of this family is one Amazon Connect Cases MINTS: each create takes
        // the identifiers of the resources above it and no identifier of its own, and the ARN
        // it answers is what the type's `Ref` returns.
        assert!(
            identity_is_service_assigned(resource_type),
            "case {resource_type:?}: expected the identity to be the owning service's, it is \
             computed from the declaration"
        );
        assert_eq!(
            published_attribute_names(resource_type),
            row.attributes,
            "case {resource_type:?}: expected the type's published return values, got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            replacement_properties(resource_type),
            row.replacement,
            "case {resource_type:?}: expected the create-only properties beside the name, got \
             {:?}",
            replacement_properties(resource_type)
        );
        assert_eq!(
            !name_is_create_only(resource_type),
            row.renamable,
            "case {resource_type:?}: expected renamable-in-place to be {}, it is not",
            row.renamable
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::Cases::Domains",
        "AWS::Cases::Layout",
        "AWS::Cases::Field",
        "AWS::Case::Domain",
        "AWS::ConnectCases::Domain",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
