// SPDX-License-Identifier: CC0-1.0

//! Two groups that scale out at CREATE time, and the per-group filtering differential their
//! launch events are judged by on the default event bus.
//!
//! The RULE under test: whichever door brings a group's instance into service — including the
//! `CreateAutoScalingGroup` that asks for capacity straight away — Auto Scaling publishes ONE
//! `EC2 Instance Launch Successful` envelope per launch onto the account's default event bus,
//! naming the group and the launched instance in its `detail` and the group's ARN beside that
//! instance's ARN in `resources`, and EventBridge hands that one envelope to the targets of
//! EVERY rule whose pattern agrees with it. A rule that fixes `detail.AutoScalingGroupName` to
//! one group's name therefore receives that group's launch and never another group's, while a
//! rule constraining the same member by a prefix the two names share receives both — and the
//! envelope one launch reaches two rules as carries ONE `id`, where two different launches never
//! share one.
//!
//! What this suite adds to the ones beside it. [`crate::published_image_launch_event_delivery`]
//! scales a group out with `SetDesiredCapacity` after creating it empty, and
//! [`crate::owed_lifecycle_deliveries_without_a_pump`] pins that such a launch reaches the
//! consumer's own read whatever state the clock pump is in. Neither reaches what this one does for
//! the capacity a group's own CREATE asks for: the envelope's `id` is a UUID and its `time` an
//! ISO-8601 second-precision UTC instant, two different launches never share an `id` while the one
//! launch two rules match carries a single `id`, and the whole differential is observed with NO
//! further Auto Scaling call made after the two creates — the group is asked what instance it
//! holds only once the envelopes naming it have already been read off the queues.
//!
//! The rules are written in the `$or` form a client proves with a BARRIER (each rule's own branch
//! of the caller's own source, published and read back before any group is created), so a queue
//! that then receives no launch is a queue whose PATTERN withheld it rather than a rule, target or
//! queue policy that was never live. The queues long-poll by default
//! (`ReceiveMessageWaitTimeSeconds`), the way a client that waits on a delivery configures them.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;

use crate::support::{ec2_query, p, query, tag_value, tag_values, REGION};

/// The `source` and `detail-type` Auto Scaling publishes an instance launch under, and the
/// envelope `version` every EventBridge event carries, spelled out here so a wrong constant in
/// the implementation cannot make a row pass.
const EVENT_SOURCE: &str = "aws.autoscaling";
const LAUNCH_SUCCESSFUL: &str = "EC2 Instance Launch Successful";
const ENVELOPE_VERSION: &str = "0";

/// The service principal EventBridge delivers to an Amazon SQS target as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The public Systems Manager parameter the group's launch template reads its image from.
///
/// SOURCE: the published `/aws/service/ami-amazon-linux-latest/` alias namespace.
const AL2023_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The instance type the launch template names.
const INSTANCE_TYPE: &str = "t3.micro";

/// The network the groups are placed in.
const VPC_CIDR: &str = "10.93.0.0/16";
const SUBNET_CIDR: &str = "10.93.1.0/24";

/// The prefix the two group names share, which the control rule filters on.
const GROUP_PREFIX: &str = "filtered-launch-";

/// The source a barrier event is published under: not this service's, so a barrier can never be
/// mistaken for a launch.
const BARRIER_SOURCE: &str = "sim2real.control";

/// How long a row waits for a condition the clock owes, and how often it looks. Generous on
/// purpose: every wait below is on the CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// How many times the filtered queue is re-read, after the control rule has already been handed
/// the launch it must not receive.
const HELD_READS: usize = 10;

/// One emulator: Auto Scaling, Amazon EC2, Systems Manager, EventBridge and Amazon SQS over one
/// shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// One `awsJson` RPC call that must be served.
async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    target_prefix: &str,
    json_version: &str,
    operation: &str,
    body: Value,
) -> Value {
    let (status, answered) = crate::support::json_rpc(
        router,
        signing_name,
        target_prefix,
        json_version,
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must be served, got {status} with {answered}"
    );
    answered
}

async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    rpc(router, case, "events", "AWSEvents", "1.1", operation, body).await
}

async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    rpc(router, case, "sqs", "AmazonSQS", "1.0", operation, body).await
}

async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = ec2_query(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EC2 {action} must be served, got {status} with {body}"
    );
    body
}

async fn asg(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Auto Scaling {action} must be served, got {status} with {body}"
    );
    body
}

/// The image id the public Systems Manager parameter resolves to.
async fn published_image(router: &MultiServiceRouter, case: &str) -> String {
    let answered = rpc(
        router,
        case,
        "ssm",
        "AmazonSSM",
        "1.1",
        "GetParameter",
        json!({ "Name": AL2023_PARAMETER }),
    )
    .await;
    answered["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an image id, got {answered}"))
        .to_string()
}

/// A subnet in a zone that offers [`INSTANCE_TYPE`], created through Amazon EC2's own wire.
async fn given_network(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = ec2(router, case, "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc_id = tag_value(&vpc, "vpcId");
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
    let zone = tag_values(&offerings, "location")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no zone offers {INSTANCE_TYPE}: {offerings}"));
    let subnet = ec2(
        router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", vpc_id),
            p("CidrBlock", SUBNET_CIDR),
            p("AvailabilityZone", zone),
        ],
    )
    .await;
    let subnet_id = tag_value(&subnet, "subnetId");
    assert!(
        !subnet_id.is_empty(),
        "case {case:?}: CreateSubnet must report the subnet's id, got {subnet}"
    );
    subnet_id
}

/// The launch template each group launches from: the published image, the instance type, and the
/// tag its instances carry. Answers the id Amazon EC2 assigned it.
async fn given_launch_template(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    image_id: &str,
) -> String {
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
        ],
    )
    .await;
    let id = tag_value(&created, "launchTemplateId");
    assert!(
        !id.is_empty(),
        "case {case:?}: CreateLaunchTemplate must report the template's id, got {created}"
    );
    id
}

/// The ARN a rule of the account's default bus carries, as a client builds it for a queue's grant
/// before the rule exists.
fn expected_rule_arn(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:rule/{name}",
        ::engine::emulator_account_id()
    )
}

/// The queue `name`, admitting EventBridge's send on behalf of `rule_arn` and nothing else.
async fn given_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    rule_arn: &str,
) -> (String, String) {
    let created = sqs(
        router,
        case,
        "CreateQueue",
        json!({
            "QueueName": name,
            "Attributes": { "ReceiveMessageWaitTimeSeconds": "10" },
        }),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": rule_arn } },
        }],
    });
    sqs(
        router,
        case,
        "SetQueueAttributes",
        json!({ "QueueUrl": &url, "Attributes": { "Policy": document.to_string() } }),
    )
    .await;
    (url, queue_arn)
}

/// The rule `name` matching `pattern` OR the barrier nonce `nonce`, pointed at a queue of its own.
async fn given_rule_with_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    nonce: &str,
    clause: Value,
) -> String {
    let built = expected_rule_arn(name);
    let (url, queue_arn) = given_queue(router, case, name, &built).await;
    let pattern = json!({
        "$or": [
            clause,
            { "source": [BARRIER_SOURCE], "detail": { "nonce": [nonce] } },
        ],
    });
    let put = events(
        router,
        case,
        "PutRule",
        json!({ "Name": name, "EventPattern": pattern.to_string(), "State": "ENABLED" }),
    )
    .await;
    assert_eq!(
        put["RuleArn"], json!(built),
        "case {case:?}: a rule of the default bus reports the ARN a client builds for it"
    );
    let targeted = events(
        router,
        case,
        "PutTargets",
        json!({ "Rule": name, "Targets": [{ "Id": "1", "Arn": &queue_arn }] }),
    )
    .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: the queue target must be accepted, got {targeted}"
    );
    url
}

/// Every envelope waiting on the queue at `url`, deleting what it hands over.
async fn read(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": 0 }),
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut taken = Vec::with_capacity(messages.len());
    for message in &messages {
        let raw = message["Body"].as_str().unwrap_or_default();
        taken.push(serde_json::from_str::<Value>(raw).unwrap_or(Value::Null));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                router,
                case,
                "DeleteMessage",
                json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            )
            .await;
        }
    }
    taken
}

/// Publish the barrier nonce until it comes back through each rule to its own queue: proof the
/// rules, their targets and the queues' grants are live before any group is created.
async fn barrier(router: &MultiServiceRouter, case: &str, queues: &[(&str, &str)]) {
    for (nonce, url) in queues {
        let giving_up_at = Instant::now() + DEADLINE;
        loop {
            events(
                router,
                case,
                "PutEvents",
                json!({
                    "Entries": [{
                        "Source": BARRIER_SOURCE,
                        "DetailType": "barrier",
                        "Detail": json!({ "nonce": nonce }).to_string(),
                    }],
                }),
            )
            .await;
            let seen = read(router, case, url).await;
            if seen
                .iter()
                .any(|envelope| envelope["detail"]["nonce"] == json!(nonce))
            {
                break;
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: the barrier nonce {nonce} must come back through its own rule \
                 inside {DEADLINE:?}, got {seen:?}"
            );
            tokio::time::sleep(LOOK_INTERVAL).await;
        }
    }
}

/// Create the group `group` asking for one instance straight away, launching from `template` at
/// `$Latest` into `subnet`.
async fn given_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    template: &str,
    subnet: &str,
) {
    asg(
        router,
        case,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("MinSize", "0"),
            ("MaxSize", "1"),
            ("DesiredCapacity", "1"),
            ("LaunchTemplate.LaunchTemplateId", template),
            ("LaunchTemplate.Version", "$Latest"),
            ("VPCZoneIdentifier", subnet),
        ],
    )
    .await;
}

/// The group's ARN and the instance ids it reports right now.
async fn group_view(router: &MultiServiceRouter, case: &str, group: &str) -> (String, Vec<String>) {
    let body = asg(
        router,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    (
        tag_value(&body, "AutoScalingGroupARN"),
        tag_values(&body, "InstanceId"),
    )
}

/// Look again at the group until it reports exactly one instance; answer its ARN and that
/// instance's id.
async fn settled_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> (String, String) {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (arn, instances) = group_view(router, case, group).await;
        if let [instance] = instances.as_slice() {
            return (arn, instance.clone());
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the group {group} must report its one launched instance inside \
             {DEADLINE:?}, got {instances:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Collect launch envelopes off the queue at `url` until `wanted` of them have arrived.
async fn launches_on(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    let mut seen: Vec<Value> = Vec::new();
    loop {
        for envelope in read(router, case, url).await {
            if envelope["detail-type"] == json!(LAUNCH_SUCCESSFUL) {
                seen.push(envelope);
            }
        }
        if seen.len() >= wanted {
            return seen;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected {wanted} launch envelope(s) on the queue inside \
             {DEADLINE:?}, got {seen:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Assert the envelope `envelope` is the launch report of `instance` in `group`, and answer its
/// `id`.
fn assert_launch_envelope(
    case: &str,
    envelope: &Value,
    group: &str,
    group_arn: &str,
    instance: &str,
) -> String {
    assert_eq!(
        (
            envelope["version"].clone(),
            envelope["source"].clone(),
            envelope["detail-type"].clone(),
            envelope["account"].clone(),
            envelope["region"].clone(),
            envelope["detail"]["AutoScalingGroupName"].clone(),
            envelope["detail"]["EC2InstanceId"].clone(),
        ),
        (
            json!(ENVELOPE_VERSION),
            json!(EVENT_SOURCE),
            json!(LAUNCH_SUCCESSFUL),
            json!(::engine::emulator_account_id()),
            json!(REGION),
            json!(group),
            json!(instance),
        ),
        "case {case:?}: expected the launch envelope of {instance} in {group}, got {envelope}"
    );
    let instance_arn = format!(
        "arn:aws:ec2:{REGION}:{}:instance/{instance}",
        ::engine::emulator_account_id()
    );
    let resources: BTreeSet<String> = envelope["resources"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect();
    assert_eq!(
        resources,
        BTreeSet::from([group_arn.to_string(), instance_arn.clone()]),
        "case {case:?}: expected the group's ARN beside {instance_arn} in resources, got \
         {envelope}"
    );
    let id = envelope["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the envelope must carry an id, got {envelope}"))
        .to_string();
    assert!(
        uuid_shaped(&id),
        "case {case:?}: expected a UUID id, got {id:?}"
    );
    let time = envelope["time"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the envelope must carry a time, got {envelope}"));
    assert!(
        iso_second_precision(time),
        "case {case:?}: expected an ISO-8601 second-precision UTC instant, got {time:?}"
    );
    id
}

/// Whether `id` has the shape of a v4 UUID: eight-four-four-four-twelve lowercase hex digits.
fn uuid_shaped(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .map(|group| group.len())
            .eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Whether `time` is an ISO-8601 second-precision UTC instant (`YYYY-MM-DDTHH:MM:SSZ`).
fn iso_second_precision(time: &str) -> bool {
    let bytes = time.as_bytes();
    bytes.len() == 20
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'Z'
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
            .into_iter()
            .all(|at| bytes[at].is_ascii_digit())
}

/// RULE: a group whose own create asks for capacity publishes one launch envelope per instance it
/// brings into service, and EventBridge hands it to every rule whose pattern agrees — so a rule
/// fixing `detail.AutoScalingGroupName` receives only its own group's launch while a rule
/// constraining the same member by the shared prefix receives both, under the same event `id`.
#[tokio::test]
async fn a_group_name_filtered_rule_receives_only_its_own_groups_launch() {
    let case = "two groups created at DesiredCapacity 1 over one launch template";
    let router = emulator();
    let subnet = given_network(&router, case).await;
    let image_id = published_image(&router, case).await;

    let group_a = format!("{GROUP_PREFIX}a");
    let group_b = format!("{GROUP_PREFIX}b");
    let template = given_launch_template(&router, case, "filtered-launch-template", &image_id).await;

    // The filtered rule names ONE group; the control constrains the same member by the prefix the
    // two names share, so it receives both groups' launches.
    let filtered_url = given_rule_with_queue(
        &router,
        case,
        "filtered-by-group-name",
        "nonce-filtered",
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [LAUNCH_SUCCESSFUL],
            "detail": { "AutoScalingGroupName": [&group_a] },
        }),
    )
    .await;
    let control_url = given_rule_with_queue(
        &router,
        case,
        "filtered-by-group-prefix",
        "nonce-control",
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [LAUNCH_SUCCESSFUL],
            "detail": { "AutoScalingGroupName": [{ "prefix": GROUP_PREFIX }] },
        }),
    )
    .await;
    barrier(
        &router,
        case,
        &[
            ("nonce-filtered", &filtered_url),
            ("nonce-control", &control_url),
        ],
    )
    .await;

    given_group(&router, case, &group_a, &template, &subnet).await;
    given_group(&router, case, &group_b, &template, &subnet).await;

    // From here to the drains the consumer calls Amazon SQS and nothing else: a client watching
    // its groups through EventBridge makes no further Auto Scaling call, so the publication
    // cannot depend on one.
    // The control is handed BOTH launches, each naming the instance its own group reports.
    let control = launches_on(&router, case, &control_url, 2).await;
    let filtered = launches_on(&router, case, &filtered_url, 1).await;
    let (arn_a, instance_a) = settled_group(&router, case, &group_a).await;
    let (arn_b, instance_b) = settled_group(&router, case, &group_b).await;
    let mut control_ids: Vec<String> = Vec::new();
    for group in [
        (&group_a, &arn_a, &instance_a),
        (&group_b, &arn_b, &instance_b),
    ] {
        let (name, arn, instance) = group;
        let envelope = control
            .iter()
            .find(|envelope| envelope["detail"]["AutoScalingGroupName"] == json!(name))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the prefix rule must receive {name}'s launch, got {control:?}")
            });
        control_ids.push(assert_launch_envelope(case, envelope, name, arn, instance));
    }
    assert_ne!(
        control_ids[0], control_ids[1],
        "case {case:?}: two different launches never share an event id, got {control_ids:?}"
    );

    // The filtered rule is handed group A's launch, as the SAME event, and nothing of group B's.
    let filtered_id =
        assert_launch_envelope(case, &filtered[0], &group_a, &arn_a, &instance_a);
    assert_eq!(
        filtered_id, control_ids[0],
        "case {case:?}: one launch reaches both rules as one event, got {filtered_id} beside \
         {:?}",
        control_ids[0]
    );
    for look in 0..HELD_READS {
        let quiet = read(&router, case, &filtered_url).await;
        assert!(
            quiet.is_empty(),
            "case {case:?}, read {look}: a rule fixing the group name receives no other group's \
             launch, got {quiet:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}
