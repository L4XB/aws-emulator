// SPDX-License-Identifier: CC0-1.0

//! `AWS::CodeConnections::Connection` and `AWS::CodeConnections::Host` are resource types a
//! template may DECLARE: every operation that submits a template admits a body declaring either,
//! and the catalogue entries behind that say what a resource of each type is identified by and
//! reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own "Return values" section publishes** — the half of the
//! rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which
//! pins the other direction: a type CloudFormation does NOT know is refused `Template format
//! error: Unrecognized resource types: [<types>]`, and that refusal must never be the answer for
//! a type AWS publishes.
//!
//! What the stack then DOES with either declaration — the calls to AWS CodeConnections' own
//! `CreateConnection` and `CreateHost`, the ARNs every reader of the stack publishes, their
//! removal with the stack and the rollback a `ProviderEndpoint` that is no URL settles on —
//! needs that service mounted beside this one, so it lives in the router's own cross-service
//! suite (`core/router/tests/all/cloudformation_codeconnections_provisioning.rs`). This suite
//! asserts admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: which of the two types the body
//! declares, the declared properties (the required ones alone, those plus the optional host
//! reference, VPC configuration and the types' own `Tags`), the template spelling (JSON and
//! YAML), how many resources one body declares, and whether the declaration stands beside a
//! resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_property_candidates, published_attribute_names,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The two type names under test, as a template declares them.
const CODECONNECTIONS_CONNECTION: &str = "AWS::CodeConnections::Connection";
const CODECONNECTIONS_HOST: &str = "AWS::CodeConnections::Host";

/// One row: a template body declaring one or both types, and the stack name it is submitted
/// under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: both types in one body, with every return value read back through
        // `Outputs`.
        Row {
            case: "a connection and a host in one body, with every return value read back",
            stack_name: "codeconnections-both-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Connection": {{"Type": "{CODECONNECTIONS_CONNECTION}",
                         "Properties": {{"ConnectionName": "my-connection",
                           "ProviderType": "GitHub"}}}},
                       "Host": {{"Type": "{CODECONNECTIONS_HOST}",
                         "Properties": {{"Name": "my-host",
                           "ProviderType": "GitHubEnterpriseServer",
                           "ProviderEndpoint": "https://my-host.example.com"}}}}}},
                     "Outputs": {{
                       "ConnectionRef": {{"Value": {{"Ref": "Connection"}}}},
                       "ConnectionArnAtt": {{"Value": {{"Fn::GetAtt": ["Connection", "ConnectionArn"]}}}},
                       "ConnectionStatusAtt": {{"Value": {{"Fn::GetAtt": ["Connection", "ConnectionStatus"]}}}},
                       "HostArn": {{"Value": {{"Ref": "Host"}}}},
                       "HostIdAtt": {{"Value": {{"Fn::GetAtt": ["Host", "HostId"]}}}},
                       "HostStatusAtt": {{"Value": {{"Fn::GetAtt": ["Host", "Status"]}}}}}}}}"#
            ),
        },
        // A connection installed ON a declared host, which is the optional property of its type,
        // with the host reference read through `Fn::GetAtt` rather than stated as a literal.
        Row {
            case: "a connection installed on a declared host",
            stack_name: "codeconnections-hosted-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Host": {{"Type": "{CODECONNECTIONS_HOST}",
                       "Properties": {{"Name": "enterprise-host",
                         "ProviderType": "GitHubEnterpriseServer",
                         "ProviderEndpoint": "https://enterprise.example.com",
                         "VpcConfiguration": {{"VpcId": "vpc-0123456789abcdef0",
                           "SubnetIds": ["subnet-0123456789abcdef0"],
                           "SecurityGroupIds": ["sg-0123456789abcdef0"]}}}}}},
                     "Connection": {{"Type": "{CODECONNECTIONS_CONNECTION}",
                       "Properties": {{"ConnectionName": "hosted-connection",
                         "HostArn": {{"Fn::GetAtt": ["Host", "HostArn"]}}}}}}}}}}"#
            ),
        },
        // The YAML spelling, with each type's own `Tags` and a short-form intrinsic.
        Row {
            case: "the YAML spelling, with each type's own Tags",
            stack_name: "codeconnections-yaml-admitted",
            template: format!(
                "\
Resources:
  Connection:
    Type: {CODECONNECTIONS_CONNECTION}
    Properties:
      ConnectionName: yaml-connection
      ProviderType: GitLab
      Tags:
        - Key: team
          Value: sre
  Host:
    Type: {CODECONNECTIONS_HOST}
    Properties:
      Name: yaml-host
      ProviderType: GitLabSelfManaged
      ProviderEndpoint: https://gitlab.example.com
      Tags:
        - Key: team
          Value: sre
Outputs:
  ConnectionArn:
    Value: !GetAtt Connection.ConnectionArn
  HostStatus:
    Value: !GetAtt Host.Status
"
            ),
        },
        // Two connections in one body, beside a resource of another type: the catalogue admits
        // every type a body declares or none of them.
        Row {
            case: "two connections beside a resource of another type",
            stack_name: "codeconnections-mixed-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{CODECONNECTIONS_CONNECTION}",
                       "Properties": {{"ConnectionName": "first", "ProviderType": "Bitbucket"}}}},
                     "Second": {{"Type": "{CODECONNECTIONS_CONNECTION}",
                       "Properties": {{"ConnectionName": "second", "ProviderType": "AzureDevOps"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "codeconnections-topic"}}}}}}}}"#
            ),
        },
        // A host whose `ProviderEndpoint` is no URL at all: still a type the catalogue carries,
        // so the body is ADMITTED here and the value is judged by the service that owns the
        // resource instead — the two questions are decided at different stages, and the type
        // catalogue answers only the first.
        Row {
            case: "a provider endpoint that is no URL, which is not a type refusal",
            stack_name: "codeconnections-bad-endpoint-admitted",
            template: format!(
                r#"{{"Resources": {{"Host": {{"Type": "{CODECONNECTIONS_HOST}",
                     "Properties": {{"Name": "bad-endpoint-host",
                       "ProviderType": "GitHubEnterpriseServer",
                       "ProviderEndpoint": "not-a-url"}}}}}}}}"#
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

/// Every operation that submits a template for deployment admits a body declaring either type,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_codeconnections_types() {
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
/// spelling of either still is not, and each type reports the identity and the return values its
/// own "Return values" section publishes.
#[test]
fn the_catalogue_publishes_both_types_and_what_each_returns() {
    // What each type publishes: the ARN AWS CodeConnections minted — which is its `Ref`, its own
    // ARN attribute and its primary identifier — beside the values only that service reports.
    let rows: [(&str, &str, &[&str], &str); 2] = [
        (
            CODECONNECTIONS_CONNECTION,
            "ConnectionName",
            &["ConnectionArn", "ConnectionStatus", "OwnerAccountId"],
            "ConnectionArn",
        ),
        (
            CODECONNECTIONS_HOST,
            "Name",
            &["HostArn", "HostId", "Status"],
            "HostArn",
        ),
    ];
    for (resource_type, name_property, attributes, identifier) in rows {
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "case {resource_type:?}: expected it in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
        // AWS CodeConnections MINTS the identifier: neither create takes one, and the ARN each
        // answers carries an id no name CloudFormation decides could be.
        assert!(
            identity_is_service_assigned(resource_type),
            "case {resource_type:?}: expected the identity to be the one the owning service \
             assigns, it is reported as computed from the declaration"
        );
        // ...and the name each create is made under is read off the type's own name property,
        // which the convention finds among its candidates: a connection's is the type's last
        // segment plus `Name` and a host's the plain `Name`, so neither needs an entry of its
        // own in the catalogue of unconventional name properties.
        assert!(
            name_property_candidates(resource_type)
                .iter()
                .any(|candidate| candidate == name_property),
            "case {resource_type:?}: expected {name_property:?} among the name properties the \
             convention reads, got {:?}",
            name_property_candidates(resource_type)
        );
        assert_eq!(
            published_attribute_names(resource_type),
            attributes,
            "case {resource_type:?}: expected the published return values {attributes:?}, got \
             {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            primary_identifier::properties(resource_type),
            vec![identifier.to_string()],
            "case {resource_type:?}: expected {identifier:?} to be the primary identifier, got \
             {:?}",
            primary_identifier::properties(resource_type)
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::CodeConnections::Connections",
        "AWS::CodeConnections::Hosts",
        "AWS::CodeConnections::RepositoryLink",
        "AWS::CodeConnection::Host",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
