// SPDX-License-Identifier: CC0-1.0

//! The AWS Network Manager global-network estate deployed as infrastructure-as-code, which is
//! the normal way these resources are created.
//!
//! The rule under test: **a resource type CloudFormation's registry publishes is accepted by
//! template validation and PROVISIONED by the owning service's own create — so the stack
//! reaches `CREATE_COMPLETE`, the handle it publishes for each resource is the identity that
//! type's primary identifier names, the resource is one the owning service's own read returns,
//! and `DeleteStack` takes it away again. `Template format error: Unrecognized resource types:
//! [<types>]` is reserved for a type the registry does NOT publish, and nothing is created for
//! such a template.**
//!
//! `networkmanager_resource_types.rs` is the ADMISSION half of that rule, which this crate
//! settles on its own; this suite is the PROVISIONING half, so it mounts AWS Network Manager
//! beside CloudFormation on a router of its OWN — the shared harness leaves it out, and the
//! cross-service test binary of `core/router` is at the link bound this project holds it to,
//! which is why the suite lives here rather than there.
//!
//! The rows span the class the rule generalises over rather than one resource: a global network,
//! whose id AWS Network Manager mints and whose `Ref` returns it; the site, the two devices, the
//! link and the device-to-device connection inside one, each identified by that global network
//! TOGETHER WITH the id that service mints for it; and the three BINDINGS a template declares
//! over them — a device wired to a link (a triple), a transit gateway registered with the
//! network and a customer gateway associated with a device (each a pair keyed by an ARN) — which
//! that service mints nothing for. So the rows differ in the SHAPE of the identity the stack
//! publishes, in how the owning service reads the object back, and in whether the type is an
//! object of that service or a binding between other resources.
//!
//! The negative half is a second test: one type name of the same namespace that the registry
//! does not publish, which must still be the refusal above, with the stack never minted.
//!
//! Nothing here is asserted about how fast the host ran: the deployment and the teardown are
//! each waited for by the harness's own poll for the stack's settled status under a generous
//! deadline.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, settled_stack, xml_blocks, xml_text, xml_texts, REGION,
};

/// The separator CloudFormation joins the parts of a COMPOSITE physical resource id with, which
/// is what a type whose primary identifier names several properties publishes through `Ref`.
const IDENTITY_SEPARATOR: &str = "|";

/// The stack this suite deploys, and the terminal statuses it is waited for.
const STACK: &str = "networkmanager-global-network-estate";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// One row: the resource the template declares, how many parts the identity the stack publishes
/// for it carries, and how AWS Network Manager's own read finds it again.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What this row is, for every assertion's message.
    case: &'static str,
    /// The logical id the template declares it under.
    logical: &'static str,
    /// The type the template declares.
    resource_type: &'static str,
    /// The segment of `/global-networks/{GlobalNetworkId}/…` the read lists; EMPTY for the
    /// global network itself, which is listed under no parent.
    collection: &'static str,
    /// The query parameters the read narrows that listing by, one for each identity part after
    /// the global network — the `@httpQuery` bindings of that read's own operation.
    queries: &'static [&'static str],
    /// The member of the read's answer that carries the listing.
    listed: &'static str,
    /// The members of a listed record that report those same identity parts, from that
    /// service's own shape for the object.
    reported: &'static [&'static str],
}

/// The rows, one per `AWS::NetworkManager::*` type the template below declares.
///
/// The collections, query parameters, listing members and record members are each read off that
/// service's own model — `smithy_query(query="operation",operation="DescribeGlobalNetworks,\
/// GetSites,GetDevices,GetLinks,GetConnections,GetLinkAssociations,\
/// GetTransitGatewayRegistrations,GetCustomerGatewayAssociations")` for the bindings, and
/// `smithy_query(query="shape",shape="GlobalNetwork,Site,Device,Link,Connection,LinkAssociation,\
/// TransitGatewayRegistration,CustomerGatewayAssociation")` for the members each record carries.
const ROWS: &[Row] = &[
    Row {
        case: "the global network, whose id that service mints",
        logical: "GlobalNetwork",
        resource_type: "AWS::NetworkManager::GlobalNetwork",
        collection: "",
        queries: &["globalNetworkIds"],
        listed: "GlobalNetworks",
        reported: &["GlobalNetworkId"],
    },
    Row {
        case: "the site inside it",
        logical: "Site",
        resource_type: "AWS::NetworkManager::Site",
        collection: "sites",
        queries: &["siteIds"],
        listed: "Sites",
        reported: &["SiteId"],
    },
    Row {
        case: "the first device at that site",
        logical: "DeviceA",
        resource_type: "AWS::NetworkManager::Device",
        collection: "devices",
        queries: &["deviceIds"],
        listed: "Devices",
        reported: &["DeviceId"],
    },
    Row {
        case: "the second device at that site",
        logical: "DeviceB",
        resource_type: "AWS::NetworkManager::Device",
        collection: "devices",
        queries: &["deviceIds"],
        listed: "Devices",
        reported: &["DeviceId"],
    },
    Row {
        case: "the link at that site",
        logical: "Link",
        resource_type: "AWS::NetworkManager::Link",
        collection: "links",
        queries: &["linkIds"],
        listed: "Links",
        reported: &["LinkId"],
    },
    Row {
        case: "the connection between the two devices",
        logical: "Connection",
        resource_type: "AWS::NetworkManager::Connection",
        collection: "connections",
        queries: &["connectionIds"],
        listed: "Connections",
        reported: &["ConnectionId"],
    },
    Row {
        case: "the association of the first device with the link",
        logical: "LinkAssociation",
        resource_type: "AWS::NetworkManager::LinkAssociation",
        collection: "link-associations",
        queries: &["deviceId", "linkId"],
        listed: "LinkAssociations",
        reported: &["DeviceId", "LinkId"],
    },
    Row {
        case: "the transit gateway registered with the global network",
        logical: "Registration",
        resource_type: "AWS::NetworkManager::TransitGatewayRegistration",
        collection: "transit-gateway-registrations",
        queries: &["transitGatewayArns"],
        listed: "TransitGatewayRegistrations",
        reported: &["TransitGatewayArn"],
    },
    Row {
        case: "the customer gateway associated with the first device",
        logical: "CgwAssociation",
        resource_type: "AWS::NetworkManager::CustomerGatewayAssociation",
        collection: "customer-gateway-associations",
        queries: &["customerGatewayArns"],
        listed: "CustomerGatewayAssociations",
        reported: &["CustomerGatewayArn"],
    },
];

/// The transit gateway the registration names: an Amazon EC2 ARN of the form that service's own
/// `TransitGatewayArn` fixes, in this target's Region and owned by the account the emulator
/// signs for — which is what `RegisterTransitGateway` holds a registration to.
fn transit_gateway_arn() -> String {
    format!(
        "arn:aws:ec2:{REGION}:{}:transit-gateway/tgw-0123456789abcdef0",
        ::engine::emulator_account_id()
    )
}

/// The customer gateway the association names, of the form `CustomerGatewayArn` fixes, in the
/// same Region — which is where the registration above puts a transit gateway the gateway can
/// reach a VPN attachment on.
fn customer_gateway_arn() -> String {
    format!(
        "arn:aws:ec2:{REGION}:{}:customer-gateway/cgw-0123456789abcdef0",
        ::engine::emulator_account_id()
    )
}

/// The estate, as a client declares it: the global network, the site, two devices and a link in
/// it, the connection between the devices, and the three bindings over them. Every reference is
/// an intrinsic over the resource it names — `Ref` for the global network, whose `Ref` returns
/// the minted id, and `Fn::GetAtt` for the ids the other objects publish.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a NetworkManager global-network estate deployed by template",
        "Resources": {
            "GlobalNetwork": {
                "Type": "AWS::NetworkManager::GlobalNetwork",
                "Properties": { "Description": "the estate this suite deploys" }
            },
            "Site": {
                "Type": "AWS::NetworkManager::Site",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "Description": "the one site of the estate",
                    "Location": {
                        "Address": "1 Example Way",
                        "Latitude": "47.6062",
                        "Longitude": "-122.3321"
                    }
                }
            },
            "DeviceA": {
                "Type": "AWS::NetworkManager::Device",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "SiteId": { "Fn::GetAtt": ["Site", "SiteId"] },
                    "Description": "the first device",
                    "Type": "router",
                    "Vendor": "example",
                    "Model": "edge-a"
                }
            },
            "DeviceB": {
                "Type": "AWS::NetworkManager::Device",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "SiteId": { "Fn::GetAtt": ["Site", "SiteId"] },
                    "Description": "the second device",
                    "Type": "router",
                    "Vendor": "example",
                    "Model": "edge-b"
                }
            },
            "Link": {
                "Type": "AWS::NetworkManager::Link",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "SiteId": { "Fn::GetAtt": ["Site", "SiteId"] },
                    "Bandwidth": { "UploadSpeed": 10, "DownloadSpeed": 50 },
                    "Provider": "example-carrier",
                    "Type": "broadband"
                }
            },
            "LinkAssociation": {
                "Type": "AWS::NetworkManager::LinkAssociation",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "DeviceId": { "Fn::GetAtt": ["DeviceA", "DeviceId"] },
                    "LinkId": { "Fn::GetAtt": ["Link", "LinkId"] }
                }
            },
            "Connection": {
                "Type": "AWS::NetworkManager::Connection",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "DeviceId": { "Fn::GetAtt": ["DeviceA", "DeviceId"] },
                    "ConnectedDeviceId": { "Fn::GetAtt": ["DeviceB", "DeviceId"] },
                    "Description": "the device-to-device connection"
                }
            },
            "Registration": {
                "Type": "AWS::NetworkManager::TransitGatewayRegistration",
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "TransitGatewayArn": transit_gateway_arn()
                }
            },
            "CgwAssociation": {
                "Type": "AWS::NetworkManager::CustomerGatewayAssociation",
                // The gateway can only be associated once the global network holds a transit
                // gateway registered in the gateway's Region, and a link stated here must
                // already be associated with the device — both of which this stack declares, so
                // the order is stated rather than left to chance.
                "DependsOn": ["Registration", "LinkAssociation"],
                "Properties": {
                    "GlobalNetworkId": { "Ref": "GlobalNetwork" },
                    "CustomerGatewayArn": customer_gateway_arn(),
                    "DeviceId": { "Fn::GetAtt": ["DeviceA", "DeviceId"] },
                    "LinkId": { "Fn::GetAtt": ["Link", "LinkId"] }
                }
            }
        },
        "Outputs": {
            "GlobalNetworkId": { "Value": { "Ref": "GlobalNetwork" } }
        }
    })
    .to_string()
}

/// The two services this estate spans, on ONE engine as `core/router/src/lib.rs` mounts them: the
/// stack is deployed through CloudFormation and every resource it reports created is read back
/// through the service that owns it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_networkmanager_networkmanager::EmulatedService::new(engine),
    );
    router
}

/// One AWS Network Manager read over its own restJson1 wire, on the method and URI its `@http`
/// binding names, signed for the name its model declares (`sigv4Name: networkmanager`).
async fn networkmanager(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    let host = format!("networkmanager.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/networkmanager/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.into_body().as_ref()).to_string();
    let answered = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    };
    (status, answered)
}

/// `name=value` with the value encoded as a query string carries it — the same encoder the
/// harness's request bodies are built with, so no suite hand-rolls a percent-encoder.
fn query(name: &str, value: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair(name, value)
        .finish()
}

/// The value `member_name` carries inside each `<member>` of a resource-reporting answer, keyed
/// by that member's `LogicalResourceId` — read per member block, so a resource reporting none of
/// it cannot shift another's value onto it.
fn per_logical_id(body: &str, member_name: &str) -> BTreeMap<String, String> {
    xml_blocks(body, "member")
        .into_iter()
        .filter_map(|block| {
            let logical = xml_text(&block, "LogicalResourceId")?;
            let value = xml_text(&block, member_name)?;
            Some((logical, value))
        })
        .collect()
}

#[tokio::test]
async fn a_declared_networkmanager_estate_deploys_and_every_object_reads_back() {
    let case = "a declared NetworkManager estate";
    let router = emulator();
    let body = template();

    // ---- The template a client submits is ACCEPTED and mints a stack id. ----
    let (status, created) = create_stack(&router, STACK, &body, &[]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {created}"
    );
    let stack_id = xml_text(&created, "StackId").unwrap_or_else(|| {
        panic!("expected CreateStack to report a StackId, got {created}")
    });

    // ---- ...and the stack provisions every declared resource. ----
    let described = settled_stack(case, &router, REGION, STACK).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    if reported != CREATE_COMPLETE {
        let (_, events) = call(
            &router,
            "DescribeStackEvents",
            &[member("StackName", STACK)],
        )
        .await;
        let failures: Vec<String> = xml_texts(&events, "ResourceStatusReason");
        panic!(
            "expected the stack to reach {CREATE_COMPLETE}, got {reported} with resource \
             failures {failures:?}"
        );
    }

    let (status, resources) = call(
        &router,
        "DescribeStackResources",
        &[member("StackName", STACK)],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeStackResources, got {status} with {resources}"
    );
    let published = per_logical_id(&resources, "PhysicalResourceId");
    let recorded_types = per_logical_id(&resources, "ResourceType");
    let global_network = published
        .get("GlobalNetwork")
        .unwrap_or_else(|| {
            panic!("the stack publishes a handle for GlobalNetwork, got {published:?}")
        })
        .clone();

    for row in ROWS {
        let identity = published.get(row.logical).unwrap_or_else(|| {
            panic!(
                "case {:?}: the stack publishes a handle for {}, got {published:?}",
                row.case, row.logical
            )
        });
        let parts: Vec<&str> = identity.split(IDENTITY_SEPARATOR).collect();

        // The stack records the resource under the type the template declared, which is the
        // registry type validation accepted.
        assert_eq!(
            recorded_types.get(row.logical).map(String::as_str),
            Some(row.resource_type),
            "case {:?}: expected the stack to record {} as {}, got {recorded_types:?}",
            row.case,
            row.logical,
            row.resource_type
        );

        // The identity is the type's own primary identifier: one part for the global network,
        // whose id that service mints, and the global network plus what each other type is
        // named by for everything inside it.
        let expected_parts = row.reported.len() + usize::from(!row.collection.is_empty());
        assert_eq!(
            parts.len(),
            expected_parts,
            "case {:?}: expected the published identity to carry {expected_parts} part(s), got \
             {identity:?}",
            row.case
        );
        if !row.collection.is_empty() {
            assert_eq!(
                parts[0], global_network,
                "case {:?}: expected the identity to name the global network {global_network:?}, \
                 got {identity:?}",
                row.case
            );
        }

        // ...and the object is one AWS Network Manager's OWN read returns, under exactly those
        // values.
        let keys = &parts[usize::from(!row.collection.is_empty())..];
        let records = read_back(&router, row, &parts).await;
        assert_eq!(
            records.len(),
            1,
            "case {:?}: expected that service's own read to return exactly the object the stack \
             published {identity:?}, got {records:?}",
            row.case
        );
        let record = &records[0];
        for (member_name, expected) in row.reported.iter().zip(keys) {
            assert_eq!(
                record.get(*member_name).and_then(Value::as_str),
                Some(*expected),
                "case {:?}: expected the record's {member_name} to be {expected:?}, got {record:?}",
                row.case
            );
        }
        if !row.collection.is_empty() {
            assert_eq!(
                record.get("GlobalNetworkId").and_then(Value::as_str),
                Some(global_network.as_str()),
                "case {:?}: expected the record to report the global network \
                 {global_network:?}, got {record:?}",
                row.case
            );
        }
    }

    // ---- DeleteStack takes the whole estate away. The global network can only be deleted once
    // nothing of it is left, so a stack that reaches DELETE_COMPLETE with the network gone is
    // one whose children were removed before it. ----
    let (status, deleted) = call(&router, "DeleteStack", &[member("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    let described = settled_stack(case, &router, REGION, &stack_id).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        reported, DELETE_COMPLETE,
        "expected the stack to reach {DELETE_COMPLETE}, got {described}"
    );
    let held = global_network_ids(&router).await;
    assert!(
        !held.contains(&global_network),
        "expected the deleted stack to leave no global network {global_network:?}, got {held:?}"
    );
}

#[tokio::test]
async fn a_type_the_registry_does_not_publish_is_still_a_template_format_error() {
    let router = emulator();
    // The same namespace, with a resource name CloudFormation's registry does not publish —
    // which is what the refusal is reserved for.
    let unpublished = "AWS::NetworkManager::NotAThing";
    let body = json!({
        "Resources": {
            "Unknown": { "Type": unpublished, "Properties": {} }
        }
    })
    .to_string();
    let stack = "networkmanager-unpublished-type";
    let (status, refused) = create_stack(&router, stack, &body, &[]).await;
    assert_eq!(
        status, 400,
        "case {unpublished:?}: expected HTTP 400 from CreateStack, got {status} with {refused}"
    );
    assert_eq!(
        xml_text(&refused, "Code").unwrap_or_default(),
        "ValidationError",
        "case {unpublished:?}: expected a ValidationError, got {refused}"
    );
    assert_eq!(
        xml_text(&refused, "Message").unwrap_or_default(),
        format!("Template format error: Unrecognized resource types: [{unpublished}]"),
        "case {unpublished:?}: expected the unrecognized-types refusal, got {refused}"
    );
    // ...and nothing was minted for it.
    let (status, described) = call(&router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 400,
        "case {unpublished:?}: expected the refused stack not to exist, got {status} with \
         {described}"
    );
}

/// The records AWS Network Manager's own read returns for the object the stack published, found
/// by the identity's own parts.
async fn read_back(router: &MultiServiceRouter, row: &Row, parts: &[&str]) -> Vec<Value> {
    let uri = if row.collection.is_empty() {
        format!("/global-networks?{}", query(row.queries[0], parts[0]))
    } else {
        let mut uri = format!("/global-networks/{}/{}", parts[0], row.collection);
        for (index, name) in row.queries.iter().enumerate() {
            uri.push(if index == 0 { '?' } else { '&' });
            uri.push_str(&query(name, parts[index + 1]));
        }
        uri
    };
    let (status, answered) = networkmanager(router, &uri).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected HTTP 200 from that service's own read of {uri}, got {status} with \
         {answered}",
        row.case
    );
    answered
        .get(row.listed)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Every global network the account holds, read through that service's own unfiltered listing.
async fn global_network_ids(router: &MultiServiceRouter) -> Vec<String> {
    let (status, answered) = networkmanager(router, "/global-networks").await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DescribeGlobalNetworks, got {status} with {answered}"
    );
    answered
        .get("GlobalNetworks")
        .and_then(Value::as_array)
        .map(|held| {
            held.iter()
                .filter_map(|network| {
                    network
                        .get("GlobalNetworkId")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}
