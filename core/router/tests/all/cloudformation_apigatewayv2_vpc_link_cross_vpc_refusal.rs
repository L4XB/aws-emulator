// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack whose `AWS::ApiGatewayV2::VpcLink` names security groups of a VPC
//! other than the one its subnets are in is REFUSED at deploy time and rolled back.
//!
//! The rule under test: **a VPC link's network interfaces live in the one VPC its subnets
//! name, and the security groups applied to those interfaces belong to that same VPC, so
//! API Gateway v2 refuses a create whose security groups belong to another VPC with 400
//! `BadRequestException` — and a stack declaring such a link fails that resource and rolls
//! back, leaving no link behind, while the same declaration whose groups are in the subnets'
//! VPC deploys and is listed.** The failed resource's reason is the refusal as that provider
//! reports one: API Gateway v2's own sentence, the diagnostic its SDK client words for the
//! refused call, and the `HandlerErrorCode` class the provider files it under. Three crates
//! have to agree for the rule to hold
//! (CloudFormation makes the call and reports the failure, API Gateway v2 refuses it, and
//! Amazon EC2 owns the subnets and the groups whose VPCs decide it), so the suite lives here
//! rather than in any of them.
//!
//! The rows differ along what the rule generalises over: whether the groups a declaration
//! names belong to the subnets' VPC or to another one, how many groups it names, where in
//! the list the group of the other VPC sits, how many subnets the placement has, and how many
//! other VPCs the groups come from.
//!
//! The refusal is also the PROVIDER's rather than a refusal of the template: only the service
//! that owns the subnets and the groups can settle which VPC each is in, so CloudFormation
//! takes the declaration, asks the provider to create the link, and reports what that
//! provider answered — which is the second test here.
//!
//! Every subnet and group id a row names was MINTED by Amazon EC2 itself, and every expected
//! value is computed from what the row declares or read from the owning service, never from
//! the answer being checked.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_provisions_cleanroomsml_training_datasets::quoted_and_class;
use crate::query_wire::form_encode;

/// The Region every request below is signed for, and so the Region the network, the stack
/// and the link belong to.
const REGION: &str = "us-east-2";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The terminal statuses a stack rests in: one that created everything it declared, and one
/// whose create was refused and undone.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The event status the resource whose create was refused records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The logical id every template below declares its link under.
const LINK: &str = "Link";

/// The sentence API Gateway v2 refuses a link whose security groups are not in the VPC its
/// subnets place it in with, spelled here as the service answers it so this suite pins the
/// wording rather than mirroring the emulator's own constant.
const NOT_ONE_VPC: &str = "All subnets and security groups should be in the same VPC";

/// The status API Gateway v2 refuses such a create with
/// (`smithy_query(query="operation", operation="CreateVpcLink")`: `BadRequestException`,
/// `httpError` 400), and the error code it answers it under.
const REFUSED_STATUS: u16 = 400;
const BAD_REQUEST: &str = "BadRequestException";

/// The name this type's provider's own SDK client reports the API Gateway v2 control plane
/// under, which is what the relayed diagnostic names.
const APIGATEWAYV2_SDK_NAME: &str = "AmazonApiGatewayV2";

/// The `HandlerErrorCode` class this provider files such a refusal under.
const GENERAL_SERVICE_EXCEPTION: &str = "GeneralServiceException";

/// How long a poll waits for a condition before giving up — generous, because what it waits
/// for is a span the services' own clocks owe rather than anything this test measures.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll pauses before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One emulator carrying the three services this suite exercises over ONE shared engine, as
/// the production router mounts them.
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
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request here; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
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
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one API Gateway v2 operation over its restJson1 wire.
async fn apigatewayv2(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let sent = body.map_or_else(Bytes::new, |document| Bytes::from(document.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("apigateway.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("apigateway"))
        .body(sent)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    // The error SHAPE a `restJson1` failure names travels in `x-amzn-errortype` while its body
    // carries the exception's own modelled members; the header is folded onto the document under
    // the member a body of the AWS JSON families would have named it in.
    let named = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mut answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    if let (Some(named), Value::Object(members)) = (named, &mut answered) {
        members
            .entry("__type")
            .or_insert_with(|| Value::String(named));
    }
    (status, answered)
}

/// One ec2Query action that must succeed, answered with its XML body.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must succeed, got {status} with {text}"
    );
    text
}

/// One VPC the account really holds: its subnets, one per entry of `zones`, and one security
/// group of it — every id minted through EC2's own operations.
struct Network {
    subnets: Vec<String>,
    group: String,
}

async fn network(router: &MultiServiceRouter, second_octet: u8, zones: &[&str]) -> Network {
    let cidr = format!("10.{second_octet}.0.0/16");
    let vpc = crate::query_wire::element(
        &ec2(router, "CreateVpc", &[("CidrBlock", &cidr)]).await,
        "vpcId",
    );
    let mut subnets = Vec::new();
    for (index, zone) in zones.iter().enumerate() {
        let subnet_cidr = format!("10.{second_octet}.{}.0/24", index + 1);
        subnets.push(crate::query_wire::element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", subnet_cidr.as_str()),
                    ("AvailabilityZone", zone),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    let group = crate::query_wire::element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("VpcId", vpc.as_str()),
                ("GroupName", &format!("vpclink-{second_octet}")),
                ("GroupDescription", "the security group of the link"),
            ],
        )
        .await,
        "groupId",
    );
    Network { subnets, group }
}

/// The template one row deploys: a single `AWS::ApiGatewayV2::VpcLink` over the subnets and
/// groups the row states.
fn template(name: &str, subnets: &[String], groups: &[String]) -> String {
    json!({
        "Resources": {
            LINK: {
                "Type": "AWS::ApiGatewayV2::VpcLink",
                "Properties": {
                    "Name": name,
                    "SubnetIds": subnets,
                    "SecurityGroupIds": groups,
                },
            },
        },
    })
    .to_string()
}

/// Poll `DescribeStacks` until the stack reports a TERMINAL status, and answer it.
///
/// Waits for the CONDITION rather than for a span: a stack settles when the creates it made
/// have been answered and, for one that failed, undone.
async fn settled(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut last = String::new();
    while Instant::now() < deadline {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {body}"
        );
        let reported =
            crate::cloudformation_provisions_stack_resources::xml_text(&body, "StackStatus")
                .unwrap_or_default();
        if reported == CREATE_COMPLETE || reported == ROLLBACK_COMPLETE {
            return reported;
        }
        last = format!("{reported} with {body}");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: expected the stack to settle, last saw {last}");
}

/// One event the stack recorded for the link: the status it moved to, and the reason it
/// carries (a status the stack reached without one carries `None`).
#[derive(Clone, Debug)]
struct Event {
    status: String,
    reason: Option<String>,
}

/// Every event the stack recorded for the link, as `DescribeStackEvents` reports them.
async fn link_events(router: &MultiServiceRouter, case: &str, stack_name: &str) -> Vec<Event> {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with {body}"
    );
    let first = |member: &str, name: &str| {
        crate::query_wire::elements(member, name)
            .into_iter()
            .next()
    };
    crate::query_wire::members_of(&body)
        .into_iter()
        .filter(|member| first(member, "LogicalResourceId").as_deref() == Some(LINK))
        .filter_map(|member| {
            Some(Event {
                status: first(member, "ResourceStatus")?,
                reason: first(member, "ResourceStatusReason"),
            })
        })
        .collect()
}

/// The `ResourceStatusReason` the stack recorded on the link's `CREATE_FAILED` event.
async fn create_failed_reason(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let events = link_events(router, case, stack_name).await;
    events
        .iter()
        .filter(|event| event.status == CREATE_FAILED)
        .find_map(|event| event.reason.clone())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a {CREATE_FAILED} event for {LINK:?} carrying a reason, \
                 got {events:?}"
            )
        })
}

/// The names of every VPC link the account holds, as `GetVpcLinks` reports them.
async fn listed_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = apigatewayv2(router, "GET", "/v2/vpclinks", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetVpcLinks, got {status} with {body}"
    );
    body.get("items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an items list in {body}"))
        .iter()
        .map(|item| {
            item.get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Which VPC the groups a row declares come from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Groups {
    /// The group of the VPC the row's subnets are in: the deployable control.
    OwnVpc,
    /// The group of a second VPC the client created, alone.
    OtherVpc,
    /// The subnets' own group first, the second VPC's after it.
    OwnThenOther,
    /// The second VPC's group first, the subnets' own after it.
    OtherThenOwn,
}

/// One row: the groups the declaration names and whether that stack can deploy.
struct Row {
    case: &'static str,
    groups: Groups,
    deployable: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the group of the subnets' own VPC",
        groups: Groups::OwnVpc,
        deployable: true,
    },
    Row {
        case: "one group of another VPC",
        groups: Groups::OtherVpc,
        deployable: false,
    },
    Row {
        case: "the group of another VPC after the subnets' own",
        groups: Groups::OwnThenOther,
        deployable: false,
    },
    Row {
        case: "the group of another VPC before the subnets' own",
        groups: Groups::OtherThenOwn,
        deployable: false,
    },
];

#[tokio::test(flavor = "multi_thread")]
async fn a_stack_whose_link_mixes_two_vpcs_is_refused_and_rolled_back() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = build_router();
        let octet = u8::try_from(index + 1).expect("a small index");
        let own = network(&router, octet, &["us-east-2a", "us-east-2b"]).await;
        let other = network(&router, octet + 100, &["us-east-2a"]).await;
        let groups: Vec<String> = match row.groups {
            Groups::OwnVpc => vec![own.group.clone()],
            Groups::OtherVpc => vec![other.group.clone()],
            Groups::OwnThenOther => vec![own.group.clone(), other.group.clone()],
            Groups::OtherThenOwn => vec![other.group.clone(), own.group.clone()],
        };

        let stack_name = format!("apigwv2-vpclink-vpcs-{index}");
        let link_name = format!("{stack_name}-link");
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", &stack_name),
                ("TemplateBody", &template(&link_name, &own.subnets, &groups)),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
        );

        let reached = settled(&router, case, &stack_name).await;
        let expected = match row.deployable {
            true => CREATE_COMPLETE,
            false => ROLLBACK_COMPLETE,
        };
        assert_eq!(
            reached, expected,
            "case {case:?}: expected the stack to settle at {expected}, got {reached}"
        );

        let listed = listed_names(&router, case).await;
        if row.deployable {
            // The control: the link really exists in the service that owns it, under the
            // name the declaration asked for.
            assert!(
                listed.contains(&link_name),
                "case {case:?}: expected GetVpcLinks to list the link {link_name:?}, got \
                 {listed:?}"
            );
            continue;
        }

        // A refused create left NO link behind — the whole point of the rollback.
        assert!(
            !listed.contains(&link_name),
            "case {case:?}: expected no VPC link named {link_name:?} after the rollback, got \
             {listed:?}"
        );

        // ... and the failure a client triages the deploy by names the refusal: API Gateway
        // v2's own sentence for a link that mixes two VPCs, with the diagnostic this
        // provider's SDK client words for the refused call, inside the envelope
        // CloudFormation reports a provider's own refusal in.
        let reason = create_failed_reason(&router, case, &stack_name).await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, GENERAL_SERVICE_EXCEPTION,
            "case {case:?}: expected the {GENERAL_SERVICE_EXCEPTION} class, got {class:?} in \
             {reason:?}"
        );
        // The id of the refused call is one value per run, so what is asserted is the fixed
        // text around it.
        let opens = format!(
            "{NOT_ONE_VPC} (Service: {APIGATEWAYV2_SDK_NAME}; Status Code: {REFUSED_STATUS}; \
             Error Code: {BAD_REQUEST}; Request ID: "
        );
        assert!(
            quoted.starts_with(&opens) && quoted.ends_with("; Proxy: null)"),
            "case {case:?}: expected {opens:?} then the refused call's id and \
             \"; Proxy: null)\", got {quoted:?}"
        );
    }
}

/// The status a resource records when its provider has been asked to create it.
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

#[tokio::test(flavor = "multi_thread")]
async fn the_mixed_vpc_refusal_is_the_providers_and_not_an_early_template_refusal() {
    // The SAME rule, read on the other side: the one VPC a link's interfaces and their groups
    // share is a fact only the service that OWNS the subnets and the groups can settle, so
    // CloudFormation cannot decide it from the template text — it takes the declaration,
    // asks the provider to create the link, and reports the refusal that provider answered.
    // What this pins beyond the rows above is therefore the SHAPE of the deployment: the
    // declaration is ACCEPTED (a stack is created and names itself in its answer), the link's
    // own event trail records the create the provider was asked for as well as the refusal it
    // answered, and the sentence the stack reports is the one API Gateway v2 answers the very
    // same request with when a client makes it directly.
    //
    // It also carries two placements the rows above do not: a single-subnet placement, and
    // groups of TWO VPCs neither of which is the subnets' own.
    let case = "two groups, each of a VPC other than the single subnet's";
    let router = build_router();
    let own = network(&router, 60, &["us-east-2a"]).await;
    let first_other = network(&router, 160, &["us-east-2a"]).await;
    let second_other = network(&router, 161, &["us-east-2b"]).await;
    let groups = vec![first_other.group.clone(), second_other.group.clone()];

    let stack_name = "apigwv2-vpclink-handler-refusal";
    let link_name = format!("{stack_name}-link");
    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", &template(&link_name, &own.subnets, &groups)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
    );
    // The declaration was TAKEN: a stack exists under the name it was created with, which is
    // what an early refusal of the template would not have left behind.
    let stack_id = crate::query_wire::element(&body, "StackId");
    assert!(
        stack_id.contains(stack_name),
        "case {case:?}: expected the created stack to name {stack_name:?} in its StackId, got \
         {stack_id:?}"
    );

    let reached = settled(&router, case, stack_name).await;
    assert_eq!(
        reached, ROLLBACK_COMPLETE,
        "case {case:?}: expected the stack to settle at {ROLLBACK_COMPLETE}, got {reached}"
    );

    // The link's own trail: the provider was ASKED (a create opened the resource, carrying no
    // reason of its own) and it answered a refusal (one create failed, carrying it) — which is
    // what an early refusal of the declaration, decided before any provider ran, would not
    // record.
    let events = link_events(&router, case, stack_name).await;
    let started: Vec<&Event> = events
        .iter()
        .filter(|event| event.status == CREATE_IN_PROGRESS)
        .collect();
    let failed: Vec<&Event> = events
        .iter()
        .filter(|event| event.status == CREATE_FAILED)
        .collect();
    // The stream is newest first, so the LAST of the creates recorded is the one that opened
    // the resource. A provider's call that is in flight may record a create of its own beside
    // it, which is why the count is not held to one.
    let opened = started.last().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a {CREATE_IN_PROGRESS} event for {LINK:?}, got {events:?}"
        )
    });
    assert_eq!(
        failed.len(),
        1,
        "case {case:?}: expected exactly one {CREATE_FAILED} event for {LINK:?}, got {events:?}"
    );
    assert!(
        opened.reason.is_none(),
        "case {case:?}: expected the create that opened the resource to carry no reason, got \
         {events:?}"
    );
    assert!(
        failed[0].reason.is_some(),
        "case {case:?}: expected the refusal to carry a reason, got {events:?}"
    );

    // The refusal the trail reports is the provider's, in the envelope CloudFormation words a
    // provider's own refusal in.
    let reason = create_failed_reason(&router, case, stack_name).await;
    let (quoted, class) = quoted_and_class(case, &reason);
    assert_eq!(
        class, GENERAL_SERVICE_EXCEPTION,
        "case {case:?}: expected the {GENERAL_SERVICE_EXCEPTION} class, got {class:?} in \
         {reason:?}"
    );
    assert!(
        quoted.starts_with(NOT_ONE_VPC),
        "case {case:?}: expected the quoted exception to open with API Gateway v2's own \
         sentence {NOT_ONE_VPC:?}, got {quoted:?}"
    );

    // Nothing was left behind, under the declared name or any other: the account holds no
    // link at all after the rollback.
    let listed = listed_names(&router, case).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected no VPC link after the rollback, got {listed:?}"
    );

    // And the very same request a client makes DIRECTLY is refused the same way: the status,
    // the error code and the sentence the stack's reason quoted.
    let (status, refused) = apigatewayv2(
        &router,
        "POST",
        "/v2/vpclinks",
        Some(json!({
            "name": link_name,
            "subnetIds": own.subnets,
            "securityGroupIds": groups,
        })),
    )
    .await;
    assert_eq!(
        status, REFUSED_STATUS,
        "case {case:?}: expected {REFUSED_STATUS} from CreateVpcLink, got {status} with \
         {refused}"
    );
    let code = refused
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        code, BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST} from CreateVpcLink, got {refused}"
    );
    assert_eq!(
        refused.get("message").and_then(Value::as_str),
        Some(NOT_ONE_VPC),
        "case {case:?}: expected the one-VPC sentence from CreateVpcLink, got {refused}"
    );
    let listed = listed_names(&router, case).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected the refused create to write no VPC link, got {listed:?}"
    );
}
