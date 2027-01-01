// SPDX-License-Identifier: CC0-1.0

//! CloudFormation DEPLOYS the AWS Deadline Cloud licensing types: an
//! `AWS::Deadline::LicenseEndpoint` and the `AWS::Deadline::MeteredProduct`s metered against it.
//!
//! The rule under test: **a resource type CloudFormation publishes is one a submitted template
//! may DECLARE — `Template format error: Unrecognized resource types: [<types>]` is reserved for
//! a type it publishes none of — and a declared type this emulator provisions has its resource
//! really created in the service that OWNS it, so the identifier and the attributes the stack
//! publishes resolve there, and deleting the stack takes the resource away again.** For these
//! two types the owning service is AWS Deadline Cloud: `CreateLicenseEndpoint` stands the
//! endpoint up and MINTS the `^le-[0-9a-f]{32}$` id the ARN the endpoint type's `Ref` returns is
//! built around, while `PutMeteredProduct` binds one published product to that endpoint, the pair
//! being what identifies a metered product.
//!
//! Two crates have to agree for the rule to hold (CloudFormation admits the template, computes
//! the identifiers and makes the calls; AWS Deadline Cloud serves them and holds the resources),
//! so the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: the Region deployed in, the logical
//! ids, the template spelling (JSON with long-form intrinsics, YAML with the short-form tags),
//! how many subnets and security groups the endpoint is placed in, how many metered products are
//! declared and which published families they name, whether the declaration carries the type's
//! own `Tags`, and which readers the template publishes each identifier through.
//!
//! Nothing here is asserted about elapsed time: what is waited for is the stack reaching a
//! TERMINAL status, looked at again until it does ([`settled_stack`]) — the licence endpoint is
//! answered in a non-terminal status and reaches `READY` when the clock makes that move due.
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{
    authorization, elements, form_encode, opt_element, outputs_of, path_encode, physical_ids_of,
};

/// How long a wait for a stack to reach a TERMINAL status may run before the suite calls it a
/// failure. What is waited for is the CONDITION — the stack out of its `_IN_PROGRESS` statuses —
/// and the deadline is only a safety net so a wait that will never be satisfied still ends. It
/// is far above every clock-owed span involved, so a loaded host cannot decide the outcome.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(180);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// AWS Deadline Cloud's signing name, which is also its ARN namespace (that model's own
/// `sigv4Name` and `awsService.arnNamespace`).
const DEADLINE: &str = "deadline";

/// The collection a licence endpoint is addressed under, from
/// `smithy_query(query="operation", operation="CreateLicenseEndpoint")`.
const ENDPOINTS_PATH: &str = "/2023-10-12/license-endpoints";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The prefix and the width of a licence endpoint's id, from the modelled `LicenseEndpointId`
/// pattern `^le-[0-9a-f]{32}$`.
const ENDPOINT_ID_PREFIX: &str = "le-";
const ENDPOINT_ID_CHARS: usize = 32;

/// The status AWS Deadline Cloud reports a licence endpoint in once it serves licences, from
/// `smithy_query(query="shape", shape="LicenseEndpointStatus")`.
const ENDPOINT_READY: &str = "READY";

/// The separator a metered product's ARN carries between the licence endpoint it is metered
/// against and the product it binds, as the path `PutMeteredProduct` binds the pair under spells
/// it.
const METERED_PRODUCT_ARN_PATH: &str = "metered-product";

/// The ARN a metered product of `license_endpoint_id` is addressed by.
fn metered_product_arn(region: &str, license_endpoint_id: &str, product_id: &str) -> String {
    format!(
        "{}/{METERED_PRODUCT_ARN_PATH}/{product_id}",
        license_endpoint_arn(region, license_endpoint_id)
    )
}

/// Whether `id` has the form the modelled `LicenseEndpointId` fixes.
fn is_license_endpoint_id(id: &str) -> bool {
    id.strip_prefix(ENDPOINT_ID_PREFIX).is_some_and(|digits| {
        digits.len() == ENDPOINT_ID_CHARS
            && digits
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// The ARN AWS Deadline Cloud holds a licence endpoint under, in `region`: its own namespace,
/// this emulator's account, and `license-endpoint/<licenseEndpointId>`.
fn license_endpoint_arn(region: &str, license_endpoint_id: &str) -> String {
    format!("arn:aws:{DEADLINE}:{region}:{ACCOUNT}:license-endpoint/{license_endpoint_id}")
}

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callbacks CloudFormation makes sign their requests either way (the
/// credential scope is what routes them).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_deadline_deadline::EmulatedService::new(engine),
    );
    router
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// [`cloudformation`] for a call whose only member is the stack it addresses.
async fn on_stack(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    stack_name: &str,
) -> (u16, String) {
    cloudformation(
        router,
        region,
        action,
        &[("StackName".to_string(), stack_name.to_string())],
    )
    .await
}

/// Call one AWS Deadline Cloud operation over its restJson1 wire, signed for `region`.
async fn deadline(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("management.{DEADLINE}.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(DEADLINE, region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// AWS Deadline Cloud's own report of ONE licence endpoint (`GetLicenseEndpoint`).
async fn reported_endpoint(
    router: &MultiServiceRouter,
    region: &str,
    license_endpoint_id: &str,
) -> (u16, Value) {
    deadline(
        router,
        region,
        "GET",
        &format!("{ENDPOINTS_PATH}/{}", path_encode(license_endpoint_id)),
    )
    .await
}

/// The product ids AWS Deadline Cloud reports one endpoint metering, out of its own
/// `ListMeteredProducts`, sorted so a row states a set rather than an order.
async fn metered_product_ids(
    router: &MultiServiceRouter,
    region: &str,
    license_endpoint_id: &str,
) -> Vec<String> {
    let (status, answered) = deadline(
        router,
        region,
        "GET",
        &format!(
            "{ENDPOINTS_PATH}/{}/metered-products",
            path_encode(license_endpoint_id)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListMeteredProducts({license_endpoint_id}) must answer 200, got {status} with {answered}"
    );
    let mut ids: Vec<String> = answered
        .get("meteredProducts")
        .and_then(Value::as_array)
        .map(|products| {
            products
                .iter()
                .filter_map(|product| product.get("productId").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids
}

/// The tags AWS Deadline Cloud holds on the resource at `arn`, out of its own
/// `ListTagsForResource`.
async fn deadline_tags(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, answered) = deadline(
        router,
        region,
        "GET",
        &format!("/2023-10-12/tags/{}", form_encode(arn)),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListTagsForResource({arn}) must answer 200, got {status} with {answered}"
    );
    answered
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline_at = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
        assert_eq!(
            status, 200,
            "DescribeStacks({stack_name}) must answer 200, got {status} with body {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline_at {
            return (reached, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same wait for a stack being DELETED, which ends with the stack gone.
async fn deleted_stack(router: &MultiServiceRouter, region: &str, stack_name: &str) -> String {
    let deadline_at = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) = on_stack(router, region, "DescribeStacks", stack_name).await;
        if status != 200 {
            return described;
        }
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline_at {
            return described;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every `ResourceStatusReason` one stack's event stream carries, which is where the refusal an
/// owning service answered a failed resource with is recorded.
async fn failure_reasons(router: &MultiServiceRouter, region: &str, stack_name: &str) -> String {
    let (_, events) = on_stack(router, region, "DescribeStackEvents", stack_name).await;
    elements(&events, "ResourceStatusReason").join(" | ")
}

/// One row: a template declaring a licence endpoint and the products metered against it.
struct Row {
    case: &'static str,
    /// The Region the row deploys in, which is the Region every ARN carries.
    region: &'static str,
    /// The endpoint's logical id in the template.
    endpoint_logical_id: &'static str,
    /// The template body.
    template: fn() -> String,
    /// The output keys whose value must be the ARN the stack publishes for the endpoint.
    endpoint_arn_outputs: &'static [&'static str],
    /// The `(logical id, product id)` pairs the template declares as metered products.
    products: &'static [(&'static str, &'static str)],
    /// The tags the declaration asks for on the endpoint.
    declared_tags: &'static [(&'static str, &'static str)],
    /// The STACK-level `Tags` the `CreateStack` call carries, which CloudFormation propagates to
    /// the resources of a stack.
    stack_tags: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        // The reported shape: one endpoint and one product metered against it, with the
        // endpoint's `Ref` and every attribute it publishes read side by side.
        Row {
            case: "one endpoint and one metered product, JSON",
            region: "us-west-2",
            endpoint_logical_id: "LicenseEndpoint",
            template: || {
                json!({
                    "AWSTemplateFormatVersion": "2010-09-09",
                    "Resources": {
                        "LicenseEndpoint": {
                            "Type": "AWS::Deadline::LicenseEndpoint",
                            "Properties": {
                                "VpcId": "vpc-0a1b2c3d4e5f60718",
                                "SubnetIds": ["subnet-0a1b2c3d4e5f60718"],
                                "SecurityGroupIds": ["sg-0a1b2c3d4e5f60718"],
                            },
                        },
                        "Nuke": {
                            "Type": "AWS::Deadline::MeteredProduct",
                            "Properties": {
                                "LicenseEndpointId": {
                                    "Fn::GetAtt": ["LicenseEndpoint", "LicenseEndpointId"],
                                },
                                "ProductId": "nuke-15",
                            },
                        },
                    },
                    "Outputs": {
                        "EndpointRef": { "Value": { "Ref": "LicenseEndpoint" } },
                        "EndpointId": {
                            "Value": { "Fn::GetAtt": ["LicenseEndpoint", "LicenseEndpointId"] },
                        },
                        "EndpointArn": { "Value": { "Fn::GetAtt": ["LicenseEndpoint", "Arn"] } },
                        "EndpointStatus": {
                            "Value": { "Fn::GetAtt": ["LicenseEndpoint", "Status"] },
                        },
                        "EndpointDnsName": {
                            "Value": { "Fn::GetAtt": ["LicenseEndpoint", "DnsName"] },
                        },
                        "ProductRef": { "Value": { "Ref": "Nuke" } },
                        "ProductVendor": { "Value": { "Fn::GetAtt": ["Nuke", "Vendor"] } },
                        "ProductFamily": { "Value": { "Fn::GetAtt": ["Nuke", "Family"] } },
                        "ProductPort": { "Value": { "Fn::GetAtt": ["Nuke", "Port"] } },
                    },
                })
                .to_string()
            },
            endpoint_arn_outputs: &["EndpointRef", "EndpointArn"],
            products: &[("Nuke", "nuke-15")],
            declared_tags: &[],
            stack_tags: &[],
        },
        // Another Region, other logical ids, several subnets and security groups, the type's own
        // `Tags`, and THREE products of three different published families — the rule does not
        // depend on how many a declaration meters.
        Row {
            case: "several subnets, declared tags, three metered families",
            region: "eu-central-1",
            endpoint_logical_id: "RenderLicences",
            template: || {
                json!({
                    "Resources": {
                        "RenderLicences": {
                            "Type": "AWS::Deadline::LicenseEndpoint",
                            "Properties": {
                                "VpcId": "vpc-0render0000000001",
                                "SubnetIds": [
                                    "subnet-0render000000001",
                                    "subnet-0render000000002",
                                    "subnet-0render000000003",
                                ],
                                "SecurityGroupIds": [
                                    "sg-0render000000000001",
                                    "sg-0render000000000002",
                                ],
                                "Tags": [
                                    { "Key": "owner", "Value": "studio" },
                                    { "Key": "tier", "Value": "render" },
                                ],
                            },
                        },
                        "Maya": {
                            "Type": "AWS::Deadline::MeteredProduct",
                            "Properties": {
                                "LicenseEndpointId": {
                                    "Fn::GetAtt": ["RenderLicences", "LicenseEndpointId"],
                                },
                                "ProductId": "maya-2026",
                            },
                        },
                        "Houdini": {
                            "Type": "AWS::Deadline::MeteredProduct",
                            "Properties": {
                                "LicenseEndpointId": {
                                    "Fn::GetAtt": ["RenderLicences", "LicenseEndpointId"],
                                },
                                "ProductId": "houdini-20.5",
                            },
                        },
                        "Redshift": {
                            "Type": "AWS::Deadline::MeteredProduct",
                            "Properties": {
                                "LicenseEndpointId": {
                                    "Fn::GetAtt": ["RenderLicences", "LicenseEndpointId"],
                                },
                                "ProductId": "redshift-2027",
                            },
                        },
                    },
                    "Outputs": {
                        "EndpointRef": { "Value": { "Ref": "RenderLicences" } },
                        "EndpointId": {
                            "Value": { "Fn::GetAtt": ["RenderLicences", "LicenseEndpointId"] },
                        },
                        "EndpointSubbed": { "Value": { "Fn::Sub": "${RenderLicences}" } },
                        "EndpointArn": { "Value": { "Fn::GetAtt": ["RenderLicences", "Arn"] } },
                        "EndpointStatus": {
                            "Value": { "Fn::GetAtt": ["RenderLicences", "Status"] },
                        },
                        "EndpointDnsName": {
                            "Value": { "Fn::GetAtt": ["RenderLicences", "DnsName"] },
                        },
                        "ProductRef": { "Value": { "Ref": "Maya" } },
                        "ProductVendor": { "Value": { "Fn::GetAtt": ["Maya", "Vendor"] } },
                        "ProductFamily": { "Value": { "Fn::GetAtt": ["Maya", "Family"] } },
                        "ProductPort": { "Value": { "Fn::GetAtt": ["Maya", "Port"] } },
                    },
                })
                .to_string()
            },
            endpoint_arn_outputs: &["EndpointRef", "EndpointArn", "EndpointSubbed"],
            products: &[
                ("Maya", "maya-2026"),
                ("Houdini", "houdini-20.5"),
                ("Redshift", "redshift-2027"),
            ],
            declared_tags: &[("owner", "studio"), ("tier", "render")],
            stack_tags: &[("cost-centre", "vfx")],
        },
        // The YAML spelling with the short-form intrinsics, one tag, and a product of a family
        // licensed on its own port.
        Row {
            case: "the YAML spelling with short-form intrinsics",
            region: "ap-northeast-1",
            endpoint_logical_id: "Licences",
            template: || {
                "\
Resources:
  Licences:
    Type: AWS::Deadline::LicenseEndpoint
    Properties:
      VpcId: vpc-0yaml00000000001
      SubnetIds:
        - subnet-0yaml000000001
      SecurityGroupIds:
        - sg-0yaml0000000000001
      Tags:
        - Key: team
          Value: lighting
  Karma:
    Type: AWS::Deadline::MeteredProduct
    Properties:
      LicenseEndpointId: !GetAtt Licences.LicenseEndpointId
      ProductId: karma-21.0
Outputs:
  EndpointRef:
    Value: !Ref Licences
  EndpointId:
    Value: !GetAtt Licences.LicenseEndpointId
  EndpointArn:
    Value: !GetAtt Licences.Arn
  EndpointStatus:
    Value: !GetAtt Licences.Status
  EndpointDnsName:
    Value: !GetAtt Licences.DnsName
  ProductRef:
    Value: !Ref Karma
  ProductVendor:
    Value: !GetAtt Karma.Vendor
  ProductFamily:
    Value: !GetAtt Karma.Family
  ProductPort:
    Value: !GetAtt Karma.Port
"
                .to_string()
            },
            endpoint_arn_outputs: &["EndpointRef", "EndpointArn"],
            products: &[("Karma", "karma-21.0")],
            declared_tags: &[("team", "lighting")],
            stack_tags: &[("env", "test")],
        },
    ]
}

/// A template declaring only published Deadline Cloud types is ACCEPTED, the stack settles
/// `CREATE_COMPLETE`, every identifier it publishes resolves in AWS Deadline Cloud itself, and
/// deleting the stack takes the endpoint and its metered products away again.
#[tokio::test]
async fn a_declared_deadline_licence_estate_is_created_read_back_and_deleted() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = build_router();
        let case = row.case;
        let region = row.region;
        let stack_name = format!("deadline-licensing-{index}");

        let mut members = vec![
            ("StackName".to_string(), stack_name.clone()),
            ("TemplateBody".to_string(), (row.template)()),
        ];
        for (position, (key, value)) in row.stack_tags.iter().enumerate() {
            let slot = position + 1;
            members.push((format!("Tags.member.{slot}.Key"), (*key).to_string()));
            members.push((format!("Tags.member.{slot}.Value"), (*value).to_string()));
        }
        let (status, body) = cloudformation(&router, region, "CreateStack", &members).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — both types are ones \
             CloudFormation publishes — got {status} with body {body}"
        );

        let (stack_status, described) = settled_stack(&router, region, &stack_name).await;
        assert_eq!(
            stack_status,
            "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {described} with \
             failures {}",
            failure_reasons(&router, region, &stack_name).await
        );

        // The physical id a client lists the stack's resources for is the ARN AWS Deadline Cloud
        // holds the endpoint under, built around the id it minted — not the generated name the
        // stack would mint for a resource whose identifier it had to choose.
        let (status, listed) = on_stack(&router, region, "ListStackResources", &stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListStackResources, got {status} with body \
             {listed}"
        );
        let physical_ids = physical_ids_of(&listed);
        let published_arn = physical_ids
            .get(row.endpoint_logical_id)
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: no physical id for {} in {listed}",
                    row.endpoint_logical_id
                )
            });
        assert!(
            !published_arn.contains(&stack_name)
                && !published_arn.contains(row.endpoint_logical_id),
            "case {case:?}: expected nothing of the generated <stack>-<logical-id>-<suffix> name \
             in the published identifier, got {published_arn:?}"
        );

        // The id that ARN is built around is the one that service minted, of the form its own
        // model fixes, and the type publishes it beside the ARN.
        let outputs = outputs_of(&described);
        let endpoint_id = outputs.get("EndpointId").cloned().unwrap_or_default();
        assert!(
            is_license_endpoint_id(&endpoint_id),
            "case {case:?}: expected a minted licence-endpoint id of the modelled form, got \
             {endpoint_id:?}"
        );
        let expected_arn = license_endpoint_arn(region, &endpoint_id);
        assert_eq!(
            published_arn, expected_arn,
            "case {case:?}: expected the published identifier to be the ARN that service holds \
             the endpoint under, got {published_arn:?}"
        );

        // Every reader of the endpoint's identity carries that same string.
        for key in row.endpoint_arn_outputs {
            assert_eq!(
                outputs.get(*key).map(String::as_str),
                Some(expected_arn.as_str()),
                "case {case:?}: expected output {key:?} to be the published ARN {expected_arn}, \
                 got {outputs:?}"
            );
        }

        // The identifier resolves in the service that OWNS the endpoint, which reports it
        // serving licences and answers the very ARN and DNS name the stack published.
        let (status, reported) = reported_endpoint(&router, region, &endpoint_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Deadline Cloud to hold the published endpoint \
             {endpoint_id}, got {status} with {reported}"
        );
        assert_eq!(
            reported.get("arn").and_then(Value::as_str),
            Some(expected_arn.as_str()),
            "case {case:?}: expected that service to hold the endpoint under the published ARN, \
             got {reported}"
        );
        assert_eq!(
            outputs.get("EndpointStatus").map(String::as_str),
            Some(ENDPOINT_READY),
            "case {case:?}: expected the published status to be the one that service reports for \
             a settled endpoint, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("EndpointDnsName").map(String::as_str),
            reported.get("dnsName").and_then(Value::as_str),
            "case {case:?}: expected the published DNS name to be the one that service announces \
             the endpoint at, got {outputs:?} against {reported}"
        );
        for property in ["vpcId", "subnetIds", "securityGroupIds"] {
            assert!(
                reported.get(property).is_some(),
                "case {case:?}: expected that service's report of {endpoint_id} to carry \
                 {property}, got {reported}"
            );
        }

        // Each metered product is really bound in that service, and each publishes the catalogue
        // row that service holds for it rather than a stand-in.
        let metered = metered_product_ids(&router, region, &endpoint_id).await;
        let mut expected: Vec<String> = row
            .products
            .iter()
            .map(|(_, product_id)| (*product_id).to_string())
            .collect();
        expected.sort();
        assert_eq!(
            metered, expected,
            "case {case:?}: expected AWS Deadline Cloud to meter exactly the declared products \
             {expected:?} against {endpoint_id}, got {metered:?}"
        );
        for (logical_id, product_id) in row.products {
            let published = physical_ids.get(*logical_id).cloned().unwrap_or_else(|| {
                panic!("case {case:?}: no physical id for {logical_id} in {listed}")
            });
            assert_eq!(
                published,
                metered_product_arn(region, &endpoint_id, product_id),
                "case {case:?} / {logical_id}: expected the ARN the binding is addressed by, got \
                 {published:?}"
            );
        }
        for key in ["ProductVendor", "ProductFamily", "ProductPort"] {
            let value = outputs.get(key).cloned().unwrap_or_default();
            assert!(
                !value.is_empty() && !value.contains("is not available"),
                "case {case:?}: expected output {key:?} to carry what that service publishes for \
                 the product, got {value:?}"
            );
        }
        let (_, first_product) = row.products[0];
        assert_eq!(
            outputs.get("ProductRef").map(String::as_str),
            Some(metered_product_arn(region, &endpoint_id, first_product).as_str()),
            "case {case:?}: expected the metered product's `Ref` to be the ARN the binding is \
             addressed by, got {outputs:?}"
        );

        // The tags the declaration asked for reached that service too, on the handle the stack
        // published, beside the stack's own — CloudFormation propagates a stack's `Tags` to the
        // resources it creates.
        let held = deadline_tags(&router, region, &expected_arn).await;
        for (key, value) in row.declared_tags.iter().chain(row.stack_tags.iter()) {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected AWS Deadline Cloud to hold tag {key:?}={value:?} on \
                 {endpoint_id}, got {held:?}"
            );
        }

        // Deleting the stack takes the estate away in that service itself.
        let (status, deleted) = on_stack(&router, region, "DeleteStack", &stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
        );
        let described = deleted_stack(&router, region, &stack_name).await;
        let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
        assert!(
            stack_status.is_empty() || stack_status == "DELETE_COMPLETE",
            "case {case:?}: expected the stack to be deleted, got {stack_status:?} with \
             {described}"
        );
        let (status, refused) = reported_endpoint(&router, region, &endpoint_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected AWS Deadline Cloud to hold no licence endpoint \
             {endpoint_id} once the stack is deleted, got {status} with {refused}"
        );
    }
}

/// A product id the owning service's published catalogue holds no row for is refused BY THAT
/// SERVICE, which fails the resource and rolls the stack back — never by template validation,
/// which is reserved for a resource TYPE CloudFormation publishes none of. Nothing is left
/// behind: the licence endpoint the rollback removed is no longer one that service holds.
#[tokio::test]
async fn an_unsupported_product_id_is_refused_by_the_owning_service_and_rolls_the_stack_back() {
    let router = build_router();
    let case = "an unpublished product id";
    let region = "us-east-1";
    let stack_name = "deadline-unsupported-product";
    let template = json!({
        "Resources": {
            "LicenseEndpoint": {
                "Type": "AWS::Deadline::LicenseEndpoint",
                "Properties": {
                    "VpcId": "vpc-0bad00000000000001",
                    "SubnetIds": ["subnet-0bad0000000001"],
                    "SecurityGroupIds": ["sg-0bad000000000000001"],
                },
            },
            "Unsupported": {
                "Type": "AWS::Deadline::MeteredProduct",
                "Properties": {
                    "LicenseEndpointId": {
                        "Fn::GetAtt": ["LicenseEndpoint", "LicenseEndpointId"],
                    },
                    // Matches the modelled `MeteredProductId` pattern and names no row of the
                    // published catalogue, so only the owning service can refuse it.
                    "ProductId": "notaproduct-1",
                },
            },
        },
    })
    .to_string();

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName".to_string(), stack_name.to_string()),
            ("TemplateBody".to_string(), template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — the types are ones a template may \
         declare — got {status} with body {body}"
    );
    assert!(
        !body.contains("Unrecognized resource types"),
        "case {case:?}: expected no template-format refusal of a published type, got {body}"
    );

    let (stack_status, described) = settled_stack(&router, region, stack_name).await;
    assert!(
        stack_status.starts_with("ROLLBACK") || stack_status == "CREATE_FAILED",
        "case {case:?}: expected the stack to fail and roll back on the resource's own refusal, \
         got {stack_status:?} with {described}"
    );
    let reasons = failure_reasons(&router, region, stack_name).await;
    assert!(
        reasons.contains(
            "The request contains the following problems: ['Product id \"notaproduct-1\" does not \
             correspond to a supported product']"
        ),
        "case {case:?}: expected the decisive event to carry the owning service's own refusal of \
         the product id, got {reasons:?}"
    );

    // Nothing is left behind: the rollback removed the licence endpoint it had created.
    let (status, listed) = deadline(&router, region, "GET", ENDPOINTS_PATH).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListLicenseEndpoints to answer 200, got {status} with {listed}"
    );
    let remaining = listed
        .get("licenseEndpoints")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        remaining, 0,
        "case {case:?}: expected no licence endpoint to be left behind, got {listed}"
    );
}
