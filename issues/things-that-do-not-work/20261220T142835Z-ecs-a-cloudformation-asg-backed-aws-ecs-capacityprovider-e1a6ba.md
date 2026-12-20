Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider estate still never becomes usable for RunTask — the placement scenario reaches no verdict at all

> _Note: this issue was identified against the code base at commit `5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an ASG-backed capacity provider created by CloudFormation never yields an ACTIVE, agent-connected container instance, so RunTask with that capacityProviderStrategy has nothing to place on and the whole deploy -> place -> tear-down sequence never settles inside the runner's wall clock.

AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): CapacityProviderStrategyItem documents that "Only capacity providers that are already associated with a cluster and have an ACTIVE or UPDATING status can be used in a capacity provider strategy" and that an Auto Scaling group capacity provider places tasks on that group's instances. ContainerInstance.status documents the lifecycle REGISTERING -> ACTIVE ("The ACTIVE status indicates that the container instance can accept tasks") and ContainerInstance.agentConnected documents "Only instances connected to an agent can accept task placement requests". RunTask returns {tasks:[...], failures:[...]} (200) and, for an EC2-backed provider, the returned Task carries launchType `EC2` and the containerInstanceArn of the instance it was placed on, reaching lastStatus `RUNNING`. The end-to-end lifecycle itself is recorded behavior only: a stack holding AWS::ECS::Cluster, an IAM role + instance profile, an EC2 LaunchTemplate whose UserData writes ECS_CLUSTER=<cluster> into /etc/ecs/ecs.config, an AutoScalingGroup at desired capacity 1, AWS::ECS::CapacityProvider (AutoScalingGroupProvider, ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE; ListContainerInstances/DescribeContainerInstances then report one ACTIVE instance in that cluster; RunTask with capacityProviderStrategy=[{capacityProvider:<name>, weight:1}] places a task on it; DeleteStack reaches DELETE_COMPLETE.
Emulator: nothing in that sequence completes — the replay reports `the check timed out: its process outlived its 60s budget and was killed`, with no assertion reached and no error returned. The check caps each of its own waits to the runner's remaining budget (its `_budget_s` helper) precisely so an exceeded wait fails with its own message, so a kill means it was still blocked inside a call or a cleanup wait that never returns (the stack-create wait, the ACTIVE-container-instance poll, the task-placed poll, or the stack-delete wait). Hypothesis: the ASG's instance is never registered as a container instance of the cluster named in the launch template's UserData, so the provider never has capacity, RunTask can never place, and the stack settles in neither direction.
Why:      a client that provisions EC2 capacity the supported way — an ASG-backed capacity provider wired to a cluster by CloudFormation — can never place a task on it; RunTask has no placement candidate, DescribeContainerInstances never reports an ACTIVE agent-connected instance, and the stack it created can neither finish nor be deleted, stranding resources. No refusal is returned either, so the client has nothing to act on.
Fix:      the ECS capacity-provider/container-instance state and the CloudFormation resource handlers for AWS::ECS::CapacityProvider and AWS::ECS::ClusterCapacityProviderAssociations — an ASG-backed provider must register its group's instances as ACTIVE, agentConnected container instances of the associated cluster, make them placement candidates for RunTask with a capacityProviderStrategy (returned Task.launchType `EC2`, Task.containerInstanceArn that instance, lastStatus reaching `RUNNING`), and release the association on delete so the stack reaches DELETE_COMPLETE.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Related OPEN issues that do NOT carry this check's replay key (the bare budget-kill produces no traceback frame, so the replay marked this check neither ALREADY FILED nor OWNED and it is still failing): 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T103423Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider-de1159.md and 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md all describe this same estate; 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md covers the CreateService variant and 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md the CDK L2 variant. None of them covers this failing check.

## Evidence
Suite report, heading `### ecs` (549/636, 86%):

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS/recording): CreateStack -> CREATE_COMPLETE; an ACTIVE container instance ARN in the cluster from ListContainerInstances/DescribeContainerInstances; RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<provider>, weight:1}]) returns HTTP 200 with failures == [] and one task; DescribeTasks reports launchType == 'EC2', containerInstanceArn == that instance's ARN and lastStatus == 'RUNNING'; cleanup DeleteStack -> DELETE_COMPLETE.
Actual (emulator): the process was killed at the runner's budget with no assertion reached — no ACTIVE container instance, no placed task, no refusal. The 60 s figure and the minted cluster/provider/family names are per-run values; the requirement is that the provider's ASG instances become ACTIVE agent-connected container instances and that RunTask places an `EC2` task on one of them.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with: AWS::ECS::Cluster, an IAM role + instance profile carrying AmazonEC2ContainerServiceforEC2Role, an EC2 LaunchTemplate (t3.micro, the ECS-optimized AMI from SSM /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, UserData `echo ECS_CLUSTER=<cluster> >> /etc/ecs/ecs.config`), an AutoScalingGroup Min/Max/Desired 1, AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100) and AWS::ECS::ClusterCapacityProviderAssociations binding it to the cluster.
3. Wait for CREATE_COMPLETE, then poll ListContainerInstances/DescribeContainerInstances on the cluster for a container instance with status ACTIVE and agentConnected true.
4. RegisterTaskDefinition (networkMode bridge, busybox, memory 128) and call RunTask with capacityProviderStrategy naming the provider; DescribeTasks until lastStatus RUNNING.
5. Observe the sequence never settles and the scenario is killed at the runner's budget. Re-replay check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (ideally with a larger budget, to record which of the four waits stalls).
