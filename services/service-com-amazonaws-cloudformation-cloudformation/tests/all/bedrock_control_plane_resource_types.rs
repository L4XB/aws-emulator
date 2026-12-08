// SPDX-License-Identifier: CC0-1.0

//! `AWS::Bedrock::GuardrailVersion`, `AWS::Bedrock::EnforcedGuardrailConfiguration`,
//! `AWS::Bedrock::ResourcePolicy`, `AWS::Bedrock::AutomatedReasoningPolicy`,
//! `AWS::Bedrock::AutomatedReasoningPolicyVersion` and
//! `AWS::Bedrock::IntelligentPromptRouter` are resource types a template may DECLARE: every
//! operation that submits a template admits a body declaring one, and the catalogue entries
//! behind that say what a resource of each type is identified by and reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own "Return values" section publishes** — the half of the
//! rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which
//! pins the other direction: a type CloudFormation does NOT know is refused `Template format
//! error: Unrecognized resource types: [<types>]`, and that refusal must never be the answer for
//! a type AWS publishes.
//!
//! What a stack then DOES with each declaration — the calls to Amazon Bedrock's own
//! `CreateGuardrailVersion`, `PutEnforcedGuardrailConfiguration`, `PutResourcePolicy`,
//! `CreateAutomatedReasoningPolicy`, `CreateAutomatedReasoningPolicyVersion` and
//! `CreatePromptRouter`, the resources that service holds afterwards and their removal with the
//! stack — needs that service mounted beside this one, so it lives in the router's own
//! cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_bedrock_control_plane.rs`). This suite
//! asserts admission and the catalogue, which is what a client sees before any resource is
//! attempted.
//!
//! The rows differ along what the rule generalises over: which of the six types the body
//! declares, whether a declaration names another resource of the same stack or a literal
//! handle, whether it carries a description, tags or a policy document, the template spelling
//! (JSON and YAML), how many resources one body declares, and whether a declaration stands
//! beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    composite_identity_properties, identity_is_service_assigned, published_attribute_names,
    replacement_properties, BEDROCK_AUTOMATED_REASONING_POLICY,
    BEDROCK_AUTOMATED_REASONING_POLICY_VERSION, BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION,
    BEDROCK_GUARDRAIL_VERSION, BEDROCK_INTELLIGENT_PROMPT_ROUTER, BEDROCK_RESOURCE_POLICY,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// A guardrail a declaration may name by id, of the form `GuardrailId`'s own pattern requires
/// (`^[a-z0-9]+$`).
const GUARDRAIL_ID: &str = "abcd1234efgh";

/// The ARN of such a guardrail, which is the other form a `guardrailIdentifier` admits.
const GUARDRAIL_ARN: &str = "arn:aws:bedrock:us-east-1:000000000000:guardrail/abcd1234efgh";

/// An automated reasoning policy ARN a version may be cut from, of the form the modelled
/// `AutomatedReasoningPolicyArn` admits
/// (`automated-reasoning-policy/<12 characters of [a-z0-9]>`).
const POLICY_ARN: &str =
    "arn:aws:bedrock:us-east-1:000000000000:automated-reasoning-policy/abcd1234efgh";

/// The definition hash a cut version is pinned at, of the width and alphabet
/// `AutomatedReasoningPolicyHash` fixes (128 characters of `[0-9a-z]`).
fn definition_hash() -> String {
    "0123456789abcdef".repeat(8)
}

/// A foundation model a prompt router may route to, of the form
/// `PromptRouterTargetModelArn`'s own pattern requires.
fn model_arn() -> &'static str {
    "arn:aws:bedrock:us-east-1::foundation-model/anthropic.claude-3-haiku-20240307-v1:0"
}

/// One row: a template body declaring one of the six types, and the stack name it is submitted
/// under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // A guardrail and an immutable VERSION cut from it, the version naming the guardrail
        // through `Fn::GetAtt` — the relation the two types are deployed in.
        Row {
            case: "a guardrail and a version cut from it, in one body",
            stack_name: "bedrock-guardrail-version-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Guardrail": {{"Type": "AWS::Bedrock::Guardrail",
                         "Properties": {{"Name": "cfn-guardrail-versioned",
                           "BlockedInputMessaging": "Blocked input.",
                           "BlockedOutputsMessaging": "Blocked output."}}}},
                       "Version": {{"Type": "{BEDROCK_GUARDRAIL_VERSION}",
                         "Properties": {{
                           "GuardrailIdentifier": {{"Fn::GetAtt": ["Guardrail", "GuardrailId"]}},
                           "Description": "The first cut."}}}}}},
                     "Outputs": {{"VersionRef": {{"Value": {{"Ref": "Version"}}}}}}}}"#
            ),
        },
        // A version cut from a guardrail the template only NAMES by its id, beside the
        // account's ENFORCED configuration over that guardrail, in the YAML spelling.
        Row {
            case: "a version on a literal guardrail id and the enforced configuration, YAML",
            stack_name: "bedrock-enforced-config-admitted",
            template: format!(
                "\
Resources:
  Version:
    Type: {BEDROCK_GUARDRAIL_VERSION}
    Properties:
      GuardrailIdentifier: {GUARDRAIL_ID}
  EnforcedConfig:
    Type: {BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION}
    Properties:
      GuardrailIdentifier: {GUARDRAIL_ID}
      GuardrailVersion: '1'
Outputs:
  ConfigId:
    Value: !GetAtt EnforcedConfig.ConfigId
"
            ),
        },
        // A RESOURCE POLICY on a guardrail the template names by ARN, its document declared
        // inline as a JSON object, beside a resource of another type.
        Row {
            case: "a resource policy on a guardrail ARN, beside another type",
            stack_name: "bedrock-resource-policy-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Policy": {{"Type": "{BEDROCK_RESOURCE_POLICY}",
                       "Properties": {{"ResourceArn": "{GUARDRAIL_ARN}",
                         "ResourcePolicy": {{"Version": "2012-10-17",
                           "Statement": [{{"Effect": "Allow",
                             "Principal": {{"AWS": "arn:aws:iam::000000000000:root"}},
                             "Action": ["bedrock:ApplyGuardrail"],
                             "Resource": "{GUARDRAIL_ARN}"}}]}}}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "bedrock-policy-topic"}}}}}},
                     "Outputs": {{"PolicyRef": {{"Value": {{"Ref": "Policy"}}}}}}}}"#
            ),
        },
        // An AUTOMATED REASONING POLICY with a custom type, two variables and a rule, and an
        // immutable VERSION cut from it at the hash the policy publishes.
        Row {
            case: "an automated reasoning policy and a version cut from it",
            stack_name: "bedrock-ar-policy-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Policy": {{"Type": "{BEDROCK_AUTOMATED_REASONING_POLICY}",
                       "Properties": {{"Name": "cfn-ar-policy-admitted",
                         "Description": "The policy this stack deploys.",
                         "PolicyDefinition": {{
                           "Types": [{{"Name": "Weather",
                             "Values": [{{"Value": "Rain"}}, {{"Value": "Sun"}}]}}],
                           "Variables": [
                             {{"Name": "isRaining", "Type": "bool",
                               "Description": "Whether the claim says it rains."}},
                             {{"Name": "observed", "Type": "Weather",
                               "Description": "The weather the claim reports."}}],
                           "Rules": [{{"Id": "ARPOLICYRULE", "Expression": "isRaining"}}]}},
                         "Tags": [{{"Key": "team", "Value": "platform"}}]}}}},
                     "Version": {{"Type": "{BEDROCK_AUTOMATED_REASONING_POLICY_VERSION}",
                       "Properties": {{
                         "PolicyArn": {{"Fn::GetAtt": ["Policy", "PolicyArn"]}},
                         "LastUpdatedDefinitionHash": {{
                           "Fn::GetAtt": ["Policy", "DefinitionHash"]}}}}}}}},
                     "Outputs": {{"VersionRef": {{"Value": {{"Ref": "Version"}}}}}}}}"#
            ),
        },
        // A VERSION cut from a policy the template only NAMES, at a literal hash, with the
        // type's own `Tags` — two versions of the same policy in ONE body.
        Row {
            case: "two versions of a literal policy ARN in one body",
            stack_name: "bedrock-ar-policy-versions-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{BEDROCK_AUTOMATED_REASONING_POLICY_VERSION}",
                       "Properties": {{"PolicyArn": "{POLICY_ARN}",
                         "LastUpdatedDefinitionHash": "{}",
                         "Tags": [{{"Key": "team", "Value": "platform"}}]}}}},
                     "Second": {{"Type": "{BEDROCK_AUTOMATED_REASONING_POLICY_VERSION}",
                       "Properties": {{"PolicyArn": "{POLICY_ARN}",
                         "LastUpdatedDefinitionHash": "{}"}}}}}}}}"#,
                definition_hash(),
                definition_hash()
            ),
        },
        // An INTELLIGENT PROMPT ROUTER over one model with a fallback, in the YAML spelling,
        // its ARN read back through `Ref`.
        Row {
            case: "an intelligent prompt router, YAML spelling",
            stack_name: "bedrock-prompt-router-admitted",
            template: format!(
                "\
Resources:
  Router:
    Type: {BEDROCK_INTELLIGENT_PROMPT_ROUTER}
    Properties:
      PromptRouterName: cfn-router-admitted
      Description: The router this stack deploys.
      Models:
        - ModelArn: {}
      FallbackModel:
        ModelArn: {}
      RoutingCriteria:
        ResponseQualityDifference: 10
      Tags:
        - Key: team
          Value: platform
Outputs:
  RouterRef:
    Value: !Ref Router
",
                model_arn(),
                model_arn()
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

/// Every operation that submits a template for deployment admits a body declaring one of these
/// types, and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_control_plane_types() {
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

/// The catalogue entries the rule rests on, one row per type: it is published and recognised,
/// and it reports the attributes and the identifier its own "Return values" section publishes.
///
/// The expected values are each type's own published set: a guardrail VERSION publishes the
/// guardrail's id, that guardrail's ARN and the number of the cut, and is identified by the
/// PAIR of the id and the number; the account's ENFORCED configuration publishes the `ConfigId`
/// it is held under beside the guardrail it enforces and the facts of the put; an automated
/// reasoning POLICY publishes the ARN and the id that service minted, the revision, the
/// definition hash and the two instants; one of its VERSIONS publishes the versioned facts of
/// the cut and is identified by the policy together with the number; a prompt ROUTER publishes
/// the ARN that service minted, the status, the kind and the two instants; and a RESOURCE
/// POLICY publishes none at all — it is a document attached to another resource.
#[test]
fn the_catalogue_publishes_each_control_plane_type_and_what_it_returns() {
    // (the type, the attributes it publishes, the properties its composite identity joins)
    let rows: &[(&str, &[&str], &[&str])] = &[
        (
            BEDROCK_GUARDRAIL_VERSION,
            &["GuardrailArn", "GuardrailId", "Version"],
            &["GuardrailId", "Version"],
        ),
        (
            BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION,
            &[
                "ConfigId",
                "CreatedAt",
                "CreatedBy",
                "GuardrailArn",
                "GuardrailId",
                "GuardrailVersion",
                "Owner",
                "UpdatedAt",
                "UpdatedBy",
            ],
            &[],
        ),
        (BEDROCK_RESOURCE_POLICY, &[], &[]),
        (
            BEDROCK_AUTOMATED_REASONING_POLICY,
            &[
                "CreatedAt",
                "DefinitionHash",
                "PolicyArn",
                "PolicyId",
                "UpdatedAt",
                "Version",
            ],
            &[],
        ),
        (
            BEDROCK_AUTOMATED_REASONING_POLICY_VERSION,
            &["CreatedAt", "DefinitionHash", "PolicyArn", "Version"],
            &["PolicyArn", "Version"],
        ),
        (
            BEDROCK_INTELLIGENT_PROMPT_ROUTER,
            &[
                "CreatedAt",
                "PromptRouterArn",
                "Status",
                "Type",
                "UpdatedAt",
            ],
            &[],
        ),
    ];
    for (resource_type, attributes, identity) in rows {
        assert!(
            AWS_RESOURCE_TYPES.contains(resource_type),
            "case {resource_type:?}: expected the type in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
        assert_eq!(
            published_attribute_names(resource_type),
            *attributes,
            "case {resource_type:?}: expected the type's published attributes, got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            composite_identity_properties(resource_type),
            *identity,
            "case {resource_type:?}: expected the properties its identity joins, got {:?}",
            composite_identity_properties(resource_type)
        );
    }

    // Five of the six identities are the owning service's: it NUMBERS every cut, mints the
    // `configId` of the account's configuration, the `policyArn` of a policy and the
    // `promptRouterArn` of a router. A RESOURCE POLICY is the exception: Amazon Bedrock mints
    // no identifier for a document attached to another resource, so the ARN the declaration
    // states is the identity.
    for assigned in [
        BEDROCK_GUARDRAIL_VERSION,
        BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION,
        BEDROCK_AUTOMATED_REASONING_POLICY,
        BEDROCK_AUTOMATED_REASONING_POLICY_VERSION,
        BEDROCK_INTELLIGENT_PROMPT_ROUTER,
    ] {
        assert!(
            identity_is_service_assigned(assigned),
            "case {assigned:?}: expected the identity to be the owning service's, it is not"
        );
    }
    assert!(
        !identity_is_service_assigned(BEDROCK_RESOURCE_POLICY),
        "case {BEDROCK_RESOURCE_POLICY:?}: expected the declared ARN to be the identity, it is \
         reported as the service's"
    );

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::Bedrock::GuardrailVersions",
        "AWS::Bedrock::EnforcedGuardrailConfigurations",
        "AWS::Bedrock::ResourcePolicies",
        "AWS::Bedrock::AutomatedReasoningPolicies",
        "AWS::Bedrock::PromptRouter",
        "AWS::BedrockGuardrail::Version",
    ] {
        assert!(
            !is_recognized(misspelled),
            "case {misspelled:?}: expected the name to stay unrecognised, it is recognised"
        );
    }

    // A cut revision, a cut policy version and a prompt router are each a resource Amazon
    // Bedrock publishes no update of, so the member its create took is create-only and a
    // declaration restating it replaces the resource; the resource a POLICY is attached to is
    // in the same position, a declaration naming another resource being a policy on a
    // different one.
    for (resource_type, create_only) in [
        (BEDROCK_GUARDRAIL_VERSION, "GuardrailIdentifier"),
        (BEDROCK_AUTOMATED_REASONING_POLICY_VERSION, "PolicyArn"),
        (BEDROCK_INTELLIGENT_PROMPT_ROUTER, "PromptRouterName"),
        (BEDROCK_RESOURCE_POLICY, "ResourceArn"),
    ] {
        assert!(
            replacement_properties(resource_type).contains(&create_only),
            "case {resource_type:?}: expected {create_only:?} to replace the resource, got {:?}",
            replacement_properties(resource_type)
        );
    }
    // The account's ENFORCED configuration and an automated reasoning POLICY each have a call
    // that rewrites one in place — the put "creates or replaces" the configuration and
    // `UpdateAutomatedReasoningPolicy` takes a policy's whole definition — so neither has a
    // create-only property at all.
    for in_place in [
        BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION,
        BEDROCK_AUTOMATED_REASONING_POLICY,
    ] {
        assert!(
            replacement_properties(in_place).is_empty(),
            "case {in_place:?}: expected no create-only property, got {:?}",
            replacement_properties(in_place)
        );
    }
}
