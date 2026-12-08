// SPDX-License-Identifier: CC0-1.0

//! The grant an `AWS::Serverless::Connector` becomes, read back off the DEPLOYED stack ONE
//! resource at a time (`DescribeStackResource`).
//!
//! RULE under test: **the `AWS::Serverless-2016-10-31` transform expands a connector into the
//! grant the profile of its source/destination pair publishes — a customer managed policy
//! registered under the connector's own logical id followed by `Policy`, attached to the role
//! the source executes as, allowing exactly the actions the requested `Permissions` publish for
//! the destination's resource type over that destination's own ARN. That policy is a resource of
//! the transformed template, so the deployed stack HOLDS it: `DescribeStackResource` answers it
//! with its type, the physical id the owning service minted and the resource status the
//! deployment left it in. The connector's own logical id names a resource of no stack, as every
//! type the macro expands does not.**
//!
//! Why it matters: a client that deploys a SAM template relying on a connector to grant its
//! source access to a destination reads the grant back through `DescribeStackResource` to
//! discover and audit it. A stack that reports `CREATE_COMPLETE` while holding no resource at
//! the connector's generated logical id has deployed none of the declared permissions, and the
//! source is denied at runtime for a permission the template expressed.
//!
//! The rows differ along what the rule generalises over: the SOURCE type a connector runs from
//! (a function, a state machine), the DESTINATION type it grants on (a table, a bucket, a
//! topic) and how that destination is declared (a type the macro expands, a type
//! CloudFormation owns outright), the PERMISSIONS asked for (reading only, writing only, both),
//! and the connector's own logical id, which is what the generated policy's id is built from.
//!
//! `sam_connector_permissions.rs` is about which `Permissions` a pair publishes at all, and
//! reads one deployed grant through the LIST reader; this suite is about the generated resource
//! itself, through the reader that answers one resource by logical id.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::elbv2_resource_provisioning::poll_to_terminal;
use crate::iam_identity_resources::xml_policy_document;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, iam, member, router_with_engine, xml_text, xml_texts,
};

/// The macro the AWS Serverless Application Model is published as.
const TRANSFORM: &str = "AWS::Serverless-2016-10-31";

/// The type the grant a connector stands for is: a customer managed policy attached to the
/// role the source executes as.
const MANAGED_POLICY: &str = "AWS::IAM::ManagedPolicy";

/// The suffix AWS SAM gives the policy it generates for a connector, after the connector's own
/// logical id.
const POLICY_SUFFIX: &str = "Policy";

/// A SAM function declaration, whose role the macro generates under `<id>Role`.
const FUNCTION: &str = r#"{"Type": "AWS::Serverless::Function", "Properties": {
    "Handler": "index.handler", "Runtime": "python3.12",
    "InlineCode": "def handler(event, context):\n    return {}\n"}}"#;

/// A SAM state machine declaration, whose role the macro generates the same way.
const STATE_MACHINE: &str = r#"{"Type": "AWS::Serverless::StateMachine", "Properties": {
    "Definition": {"StartAt": "Done", "States": {"Done": {"Type": "Succeed"}}}}}"#;

/// One row: the connector a document declares, and the grant its profile publishes for it.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The logical id of the connector itself — what the generated policy's id is built from.
    connector: &'static str,
    /// The logical id of the resource the connector runs FROM, whose generated role the policy
    /// must be attached to.
    source: &'static str,
    /// The logical id of the resource the connector grants ON.
    destination: &'static str,
    /// The `Resources` section of the document, as a JSON fragment.
    resources: String,
    /// Actions the generated policy document must allow: the ones the requested permissions
    /// publish for the destination's type, as `src/state/sam/connector.rs`'s `TARGETS` table
    /// carries them from the AWS SAM connector reference.
    allowed: &'static [&'static str],
    /// Actions the document must NOT carry: those of an access category this connector did not
    /// ask for.
    withheld: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        // READING a table the macro itself generates, through a function's generated role.
        Row {
            case: "reading the table a simple-table declaration becomes",
            stack: "connector-policy-read-a-table",
            connector: "Connector",
            source: "Reader",
            destination: "Items",
            resources: format!(
                r#"{{
                    "Reader": {FUNCTION},
                    "Items": {{"Type": "AWS::Serverless::SimpleTable", "Properties": {{
                        "PrimaryKey": {{"Name": "id", "Type": "String"}}}}}},
                    "Connector": {{"Type": "AWS::Serverless::Connector", "Properties": {{
                        "Source": {{"Id": "Reader"}},
                        "Destination": {{"Id": "Items"}},
                        "Permissions": ["Read"]}}}}
                }}"#
            ),
            allowed: &["dynamodb:GetItem", "dynamodb:Query", "dynamodb:Scan"],
            withheld: &["dynamodb:PutItem", "dynamodb:DeleteItem"],
        },
        // WRITING a table declared as the type CloudFormation owns, from a STATE MACHINE's
        // generated role, under a connector logical id of its own.
        Row {
            case: "a state machine writing a table declared as the CloudFormation type",
            stack: "connector-policy-write-a-table",
            connector: "ItemWriter",
            source: "Flow",
            destination: "Table",
            resources: format!(
                r#"{{
                    "Flow": {STATE_MACHINE},
                    "Table": {{"Type": "AWS::DynamoDB::Table", "Properties": {{
                        "KeySchema": [{{"AttributeName": "id", "KeyType": "HASH"}}],
                        "AttributeDefinitions": [
                            {{"AttributeName": "id", "AttributeType": "S"}}],
                        "BillingMode": "PAY_PER_REQUEST"}}}},
                    "ItemWriter": {{"Type": "AWS::Serverless::Connector", "Properties": {{
                        "Source": {{"Id": "Flow"}},
                        "Destination": {{"Id": "Table"}},
                        "Permissions": ["Write"]}}}}
                }}"#
            ),
            allowed: &[
                "dynamodb:PutItem",
                "dynamodb:UpdateItem",
                "dynamodb:DeleteItem",
            ],
            withheld: &["dynamodb:GetItem", "dynamodb:Scan"],
        },
        // BOTH permissions on a destination of another type entirely.
        Row {
            case: "reading and writing a bucket",
            stack: "connector-policy-read-write-a-bucket",
            connector: "Objects",
            source: "Worker",
            destination: "Bucket",
            resources: format!(
                r#"{{
                    "Worker": {FUNCTION},
                    "Bucket": {{"Type": "AWS::S3::Bucket", "Properties": {{}}}},
                    "Objects": {{"Type": "AWS::Serverless::Connector", "Properties": {{
                        "Source": {{"Id": "Worker"}},
                        "Destination": {{"Id": "Bucket"}},
                        "Permissions": ["Read", "Write"]}}}}
                }}"#
            ),
            allowed: &[
                "s3:GetObject",
                "s3:ListBucket",
                "s3:PutObject",
                "s3:DeleteObject",
            ],
            withheld: &[],
        },
        // The one permission a write-only pair publishes, on a destination whose grant is a
        // single action.
        Row {
            case: "writing a topic whose pair publishes only writing",
            stack: "connector-policy-write-a-topic",
            connector: "Notifier",
            source: "Publisher",
            destination: "Topic",
            resources: format!(
                r#"{{
                    "Publisher": {FUNCTION},
                    "Topic": {{"Type": "AWS::SNS::Topic", "Properties": {{}}}},
                    "Notifier": {{"Type": "AWS::Serverless::Connector", "Properties": {{
                        "Source": {{"Id": "Publisher"}},
                        "Destination": {{"Id": "Topic"}},
                        "Permissions": ["Write"]}}}}
                }}"#
            ),
            allowed: &["sns:Publish"],
            withheld: &["sns:Subscribe", "sns:GetTopicAttributes"],
        },
    ]
}

/// `DescribeStackResource` for one logical id of one stack: the HTTP status and the XML body.
async fn describe_stack_resource(
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await
}

/// The `PhysicalResourceId` the stack reports for `logical_id`, read through the same one-resource
/// reader the rule is about.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = describe_stack_resource(router, stack, logical_id).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack must hold {logical_id:?}, got {code} {body}"
    );
    let physical = xml_text(&body, "PhysicalResourceId").unwrap_or_default();
    assert!(
        !physical.is_empty(),
        "case {case:?}: expected {logical_id:?} to carry a physical id, got {body}"
    );
    physical
}

/// The policy document IAM holds for the managed policy `arn`, decoded back to plain JSON.
async fn held_document(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (code, policy) = iam(router, "GetPolicy", &[("PolicyArn", arn)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected IAM to hold {arn:?}, got {code} {policy}"
    );
    let version = xml_text(&policy, "DefaultVersionId").unwrap_or_default();
    let (code, held) = iam(
        router,
        "GetPolicyVersion",
        &[("PolicyArn", arn), ("VersionId", &version)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetPolicyVersion({version:?}) to answer, got {code} {held}"
    );
    xml_policy_document(&held, "Document").unwrap_or_default()
}

/// Deploy one row's document and answer the router, the engine and the stack's own id.
async fn deployed(row: &Row) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, String) {
    let case = row.case;
    let (router, engine) = router_with_engine();
    let body = format!(
        r#"{{"AWSTemplateFormatVersion":"2010-09-09","Transform":"{TRANSFORM}","Resources":{}}}"#,
        row.resources
    );
    let (code, created) = create_stack(
        &router,
        row.stack,
        &body,
        &acknowledging_iam(&[member("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND")]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let stack_id = xml_text(&created, "StackId").unwrap_or_default();
    settle_the_store(&router, &engine).await;
    let described = poll_to_terminal(&router, case, row.stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: the connector's grant must deploy, got {described}"
    );
    (router, engine, stack_id)
}

#[tokio::test]
async fn a_connectors_generated_policy_is_a_resource_of_the_deployed_stack() {
    for row in rows() {
        let case = row.case;
        let (router, _engine, stack_id) = deployed(&row).await;
        let policy_id = format!("{}{POLICY_SUFFIX}", row.connector);

        // The generated grant is a resource the stack holds, under the connector's own logical
        // id followed by the published suffix.
        let (code, detail) = describe_stack_resource(&router, row.stack, &policy_id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the stack must hold {policy_id:?}, got {code} {detail}"
        );
        assert_eq!(
            xml_text(&detail, "LogicalResourceId").as_deref(),
            Some(policy_id.as_str()),
            "case {case:?}: expected the grant reported under {policy_id:?}, got {detail}"
        );
        assert_eq!(
            xml_text(&detail, "ResourceType").as_deref(),
            Some(MANAGED_POLICY),
            "case {case:?}: expected the grant to be a managed policy, got {detail}"
        );
        assert_eq!(
            xml_text(&detail, "ResourceStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the grant created, got {detail}"
        );
        let policy_arn = xml_text(&detail, "PhysicalResourceId").unwrap_or_default();
        assert!(
            !policy_arn.is_empty(),
            "case {case:?}: expected the grant to carry a physical id, got {detail}"
        );

        // IAM holds that policy, and what it holds allows the actions the requested permissions
        // publish for the destination's type — and none of another category — over the
        // destination the connector names.
        let document = held_document(&router, case, &policy_arn).await;
        let destination = physical_id(&router, case, row.stack, row.destination).await;
        assert!(
            document.contains(&destination),
            "case {case:?}: expected the grant taken on {destination:?}, got {document:?}"
        );
        for action in row.allowed {
            assert!(
                document.contains(action),
                "case {case:?}: expected the grant to allow {action:?}, got {document:?}"
            );
        }
        for action in row.withheld {
            assert!(
                !document.contains(action),
                "case {case:?}: expected the grant to withhold {action:?}, got {document:?}"
            );
        }

        // ...and it is attached in IAM to the role the connector's source executes as, which is
        // what makes the connector a grant at all.
        let role = physical_id(&router, case, row.stack, &format!("{}Role", row.source)).await;
        let (code, attached) =
            iam(&router, "ListAttachedRolePolicies", &[("RoleName", &role)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected ListAttachedRolePolicies({role:?}) to answer, got {code} \
             {attached}"
        );
        assert!(
            xml_texts(&attached, "PolicyArn").contains(&policy_arn),
            "case {case:?}: expected {policy_arn:?} attached to {role:?}, got {attached}"
        );

        // The connector is the macro's INPUT, so its own logical id is a resource of no stack:
        // that read is refused in the words CloudFormation refuses a logical id the stack has
        // not deployed.
        let (code, refused) = describe_stack_resource(&router, &stack_id, row.connector).await;
        assert_eq!(
            code, 400,
            "case {case:?}: expected the connector itself to be no resource, got {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message").unwrap_or_default(),
            format!(
                "Resource {} does not exist for stack {stack_id}",
                row.connector
            ),
            "case {case:?}: expected the absent-resource refusal, got {refused}"
        );
    }
}
