// SPDX-License-Identifier: CC0-1.0

//! A launch held by `autoscaling:EC2_INSTANCE_LAUNCHING` hooks, driven the way a client that
//! builds its own launch source drives it: the image resolved out of Systems Manager, the
//! launch template written over Amazon EC2's own wire, and the group placed across subnets of
//! a VPC that service holds.
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded case: a group
//! carrying hooks for the launching transition holds EVERY instance it launches in that
//! transition's wait state under one lifecycle action per hook, and nothing but a callback or
//! the hook's own timeouts ends a hold — so HOW the group's launch source is addressed (by
//! template name or id, floating on `$Latest` or `$Default`, pinned to a version number, or
//! naming no version at all), how many subnets it places across, and how much room its
//! `MaxSize` leaves make no difference to the hold. A `CompleteLifecycleAction` carrying
//! `CONTINUE` consumes ONLY the action of the hook it names, so the instance goes on reading
//! `Pending:Wait` while any other action of it is outstanding; the same call REPEATED on the
//! action it already consumed is refused HTTP 400 `ValidationError` naming the half of the
//! address that matched nothing, and releases nothing; and the callback that resolves the LAST
//! outstanding action admits THAT SAME instance — no replacement — which Amazon EC2 runs.
//!
//! Why these rows: the hold suites beside this one
//! ([`crate::launching_hooks_hold_until_the_last_callback`],
//! [`crate::held_launch_is_observable_on_the_first_read`]) drive groups whose launch template
//! is seeded into the account's store with a plain AMI id and a single placement. This suite
//! varies the LAUNCH SOURCE and the PLACEMENT instead, because the hold is a fact about the
//! group's hooks rather than about the source the capacity was launched from: a row that
//! resolved its source differently must be held identically.
//!
//! Nothing here is timed. The claim "the refusal released nothing, at every later instant" is
//! asserted two ways that do not depend on how fast the host runs: the group is read again,
//! back to back, after every refusal, and the hooks' own projected `HeartbeatTimeout` and
//! `GlobalTimeout` are asserted to be the hours-long spans the request asked for — the only
//! instants at which this service owes the hold anything at all.
//!
//! The sentences, the `LifecycleState` values and the timeout arithmetic are spelled out here
//! rather than taken from the crate, so no row can pass on the implementation's own word for
//! them — the convention every refusal-sentence suite in this crate follows, which is why the
//! two sentence builders below are stated here and not shared.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;
use service_com_amazonaws_ssm_amazonssm as ssm_service;

use crate::lifecycle_hook_execution::{
    ec2_state, held_actions, poll_states, poll_until_state_of, refusal_of, reported_instances,
    state_of, CONTINUE, EC2_RUNNING, IN_SERVICE, LAUNCHING, PENDING_WAIT,
};
use crate::support::{borrowed, ec2_query, json_rpc, p, query, tag_value, tag_values};

/// The public Systems Manager parameter a client reads the current Amazon Linux 2023 build's id
/// out of before it writes its launch template.
///
/// SOURCE: the published `/aws/service/ami-amazon-linux-latest/` alias namespace.
const AL2023_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The instance type every launch template here names, and the type every subnet's zone has to
/// offer.
const INSTANCE_TYPE: &str = "t3.micro";

/// The network the groups are placed in, and the width of each subnet cut out of it.
const VPC_CIDR: &str = "10.94.0.0/16";

/// The Query error code this service refuses a client request with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The `HeartbeatTimeout` every hook here is stored with, inside the documented range ("The
/// range is from 30 to 7200 seconds",
/// `smithy_query(query="operation",operation="PutLifecycleHook")`).
const HEARTBEAT_TIMEOUT: i32 = 3_600;

/// The ceiling on the span an instance may stay in a wait state, and how many heartbeat
/// timeouts a `GlobalTimeout` spans below it: "The maximum time, in seconds, that an instance
/// can remain in a wait state. The maximum is 172800 seconds (48 hours) or 100 times
/// HeartbeatTimeout, whichever is smaller"
/// (`smithy_query(query="doc",shape="LifecycleHook",member="GlobalTimeout")`).
const MAX_GLOBAL_TIMEOUT: i32 = 172_800;
const GLOBAL_TIMEOUT_HEARTBEATS: i32 = 100;

/// How many times, back to back, the group is read again while an action is still outstanding —
/// after an accepted callback and after a refused one alike.
///
/// Reads alone, with nothing slept for and nothing timed: a hold this service ends only on a
/// callback or on the hook's own timeouts must survive being looked at, however often and
/// however fast.
const READS_WHILE_HELD: usize = 8;

/// How the group addresses the launch template it launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Address {
    /// `LaunchTemplate.LaunchTemplateName`, which is how the recorded client names it.
    ByName,
    /// `LaunchTemplate.LaunchTemplateId`, the other half of the specification's identity.
    ById,
}

/// Which version of that template the group launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Version {
    /// No `Version` member at all.
    Absent,
    /// `$Latest`, which is what the recorded client states.
    Latest,
    /// `$Default`.
    Default,
    /// The version number Amazon EC2 reported for the template it created.
    Pinned,
}

/// One case of the rule.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// How the group addresses its launch template.
    address: Address,
    /// Which version of it the group launches from.
    version: Version,
    /// How many subnets the group places its capacity across.
    subnets: usize,
    /// The group's `MaxSize`: a row that leaves room above the capacity asked for shows the
    /// group launches no second instance while the first one is held.
    max_size: i32,
    /// How many launching hooks the group carries, which is how many actions hold one launch.
    hooks: usize,
}

/// The rows, differing along what the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "two hooks, by name on $Latest, two subnets, no room above the capacity",
        address: Address::ByName,
        version: Version::Latest,
        subnets: 2,
        max_size: 1,
        hooks: 2,
    },
    Row {
        case: "two hooks, by id on $Default, one subnet, room for one more instance",
        address: Address::ById,
        version: Version::Default,
        subnets: 1,
        max_size: 2,
        hooks: 2,
    },
    Row {
        case: "three hooks, by name pinned to the created version, three subnets",
        address: Address::ByName,
        version: Version::Pinned,
        subnets: 3,
        max_size: 1,
        hooks: 3,
    },
    Row {
        case: "one hook, by name stating no version, two subnets",
        address: Address::ByName,
        version: Version::Absent,
        subnets: 2,
        max_size: 1,
        hooks: 1,
    },
];

/// The `GlobalTimeout` a hook carrying `heartbeat` seconds stands with, as the model states the
/// arithmetic.
fn global_timeout_of(heartbeat: i32) -> i32 {
    heartbeat
        .saturating_mul(GLOBAL_TIMEOUT_HEARTBEATS)
        .min(MAX_GLOBAL_TIMEOUT)
}

/// The sentence a callback naming an instance that is STILL held, under a hook holding none of
/// it, is refused with: fixed text around the request's own two members.
fn under_hook_sentence(instance_id: &str, hook_name: &str) -> String {
    format!(
        "No active Lifecycle Action found with instance ID {instance_id} and HookName {hook_name}"
    )
}

/// The sentence a callback naming an instance its group holds no action for at all is refused
/// with: the same fixed text with the instance alone.
fn by_instance_sentence(instance_id: &str) -> String {
    format!("No active Lifecycle Action found with instance ID {instance_id}")
}

/// One emulator: Auto Scaling, Amazon EC2 and Systems Manager over ONE engine, so the
/// parameter, the image, the network, the template and the instances are all one account's.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ssm_service::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One Auto Scaling awsQuery call that must be served.
async fn asg(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Auto Scaling {action} must be served, got {status} with {body:?}"
    );
    body
}

/// One Amazon EC2 ec2Query call that must be served.
async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = ec2_query(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must be served, got {status} with {body:?}"
    );
    body
}

/// One Systems Manager call that must be served.
async fn ssm(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answered) = json_rpc(router, "ssm", "AmazonSSM", "1.1", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Systems Manager {operation} must be served, got {status} with {answered}"
    );
    answered
}

/// The image id the published parameter resolves to, read the way the client reads it.
async fn published_image(router: &MultiServiceRouter, case: &str) -> String {
    let answered = ssm(
        router,
        case,
        "GetParameter",
        json!({ "Name": AL2023_PARAMETER }),
    )
    .await;
    let image_id = answered["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an image id, got {answered}"))
        .to_string();
    assert!(
        image_id.starts_with("ami-"),
        "case {case:?}: the published parameter must resolve to an AMI id, got {image_id:?}"
    );
    image_id
}

/// `count` subnets of one VPC, each in a zone that OFFERS [`INSTANCE_TYPE`], created over
/// Amazon EC2's own wire; answers their ids in creation order.
async fn given_subnets(router: &MultiServiceRouter, case: &str, count: usize) -> Vec<String> {
    let vpc = ec2(router, case, "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc_id = tag_value(&vpc, "vpcId");
    assert!(
        !vpc_id.is_empty(),
        "case {case:?}: CreateVpc must report the VPC's id, got {vpc}"
    );
    let offerings = ec2(
        router,
        case,
        "DescribeInstanceTypeOfferings",
        &[
            p("LocationType", "availability-zone"),
            p("Filter.1.Name", "instance-type"),
            p("Filter.1.Value.1", INSTANCE_TYPE),
        ],
    )
    .await;
    let zones = tag_values(&offerings, "location");
    assert!(
        zones.len() >= count,
        "case {case:?}: the Region must offer {INSTANCE_TYPE} in at least {count} zone(s), got \
         {zones:?}"
    );
    let mut subnets = Vec::with_capacity(count);
    for (index, zone) in zones.iter().take(count).enumerate() {
        let created = ec2(
            router,
            case,
            "CreateSubnet",
            &[
                p("VpcId", vpc_id.clone()),
                p("CidrBlock", format!("10.94.{}.0/24", index + 1)),
                p("AvailabilityZone", zone.clone()),
            ],
        )
        .await;
        let subnet_id = tag_value(&created, "subnetId");
        assert!(
            !subnet_id.is_empty(),
            "case {case:?}: CreateSubnet must report the subnet's id, got {created}"
        );
        subnets.push(subnet_id);
    }
    subnets
}

/// The launch template the row's group launches from: the published image, the instance type
/// and the tags its instances and their volumes carry. Answers `(id, latest version number)`.
async fn given_launch_template(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    image_id: &str,
) -> (String, String) {
    let created = ec2(
        router,
        case,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", image_id),
            p("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
            p("LaunchTemplateData.TagSpecification.1.ResourceType", "instance"),
            p("LaunchTemplateData.TagSpecification.1.Tag.1.Key", "Name"),
            p("LaunchTemplateData.TagSpecification.1.Tag.1.Value", name),
            p("LaunchTemplateData.TagSpecification.2.ResourceType", "volume"),
            p("LaunchTemplateData.TagSpecification.2.Tag.1.Key", "Name"),
            p("LaunchTemplateData.TagSpecification.2.Tag.1.Value", name),
        ],
    )
    .await;
    let id = tag_value(&created, "launchTemplateId");
    let latest_version = tag_value(&created, "latestVersionNumber");
    assert!(
        !id.is_empty() && !latest_version.is_empty(),
        "case {case:?}: CreateLaunchTemplate must report the template's id and latest version \
         number, got {created}"
    );
    (id, latest_version)
}

/// The group of a row: empty, placed across its subnets, launching from the template the row
/// addresses, with a grace period of no seconds so nothing but the hooks stands in front of the
/// launch.
async fn create_group(
    router: &MultiServiceRouter,
    row: &Row,
    group: &str,
    template: &Template<'_>,
    subnets: &[String],
) {
    let mut params = vec![
        p("AutoScalingGroupName", group),
        p("MinSize", "0"),
        p("MaxSize", row.max_size.to_string()),
        p("DesiredCapacity", "0"),
        p("VPCZoneIdentifier", subnets.join(",")),
        p("HealthCheckGracePeriod", "0"),
    ];
    match row.address {
        Address::ByName => params.push(p("LaunchTemplate.LaunchTemplateName", template.name)),
        Address::ById => params.push(p("LaunchTemplate.LaunchTemplateId", template.id)),
    }
    match row.version {
        Version::Absent => {}
        Version::Latest => params.push(p("LaunchTemplate.Version", "$Latest")),
        Version::Default => params.push(p("LaunchTemplate.Version", "$Default")),
        Version::Pinned => params.push(p("LaunchTemplate.Version", template.latest_version)),
    }
    asg(
        router,
        row.case,
        "CreateAutoScalingGroup",
        &borrowed(&params),
    )
    .await;
}

/// The launch template a row's group is created against.
struct Template<'a> {
    name: &'a str,
    id: &'a str,
    latest_version: &'a str,
}

/// Store one launching hook on the group. What the group PROJECTS for it — the two timeouts
/// that are the only instants at which this service owes the hold anything — is asserted by
/// the caller through [`reported_hooks`], once every hook of the row is stored.
async fn put_hook(router: &MultiServiceRouter, case: &str, group: &str, hook: &str) {
    let heartbeat = HEARTBEAT_TIMEOUT.to_string();
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LifecycleHookName", hook),
        p("LifecycleTransition", LAUNCHING),
        p("DefaultResult", CONTINUE),
        p("HeartbeatTimeout", heartbeat),
    ];
    asg(router, case, "PutLifecycleHook", &borrowed(&params)).await;
}

/// The hooks the group reports, as `(name, HeartbeatTimeout, GlobalTimeout)`, in report order.
async fn reported_hooks(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<(String, String, String)> {
    let body = asg(
        router,
        case,
        "DescribeLifecycleHooks",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    crate::support::list_members(&body, "LifecycleHooks")
        .into_iter()
        .map(|member| {
            (
                tag_value(member, "LifecycleHookName"),
                tag_value(member, "HeartbeatTimeout"),
                tag_value(member, "GlobalTimeout"),
            )
        })
        .collect()
}

/// Post one `CompleteLifecycleAction` addressed at `instance_id` under `hook`, and answer its
/// `(status, body)`.
async fn callback(
    router: &MultiServiceRouter,
    group: &str,
    hook: &str,
    instance_id: &str,
) -> (u16, String) {
    query(
        router,
        "CompleteLifecycleAction",
        &[
            ("AutoScalingGroupName", group),
            ("LifecycleHookName", hook),
            ("LifecycleActionResult", CONTINUE),
            ("InstanceId", instance_id),
        ],
    )
    .await
}

/// The rule, for one row.
async fn the_launch_source_rule_holds_for(index: usize, row: &Row) {
    let case = row.case;
    let (router, engine) = emulator();
    let group = format!("asg-launch-source-hold-{index}");
    let template_name = format!("lt-launch-source-hold-{index}");

    // The client's own launch source: the image out of Systems Manager, the template over
    // Amazon EC2's wire, the network in that same account.
    let image_id = published_image(&router, case).await;
    let (template_id, latest_version) =
        given_launch_template(&router, case, &template_name, &image_id).await;
    let subnets = given_subnets(&router, case, row.subnets).await;
    create_group(
        &router,
        row,
        &group,
        &Template {
            name: &template_name,
            id: &template_id,
            latest_version: &latest_version,
        },
        &subnets,
    )
    .await;

    let hooks: Vec<String> = (0..row.hooks).map(|n| format!("hook-{n}")).collect();
    for hook in &hooks {
        put_hook(&router, case, &group, hook).await;
    }
    let mut listed = reported_hooks(&router, case, &group).await;
    listed.sort();
    let expected_hooks: Vec<(String, String, String)> = hooks
        .iter()
        .map(|hook| {
            (
                hook.clone(),
                HEARTBEAT_TIMEOUT.to_string(),
                global_timeout_of(HEARTBEAT_TIMEOUT).to_string(),
            )
        })
        .collect();
    assert_eq!(
        listed, expected_hooks,
        "case {case:?}: the group must carry every hook with the timeouts the request asked for, \
         got {listed:?}"
    );

    // The capacity change that launches the instance the hooks hold.
    asg(
        &router,
        case,
        "SetDesiredCapacity",
        &[
            ("AutoScalingGroupName", group.as_str()),
            ("DesiredCapacity", "1"),
            ("HonorCooldown", "false"),
        ],
    )
    .await;

    // Exactly one instance, held in the launching transition's wait state — whatever room the
    // group's `MaxSize` leaves above the capacity asked for.
    let instances = poll_states(&router, case, &group, PENDING_WAIT, 1).await;
    let instance_id = instances
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the held instance must be reported"));

    // One action per hook, every one of them on that instance.
    let held = held_actions(&engine, &group);
    let mut held_hooks: Vec<String> = held.iter().map(|(_, hook, _)| hook.clone()).collect();
    held_hooks.sort();
    assert_eq!(
        held_hooks, hooks,
        "case {case:?}: every hook of the group must hold one action of the launch, got {held:?}"
    );
    for (held_instance, hook, _) in &held {
        assert_eq!(
            held_instance, &instance_id,
            "case {case:?}: the action of {hook:?} must hold the launched instance, got {held:?}"
        );
    }

    for (resolved, hook) in hooks.iter().enumerate() {
        let outstanding = row.hooks - resolved - 1;
        let (status, body) = callback(&router, &group, hook, &instance_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the callback of {hook:?} must be accepted, got {status} with {body:?}"
        );

        // The holds this callback did NOT address, which the refusal below must leave alone.
        let still_held = held_actions(&engine, &group);
        assert_eq!(
            still_held.len(),
            outstanding,
            "case {case:?}: the callback of {hook:?} must consume that hook's action and no \
             other, got {still_held:?}"
        );

        // While any action of the instance is outstanding it is still waiting — and it is the
        // LAST callback that admits it, which the group reports once the span this service owes
        // an admission has passed.
        let expected = if outstanding == 0 {
            poll_until_state_of(&router, case, &group, &instance_id, Some(IN_SERVICE)).await;
            IN_SERVICE
        } else {
            PENDING_WAIT
        };

        // The IDENTICAL call, on the action it already consumed.
        let (status, body) = callback(&router, &group, hook, &instance_id).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the repeated callback of {hook:?} must be refused, got {status} with \
             {body:?}"
        );
        let (code, message) = refusal_of(&body);
        let sentence = if outstanding == 0 {
            by_instance_sentence(&instance_id)
        } else {
            under_hook_sentence(&instance_id, hook)
        };
        assert_eq!(
            (code.as_str(), message.as_str()),
            (VALIDATION_ERROR, sentence.as_str()),
            "case {case:?}: the repeated callback of {hook:?} must be refused {VALIDATION_ERROR} \
             {sentence:?}, got {code:?} {message:?}"
        );

        // And that refusal released nothing: not at the instant of it, and not over the reads
        // that follow it.
        for read in 0..READS_WHILE_HELD {
            let seen = state_of(&router, case, &group, &instance_id).await;
            assert_eq!(
                seen.as_deref(),
                Some(expected),
                "case {case:?}: read {read} after the refused callback of {hook:?}, with \
                 {outstanding} action(s) outstanding, must report {instance_id} {expected:?}, got \
                 {seen:?}"
            );
            assert_eq!(
                held_actions(&engine, &group),
                still_held,
                "case {case:?}: read {read} after the refused callback of {hook:?} must leave \
                 every outstanding action alone"
            );
            assert_eq!(
                reported_instances(&router, case, &group).await,
                vec![instance_id.clone()],
                "case {case:?}: read {read} after the refused callback of {hook:?} must report \
                 the one instance the group launched and no replacement"
            );
        }
    }

    // The callback that resolved the LAST action admitted THAT SAME instance, which the service
    // that owns it runs, and the group launched no replacement for it.
    assert_eq!(
        state_of(&router, case, &group, &instance_id).await.as_deref(),
        Some(IN_SERVICE),
        "case {case:?}: the released instance {instance_id} must be reported {IN_SERVICE:?}"
    );
    assert_eq!(
        reported_instances(&router, case, &group).await,
        vec![instance_id.clone()],
        "case {case:?}: the group must hold the instance it held all along and no replacement"
    );
    assert!(
        held_actions(&engine, &group).is_empty(),
        "case {case:?}: every action of the launch must be resolved, got {:?}",
        held_actions(&engine, &group)
    );
    let ec2_reported = ec2_state(&router, case, &instance_id).await;
    assert_eq!(
        ec2_reported, EC2_RUNNING,
        "case {case:?}: Amazon EC2 must report the admitted instance {instance_id} \
         {EC2_RUNNING:?}, got {ec2_reported:?}"
    );
}

/// The recorded shape: two hooks over a template named by name and floated on `$Latest`, across
/// two subnets, in a group with no room above the capacity it was asked for.
#[tokio::test]
async fn two_hooks_hold_a_launch_from_a_template_floated_on_latest() {
    the_launch_source_rule_holds_for(0, &ROWS[0]).await;
}

/// The same hold where the group addresses its template BY ID on `$Default` and has room for a
/// second instance: the held one still counts towards the capacity, so no replacement is
/// launched beside it.
#[tokio::test]
async fn a_held_launch_from_a_template_named_by_id_is_not_joined_by_a_second() {
    the_launch_source_rule_holds_for(1, &ROWS[1]).await;
}

/// Three hooks over a template PINNED to the version Amazon EC2 created: the instance proceeds
/// only once the last of them has carried on.
#[tokio::test]
async fn three_hooks_hold_a_launch_from_a_pinned_template_version() {
    the_launch_source_rule_holds_for(2, &ROWS[2]).await;
}

/// One hook over a specification stating NO version at all.
#[tokio::test]
async fn one_hook_holds_a_launch_from_a_specification_with_no_version() {
    the_launch_source_rule_holds_for(3, &ROWS[3]).await;
}
