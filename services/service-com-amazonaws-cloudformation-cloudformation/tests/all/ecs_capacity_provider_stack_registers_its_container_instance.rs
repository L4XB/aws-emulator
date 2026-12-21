// SPDX-License-Identifier: CC0-1.0

//! The ECS-on-EC2 capacity-provider estate a CloudFormation stack declares, from the deploy to
//! the TEARDOWN: an `AWS::ECS::CapacityProvider` over an Auto Scaling group plus an
//! `AWS::ECS::ClusterCapacityProviderAssociations` binding it to the cluster, the container
//! instance the group's machine registers, the task `RunTask` places through that provider's
//! strategy — and the stack coming down again once the client has released that task.
//!
//! The rule the teardown half turns on, from `PutClusterCapacityProviders`' own documentation
//! ("any existing capacity providers that are associated with a cluster that are omitted from a
//! PutClusterCapacityProviders API call will be disassociated with the cluster. You can only
//! disassociate an existing capacity provider from a cluster if it's not being used by any
//! existing tasks"):
//!
//! > **A capacity provider is held by the tasks the caller still WANTS running on it, and
//! > released the moment it has asked for them to stop** — so the resource that IS a cluster's
//! > capacity-provider configuration can be deleted once the client has released the tasks it
//! > placed, and the stack that declared the estate reaches `DELETE_COMPLETE` rather than
//! > `DELETE_FAILED`.
//!
//! The deploy half is the estate a client really provisions: the ECS-optimized AMI the published
//! Systems Manager parameter recommends, a default subnet and the default security group of the
//! account's own network, the instance role and profile the container agent runs under, and the
//! group at desired capacity one — so what is asserted is what a client that deploys this
//! template and then uses the provider observes.
//!
//! The rows differ along what the rule generalises over: how the declaration names the launch
//! source's image (an AMI id the client resolved itself, and the dynamic reference that resolves
//! the same parameter during the deployment), how it names the instance profile (by ARN and by
//! name), and which of the fleet's optional properties the template carries — the launch
//! template's metadata options, block devices and tag specifications, the group's health check,
//! cooldown, scale-in protection and propagated tags, the cluster's settings and the provider's
//! own tags. Every row's estate must deploy, hold capacity, place a task and come down again.
//!
//! The owning services are all mounted beside CloudFormation on one engine (`harness.rs`), so
//! every value read back is the one the deployment wrote through that service's own API.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_and_ecs_service_resources::ecs;
use crate::dynamic_references::ssm;
use crate::harness::{settled_stack_status, stack_event_reasons};
use crate::stack_lifecycle::{
    autoscaling, call, create_stack, ec2, member, router, xml_text, xml_texts, REGION,
};

/// How a read waits for the clock-owed moves this scenario is made of — the stack's resources
/// coming up, the agent registration the launched machine owes its cluster, the placement the
/// task then gets, and the teardown. The deadline is only here so a failure is a failure rather
/// than a hang; what every case asserts is the CONDITION, never how long it took.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The published parameter that recommends the ECS-optimized AMI, which is where a client reads
/// the image its container hosts boot from.
const ECS_OPTIMIZED_IMAGE_PARAMETER: &str =
    "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id";

/// The same parameter as a template's own dynamic reference, resolved during the deployment.
const ECS_OPTIMIZED_IMAGE_REFERENCE: &str =
    "'{{resolve:ssm:/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id}}'";

/// How one row's declaration names the IAM instance profile the container agent runs under —
/// both spellings `LaunchTemplateData.IamInstanceProfile` admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Profile {
    /// `IamInstanceProfile: { Arn: !GetAtt InstanceProfile.Arn }`.
    Arn,
    /// `IamInstanceProfile: { Name: !Ref InstanceProfile }`.
    Name,
}

/// One row: the estate it declares and the names its resources take, so no two rows collide.
struct Row {
    case: &'static str,
    stack: &'static str,
    cluster: &'static str,
    provider: &'static str,
    family: &'static str,
    /// Whether the image is the id the client resolved itself, or the dynamic reference.
    resolved_image: bool,
    profile: Profile,
    /// The optional launch-template properties the declaration carries, appended inside
    /// `LaunchTemplateData`.
    launch_template_extras: &'static str,
    /// The optional group properties the declaration carries.
    group_extras: &'static str,
    /// The optional cluster properties the declaration carries.
    cluster_extras: &'static str,
    /// The optional capacity-provider properties the declaration carries.
    provider_extras: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded shape: the AMI the client resolved, the profile named by ARN",
        stack: "cpestate-plain",
        cluster: "cpestate-plain-cluster",
        provider: "cpestate-plain-provider",
        family: "cpestate-plain-task",
        resolved_image: true,
        profile: Profile::Arn,
        launch_template_extras: "",
        group_extras: "",
        cluster_extras: "",
        provider_extras: "",
    },
    Row {
        case: "the image named by the dynamic reference, the profile by name, and a launch \
               template carrying its metadata options, block devices and tag specifications",
        stack: "cpestate-resolved",
        cluster: "cpestate-resolved-cluster",
        provider: "cpestate-resolved-provider",
        family: "cpestate-resolved-task",
        resolved_image: false,
        profile: Profile::Name,
        launch_template_extras: concat!(
            "        MetadataOptions:\n",
            "          HttpTokens: required\n",
            "          HttpPutResponseHopLimit: 2\n",
            "        BlockDeviceMappings:\n",
            "          - DeviceName: /dev/xvda\n",
            "            Ebs:\n",
            "              VolumeSize: 30\n",
            "              VolumeType: gp3\n",
            "              DeleteOnTermination: true\n",
            "        TagSpecifications:\n",
            "          - ResourceType: instance\n",
            "            Tags:\n",
            "              - Key: Role\n",
            "                Value: container-host\n",
        ),
        group_extras: "",
        cluster_extras: "",
        provider_extras: "",
    },
    Row {
        case: "a group, cluster and provider carrying the operational properties such a \
               template usually declares",
        stack: "cpestate-dressed",
        cluster: "cpestate-dressed-cluster",
        provider: "cpestate-dressed-provider",
        family: "cpestate-dressed-task",
        resolved_image: true,
        profile: Profile::Arn,
        launch_template_extras: "",
        group_extras: concat!(
            "      HealthCheckType: EC2\n",
            "      HealthCheckGracePeriod: 300\n",
            "      NewInstancesProtectedFromScaleIn: false\n",
            "      Cooldown: \"300\"\n",
            "      Tags:\n",
            "        - Key: Name\n",
            "          Value: cpestate-dressed-host\n",
            "          PropagateAtLaunch: true\n",
        ),
        cluster_extras: concat!(
            "      ClusterSettings:\n",
            "        - Name: containerInsights\n",
            "          Value: enabled\n",
        ),
        provider_extras: concat!(
            "      Tags:\n",
            "        - Key: Owner\n",
            "          Value: platform\n",
        ),
    },
];

/// The template one row deploys.
fn template(row: &Row, image: &str, subnet: &str, security_group: &str) -> String {
    let profile = match row.profile {
        Profile::Arn => concat!(
            "        IamInstanceProfile:\n",
            "          Arn: !GetAtt InstanceProfile.Arn\n",
        ),
        Profile::Name => concat!(
            "        IamInstanceProfile:\n",
            "          Name: !Ref InstanceProfile\n",
        ),
    };
    format!(
        r##"Resources:
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: {cluster}
{cluster_extras}  InstanceRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: "2012-10-17"
        Statement:
          - Effect: Allow
            Principal:
              Service: ec2.amazonaws.com
            Action: sts:AssumeRole
      ManagedPolicyArns:
        - arn:aws:iam::aws:policy/service-role/AmazonEC2ContainerServiceforEC2Role
  InstanceProfile:
    Type: AWS::IAM::InstanceProfile
    Properties:
      Roles:
        - !Ref InstanceRole
  LaunchTemplate:
    Type: AWS::EC2::LaunchTemplate
    Properties:
      LaunchTemplateName: {cluster}-lt
      LaunchTemplateData:
        ImageId: {image}
        InstanceType: t3.micro
{profile}        SecurityGroupIds:
          - {security_group}
{launch_template_extras}        UserData:
          Fn::Base64: !Sub "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
  Asg:
    Type: AWS::AutoScaling::AutoScalingGroup
    Properties:
      MinSize: "1"
      MaxSize: "1"
      DesiredCapacity: "1"
      VPCZoneIdentifier:
        - {subnet}
      LaunchTemplate:
        LaunchTemplateId: !Ref LaunchTemplate
        Version: !GetAtt LaunchTemplate.LatestVersionNumber
{group_extras}  Provider:
    Type: AWS::ECS::CapacityProvider
    Properties:
      Name: {provider}
      AutoScalingGroupProvider:
        AutoScalingGroupArn: !Ref Asg
        ManagedScaling:
          Status: ENABLED
          TargetCapacity: 100
        ManagedTerminationProtection: DISABLED
{provider_extras}  Associations:
    Type: AWS::ECS::ClusterCapacityProviderAssociations
    Properties:
      Cluster: !Ref Cluster
      CapacityProviders:
        - !Ref Provider
      DefaultCapacityProviderStrategy:
        - CapacityProvider: !Ref Provider
          Weight: 1
"##,
        cluster = row.cluster,
        provider = row.provider,
        cluster_extras = row.cluster_extras,
        launch_template_extras = row.launch_template_extras,
        group_extras = row.group_extras,
        provider_extras = row.provider_extras,
    )
}

#[tokio::test]
async fn a_declared_capacity_provider_estate_holds_capacity_and_comes_down_again() {
    let router = router();
    let setup = "setup";

    // The ECS-optimized AMI id, read the way a client reads it.
    let (code, parameter) = ssm(
        &router,
        "GetParameter",
        &json!({ "Name": ECS_OPTIMIZED_IMAGE_PARAMETER }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {setup:?}: expected the published AMI parameter, got {code} with {parameter}"
    );
    let resolved_image = parameter["Parameter"]["Value"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        resolved_image.starts_with("ami-"),
        "case {setup:?}: expected an AMI id from the parameter, got {parameter}"
    );

    // A default subnet of the account's own network, and that network's default security group.
    let (code, subnets) = ec2(
        &router,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az"),
            ("Filter.1.Value.1", "true"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {setup:?}: expected HTTP 200 from DescribeSubnets, got {code} with {subnets}"
    );
    let subnet = xml_texts(&subnets, "subnetId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {setup:?}: no default subnet in {subnets}"));
    let (code, groups) = ec2(
        &router,
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "group-name"),
            ("Filter.1.Value.1", "default"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {setup:?}: expected HTTP 200 from DescribeSecurityGroups, got {code} with {groups}"
    );
    let security_group = xml_texts(&groups, "groupId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {setup:?}: no default security group in {groups}"));

    for row in ROWS {
        let case = row.case;
        let image = match row.resolved_image {
            true => resolved_image.clone(),
            false => ECS_OPTIMIZED_IMAGE_REFERENCE.to_string(),
        };
        let body = template(row, &image, &subnet, &security_group);
        let (code, created) = create_stack(
            &router,
            row.stack,
            &body,
            &[
                (
                    "Capabilities.member.1".to_string(),
                    "CAPABILITY_IAM".to_string(),
                ),
                ("OnFailure".to_string(), "DELETE".to_string()),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {code} with {created}"
        );
        let stack_id = xml_text(&created, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: no StackId in {created}"));

        let status = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            status, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to settle CREATE_COMPLETE, got {status:?}; the \
             stack reported {:?}",
            stack_event_reasons(&router, REGION, &stack_id).await,
        );

        // The capacity the provider's group gives the cluster: an ACTIVE, agent-connected
        // container instance, which is what tells a client the provider can take tasks.
        let instance = match active_container_instance(&router, case, row.cluster).await {
            Some(arn) => arn,
            None => {
                let groups = group_report(&router).await;
                panic!(
                    "case {case:?}: expected an ACTIVE, agent-connected container instance in \
                     {:?}; the groups reported {groups}",
                    row.cluster,
                )
            }
        };

        // The task the provider's own strategy places on that capacity.
        let (code, registered) = ecs(
            &router,
            "RegisterTaskDefinition",
            &json!({
                "family": row.family,
                "networkMode": "bridge",
                "containerDefinitions": [{
                    "name": "app",
                    "image": "public.ecr.aws/docker/library/busybox:1.36",
                    "command": ["sh", "-c", "sleep 300"],
                    "memory": 128,
                    "essential": true,
                }],
            }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from RegisterTaskDefinition, got {code} with \
             {registered}"
        );

        let (code, run) = ecs(
            &router,
            "RunTask",
            &json!({
                "cluster": row.cluster,
                "taskDefinition": row.family,
                "count": 1,
                "capacityProviderStrategy": [
                    { "capacityProvider": row.provider, "weight": 1 },
                ],
            }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from RunTask, got {code} with {run}"
        );
        assert!(
            run["failures"]
                .as_array()
                .is_none_or(|failures| failures.is_empty()),
            "case {case:?}: expected the run through the provider to report no failures, got {run}"
        );
        let task = run["tasks"][0]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no task in {run}"))
            .to_string();

        let placed = settled_task(&router, case, row.cluster, &task).await;
        assert_eq!(
            (
                placed["lastStatus"].as_str(),
                placed["launchType"].as_str(),
                placed["containerInstanceArn"].as_str(),
            ),
            (Some("RUNNING"), Some("EC2"), Some(instance.as_str())),
            "case {case:?}: expected the task RUNNING with launchType EC2 on {instance}, got \
             {placed}"
        );

        // The teardown a client that tears its estate down in one go makes: the task it started
        // is released and the stack deleted straight after, without waiting for the task's own
        // stop to finish.
        let (code, stopped) = ecs(
            &router,
            "StopTask",
            &json!({ "cluster": row.cluster, "task": task, "reason": "the case is over" }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from StopTask, got {code} with {stopped}"
        );
        assert_eq!(
            stopped["task"]["desiredStatus"].as_str(),
            Some("STOPPED"),
            "case {case:?}: expected the stop to be recorded on the task, got {stopped}"
        );

        let (code, deleted) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with {deleted}"
        );
        let status = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            status, "DELETE_COMPLETE",
            "case {case:?}: expected the stack to settle DELETE_COMPLETE, got {status:?}; the \
             stack reported {:?}",
            stack_event_reasons(&router, REGION, &stack_id).await,
        );
    }
}

/// The ARN of an `ACTIVE`, agent-connected container instance of `cluster`, looked for until one
/// appears — `None` once the deadline has passed with none.
async fn active_container_instance(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
) -> Option<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, listed) = ecs(
            router,
            "ListContainerInstances",
            &json!({ "cluster": cluster, "status": "ACTIVE" }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from ListContainerInstances, got {code} with {listed}"
        );
        let arns: Vec<String> = listed["containerInstanceArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if !arns.is_empty() {
            let (code, described) = ecs(
                router,
                "DescribeContainerInstances",
                &json!({ "cluster": cluster, "containerInstances": arns }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from DescribeContainerInstances, got {code} \
                 with {described}"
            );
            let connected = described["containerInstances"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|instance| {
                    instance["agentConnected"].as_bool() == Some(true)
                        && instance["status"].as_str() == Some("ACTIVE")
                })
                .and_then(|instance| instance["containerInstanceArn"].as_str())
                .map(str::to_string);
            if connected.is_some() {
                return connected;
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One task of `cluster`, read until its placement has settled.
async fn settled_task(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    task: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, described) = ecs(
            router,
            "DescribeTasks",
            &json!({ "cluster": cluster, "tasks": [task] }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DescribeTasks, got {code} with {described}"
        );
        let reported = described["tasks"][0].clone();
        let status = reported["lastStatus"].as_str().unwrap_or_default();
        if status == "RUNNING" || status == "STOPPED" || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// What Amazon EC2 Auto Scaling reports about the account's groups, for a failure message.
async fn group_report(router: &MultiServiceRouter) -> String {
    let (_, body) = autoscaling(router, "DescribeAutoScalingGroups", &[]).await;
    body
}
