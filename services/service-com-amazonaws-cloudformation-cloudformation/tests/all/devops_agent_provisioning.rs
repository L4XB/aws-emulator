// SPDX-License-Identifier: CC0-1.0

//! A stack that declares an `AWS::DevOpsAgent::AgentSpace`, an `AWS::DevOpsAgent::Association`
//! or an `AWS::DevOpsAgent::PrivateConnection` deploys: each resource is created in the Amazon
//! Web Services DevOps Agent control plane's own store, the stack publishes the identity that
//! service answered, deleting the stack takes the resource away — and an association whose
//! assumable role that service will not assume fails the resource with that service's own
//! refusal and rolls the stack back.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and what that service refuses is a FAILED RESOURCE
//! rather than a template-format error.** This suite is the PROVISIONING half of that rule, so
//! it mounts the DevOps Agent control plane and IAM beside CloudFormation on a router of its OWN
//! — the shared harness leaves the first out, and the router's own cross-service test binary is
//! at the link bound this project holds it to.
//!
//! The rows differ along what the rule generalises over: which of the three types the stack
//! declares, which of each type's properties the declaration states (a name alone against a
//! description, a locale and the type's own `Tags`; a service-managed connection configuration
//! stating every member against one stating only what its mode requires), which published return
//! value an output reads (`Ref`, `Fn::GetAtt Arn`, `Fn::GetAtt Status`,
//! `Fn::GetAtt AssociationId`) and the trust document in force on the role an association names.
//!
//! Nothing here waits a fixed time: a private connection's creation and deletion and a stack's
//! transition are all clock-owed, so every wait polls the condition until it holds or a generous
//! deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    create_stack, failed_resource_reason, member, settled_stack, stack_event_reasons, xml_text,
    REGION,
};
use crate::stack_lifecycle::output_value;

/// How long a clock-owed transition is waited for before the wait is a failure: generously more
/// than the spans a connection owes, so a loaded host still reaches the condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The signing name the DevOps Agent control plane publishes, which is also its ARN namespace
/// and its endpoint prefix (`sigv4Name`, `awsService.arnNamespace`, `endpointPrefix`:
/// `aidevops`).
const AIDEVOPS: &str = "aidevops";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for types AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The three resource types under test.
const AGENT_SPACE_TYPE: &str = "AWS::DevOpsAgent::AgentSpace";
const ASSOCIATION_TYPE: &str = "AWS::DevOpsAgent::Association";
const PRIVATE_CONNECTION_TYPE: &str = "AWS::DevOpsAgent::PrivateConnection";

/// That service's own service principal, the one a role it assumes has to trust
/// (`SourceAwsConfiguration$assumableRoleArn` names it).
const SERVICE_PRINCIPAL: &str = "aidevops.amazonaws.com";

/// An account that is NOT the one this emulator serves, which a trust policy's
/// `aws:SourceAccount` condition narrowed to it withholds the assume from.
const OTHER_ACCOUNT: &str = "111122223333";

/// The `ValidationStatus` that service reports an association it validated in, and the
/// `PrivateConnectionStatus` a connection settles at.
const STATUS_VALID: &str = "valid";
const CONNECTION_ACTIVE: &str = "ACTIVE";

/// The `PrivateConnectionType` a service-managed connection is reported as.
const SERVICE_MANAGED: &str = "SERVICE_MANAGED";

/// The `HandlerErrorCode` class the association's provider reports a refusal of that service
/// under, and the opener its own wording puts that refusal's message in.
const GENERAL_SERVICE_EXCEPTION: &str = "HandlerErrorCode: GeneralServiceException";
const OPERATION_FAILURE_OPENER: &str = "Error occurred during operation 'AWS::DevOpsAgent::Association:";

/// The fixed text that service's refusal of a role it could not assume carries, whose one
/// variable part is the session the verification was attempted under.
const INVALID_STS_ROLE: &str = "Invalid STS role configuration for session";

/// Which kind of resource one row of the deploy table declares, so the read-back is the one
/// that service serves for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    AgentSpace,
    PrivateConnection,
}

/// CloudFormation, the service that OWNS the declared types, and IAM — which holds the roles an
/// association's configuration names — on ONE engine as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// Call one DevOps Agent control-plane operation over its own restJson1 wire, on the method and
/// URI its `@http` binding names, signed for the name its model declares.
async fn devops_agent(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = match &body {
        Some(document) => bytes::Bytes::from(document.to_string()),
        None => bytes::Bytes::new(),
    };
    let host = format!("{AIDEVOPS}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{AIDEVOPS}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(payload)
        .expect("a well-formed DevOps Agent control-plane request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `GetAgentSpace` for one `agentSpaceId`.
async fn get_agent_space(router: &MultiServiceRouter, agent_space_id: &str) -> (u16, Value) {
    devops_agent(router, "GET", &format!("/v1/agentspaces/{agent_space_id}"), None).await
}

/// The `agentSpaceId`s `ListAgentSpaces` reports for this account.
async fn listed_agent_spaces(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, answered) =
        devops_agent(router, "POST", "/v1/agentspaces/list", Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListAgentSpaces, got {status} with {answered}"
    );
    answered["agentSpaces"]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .filter_map(|space| space["agentSpaceId"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `DescribePrivateConnection` for one name.
async fn describe_connection(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    devops_agent(
        router,
        "GET",
        &format!("/v1/private-connections/{name}"),
        None,
    )
    .await
}

/// The names `ListPrivateConnections` reports for this account.
async fn listed_connections(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, answered) = devops_agent(router, "GET", "/v1/private-connections", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListPrivateConnections, got {status} with \
         {answered}"
    );
    answered["privateConnections"]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .filter_map(|connection| connection["name"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The associations `ListAssociations` reports for one agent space.
async fn listed_associations(
    router: &MultiServiceRouter,
    case: &str,
    agent_space_id: &str,
) -> Vec<Value> {
    let (status, answered) = devops_agent(
        router,
        "POST",
        &format!("/v1/agentspaces/{agent_space_id}/associations/list"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListAssociations, got {status} with {answered}"
    );
    answered["associations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The tag set that service's own tag plane reports for one resource ARN.
async fn listed_tags(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> Value {
    let encoded = resource_arn.replace(':', "%3A").replace('/', "%2F");
    let (status, answered) = devops_agent(router, "GET", &format!("/tags/{encoded}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListTagsForResource on {resource_arn}, got \
         {status} with {answered}"
    );
    answered["tags"].clone()
}

/// Look again until `look` reports the condition holds or [`SETTLE_DEADLINE`] passes, panicking
/// with `case` and whatever the last look saw.
///
/// What is being waited for is a CONDITION the clock makes true, never an elapsed time, so
/// nothing here sleeps for a span and then asserts.
async fn poll_until<F, Fut>(case: &str, waiting_for: &str, mut look: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = (bool, String)>,
{
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (held, seen) = look().await;
        if held {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: timed out waiting for {waiting_for}; last saw {seen}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The stack-level tag every deploy here carries, which CloudFormation propagates to every
/// taggable resource it creates.
const STACK_TAG: (&str, &str) = ("sim2real", "devops-agent");

/// Create a stack carrying the stack-level tag and whatever capabilities the row needs, then
/// wait for it to settle and answer the `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
    capabilities: &[&str],
) -> String {
    let mut extra = vec![
        member("Tags.member.1.Key", STACK_TAG.0),
        member("Tags.member.1.Value", STACK_TAG.1),
    ];
    for (index, capability) in capabilities.iter().enumerate() {
        extra.push(member(
            &format!("Capabilities.member.{}", index + 1),
            capability,
        ));
    }
    let (status, body) = create_stack(router, stack_name, template, &extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — the DevOps Agent types are types a \
         template may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected every declared type to be recognised, got {body}"
    );
    settled_stack(case, router, REGION, stack_name).await
}

/// Assert the stack rested in `CREATE_COMPLETE`, naming — for a create that did NOT — the
/// failure reasons the owning service's own refusal was reported on the resource with.
async fn assert_create_completed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    body: &str,
) {
    let status = xml_text(body, "StackStatus").unwrap_or_default();
    if status == "CREATE_COMPLETE" {
        return;
    }
    let reasons = stack_event_reasons(router, REGION, stack_name).await;
    panic!("case {case:?}: expected the create to complete, got {status:?} with {reasons:?}");
}

/// Delete `stack_name` through CloudFormation's own `DeleteStack`.
async fn delete_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) {
    let (status, deleted) = crate::harness::call(
        router,
        "DeleteStack",
        &[member("StackName", stack_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
}

/// One row of the deploy table: a taggable resource of one of the two types a stack can declare
/// on its own.
struct Row {
    case: &'static str,
    kind: Kind,
    stack_name: &'static str,
    /// The logical id the declaration gives the resource, which CloudFormation records on it.
    logical_id: &'static str,
    /// The `Name` the declaration states, which for a connection is also its identity.
    declared_name: &'static str,
    template: String,
    /// The members that service must report for the resource, beside its identity.
    reported: Vec<(&'static str, &'static str)>,
}

fn rows() -> Vec<Row> {
    vec![
        // An agent space stating every property its type carries, with every published return
        // value read back through `Outputs`.
        Row {
            case: "an agent space with a description, a locale and its own tags",
            kind: Kind::AgentSpace,
            stack_name: "devopsagent-space",
            logical_id: "Space",
            declared_name: "deployed space",
            reported: vec![
                ("name", "deployed space"),
                ("description", "the space a stack deployed"),
                ("locale", "en-US"),
            ],
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Space": {
                        "Type": AGENT_SPACE_TYPE,
                        "Properties": {
                            "Name": "deployed space",
                            "Description": "the space a stack deployed",
                            "Locale": "en-US",
                            "Tags": [{ "Key": "team", "Value": "platform" }]
                        }
                    }
                },
                "Outputs": {
                    "Identity": { "Value": { "Ref": "Space" } },
                    "Arn": { "Value": { "Fn::GetAtt": ["Space", "Arn"] } },
                    "AgentSpaceId": { "Value": { "Fn::GetAtt": ["Space", "AgentSpaceId"] } }
                }
            })
            .to_string(),
        },
        // An agent space stating only the one property its type requires, in the YAML spelling
        // with the short-form intrinsic tags.
        Row {
            case: "an agent space named and nothing else, in YAML",
            kind: Kind::AgentSpace,
            stack_name: "devopsagent-space-bare",
            logical_id: "Space",
            declared_name: "bare-space",
            reported: vec![("name", "bare-space")],
            template: format!(
                "\
Resources:
  Space:
    Type: {AGENT_SPACE_TYPE}
    Properties:
      Name: bare-space
Outputs:
  Identity:
    Value: !Ref Space
  Arn:
    Value: !GetAtt Space.Arn
"
            ),
        },
        // A service-managed private connection stating every member of its mode, including the
        // port ranges and the DNS resolution the gateway is built for.
        Row {
            case: "a service-managed private connection stating every member of its mode",
            kind: Kind::PrivateConnection,
            stack_name: "devopsagent-connection",
            logical_id: "Connection",
            declared_name: "deployed-connection",
            reported: vec![
                ("type", SERVICE_MANAGED),
                ("hostAddress", "10.98.1.200"),
                ("vpcId", "vpc-0123456789abcdef0"),
                ("status", CONNECTION_ACTIVE),
                ("dnsResolution", "IN_VPC"),
            ],
            template: json!({
                "Resources": {
                    "Connection": {
                        "Type": PRIVATE_CONNECTION_TYPE,
                        "Properties": {
                            "Name": "deployed-connection",
                            "ConnectionConfiguration": {
                                "ServiceManaged": {
                                    "HostAddress": "10.98.1.200",
                                    "VpcId": "vpc-0123456789abcdef0",
                                    "SubnetIds": ["subnet-0123456789abcdef0"],
                                    "SecurityGroupIds": ["sg-0123456789abcdef0"],
                                    "PortRanges": ["443"],
                                    "DnsResolution": "IN_VPC"
                                }
                            },
                            "Tags": [{ "Key": "team", "Value": "platform" }]
                        }
                    }
                },
                "Outputs": {
                    "Identity": { "Value": { "Ref": "Connection" } },
                    "Arn": { "Value": { "Fn::GetAtt": ["Connection", "Arn"] } },
                    "Status": { "Value": { "Fn::GetAtt": ["Connection", "Status"] } },
                    "Type": { "Value": { "Fn::GetAtt": ["Connection", "Type"] } }
                }
            })
            .to_string(),
        },
        // A service-managed connection stating only what its mode requires, so the DNS
        // resolution it is reported in is the documented default.
        Row {
            case: "a service-managed private connection stating only its required members",
            kind: Kind::PrivateConnection,
            stack_name: "devopsagent-connection-bare",
            logical_id: "Connection",
            declared_name: "bare-connection",
            reported: vec![
                ("type", SERVICE_MANAGED),
                ("hostAddress", "db.internal.example"),
                ("vpcId", "vpc-0abc1234"),
                ("status", CONNECTION_ACTIVE),
                ("dnsResolution", "PUBLIC"),
            ],
            template: json!({
                "Resources": {
                    "Connection": {
                        "Type": PRIVATE_CONNECTION_TYPE,
                        "Properties": {
                            "Name": "bare-connection",
                            "ConnectionConfiguration": {
                                "ServiceManaged": {
                                    "HostAddress": "db.internal.example",
                                    "VpcId": "vpc-0abc1234",
                                    "SubnetIds": ["subnet-00001111222233334"]
                                }
                            }
                        }
                    }
                },
                "Outputs": {
                    "Identity": { "Value": { "Ref": "Connection" } },
                    "Arn": { "Value": { "Fn::GetAtt": ["Connection", "Arn"] } }
                }
            })
            .to_string(),
        },
    ]
}

#[tokio::test]
async fn a_deployed_stack_publishes_what_the_devops_agent_control_plane_created() {
    for row in rows() {
        let router = emulator();
        let case = row.case;
        let body = create_and_settle(&router, case, row.stack_name, &row.template, &[]).await;
        assert_create_completed(&router, case, row.stack_name, &body).await;

        // What `Ref` resolved to is the identity that service answered for the resource, and it
        // resolves THERE: the control plane's own read answers the resource the template
        // declared.
        let identity = output_value(&body, "Identity")
            .unwrap_or_else(|| panic!("case {case:?}: no Identity output in {body}"));
        let (status, reported) = match row.kind {
            Kind::AgentSpace => {
                let (status, answered) = get_agent_space(&router, &identity).await;
                (status, answered["agentSpace"].clone())
            }
            Kind::PrivateConnection => describe_connection(&router, &identity).await,
        };
        assert_eq!(
            status, 200,
            "case {case:?}: expected the DevOps Agent control plane to resolve the published \
             identity {identity:?}, got {status} with {reported}"
        );
        for (member, expected) in &row.reported {
            assert_eq!(
                reported[*member].as_str(),
                Some(*expected),
                "case {case:?}: expected the resource the template declared to report {member} \
                 {expected:?}, got {reported}"
            );
        }

        // A connection is identified by the NAME its declaration states; a space by the id that
        // service minted, which is no name a template wrote.
        match row.kind {
            Kind::PrivateConnection => {
                assert_eq!(
                    identity, row.declared_name,
                    "case {case:?}: expected Ref to return the declared name"
                );
                assert!(
                    listed_connections(&router, case).await.contains(&identity),
                    "case {case:?}: expected ListPrivateConnections to report the connection the \
                     stack created"
                );
            }
            Kind::AgentSpace => {
                assert_ne!(
                    identity, row.declared_name,
                    "case {case:?}: expected Ref to return the agentSpaceId that service minted \
                     rather than the declared name"
                );
                assert!(
                    listed_agent_spaces(&router, case).await.contains(&identity),
                    "case {case:?}: expected ListAgentSpaces to report the space the stack created"
                );
                if let Some(published) = output_value(&body, "AgentSpaceId") {
                    assert_eq!(
                        published, identity,
                        "case {case:?}: expected the published AgentSpaceId to be the identity \
                         Ref returns"
                    );
                }
            }
        }

        // The ARN the stack published is the one that service's own tag plane resolves, and the
        // tags on it are the declaration's own beside the stack-level tag CloudFormation
        // propagates and the three `aws:cloudformation:*` records it keeps about the resource.
        let arn = output_value(&body, "Arn")
            .unwrap_or_else(|| panic!("case {case:?}: no Arn output in {body}"));
        let tags = listed_tags(&router, case, &arn).await;
        assert_eq!(
            tags[STACK_TAG.0].as_str(),
            Some(STACK_TAG.1),
            "case {case:?}: expected the stack-level tag on {arn}, got {tags}"
        );
        if row.template.contains("\"team\"") {
            assert_eq!(
                tags["team"].as_str(),
                Some("platform"),
                "case {case:?}: expected the declaration's own tag on {arn}, got {tags}"
            );
        }
        // CloudFormation records the stack and the resource's place in it ON the resource, and
        // the stack id it records is the one `CreateStack` answered.
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        for (key, expected) in [
            ("aws:cloudformation:stack-id", stack_id.as_str()),
            ("aws:cloudformation:stack-name", row.stack_name),
            ("aws:cloudformation:logical-id", row.logical_id),
        ] {
            assert_eq!(
                tags[key].as_str(),
                Some(expected),
                "case {case:?}: expected {key} {expected:?} on {arn}, got {tags}"
            );
        }

        if let Some(published) = output_value(&body, "Status") {
            assert_eq!(
                published, CONNECTION_ACTIVE,
                "case {case:?}: expected the published Status to be the one the resource settled \
                 at"
            );
        }
        if let Some(published) = output_value(&body, "Type") {
            assert_eq!(
                published, SERVICE_MANAGED,
                "case {case:?}: expected the published Type to be the one the declared mode put \
                 the connection in"
            );
        }

        // Deleting the stack takes the resource away in that service itself.
        delete_stack(&router, case, row.stack_name).await;
        poll_until(case, "the control plane to let the resource go", || async {
            let (status, answered) = match row.kind {
                Kind::AgentSpace => get_agent_space(&router, &identity).await,
                Kind::PrivateConnection => describe_connection(&router, &identity).await,
            };
            (status == 404, format!("HTTP {status} with {answered}"))
        })
        .await;
    }
}

/// A trust policy that lets this service make the assume an association's role is taken under,
/// under `condition` (`Value::Null` for a document with none).
fn trust_policy(condition: Value) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": { "Service": SERVICE_PRINCIPAL },
        "Action": "sts:AssumeRole"
    });
    if !condition.is_null() {
        statement["Condition"] = condition;
    }
    json!({ "Version": "2012-10-17", "Statement": [statement] })
}

/// A stack declaring an agent space, the role an association is operated under and the
/// association itself — the shape the recorded deployment of this family takes.
fn association_template(role_name: &str, trust: Value) -> String {
    json!({
        "Resources": {
            "Space": {
                "Type": AGENT_SPACE_TYPE,
                "Properties": { "Name": "association-space" }
            },
            "AssocRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": role_name,
                    "AssumeRolePolicyDocument": trust
                }
            },
            "Association": {
                "Type": ASSOCIATION_TYPE,
                "Properties": {
                    "AgentSpaceId": { "Ref": "Space" },
                    "ServiceId": "aws",
                    "Configuration": {
                        "Aws": {
                            "AccountId": { "Ref": "AWS::AccountId" },
                            "AccountType": "monitor",
                            "AssumableRoleArn": { "Fn::GetAtt": "AssocRole.Arn" }
                        }
                    }
                }
            }
        },
        "Outputs": {
            "SpaceId": { "Value": { "Ref": "Space" } },
            "AssociationId": {
                "Value": { "Fn::GetAtt": ["Association", "AssociationId"] }
            }
        }
    })
    .to_string()
}

#[tokio::test]
async fn a_deployed_association_is_reported_by_the_control_plane_as_one_it_validated() {
    let router = emulator();
    let case = "an association whose assumable role trusts this service";
    let stack_name = "devopsagent-association";
    let template = association_template("devopsagent-assoc-role", trust_policy(Value::Null));
    let body = create_and_settle(
        &router,
        case,
        stack_name,
        &template,
        &["CAPABILITY_NAMED_IAM"],
    )
    .await;
    assert_create_completed(&router, case, stack_name, &body).await;

    let agent_space_id = output_value(&body, "SpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: no SpaceId output in {body}"));
    let association_id = output_value(&body, "AssociationId")
        .unwrap_or_else(|| panic!("case {case:?}: no AssociationId output in {body}"));

    // The association resolves in the space the declaration named it in, under the service id
    // the declaration stated, in the status that service reports a validated one in.
    let listed = listed_associations(&router, case, &agent_space_id).await;
    let reported: Vec<(Option<&str>, Option<&str>, Option<&str>)> = listed
        .iter()
        .map(|association| {
            (
                association["associationId"].as_str(),
                association["serviceId"].as_str(),
                association["status"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        reported,
        vec![(
            Some(association_id.as_str()),
            Some("aws"),
            Some(STATUS_VALID)
        )],
        "case {case:?}: expected ListAssociations to report exactly the association the stack \
         created, got {listed:?}"
    );

    // Deleting the stack takes the association and the space it was in away.
    delete_stack(&router, case, stack_name).await;
    poll_until(case, "the control plane to let the space go", || async {
        let (status, answered) = get_agent_space(&router, &agent_space_id).await;
        (status == 404, format!("HTTP {status} with {answered}"))
    })
    .await;
}

#[tokio::test]
async fn an_association_naming_a_role_that_service_will_not_assume_rolls_the_stack_back() {
    // The trust documents that all WITHHOLD the assume this service makes for a space of THIS
    // account, differing along what the rule generalises over: the condition that narrows the
    // grant to another account (with the action stated as a scalar and as the one-element list a
    // document may also spell it), the principal it is granted to, and an explicit deny beside an
    // allow. Each must fail the resource with the owning service's own refusal, never a
    // template-format error.
    let documents: &[(&str, &str, &str, Value)] = &[
        (
            "a condition narrowed to another account",
            "devopsagent-untrusted-role",
            "devopsagent-association-untrusted",
            trust_policy(json!({"StringEquals": {"aws:SourceAccount": OTHER_ACCOUNT}})),
        ),
        (
            "the same condition, with every value as the one-element list a document may spell",
            "devopsagent-untrusted-list-role",
            "devopsagent-association-untrusted-list",
            json!({"Version": "2012-10-17", "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": [SERVICE_PRINCIPAL]},
                "Action": ["sts:AssumeRole"],
                "Condition": {"StringEquals": {"aws:SourceAccount": [OTHER_ACCOUNT]}}
            }]}),
        ),
        (
            "a grant to another service principal",
            "devopsagent-other-principal-role",
            "devopsagent-association-other-principal",
            json!({"Version": "2012-10-17", "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": "lambda.amazonaws.com"},
                "Action": "sts:AssumeRole"
            }]}),
        ),
        (
            "an explicit deny beside the allow",
            "devopsagent-denied-role",
            "devopsagent-association-denied",
            json!({"Version": "2012-10-17", "Statement": [
                {
                    "Effect": "Allow",
                    "Principal": {"Service": SERVICE_PRINCIPAL},
                    "Action": "sts:AssumeRole"
                },
                {
                    "Effect": "Deny",
                    "Principal": {"Service": SERVICE_PRINCIPAL},
                    "Action": "sts:AssumeRole"
                }
            ]}),
        ),
    ];

    for (case, role_name, stack_name, trust) in documents {
        let router = emulator();
        let template = association_template(role_name, trust.clone());
        let body = create_and_settle(
            &router,
            case,
            stack_name,
            &template,
            &["CAPABILITY_NAMED_IAM"],
        )
        .await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the failed create to be rolled back rather than publish an \
             identity that service never answered, got {body}"
        );
        assert!(
            output_value(&body, "AssociationId").is_none(),
            "case {case:?}: expected no output for a resource nothing created, got {body}"
        );

        let reasons = stack_event_reasons(&router, REGION, stack_name).await;
        assert!(
            reasons
                .iter()
                .all(|reason| !reason.contains(UNRECOGNIZED_TYPES)),
            "case {case:?}: expected no template-format error for types AWS publishes, got \
             {reasons:?}"
        );
        // The association itself is the resource that failed, so the stack records a
        // `CREATE_FAILED` event for ITS logical id — which is where a client reading a
        // rolled-back deployment finds out which resource failed and why. The event names the
        // TYPE it failed for too, so a client triaging the rollback reads both off one row.
        let (status, events) = crate::harness::call(
            &router,
            "DescribeStackEvents",
            &[member("StackName", stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with {events}"
        );
        let failed: Vec<String> = crate::harness::xml_blocks(&events, "member")
            .into_iter()
            .filter(|entry| {
                xml_text(entry, "LogicalResourceId").as_deref() == Some("Association")
                    && xml_text(entry, "ResourceStatus").as_deref() == Some("CREATE_FAILED")
            })
            .collect();
        assert_eq!(
            failed.len(),
            1,
            "case {case:?}: expected exactly one CREATE_FAILED event for the association, got \
             {failed:?} out of {events}"
        );
        assert_eq!(
            xml_text(&failed[0], "ResourceType").as_deref(),
            Some(ASSOCIATION_TYPE),
            "case {case:?}: expected the failed event to name the type it failed for, got {:?}",
            failed[0]
        );
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            stack_name,
            "Association",
            "CREATE_FAILED",
        )
        .await;
        // The provider reports the call it made as an operation that failed, quoting the type it
        // manages and that service's own sentence, under the class for a service that failed.
        for expected in [
            OPERATION_FAILURE_OPENER,
            INVALID_STS_ROLE,
            "(Service: DevOpsAgent, Status Code: 400",
            GENERAL_SERVICE_EXCEPTION,
        ] {
            assert!(
                reason.contains(expected),
                "case {case:?}: expected the association's own provider wording of that service's \
                 refusal to carry {expected:?}, got {reason:?}"
            );
        }

        // And the rollback left no agent space behind: the space the stack created on the way is
        // gone with it.
        poll_until(case, "the control plane to hold no agent space", || async {
            let spaces = listed_agent_spaces(&router, case).await;
            (spaces.is_empty(), format!("{spaces:?}"))
        })
        .await;
    }
}
