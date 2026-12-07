// SPDX-License-Identifier: CC0-1.0

//! What a CLUSTER reports as its `attachments`: the managed scaling plan Amazon ECS provisioned
//! for each capacity provider associated with it, over the whole mounted service set the binary
//! assembles.
//!
//! The RULE under test, from `Cluster$attachments`' own documentation ("The resources attached
//! to a cluster. When using a capacity provider with a cluster, the capacity provider and
//! associated resources are returned as cluster attachments") read together with
//! `ManagedScaling`'s ("When managed scaling is turned on, Amazon ECS manages the scale-in and
//! scale-out actions of the Auto Scaling group. Amazon ECS manages a target tracking scaling
//! policy using an Amazon ECS managed CloudWatch metric ... If managed scaling is off, the user
//! must manage the scaling of the Auto Scaling group"):
//!
//! > **A cluster reports ONE attachment per associated capacity provider Amazon ECS provisioned
//! > a managed scaling plan for — naming that provider and the plan itself, which is the scaling
//! > policy Amazon EC2 Auto Scaling reports on the provider's group — and reports none for a
//! > provider it provisioned nothing for.** The attachment FOLLOWS the plan: a re-target leaves
//! > the same attachment, and turning managed scaling off or taking the association away
//! > withdraws it with the plan it named.
//!
//! Why the suite lives beside the router: three crates have to agree over one engine for any of
//! this to hold. Amazon EC2 holds the launch template, Amazon EC2 Auto Scaling owns the group
//! and the policy `DescribePolicies` reports, and Amazon ECS owns the provider, the plan it
//! manages and the cluster that attaches it. Every value asserted is read back through an owning
//! service's own API — the plan name on the attachment is held against the policy name that
//! service reports, so a cluster can never attach a plan nobody holds.
//!
//! The rows differ along what the rule generalises over: how many providers a cluster is
//! associated with, how many of them have managed scaling on, and whether the cluster is
//! associated with any at all.
//!
//! Every wait here ends on the CONDITION a client polls for, never on a span of the clock; the
//! deadline is only there so a convergence that never happens fails the case instead of hanging
//! it.

use std::collections::BTreeMap;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder and element readers this test crate keeps for awsQuery suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{block_of, element, elements, form_encode};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The API versions an ec2Query and an Auto Scaling request carries.
const EC2_API_VERSION: &str = "2016-11-15";
const ASG_VERSION: &str = "2011-01-01";

/// The `X-Amz-Target` prefix Amazon ECS's model fixes (service shape
/// `AmazonEC2ContainerServiceV20141113`).
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

/// The access key id of the account's own published credential.
const ACCOUNT_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The AMI and instance type the launch template below names.
const IMAGE_ID: &str = "ami-0abcdef1234567890";
const INSTANCE_TYPE: &str = "t3.micro";

/// The launch template every group of this suite launches from.
const TEMPLATE: &str = "ecsclusterattachment-template";

/// What the attachment of a managed scaling plan IS, spelled out here rather than imported from
/// the implementation, so a wrong constant in the implementation cannot make a test pass.
const PLAN_ATTACHMENT_TYPE: &str = "asp";
const PLAN_ATTACHMENT_STATUS: &str = "CREATED";
const PROVIDER_DETAIL: &str = "capacityProviderName";
const PLAN_DETAIL: &str = "scalingPlanName";

/// `Cluster$attachmentsStatus` once an association has been applied.
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// How often a poll re-reads a surface it waits on, and how long it keeps trying. The deadline
/// is generous and only here so a failure is a failure rather than a hang.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);
const POLL_BUDGET: std::time::Duration = std::time::Duration::from_secs(60);

/// The whole emulator over one engine, exactly as the binary assembles it.
fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(engine);
    // Signature verification is the front door's concern, not this suite's: the credential
    // scope in the `Authorization` header is what names the caller.
    router.set_request_authentication(false);
    router
}

/// One form body: the action, the version and the parameters.
fn form(action: &str, version: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// Send one form-encoded request to `signing_name`, signed by the account's own credential.
async fn form_call(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One ec2Query action that must succeed.
async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = form_call(router, "ec2", form(action, EC2_API_VERSION, params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must succeed, got {status} with {body}"
    );
    body
}

/// One Auto Scaling action that must succeed.
async fn asg(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = form_call(router, "autoscaling", form(action, ASG_VERSION, params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 Auto Scaling {action} must succeed, got {status} with {body}"
    );
    body
}

/// One Amazon ECS call that must answer 200.
async fn ecs_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ECS_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/ecs/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let answer: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon ECS {operation} to answer 200, got {status} with {answer}"
    );
    answer
}

/// The network and the launch template every group of this suite is built on, answered as the
/// subnet the groups place their instances in.
async fn seed_launch_source(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = element(
        &ec2(router, case, "CreateVpc", &[("CidrBlock", "10.93.0.0/16")]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.93.1.0/24"),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    );
    ec2(
        router,
        case,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", TEMPLATE),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
    )
    .await;
    subnet
}

/// One Auto Scaling group holding no instances, created through that service's own API and
/// answered by the ARN that service minted for it — which is what a capacity provider names.
async fn given_group(router: &MultiServiceRouter, case: &str, subnet: &str, name: &str) -> String {
    asg(
        router,
        case,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", name),
            ("MinSize", "0"),
            ("MaxSize", "2"),
            ("DesiredCapacity", "0"),
            ("LaunchTemplate.LaunchTemplateName", TEMPLATE),
            ("VPCZoneIdentifier", subnet),
        ],
    )
    .await;
    let described = asg(
        router,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    element(&described, "AutoScalingGroupARN")
}

/// One capacity provider over `group_arn`, with managed scaling in `status`.
async fn given_provider(
    router: &MultiServiceRouter,
    case: &str,
    provider: &str,
    group_arn: &str,
    status: &str,
) {
    ecs_ok(
        router,
        case,
        "CreateCapacityProvider",
        &json!({
            "name": provider,
            "autoScalingGroupProvider": {
                "autoScalingGroupArn": group_arn,
                "managedScaling": { "status": status, "targetCapacity": 100 },
                "managedTerminationProtection": "DISABLED",
            },
        }),
    )
    .await;
}

/// Associate `providers` with `cluster`, through the operation that owns the association.
async fn associate(router: &MultiServiceRouter, case: &str, cluster: &str, providers: &[&str]) {
    ecs_ok(
        router,
        case,
        "PutClusterCapacityProviders",
        &json!({
            "cluster": cluster,
            "capacityProviders": providers,
            "defaultCapacityProviderStrategy": [],
        }),
    )
    .await;
}

/// The cluster as `DescribeClusters` reports it, with `include` naming `ATTACHMENTS`.
async fn described_cluster(router: &MultiServiceRouter, case: &str, cluster: &str) -> Value {
    let read = ecs_ok(
        router,
        case,
        "DescribeClusters",
        &json!({ "clusters": [cluster], "include": ["ATTACHMENTS"] }),
    )
    .await;
    read["clusters"][0].clone()
}

/// ONE attachment as a client reads it off a described cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Attachment {
    id: String,
    attachment_type: String,
    status: String,
    /// `Attachment$details`, by detail name.
    details: BTreeMap<String, String>,
}

/// The attachments the cluster reports, in the order it reports them.
fn attachments_of(cluster: &Value) -> Vec<Attachment> {
    cluster["attachments"]
        .as_array()
        .map(|attachments| {
            attachments
                .iter()
                .map(|attachment| Attachment {
                    id: attachment["id"].as_str().unwrap_or_default().to_string(),
                    attachment_type: attachment["type"].as_str().unwrap_or_default().to_string(),
                    status: attachment["status"].as_str().unwrap_or_default().to_string(),
                    details: attachment["details"]
                        .as_array()
                        .map(|details| {
                            details
                                .iter()
                                .map(|detail| {
                                    (
                                        detail["name"].as_str().unwrap_or_default().to_string(),
                                        detail["value"].as_str().unwrap_or_default().to_string(),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The capacity providers the cluster's attachments name, in the order they are reported.
fn attached_providers(attachments: &[Attachment]) -> Vec<String> {
    attachments
        .iter()
        .map(|attachment| {
            attachment
                .details
                .get(PROVIDER_DETAIL)
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

/// The cluster's attachments once they name exactly `wanted`, and its attachments update has
/// landed — looked at again until both hold, or the budget runs out.
async fn settled_attachments(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    wanted: &[&str],
) -> Vec<Attachment> {
    let expected: Vec<String> = wanted.iter().map(|name| (*name).to_string()).collect();
    let deadline = std::time::Instant::now() + POLL_BUDGET;
    loop {
        let read = described_cluster(router, case, cluster).await;
        let attachments = attachments_of(&read);
        let landed = read["attachmentsStatus"].as_str() == Some(UPDATE_COMPLETE);
        if landed && attached_providers(&attachments) == expected {
            return attachments;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected {cluster} to attach the managed scaling plan of each of \
             {wanted:?} and its attachments update to land, got {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The scaling policies Amazon EC2 Auto Scaling reports on `group`, by name.
async fn policy_names(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let body = asg(
        router,
        case,
        "DescribePolicies",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    elements(&body, "PolicyName")
}

/// The ONE policy Amazon ECS manages on `group` once that service reports it — looked at again
/// until it does, or the budget runs out.
async fn settled_policy_name(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let deadline = std::time::Instant::now() + POLL_BUDGET;
    loop {
        let names = policy_names(router, case, group).await;
        assert!(
            names.len() <= 1,
            "case {case:?}: expected at most one scaling policy on {group}, got {names:?}"
        );
        if let Some(name) = names.into_iter().next() {
            return name;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected Amazon ECS to hold a managed scaling policy on {group}, \
             and that group still holds none"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Hold one attachment to what the rule says it must be: the plan's own type and status, the
/// provider it was provisioned for, and the plan Amazon EC2 Auto Scaling reports on that
/// provider's group.
fn assert_attachment(case: &str, attachment: &Attachment, provider: &str, plan: &str) {
    assert_eq!(
        attachment.attachment_type, PLAN_ATTACHMENT_TYPE,
        "case {case:?}: expected the managed scaling plan of {provider} to attach as \
         {PLAN_ATTACHMENT_TYPE}, got {attachment:?}"
    );
    assert_eq!(
        attachment.status, PLAN_ATTACHMENT_STATUS,
        "case {case:?}: expected the plan attachment of {provider} to report \
         {PLAN_ATTACHMENT_STATUS}, got {attachment:?}"
    );
    assert!(
        !attachment.id.is_empty(),
        "case {case:?}: an attachment carries the identifier Amazon ECS minted for it, got \
         {attachment:?}"
    );
    assert_eq!(
        attachment.details.get(PROVIDER_DETAIL).map(String::as_str),
        Some(provider),
        "case {case:?}: expected the attachment to name {provider}, got {attachment:?}"
    );
    assert_eq!(
        attachment.details.get(PLAN_DETAIL).map(String::as_str),
        Some(plan),
        "case {case:?}: expected the attachment to name the plan {plan} Amazon EC2 Auto Scaling \
         holds on the provider's group, got {attachment:?}"
    );
}

/// One row of the association table: the providers a cluster is associated with, split by
/// whether Amazon ECS manages their scaling, and the groups behind them.
struct Row {
    case: &'static str,
    cluster: &'static str,
    /// `(provider, group)` pairs whose managed scaling is ENABLED, so Amazon ECS provisions a
    /// plan for each and the cluster attaches it.
    managed: &'static [(&'static str, &'static str)],
    /// `(provider, group)` pairs whose managed scaling is DISABLED: the caller manages the
    /// scaling of those groups, so nothing is provisioned and nothing is attached.
    unmanaged: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "one provider whose scaling Amazon ECS manages",
        cluster: "ecsattachone",
        managed: &[("cpattachonly", "ecsattach-one")],
        unmanaged: &[],
    },
    Row {
        case: "two providers, both managed: one plan each",
        cluster: "ecsattachpair",
        managed: &[
            ("cpattachalpha", "ecsattach-alpha"),
            ("cpattachbeta", "ecsattach-beta"),
        ],
        unmanaged: &[],
    },
    Row {
        case: "a managed provider beside one the caller scales itself",
        cluster: "ecsattachmixed",
        managed: &[("cpattachmanaged", "ecsattach-managed")],
        unmanaged: &[("cpattachmanual", "ecsattach-manual")],
    },
    Row {
        case: "every provider scaled by the caller: nothing provisioned, nothing attached",
        cluster: "ecsattachnone",
        managed: &[],
        unmanaged: &[("cpattachhands", "ecsattach-hands")],
    },
];

/// A cluster attaches the managed scaling plan of each associated provider Amazon ECS
/// provisioned one for, and nothing else.
#[tokio::test]
async fn a_cluster_attaches_the_managed_scaling_plan_of_each_associated_provider() {
    let router = router();
    let subnet = seed_launch_source(&router, "setup").await;
    for row in ROWS {
        let case = row.case;
        let mut associated: Vec<&str> = Vec::new();
        for &(provider, group) in row.managed.iter().chain(row.unmanaged) {
            let arn = given_group(&router, case, &subnet, group).await;
            let status = if row.managed.iter().any(|&(named, _)| named == provider) {
                "ENABLED"
            } else {
                "DISABLED"
            };
            given_provider(&router, case, provider, &arn, status).await;
            associated.push(provider);
        }
        ecs_ok(&router, case, "CreateCluster", &json!({ "clusterName": row.cluster })).await;
        associate(&router, case, row.cluster, &associated).await;

        let wanted: Vec<&str> = row.managed.iter().map(|(provider, _)| *provider).collect();
        let attachments = settled_attachments(&router, case, row.cluster, &wanted).await;
        assert_eq!(
            attachments.len(),
            row.managed.len(),
            "case {case:?}: expected one attachment per managed provider, got {attachments:?}"
        );
        for (attachment, &(provider, group)) in attachments.iter().zip(row.managed) {
            let plan = settled_policy_name(&router, case, group).await;
            assert_attachment(case, attachment, provider, &plan);
        }
        // An identity per attachment: two providers of one cluster are two attachments, not one
        // read twice.
        let ids: std::collections::BTreeSet<&str> = attachments
            .iter()
            .map(|attachment| attachment.id.as_str())
            .collect();
        assert_eq!(
            ids.len(),
            attachments.len(),
            "case {case:?}: every attachment carries its own identifier, got {attachments:?}"
        );
        // And a provider the caller scales itself has no plan to attach, which is also what
        // Amazon EC2 Auto Scaling says about its group.
        for &(provider, group) in row.unmanaged {
            let names = policy_names(&router, case, group).await;
            assert!(
                names.is_empty(),
                "case {case:?}: {provider} turns managed scaling off, so Amazon ECS holds no \
                 policy on {group}, got {names:?}"
            );
            assert!(
                !attached_providers(&attachments).contains(&provider.to_string()),
                "case {case:?}: expected no attachment for {provider}, got {attachments:?}"
            );
        }
        // `attachments` is what `include` `ATTACHMENTS` asks for: a read that does not ask gets
        // no such member at all.
        let plain = ecs_ok(
            &router,
            case,
            "DescribeClusters",
            &json!({ "clusters": [row.cluster] }),
        )
        .await;
        assert!(
            plain["clusters"][0]["attachments"].is_null(),
            "case {case:?}: a read that does not ask for ATTACHMENTS reports none, got {plain}"
        );
    }
}

/// The attachment FOLLOWS the plan it names: a re-target leaves the same attachment, turning
/// managed scaling off withdraws it, turning it back on attaches the new plan, and removing the
/// association withdraws it again.
#[tokio::test]
async fn the_plan_attachment_follows_the_provider_it_was_provisioned_for() {
    let case = "a provider re-targeted, turned off, turned on and dissociated";
    let router = router();
    let subnet = seed_launch_source(&router, case).await;
    let group = "ecsattach-follows";
    let provider = "cpattachfollows";
    let cluster = "ecsattachfollows";
    let group_arn = given_group(&router, case, &subnet, group).await;
    given_provider(&router, case, provider, &group_arn, "ENABLED").await;
    ecs_ok(&router, case, "CreateCluster", &json!({ "clusterName": cluster })).await;
    associate(&router, case, cluster, &[provider]).await;

    let attached = settled_attachments(&router, case, cluster, &[provider]).await;
    let plan = settled_policy_name(&router, case, group).await;
    assert_attachment(case, &attached[0], provider, &plan);

    // A re-target moves the plan's target value, not the plan: the same attachment, naming the
    // same policy.
    ecs_ok(
        &router,
        case,
        "UpdateCapacityProvider",
        &json!({
            "name": provider,
            "autoScalingGroupProvider": {
                "managedScaling": { "status": "ENABLED", "targetCapacity": 40 },
            },
        }),
    )
    .await;
    let retargeted = settled_attachments(&router, case, cluster, &[provider]).await;
    assert_eq!(
        retargeted, attached,
        "case {case:?}: a re-target leaves the attachment as it stood, got {retargeted:?} after \
         {attached:?}"
    );
    assert_eq!(
        settled_policy_name(&router, case, group).await,
        plan,
        "case {case:?}: a re-target keeps the plan the attachment names"
    );

    // Managed scaling turned OFF: the caller manages the group's scaling, so there is no plan
    // and nothing attached.
    ecs_ok(
        &router,
        case,
        "UpdateCapacityProvider",
        &json!({
            "name": provider,
            "autoScalingGroupProvider": {
                "managedScaling": { "status": "DISABLED" },
            },
        }),
    )
    .await;
    let withdrawn = settled_attachments(&router, case, cluster, &[]).await;
    assert!(
        withdrawn.is_empty(),
        "case {case:?}: turning managed scaling off withdraws the attachment, got {withdrawn:?}"
    );
    assert!(
        policy_names(&router, case, group).await.is_empty(),
        "case {case:?}: and takes the policy off the group with it"
    );

    // Turned back ON: a plan is provisioned again, and the cluster attaches the one Amazon EC2
    // Auto Scaling now reports.
    ecs_ok(
        &router,
        case,
        "UpdateCapacityProvider",
        &json!({
            "name": provider,
            "autoScalingGroupProvider": {
                "managedScaling": { "status": "ENABLED", "targetCapacity": 70 },
            },
        }),
    )
    .await;
    let reattached = settled_attachments(&router, case, cluster, &[provider]).await;
    let replan = settled_policy_name(&router, case, group).await;
    assert_attachment(case, &reattached[0], provider, &replan);

    // The association taken away: the provider reserves capacity for no cluster, so the plan
    // goes and so does the attachment.
    associate(&router, case, cluster, &[]).await;
    let dissociated = settled_attachments(&router, case, cluster, &[]).await;
    assert!(
        dissociated.is_empty(),
        "case {case:?}: removing the association withdraws the attachment, got {dissociated:?}"
    );
    assert!(
        policy_names(&router, case, group).await.is_empty(),
        "case {case:?}: and the group holds no Amazon ECS-managed policy any more"
    );
    // The group itself is untouched by any of that: it is the caller's resource throughout.
    let described = asg(
        &router,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert!(
        block_of(&described, "AutoScalingGroups").is_some(),
        "case {case:?}: the caller's group is still there, got {described}"
    );
}
