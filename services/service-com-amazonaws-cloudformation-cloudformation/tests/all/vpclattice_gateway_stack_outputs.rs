// SPDX-License-Identifier: CC0-1.0

//! What a stack that deploys the Amazon VPC Lattice RESOURCE-ACCESS estate publishes through
//! its `Outputs`, read the way a client reads them.
//!
//! RULE: `DescribeStacks` reports every output a SETTLED stack's template declares as a
//! COMPLETE pair — an `OutputKey` and the `OutputValue` its declared `Value` resolved to — and
//! the value of a `Ref`/`Fn::GetAtt` output is the return value the resource TYPE publishes,
//! which is the value the service that OWNS the resource answers its own read with. There is no
//! success response in which an entry carries a key and no value, so the standard
//! `{o["OutputKey"]: o["OutputValue"]}` read of a `CREATE_COMPLETE` stack cannot raise — and no
//! value is one this suite could have spelled: each is minted, recorded or reported by the
//! owning service.
//!
//! The rows differ along what the rule generalises over:
//!
//! * the owning SERVICE and its wire — Amazon EC2 for the VPC, the subnet and the security
//!   group the gateway is opened in (an `ec2Query` read), Amazon VPC Lattice for the service
//!   network, the resource gateway, the resource configuration and the two associations (a
//!   `restJson1` read);
//! * the KIND of published value — an identifier the owning service mints, the ARN it builds
//!   around it, the instant it recorded the resource at, and the lifecycle status it reports
//!   it in;
//! * the EXPRESSION the output is declared as — `Ref`, `Fn::GetAtt` of each published
//!   attribute, and two outputs that COMPOSE reads of two resources (`Fn::Sub`, `Fn::Join`);
//! * the template SPELLING — the JSON long form and the YAML short-form tags.
//!
//! The forms asserted are the ones each owning model fixes, never a value taken from one run:
//! `smithy_query(query="operation",operation="GetServiceNetwork,GetResourceGateway,\
//! GetResourceConfiguration,GetServiceNetworkResourceAssociation,\
//! GetServiceNetworkVpcAssociation",model_path="services/\
//! service-com-amazonaws-vpclattice-mercurycontrolplane/smithy-model/\
//! com-amazonaws-vpclattice-mercurycontrolplane.json")`.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::elbv2_resource_provisioning::{output, outputs_of};
use crate::harness::{is_assigned_id, stack_event_reasons};
use crate::stack_lifecycle::{
    create_stack, describe_stack, ec2, is_service_assigned_id, router, settled_stack, xml_text,
    xml_texts, REGION,
};
use crate::stack_outputs::wire_outputs;
use crate::vpclattice_access_log_subscription_provisioning::{encoded, vpc_lattice};
use service_com_amazonaws_cloudformation_cloudformation::state::{scalar_text, status};

/// The stack the whole estate is deployed as, and the one the YAML row deploys as.
const ESTATE_STACK: &str = "vpclattice-outputs-estate";
const YAML_STACK: &str = "vpclattice-outputs-yaml";

/// The blocks the estate's network is declared with, and the address the resource
/// configuration names inside it.
const VPC_CIDR: &str = "10.123.0.0/16";
const SUBNET_CIDR: &str = "10.123.0.0/24";
const RESOURCE_ADDRESS: &str = "10.123.1.50";

/// How many characters of the owning service's own alphabet an Amazon VPC Lattice identifier
/// carries after its prefix, and the ARN namespace every one of those ARNs sits in: each
/// type's own `…Id` pattern is `<prefix>-[0-9a-z]{17}` (the resource association's narrower
/// `[0-9a-f]{17}`) and its `…Arn` pattern names `vpc-lattice`.
const LATTICE_ID_CHARACTERS: usize = 17;
const LATTICE_ARN_NAMESPACE: &str = "vpc-lattice";

/// The status every resource of this estate serves in, from the four status enums the types
/// publish (`ResourceGatewayStatus`, `ResourceConfigurationStatus`,
/// `ServiceNetworkResourceAssociationStatus`, `ServiceNetworkVpcAssociationStatus`).
const ACTIVE: &str = "ACTIVE";

/// One Amazon EC2 resource of the estate: the output the template publishes it through, the
/// id form the owning service mints, and the read that service answers for exactly one
/// resource of the type.
struct Ec2Resource {
    case: &'static str,
    output_key: &'static str,
    /// The prefix Amazon EC2's own id for the type carries (`vpc-`, `subnet-`, `sg-`).
    id_prefix: &'static str,
    action: &'static str,
    /// The request member that read addresses ONE resource by, flattened the way an
    /// `ec2Query` list member is.
    request_member: &'static str,
    /// The element that read reports the resource's own id in.
    reported_element: &'static str,
}

/// The three Amazon EC2 resources the gateway is opened in, with the output each is published
/// through: two by `Ref` and one by the `GroupId` attribute its type publishes.
const EC2_RESOURCES: &[Ec2Resource] = &[
    Ec2Resource {
        case: "the VPC the estate sits in, published by Ref",
        output_key: "VpcId",
        id_prefix: "vpc",
        action: "DescribeVpcs",
        request_member: "VpcId.1",
        reported_element: "vpcId",
    },
    Ec2Resource {
        case: "the subnet the gateway is opened in, published by Ref",
        output_key: "SubnetId",
        id_prefix: "subnet",
        action: "DescribeSubnets",
        request_member: "SubnetId.1",
        reported_element: "subnetId",
    },
    Ec2Resource {
        case: "the security group, published by its GroupId attribute",
        output_key: "SgGroupId",
        id_prefix: "sg",
        action: "DescribeSecurityGroups",
        request_member: "GroupId.1",
        reported_element: "groupId",
    },
];

/// One Amazon VPC Lattice resource of the estate: where that service addresses it, the forms
/// its own model fixes for its identity, and every value the stack publishes for it.
struct LatticeResource {
    case: &'static str,
    /// The logical id the template declares it under, which every output key of it begins
    /// with.
    logical_id: &'static str,
    /// The collection the type's `@http` URI addresses its resources under.
    collection: &'static str,
    /// The prefix the type's own id pattern fixes.
    id_prefix: &'static str,
    /// The alphabet the characters after that prefix are drawn from, as the type's own id
    /// pattern fixes it: the resource association's is `[0-9a-f]`, the other four's `[0-9a-z]`.
    id_alphabet: fn(char) -> bool,
    /// The resource path the type's own ARN pattern carries before that id.
    arn_path: &'static str,
    /// Every value the stack publishes for the resource: the `Fn::GetAtt` attribute the
    /// template reads, and the member that service's own read answers it in.
    published: &'static [(&'static str, &'static str)],
}

/// The five Amazon VPC Lattice resources, with what each publishes. `Ref` returns each type's
/// primary identifier — its ARN — for all five, which is asserted for every row beside the
/// attributes listed here.
const LATTICE_RESOURCES: &[LatticeResource] = &[
    LatticeResource {
        case: "the service network",
        logical_id: "ServiceNetwork",
        collection: "/servicenetworks",
        id_prefix: "sn",
        id_alphabet: lowercase_alphanumeric,
        arn_path: "servicenetwork",
        published: &[("Id", "id"), ("Arn", "arn"), ("CreatedAt", "createdAt")],
    },
    LatticeResource {
        case: "the resource gateway",
        logical_id: "ResourceGateway",
        collection: "/resourcegateways",
        id_prefix: "rgw",
        id_alphabet: lowercase_alphanumeric,
        arn_path: "resourcegateway",
        published: &[("Id", "id"), ("Arn", "arn")],
    },
    LatticeResource {
        case: "the resource configuration",
        logical_id: "ResourceConfiguration",
        collection: "/resourceconfigurations",
        id_prefix: "rcfg",
        id_alphabet: lowercase_alphanumeric,
        arn_path: "resourceconfiguration",
        published: &[("Id", "id"), ("Arn", "arn")],
    },
    LatticeResource {
        case: "the service-network/resource association",
        logical_id: "SnResourceAssoc",
        collection: "/servicenetworkresourceassociations",
        id_prefix: "snra",
        id_alphabet: lowercase_hexadecimal,
        arn_path: "servicenetworkresourceassociation",
        published: &[("Id", "id"), ("Arn", "arn")],
    },
    LatticeResource {
        case: "the service-network/VPC association",
        logical_id: "SnVpcAssoc",
        collection: "/servicenetworkvpcassociations",
        id_prefix: "snva",
        id_alphabet: lowercase_alphanumeric,
        arn_path: "servicenetworkvpcassociation",
        published: &[
            ("Id", "id"),
            ("Arn", "arn"),
            ("CreatedAt", "createdAt"),
            ("Status", "status"),
        ],
    },
];

/// The two outputs that COMPOSE reads of two resources, named here so the template and the
/// assertions cannot disagree about them.
const COMPOSED_SUB: &str = "GatewayInVpc";
const COMPOSED_JOIN: &str = "JoinedIds";

/// The two alphabets those patterns are written over: `[0-9a-z]` for the service network, the
/// gateway, the configuration and the VPC association, and the narrower `[0-9a-f]` the resource
/// association's own `…Id`/`…Arn` patterns fix. The characters themselves are that service's to
/// draw, so a case asserts the alphabet and the width its model states, never a value.
fn lowercase_alphanumeric(character: char) -> bool {
    character.is_ascii_digit() || character.is_ascii_lowercase()
}

/// See [`lowercase_alphanumeric`].
fn lowercase_hexadecimal(character: char) -> bool {
    character.is_ascii_hexdigit() && !character.is_ascii_uppercase()
}

/// One Amazon VPC Lattice read of the resource `arn` names, over that service's own
/// `restJson1` wire: the GET its operation's `@http` binding declares, on the collection of the
/// type. The wire call and the path escaping are this target's existing ones
/// ([`crate::vpclattice_access_log_subscription_provisioning::vpc_lattice`] and `encoded`), so
/// no second copy of either lives here.
async fn lattice_read(router: &MultiServiceRouter, collection: &str, arn: &str) -> (u16, Value) {
    vpc_lattice(
        router,
        "GET",
        &format!("{collection}/{}", encoded(arn)),
        None,
    )
    .await
}

/// The first Availability Zone Amazon EC2 reports for the Region, which the declared subnet is
/// placed in rather than a zone name written here.
async fn first_zone(router: &MultiServiceRouter) -> String {
    let (code, body) = ec2(router, "DescribeAvailabilityZones", &[]).await;
    assert_eq!(
        code, 200,
        "DescribeAvailabilityZones must answer 200, got {code} {body}"
    );
    xml_texts(&body, "zoneName")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("expected at least one Availability Zone, got {body}"))
}

/// The estate's template in the JSON long form, with one output per published value of every
/// resource — `<LogicalId>Ref` and `<LogicalId><Attribute>` for the VPC Lattice resources, the
/// Amazon EC2 ones under the keys their rows name — plus the two composed outputs.
fn estate_template(zone: &str) -> String {
    let mut outputs = String::new();
    for resource in LATTICE_RESOURCES {
        let logical_id = resource.logical_id;
        outputs.push_str(&format!(
            r#""{logical_id}Ref":{{"Value":{{"Ref":"{logical_id}"}}}},"#
        ));
        for (attribute, _) in resource.published {
            outputs.push_str(&format!(
                r#""{logical_id}{attribute}":{{"Value":{{"Fn::GetAtt":["{logical_id}","{attribute}"]}}}},"#
            ));
        }
    }
    format!(
        r#"{{"AWSTemplateFormatVersion":"2010-09-09",
  "Resources":{{
    "Vpc":{{"Type":"AWS::EC2::VPC","Properties":{{"CidrBlock":"{VPC_CIDR}"}}}},
    "Subnet":{{"Type":"AWS::EC2::Subnet","Properties":{{
      "VpcId":{{"Ref":"Vpc"}},"CidrBlock":"{SUBNET_CIDR}","AvailabilityZone":"{zone}"}}}},
    "Sg":{{"Type":"AWS::EC2::SecurityGroup","Properties":{{
      "GroupDescription":"the resource gateway","VpcId":{{"Ref":"Vpc"}}}}}},
    "ServiceNetwork":{{"Type":"AWS::VpcLattice::ServiceNetwork","Properties":{{
      "Name":"outputs-estate-net"}}}},
    "ResourceGateway":{{"Type":"AWS::VpcLattice::ResourceGateway","Properties":{{
      "Name":"outputs-estate-gateway","VpcIdentifier":{{"Ref":"Vpc"}},
      "SubnetIds":[{{"Ref":"Subnet"}}],"SecurityGroupIds":[{{"Ref":"Sg"}}]}}}},
    "ResourceConfiguration":{{"Type":"AWS::VpcLattice::ResourceConfiguration","Properties":{{
      "Name":"outputs-estate-config","ResourceConfigurationType":"SINGLE",
      "ResourceGatewayId":{{"Fn::GetAtt":["ResourceGateway","Id"]}},
      "ResourceConfigurationDefinition":{{"IpResource":"{RESOURCE_ADDRESS}"}},
      "PortRanges":["443"]}}}},
    "SnResourceAssoc":{{"Type":"AWS::VpcLattice::ServiceNetworkResourceAssociation",
      "Properties":{{
        "ResourceConfigurationId":{{"Fn::GetAtt":["ResourceConfiguration","Id"]}},
        "ServiceNetworkId":{{"Fn::GetAtt":["ServiceNetwork","Id"]}}}}}},
    "SnVpcAssoc":{{"Type":"AWS::VpcLattice::ServiceNetworkVpcAssociation","Properties":{{
      "ServiceNetworkIdentifier":{{"Fn::GetAtt":["ServiceNetwork","Id"]}},
      "VpcIdentifier":{{"Ref":"Vpc"}}}}}}}},
  "Outputs":{{
    "VpcId":{{"Value":{{"Ref":"Vpc"}}}},
    "SubnetId":{{"Value":{{"Ref":"Subnet"}}}},
    "SgGroupId":{{"Value":{{"Fn::GetAtt":["Sg","GroupId"]}}}},
    {outputs}
    "{COMPOSED_SUB}":{{"Value":{{"Fn::Sub":"${{ResourceGateway.Id}}@${{Vpc}}"}}}},
    "{COMPOSED_JOIN}":{{"Value":{{"Fn::Join":["|",
      [{{"Ref":"Subnet"}},{{"Fn::GetAtt":["ServiceNetwork","Id"]}}]]}}}}}}}}"#
    )
}

/// How many outputs that template declares: the three Amazon EC2 keys, a `Ref` plus every
/// published attribute of each VPC Lattice resource, and the two composed outputs. Asserted
/// against what the response carries, so an output DROPPED is as visible as one reported
/// without a value.
fn declared_output_count() -> usize {
    3 + LATTICE_RESOURCES
        .iter()
        .map(|resource| 1 + resource.published.len())
        .sum::<usize>()
        + 2
}

/// Deploy `template` as `stack`, wait for it to settle and answer the `DescribeStacks` body
/// that reported it complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let (code, body) = create_stack(router, stack, template, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {body}"
    );
    let described = settled_stack(router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the estate must deploy, got {described} with the reasons {:?}",
        stack_event_reasons(router, REGION, stack).await
    );
    described
}

#[tokio::test]
async fn every_declared_output_of_a_vpclattice_estate_carries_its_owning_services_value() {
    let case = "the resource-access estate";
    let router = router();
    let zone = first_zone(&router).await;
    let described = deployed(&router, case, ESTATE_STACK, &estate_template(&zone)).await;

    // The half of the rule a client reads the deployment through: every declared output is
    // reported, and every one of them as a COMPLETE pair. The count is asserted over the
    // entries as they come off the wire, so an output DROPPED is caught here, and `outputs_of`
    // then panics naming any key that carries no value — the read that raises in a client.
    assert_eq!(
        wire_outputs(&described).len(),
        declared_output_count(),
        "case {case:?}: every output the template declares must be reported, got {described}"
    );
    let published = outputs_of(case, &described);

    // Amazon EC2's resources: the published value is an id of the form that service mints, and
    // a read of that service addressed by exactly that value reports exactly that resource.
    for resource in EC2_RESOURCES {
        let row = resource.case;
        let value = output(case, &published, resource.output_key);
        assert!(
            is_service_assigned_id(&value, resource.id_prefix),
            "case {row:?}: expected the {}- id Amazon EC2 minted, got {value:?}",
            resource.id_prefix
        );
        let (code, reported) = ec2(
            &router,
            resource.action,
            &[(resource.request_member, value.as_str())],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {row:?}: {}({value}) must answer 200, got {code} {reported}",
            resource.action
        );
        assert_eq!(
            xml_texts(&reported, resource.reported_element),
            vec![value.clone()],
            "case {row:?}: {}({value}) must report exactly that one resource, got {reported}",
            resource.action
        );
    }

    // Amazon VPC Lattice's resources: `Ref` returns the type's primary identifier, its ARN, and
    // every published value is the one that service's own read answers.
    for resource in LATTICE_RESOURCES {
        let row = resource.case;
        let logical_id = resource.logical_id;
        let arn = output(case, &published, &format!("{logical_id}Arn"));
        let published_ref = output(case, &published, &format!("{logical_id}Ref"));
        assert_eq!(
            published_ref, arn,
            "case {row:?}: expected Ref to return the resource's ARN {arn:?}, got \
             {published_ref:?}"
        );

        let (code, read) = lattice_read(&router, resource.collection, &arn).await;
        assert_eq!(
            code, 200,
            "case {row:?}: Amazon VPC Lattice must answer 200 for the resource the stack \
             published under {arn:?}, got {code} {read}"
        );

        for (attribute, member) in resource.published {
            let value = output(case, &published, &format!("{logical_id}{attribute}"));
            let answered = read.get(*member).and_then(scalar_text);
            assert_eq!(
                answered.as_deref(),
                Some(value.as_str()),
                "case {row:?}: expected the output {attribute:?} to carry the value Amazon VPC \
                 Lattice answers in {member:?}, got {value:?} against {read}"
            );
        }

        // The identity is that service's own: an id of the form its model fixes, and an ARN in
        // its namespace built around exactly that id.
        let id = output(case, &published, &format!("{logical_id}Id"));
        assert!(
            is_assigned_id(
                &id,
                resource.id_prefix,
                LATTICE_ID_CHARACTERS,
                resource.id_alphabet
            ),
            "case {row:?}: expected the {}- identifier Amazon VPC Lattice minted, got {id:?}",
            resource.id_prefix
        );
        let tail = format!(":{}/{id}", resource.arn_path);
        assert!(
            arn.contains(&format!(":{LATTICE_ARN_NAMESPACE}:{REGION}:")) && arn.ends_with(&tail),
            "case {row:?}: expected an ARN in the {LATTICE_ARN_NAMESPACE} namespace ending \
             {tail:?}, got {arn:?}"
        );
    }

    // The lifecycle status the VPC association publishes is the one that service reports it in,
    // and a stack that completed created a resource that SERVES: `ACTIVE`.
    let association_status = output(case, &published, "SnVpcAssocStatus");
    assert_eq!(
        association_status, ACTIVE,
        "case {case:?}: a resource a completed stack created must be {ACTIVE}, got \
         {association_status:?}"
    );

    // The composed outputs: an expression reading two resources resolves to both their values,
    // so the rule is not satisfied only for an output that is one bare read.
    let gateway_id = output(case, &published, "ResourceGatewayId");
    let vpc_id = output(case, &published, "VpcId");
    assert_eq!(
        output(case, &published, COMPOSED_SUB),
        format!("{gateway_id}@{vpc_id}"),
        "case {case:?}: the substituted output must carry both reads, got {published:?}"
    );
    let subnet_id = output(case, &published, "SubnetId");
    let network_id = output(case, &published, "ServiceNetworkId");
    assert_eq!(
        output(case, &published, COMPOSED_JOIN),
        format!("{subnet_id}|{network_id}"),
        "case {case:?}: the joined output must carry both reads, got {published:?}"
    );

    // A published value belongs to the resource, not to the read: a second `DescribeStacks`
    // reports the same pairs.
    let (code, again) = describe_stack(&router, ESTATE_STACK).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the second DescribeStacks must answer 200, got {code} {again}"
    );
    assert_eq!(
        outputs_of(case, &again),
        published,
        "case {case:?}: a second read must report the same outputs"
    );
}

/// The same rule under the OTHER template spelling: the YAML short-form tags, over the two
/// types whose published values include an instant and a status. What a client reads must not
/// depend on how the template was written.
#[tokio::test]
async fn the_yaml_spelling_of_the_same_estate_publishes_the_same_complete_pairs() {
    let case = "the YAML short-form spelling";
    let router = router();
    let template = format!(
        concat!(
            "Resources:\n",
            "  Vpc:\n",
            "    Type: AWS::EC2::VPC\n",
            "    Properties:\n",
            "      CidrBlock: {}\n",
            "  ServiceNetwork:\n",
            "    Type: AWS::VpcLattice::ServiceNetwork\n",
            "    Properties:\n",
            "      Name: outputs-yaml-net\n",
            "  SnVpcAssoc:\n",
            "    Type: AWS::VpcLattice::ServiceNetworkVpcAssociation\n",
            "    Properties:\n",
            "      ServiceNetworkIdentifier: !GetAtt ServiceNetwork.Id\n",
            "      VpcIdentifier: !Ref Vpc\n",
            "Outputs:\n",
            "  VpcId:\n",
            "    Value: !Ref Vpc\n",
            "  NetworkArn:\n",
            "    Value: !GetAtt ServiceNetwork.Arn\n",
            "  AssocRef:\n",
            "    Value: !Ref SnVpcAssoc\n",
            "  AssocId:\n",
            "    Value: !GetAtt SnVpcAssoc.Id\n",
            "  AssocCreatedAt:\n",
            "    Value: !GetAtt SnVpcAssoc.CreatedAt\n",
            "  AssocStatus:\n",
            "    Value: !GetAtt SnVpcAssoc.Status\n",
        ),
        VPC_CIDR
    );
    let described = deployed(&router, case, YAML_STACK, &template).await;

    let published = outputs_of(case, &described);
    assert_eq!(
        published.len(),
        6,
        "case {case:?}: every output the template declares must be reported with a value, got \
         {published:?}"
    );

    // Each value is the owning service's own, read back through its own wire.
    let vpc_id = output(case, &published, "VpcId");
    assert!(
        is_service_assigned_id(&vpc_id, "vpc"),
        "case {case:?}: expected the vpc- id Amazon EC2 minted, got {vpc_id:?}"
    );
    // `Ref` returns the association's primary identifier, its ARN, which is the handle every
    // later call on it takes — so it is what the read below is made with.
    let association = output(case, &published, "AssocRef");
    assert!(
        association.contains(&format!(":{LATTICE_ARN_NAMESPACE}:{REGION}:"))
            && association.contains("servicenetworkvpcassociation/snva-"),
        "case {case:?}: expected Ref to return the association's own ARN, got {association:?}"
    );
    let network_arn = output(case, &published, "NetworkArn");
    assert!(
        network_arn.contains(&format!(":{LATTICE_ARN_NAMESPACE}:{REGION}:"))
            && network_arn.contains("servicenetwork/sn-"),
        "case {case:?}: expected the service network's own ARN, got {network_arn:?}"
    );
    let (code, read) = lattice_read(&router, "/servicenetworkvpcassociations", &association).await;
    assert_eq!(
        code, 200,
        "case {case:?}: Amazon VPC Lattice must answer 200 for {association:?}, got {code} {read}"
    );
    for (key, member) in [
        ("AssocRef", "arn"),
        ("AssocId", "id"),
        ("AssocCreatedAt", "createdAt"),
        ("AssocStatus", "status"),
    ] {
        let value = output(case, &published, key);
        assert_eq!(
            read.get(member).and_then(scalar_text).as_deref(),
            Some(value.as_str()),
            "case {case:?}: expected {key:?} to carry the value Amazon VPC Lattice answers in \
             {member:?}, got {value:?} against {read}"
        );
    }
    assert_eq!(
        output(case, &published, "AssocStatus"),
        ACTIVE,
        "case {case:?}: a resource a completed stack created must be {ACTIVE}, got {published:?}"
    );
}
