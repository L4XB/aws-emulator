// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation stack PUBLISHES for an Amazon VPC Lattice resource, across the three
//! services that own the halves of it: CloudFormation reads the template and makes the calls,
//! Amazon EC2 holds the VPC, subnet and security group the gateway is opened in, and VPC
//! Lattice holds the service network, the resource gateway, the resource configuration and the
//! two associations.
//!
//! This suite needs more than one service by construction: the values under test are the ones
//! VPC Lattice itself fills in — the identifiers it mints, the instants it records and the
//! status it reports — so no single-service test can assert that what the stack publishes is
//! what that service's own read answers.
//!
//! The RULES asserted over the tables below:
//!
//! 1. A resource is reported created only once the service that owns it reports it in the
//!    status it SERVES in. Every one of the four resource-access creates answers the resource
//!    `CREATE_IN_PROGRESS`, so a stack that reports `CREATE_COMPLETE` has every one of them
//!    `ACTIVE` in VPC Lattice's own reads.
//! 2. A type publishes exactly the `Fn::GetAtt` return values its own resource type declares
//!    as read-only, and each published value is the one the owning service's own read answers
//!    for the resource — the ARN it minted, the id inside it, the instant it recorded and the
//!    status it reports — with `Ref` returning the type's primary identifier, its ARN. The
//!    rows span the class the rule generalises over: five types, and per type each kind of
//!    published value (a minted ARN, a minted id, an instant of that service's clock, a
//!    lifecycle status).
//! 3. A read the TYPE publishes no such attribute for can never resolve, whatever the
//!    resources do, so the deployment carrying it does not deploy — which is what keeps rule 2
//!    from being satisfied by publishing every name a template happens to ask for.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{blocks_of, elements, form_encode, opt_element, outputs_of};

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The VPC block, the subnet block and the address the declared resource configuration names
/// inside it.
const VPC_CIDR: &str = "10.122.0.0/16";
const SUBNET_CIDR: &str = "10.122.0.0/24";
const RESOURCE_ADDRESS: &str = "10.122.1.50";

/// How long a poll waits between reads of a stack, and how many reads it makes: generous
/// enough for every clock-owed span of the deploy to come due on a loaded host, with the loop
/// stopping as soon as the stack reports a terminal status.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const POLL_ATTEMPTS: usize = 1_200;

/// The status Amazon VPC Lattice reports every resource of this estate as serving in, from
/// each of their status enums
/// (`smithy_query(query="shape",shape="ResourceGatewayStatus,ResourceConfigurationStatus,ServiceNetworkResourceAssociationStatus,ServiceNetworkVpcAssociationStatus")`).
const ACTIVE: &str = "ACTIVE";

/// The stack status a deployment that carried through reports, and the one a deployment that
/// could not be carried through settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// What one `restJson1` call answered.
struct Answered {
    status: u16,
    body: Value,
}

/// One declared resource of the estate: its logical id, the collection VPC Lattice addresses
/// its resources under, and the `(attribute, member)` pairs its type publishes — the attribute
/// a template reads, and the member that service's own read answers it in.
///
/// SOURCE for each pair: the type's own "Return values" section against
/// `smithy_query(query="operation",operation="GetServiceNetwork,GetResourceGateway,GetResourceConfiguration,GetServiceNetworkResourceAssociation,GetServiceNetworkVpcAssociation")`.
struct Declared {
    logical_id: &'static str,
    collection: &'static str,
    published: &'static [(&'static str, &'static str)],
}

/// Every resource of the estate, with what each one publishes. `Ref` returns each type's
/// primary identifier — its ARN — for all five.
const DECLARED: &[Declared] = &[
    Declared {
        logical_id: "ServiceNetwork",
        collection: "/servicenetworks",
        published: &[
            ("Arn", "arn"),
            ("CreatedAt", "createdAt"),
            ("Id", "id"),
            ("LastUpdatedAt", "lastUpdatedAt"),
        ],
    },
    Declared {
        logical_id: "ResourceGateway",
        collection: "/resourcegateways",
        published: &[("Arn", "arn"), ("Id", "id")],
    },
    Declared {
        logical_id: "ResourceConfiguration",
        collection: "/resourceconfigurations",
        published: &[("Arn", "arn"), ("Id", "id")],
    },
    Declared {
        logical_id: "ResourceAssociation",
        collection: "/servicenetworkresourceassociations",
        published: &[("Arn", "arn"), ("Id", "id")],
    },
    Declared {
        logical_id: "VpcAssociation",
        collection: "/servicenetworkvpcassociations",
        published: &[
            ("Arn", "arn"),
            ("CreatedAt", "createdAt"),
            ("Id", "id"),
            ("Status", "status"),
        ],
    },
];

/// CloudFormation, Amazon EC2 and VPC Lattice over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them: the stack's resources are created where a client
/// creates them, and each owning service serves its own reads.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_vpclattice_mercurycontrolplane::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
/// request and what names the Region its ARNs carry. The signature is never checked here.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDROUTERTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One form-encoded call on a query wire, as its HTTP status and body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One CloudFormation call over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "cloudformation", "2010-05-15", action, members).await
}

/// One VPC Lattice read over its `restJson1` wire.
async fn lattice(router: &MultiServiceRouter, uri: &str) -> Answered {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("vpc-lattice.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("vpc-lattice"))
        .body(Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    Answered { status, body }
}

/// An ARN used as an `@httpLabel`, encoded the way an AWS SDK encodes a non-greedy label.
fn as_label(value: &str) -> String {
    value.replace('/', "%2F")
}

/// One JSON scalar as the text a stack publishes it as, which is the one spelling each of the
/// three scalars has; a member the read does not answer contributes nothing.
fn scalar_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// The first Availability Zone Amazon EC2 reports for the Region, which the declared subnet is
/// placed in rather than a zone name written here.
async fn first_zone(router: &MultiServiceRouter) -> String {
    let (status, body) = query(router, "ec2", "2016-11-15", "DescribeAvailabilityZones", &[]).await;
    assert_eq!(
        status, 200,
        "expected 200 from DescribeAvailabilityZones, got {status} / {body}"
    );
    elements(&body, "zoneName")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("expected at least one Availability Zone, got {body}"))
}

/// What the stack's own events say about every resource that failed, for a case that did not
/// reach the status it was asserted to.
async fn failures(router: &MultiServiceRouter, stack: &str) -> String {
    let (_, events) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    blocks_of(&events, "member")
        .into_iter()
        .filter(|member| member.contains("_FAILED"))
        .map(|member| {
            format!(
                "{:?} {:?} {:?}",
                opt_element(member, "LogicalResourceId").unwrap_or_default(),
                opt_element(member, "ResourceStatus").unwrap_or_default(),
                opt_element(member, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect::<Vec<String>>()
        .join("\n")
}

/// Read a stack until it reports a status that is no longer in progress, answering that read's
/// body.
async fn poll_to_terminal(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let mut described = String::new();
    for _ in 0..POLL_ATTEMPTS {
        let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from DescribeStacks, got {status} / {body}"
        );
        described = body;
        if !opt_element(&described, "StackStatus")
            .unwrap_or_default()
            .ends_with("_IN_PROGRESS")
        {
            return described;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    described
}

/// The template of the whole estate, with ONE `Output` per published return value of each VPC
/// Lattice resource beside the `Ref` of each: `<LogicalId>Ref` and `<LogicalId><Attribute>`.
fn estate_template(zone: &str) -> Value {
    let mut outputs = serde_json::Map::new();
    for declared in DECLARED {
        outputs.insert(
            format!("{}Ref", declared.logical_id),
            json!({"Value": {"Ref": declared.logical_id}}),
        );
        for (attribute, _) in declared.published {
            outputs.insert(
                format!("{}{attribute}", declared.logical_id),
                json!({"Value": {"Fn::GetAtt": [declared.logical_id, attribute]}}),
            );
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Vpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": {"CidrBlock": VPC_CIDR},
            },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": {"Ref": "Vpc"},
                    "CidrBlock": SUBNET_CIDR,
                    "AvailabilityZone": zone,
                },
            },
            "Sg": {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "resource gateway",
                    "VpcId": {"Ref": "Vpc"},
                },
            },
            "ServiceNetwork": {
                "Type": "AWS::VpcLattice::ServiceNetwork",
                "Properties": {"Name": "published-values-net"},
            },
            "ResourceGateway": {
                "Type": "AWS::VpcLattice::ResourceGateway",
                "Properties": {
                    "Name": "published-values-gateway",
                    "VpcIdentifier": {"Ref": "Vpc"},
                    "SubnetIds": [{"Ref": "Subnet"}],
                    // A security group named by `Ref`, which for this type returns the group
                    // id, exactly as a declaration of this estate names one.
                    "SecurityGroupIds": [{"Ref": "Sg"}],
                },
            },
            "ResourceConfiguration": {
                "Type": "AWS::VpcLattice::ResourceConfiguration",
                "Properties": {
                    "Name": "published-values-config",
                    "ResourceConfigurationType": "SINGLE",
                    "ResourceGatewayId": {"Fn::GetAtt": ["ResourceGateway", "Id"]},
                    "ResourceConfigurationDefinition": {"IpResource": RESOURCE_ADDRESS},
                    "PortRanges": ["443"],
                },
            },
            "ResourceAssociation": {
                "Type": "AWS::VpcLattice::ServiceNetworkResourceAssociation",
                "Properties": {
                    "ResourceConfigurationId": {"Fn::GetAtt": ["ResourceConfiguration", "Id"]},
                    "ServiceNetworkId": {"Fn::GetAtt": ["ServiceNetwork", "Id"]},
                },
            },
            "VpcAssociation": {
                "Type": "AWS::VpcLattice::ServiceNetworkVpcAssociation",
                "Properties": {
                    "ServiceNetworkIdentifier": {"Fn::GetAtt": ["ServiceNetwork", "Id"]},
                    "VpcIdentifier": {"Ref": "Vpc"},
                },
            },
        },
        "Outputs": Value::Object(outputs),
    })
}

/// Rules 1 and 2: the estate deploys, every resource of it is `ACTIVE` in VPC Lattice's own
/// reads by the time the stack reports complete, and every value the stack publishes for one
/// is the value that service's own read answers.
#[tokio::test]
async fn every_published_return_value_is_the_owning_services_own_value() {
    let router = emulator();
    let zone = first_zone(&router).await;
    let case = "the resource-access estate";
    let stack = "published-values";
    let template = estate_template(&zone).to_string();

    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CreateStack, got {status} / {body}"
    );

    let described = poll_to_terminal(&router, case, stack).await;
    let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        stack_status,
        CREATE_COMPLETE,
        "case {case:?}: expected {CREATE_COMPLETE}, got {stack_status:?}; failed resources:\n{}",
        failures(&router, stack).await
    );

    let outputs: BTreeMap<String, String> = outputs_of(&described);
    for declared in DECLARED {
        let logical_id = declared.logical_id;
        // The ARN the stack publishes is the handle every later call on the resource takes, so
        // it is what the read below is made with — and `Ref` returns that same ARN, the type's
        // primary identifier.
        let arn = outputs
            .get(&format!("{logical_id}Arn"))
            .cloned()
            .unwrap_or_default();
        assert!(
            !arn.is_empty(),
            "case {logical_id:?}: expected the stack to publish an Arn, got {outputs:?}"
        );
        let published_ref = outputs
            .get(&format!("{logical_id}Ref"))
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            published_ref, arn,
            "case {logical_id:?}: expected Ref to return the resource's ARN {arn:?}, got \
             {published_ref:?}"
        );

        let read = lattice(
            &router,
            &format!("{}/{}", declared.collection, as_label(&arn)),
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {logical_id:?}: expected VPC Lattice to answer 200 for the resource the stack \
             published, got {} / {}",
            read.status, read.body
        );

        // Rule 1: the stack reported the resource created, so the owning service reports it in
        // the status it serves in. A service network has no status of its own — its API reports
        // none — so the four resource-access resources are the ones this holds for.
        if let Some(reported) = scalar_text(read.body.get("status")) {
            assert_eq!(
                reported, ACTIVE,
                "case {logical_id:?}: a resource a completed stack created must be {ACTIVE}, got \
                 {reported:?}"
            );
        }

        // Rule 2: every published value is that service's own.
        for (attribute, member) in declared.published {
            let published = outputs
                .get(&format!("{logical_id}{attribute}"))
                .cloned()
                .unwrap_or_default();
            let answered = scalar_text(read.body.get(*member)).unwrap_or_default();
            assert!(
                !answered.is_empty(),
                "case {logical_id:?} {attribute:?}: expected VPC Lattice's own read to answer \
                 {member:?}, got {}",
                read.body
            );
            assert_eq!(
                published, answered,
                "case {logical_id:?} {attribute:?}: expected the value VPC Lattice answers in \
                 {member:?} ({answered:?}), got {published:?}"
            );
        }
    }
}

/// Rule 3: an `Output` reading a name the TYPE publishes no attribute for can never resolve,
/// so the deployment carrying it does not deploy — while the same deployment reading any name
/// the type DOES publish completes and publishes that value.
///
/// Driven over a one-resource template, because what is under test is the attribute NAME rather
/// than the estate: a service network's four published values, a status (which that type
/// publishes none of — its API reports no status for a network) and a name of no attribute at
/// all.
#[tokio::test]
async fn an_output_reading_a_name_the_type_does_not_publish_does_not_deploy() {
    let router = emulator();

    // (case, the attribute an output reads, whether the type publishes it)
    let rows: &[(&str, &str, bool)] = &[
        ("the ARN the type publishes", "Arn", true),
        ("the id the type publishes", "Id", true),
        ("the created instant the type publishes", "CreatedAt", true),
        (
            "the last-updated instant the type publishes",
            "LastUpdatedAt",
            true,
        ),
        ("a status, which this type publishes none of", "Status", false),
        ("a name of no attribute at all", "NotAnAttributeOfTheType", false),
    ];

    for (index, (case, attribute, published)) in rows.iter().enumerate() {
        let stack = format!("published-name-case-{index}");
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Resources": {
                "ServiceNetwork": {
                    "Type": "AWS::VpcLattice::ServiceNetwork",
                    "Properties": {"Name": format!("published-name-{index}")},
                },
            },
            "Outputs": {
                "Read": {"Value": {"Fn::GetAtt": ["ServiceNetwork", attribute]}},
            },
        })
        .to_string();
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[("StackName", &stack), ("TemplateBody", &template)],
        )
        .await;
        if !*published {
            // A read that can never resolve is refused: either where the template is read, or
            // where the outputs would be installed — which rolls the deployment back.
            if status != 200 {
                continue;
            }
            let described = poll_to_terminal(&router, case, &stack).await;
            let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
            assert_eq!(
                stack_status, ROLLBACK_COMPLETE,
                "case {case:?}: a read of an attribute the type does not publish must not \
                 deploy, got {stack_status:?}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from CreateStack, got {status} / {body}"
        );
        let described = poll_to_terminal(&router, case, &stack).await;
        let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            stack_status,
            CREATE_COMPLETE,
            "case {case:?}: expected {CREATE_COMPLETE}, got {stack_status:?}; failed \
             resources:\n{}",
            failures(&router, &stack).await
        );
        let read = outputs_of(&described)
            .get("Read")
            .cloned()
            .unwrap_or_default();
        assert!(
            !read.is_empty(),
            "case {case:?}: expected the stack to publish the attribute it reads, got \
             {described}"
        );
    }
}
