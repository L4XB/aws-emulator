// SPDX-License-Identifier: CC0-1.0

//! The ECS-on-EC2 capacity-provider estate a CloudFormation stack declares, driven on the
//! emulator as it is ASSEMBLED (`aws_emulator_router::build_router`): the stack deploys, the
//! Auto Scaling group's machine joins the cluster as an `ACTIVE`, agent-connected container
//! instance, `RunTask` through the provider's own strategy places an `EC2` task on it, and the
//! stack comes down again once the client has released that task.
//!
//! The rule under test, from `PutClusterCapacityProviders`' own documentation ("any existing
//! capacity providers that are associated with a cluster that are omitted from a
//! PutClusterCapacityProviders API call will be disassociated with the cluster. You can only
//! disassociate an existing capacity provider from a cluster if it's not being used by any
//! existing tasks") read together with `ContainerInstance$status` ("The ACTIVE status indicates
//! that the container instance can accept tasks") and `ContainerInstance$agentConnected` ("Only
//! instances connected to an agent can accept task placement requests"):
//!
//! > **An Auto Scaling group-backed capacity provider associated with a cluster IS that
//! > cluster's capacity** — the group's machines register as `ACTIVE`, agent-connected
//! > container instances and a `capacityProviderStrategy` naming the provider places `EC2`
//! > tasks on them — **and the provider is held only by the tasks the caller still wants
//! > running on it**, so the configuration can be removed, and the stack that declared the
//! > estate taken down, once those tasks have been released.
//!
//! Six crates have to agree for this to hold, which is why the suite lives here: CloudFormation
//! makes every create call, Systems Manager publishes the ECS-optimized AMI, Amazon EC2 holds
//! the launch template and the machine, Amazon EC2 Auto Scaling the group, IAM the instance
//! role and profile the agent runs under, and Amazon ECS the cluster, the provider and the
//! task. Nothing is written into a store by hand.
//!
//! What this suite adds beside the CloudFormation crate's own table over the same estate
//! (`ecs_capacity_provider_stack_registers_its_container_instance.rs`, which spans how the
//! estate is DECLARED) is WHERE it runs: every service of the emulator mounted on one engine as
//! the binary serves them, on a multi-threaded runtime, so the clock pumps of three stores and
//! the client's own reads run beside one another exactly as they do against a booted emulator.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, opt_element};

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// How a read waits for the clock-owed moves this scenario is made of. The deadline is only
/// here so a failure is a failure rather than a hang; what every case asserts is the CONDITION.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The statuses a stack operation settles in, every one of which ends a client's wait.
const TERMINAL_STATUSES: [&str; 7] = [
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
    "UPDATE_ROLLBACK_COMPLETE",
];

/// The names this suite's one estate takes.
const STACK: &str = "cpestate";
const CLUSTER: &str = "cpestate-cluster";
const PROVIDER: &str = "cpestate-provider";
const FAMILY: &str = "cpestate-task";

/// The emulator as it is ASSEMBLED, on one engine: every service mounted, as the production
/// entrypoint serves it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One form-encoded (awsQuery / ec2Query) call.
async fn form_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in params {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One awsJson1.1 call.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// One Amazon ECS operation.
async fn ecs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    json_call(
        router,
        "ecs",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        request,
    )
    .await
}

/// One AWS Systems Manager operation.
async fn ssm(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    json_call(router, "ssm", &format!("AmazonSSM.{operation}"), request).await
}

/// One CloudFormation call.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    form_call(router, "cloudformation", "2010-05-15", action, params).await
}

/// One Amazon EC2 call.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> (u16, String) {
    form_call(router, "ec2", "2016-11-15", action, params).await
}

/// The template the estate is declared by.
fn template(image: &str, subnet: &str, security_group: &str) -> String {
    format!(
        r##"Resources:
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: {CLUSTER}
  InstanceRole:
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
      LaunchTemplateName: {CLUSTER}-lt
      LaunchTemplateData:
        ImageId: {image}
        InstanceType: t3.micro
        IamInstanceProfile:
          Name: !Ref InstanceProfile
        SecurityGroupIds:
          - {security_group}
        UserData:
          Fn::Base64: !Sub "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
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
  Provider:
    Type: AWS::ECS::CapacityProvider
    Properties:
      Name: {PROVIDER}
      AutoScalingGroupProvider:
        AutoScalingGroupArn: !Ref Asg
        ManagedScaling:
          Status: ENABLED
          TargetCapacity: 100
        ManagedTerminationProtection: DISABLED
  Associations:
    Type: AWS::ECS::ClusterCapacityProviderAssociations
    Properties:
      Cluster: !Ref Cluster
      CapacityProviders:
        - !Ref Provider
      DefaultCapacityProviderStrategy:
        - CapacityProvider: !Ref Provider
          Weight: 1
"##
    )
}

/// Read the stack until it reports a status no operation is still in flight in.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if status == 200 && TERMINAL_STATUSES.contains(&reported.as_str()) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to settle, last read {status} {body}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The reasons the stack's events carry, for a failure message.
async fn event_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, body) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    elements(&body, "ResourceStatusReason")
}

/// The ARN of an `ACTIVE`, agent-connected container instance of the cluster, looked for until
/// one appears.
async fn active_container_instance(router: &MultiServiceRouter, case: &str) -> Option<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, listed) = ecs(
            router,
            "ListContainerInstances",
            &json!({ "cluster": CLUSTER, "status": "ACTIVE" }),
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
                &json!({ "cluster": CLUSTER, "containerInstances": arns }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from DescribeContainerInstances, got {code} with \
                 {described}"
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

/// One task, read until its placement has settled.
async fn settled_task(router: &MultiServiceRouter, case: &str, task: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, described) = ecs(
            router,
            "DescribeTasks",
            &json!({ "cluster": CLUSTER, "tasks": [task] }),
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_declared_capacity_provider_estate_is_usable_for_run_task_and_comes_down_again() {
    let case = "the ASG-backed capacity-provider estate";
    let router = emulator();

    // The ECS-optimized AMI, read the way a client reads it.
    let (code, parameter) = ssm(
        &router,
        "GetParameter",
        &json!({ "Name": "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id" }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the published AMI parameter, got {code} with {parameter}"
    );
    let image = parameter["Parameter"]["Value"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        image.starts_with("ami-"),
        "case {case:?}: expected an AMI id, got {parameter}"
    );

    // A subnet and the default security group of the account's own network.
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
        "case {case:?}: expected HTTP 200 from DescribeSubnets, got {code} with {subnets}"
    );
    let subnet = elements(&subnets, "subnetId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: no default subnet in {subnets}"));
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
        "case {case:?}: expected HTTP 200 from DescribeSecurityGroups, got {code} with {groups}"
    );
    let security_group = elements(&groups, "groupId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: no default security group in {groups}"));

    let body = template(&image, &subnet, &security_group);
    let (code, created) = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &body),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("OnFailure", "DELETE"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {code} with {created}"
    );
    let stack_id = opt_element(&created, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: no StackId in {created}"));

    let status = settled_stack(&router, case, &stack_id).await;
    assert_eq!(
        status, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {status:?}; the stack \
         reported {:?}",
        event_reasons(&router, &stack_id).await,
    );

    let instance = active_container_instance(&router, case).await.unwrap_or_else(|| {
        panic!("case {case:?}: no ACTIVE, agent-connected container instance in {CLUSTER}")
    });

    let (code, registered) = ecs(
        &router,
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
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
        "case {case:?}: expected HTTP 200 from RegisterTaskDefinition, got {code} with {registered}"
    );

    let (code, run) = ecs(
        &router,
        "RunTask",
        &json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "count": 1,
            "capacityProviderStrategy": [{ "capacityProvider": PROVIDER, "weight": 1 }],
        }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from RunTask, got {code} with {run}"
    );
    assert!(
        run["failures"].as_array().is_none_or(|failures| failures.is_empty()),
        "case {case:?}: expected the run to report no failures, got {run}"
    );
    let task = run["tasks"][0]["taskArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no task in {run}"))
        .to_string();

    let placed = settled_task(&router, case, &task).await;
    assert_eq!(
        (
            placed["lastStatus"].as_str(),
            placed["launchType"].as_str(),
            placed["containerInstanceArn"].as_str(),
        ),
        (Some("RUNNING"), Some("EC2"), Some(instance.as_str())),
        "case {case:?}: expected the task RUNNING with launchType EC2 on {instance}, got {placed}"
    );

    // The cleanup: the task is released and the stack deleted straight after.
    let (code, stopped) = ecs(
        &router,
        "StopTask",
        &json!({ "cluster": CLUSTER, "task": task, "reason": "the case is over" }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from StopTask, got {code} with {stopped}"
    );
    let (code, deleted) = cloudformation(&router, "DeleteStack", &[("StackName", STACK)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with {deleted}"
    );
    let status = settled_stack(&router, case, &stack_id).await;
    assert_eq!(
        status, "DELETE_COMPLETE",
        "case {case:?}: expected the stack to reach DELETE_COMPLETE, got {status:?}; the stack \
         reported {:?}",
        event_reasons(&router, &stack_id).await,
    );
}
