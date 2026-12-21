Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider estate still never becomes usable for RunTask — the placement scenario is killed at its budget with no verdict

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an Auto Scaling group fronted by an AWS::ECS::CapacityProvider that is associated to a cluster never yields an ACTIVE, agent-connected container instance, so RunTask with that capacityProviderStrategy can never place a task and the scenario reaches no verdict.

AWS: a CloudFormation stack holding AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate for the ECS-optimized image whose UserData sets ECS_CLUSTER, an AWS::AutoScaling::AutoScalingGroup with DesiredCapacity 1, an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, and the instance the ASG launches joins the cluster: ecs ListContainerInstances/DescribeContainerInstances report it ACTIVE with agentConnected true. A subsequent ecs RunTask(cluster, taskDefinition, count=1, capacityProviderStrategy=[{capacityProvider, weight 1}]) then returns tasks with no failures, and the task settles with launchType 'EC2', containerInstanceArn equal to the ASG-registered instance and lastStatus 'RUNNING' (Smithy: ecs RunTask input carries capacityProviderStrategy of CapacityProviderStrategyItem and output tasks/failures; Task.launchType, Task.containerInstanceArn and Task.lastStatus are the modelled read-backs; the end-to-end relation is recorded behavior).

Emulator: the check is killed — 'the check timed out: its process outlived its 60s budget and was killed' — before any assertion is reached. The scenario's own waits are budget-aware (each poll is clamped to the runner's remaining time so it can fail with its own message), so the kill means the emulator leaves one of those waits unsatisfiable rather than answering: no ACTIVE container instance ever appears for the ASG-backed provider, so no task can be placed through the strategy. Hypothesis: the ASG's instance is never registered into the ECS cluster (the capacity provider's ASG association does not drive container-instance registration), which also makes the launchType/containerInstanceArn/lastStatus read-backs unreachable.

Why: the entire EC2 capacity-provider path is unusable. Any client that provisions ECS capacity the recommended way (ASG + capacity provider + cluster association, in CloudFormation) and then runs work with capacityProviderStrategy gets no instance to place on and no task, and because the calls hang rather than refuse, the client cannot even distinguish 'no capacity yet' from 'this will never happen'.

Fix: the ECS capacity-provider/container-instance registration path — an Auto Scaling group behind a capacity provider associated with a cluster must register its instances as container instances (ACTIVE, agentConnected) — and the RunTask placement path that resolves a capacityProviderStrategy to such an instance and reports launchType 'EC2' with the placing containerInstanceArn.

Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Related OPEN issues that do not carry this check's replay key and therefore do not cover it: 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md, 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md and, for the CloudFormation resource itself, 20261117T121318Z-cloudformation-ecs-an-aws-ecs-capacityprovider-cannot-be.md (a different service token and different causes).

## Evidence
Suite report, '### ecs' 549/636 (86%), check NOT marked ALREADY FILED or OWNED:

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): after the stack reaches CREATE_COMPLETE, ListContainerInstances/DescribeContainerInstances return one ACTIVE instance arn for the cluster; RunTask with capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}] returns failures == [] and the task reaches launchType 'EC2', containerInstanceArn == that instance arn, lastStatus 'RUNNING'.
Actual (emulator): the scenario never gets past waiting for an ACTIVE container instance for the ASG-backed capacity provider ('no ACTIVE container instance arn returned for the ASG-backed capacity provider' is the assertion it is blocked before reaching), and the process is killed at its budget. The 60 s figure is the harness budget, not a requirement.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. ssm GetParameter('/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id') for the AMI; pick a default subnet and security group.
3. cloudformation CreateStack with AWS::ECS::Cluster, an IAM role/instance profile for the host, an AWS::EC2::LaunchTemplate (that AMI, t3.micro, UserData 'echo ECS_CLUSTER=<ClusterName> >> /etc/ecs/ecs.config'), an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), an AWS::ECS::CapacityProvider over that ASG with ManagedScaling ENABLED/TargetCapacity 100 and ManagedTerminationProtection DISABLED, and AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster as the default strategy; wait for CREATE_COMPLETE.
4. Poll ecs ListContainerInstances + DescribeContainerInstances on the cluster for an ACTIVE instance — none appears.
5. RegisterTaskDefinition (bridge, one busybox container, memory 128) and call ecs RunTask with capacityProviderStrategy=[{capacityProvider: <provider name>, weight: 1}]; then DescribeTasks for launchType/containerInstanceArn/lastStatus.
6. Re-replay check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
