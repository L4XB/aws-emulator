Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ecs: a CloudFormation-provisioned ASG-backed capacity provider again yields no agent-connected container instance, so RunTask with its capacityProviderStrategy reaches no verdict

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListContainerInstances

## Description
Cause 1 of 1: a CloudFormation stack carrying an ASG-backed AWS::ECS::CapacityProvider plus AWS::ECS::ClusterCapacityProviderAssociations never produces an ACTIVE, agent-connected container instance in its cluster, so the scenario that proves the provider is USABLE — RunTask with that capacityProviderStrategy placing a task on an instance from the ASG — never reaches a verdict inside the replay budget.

AWS:      recorded behavior only (no Smithy member constrains the provisioning latency; the shape of the outcome is modelled). The recording shows the stack reaching CREATE_COMPLETE, then ListContainerInstances(cluster, status='ACTIVE') returning one ARN for an instance launched by the provider's ASG whose agent is connected, then RunTask with capacityProviderStrategy=[{capacityProvider: <provider name>, weight: 1}] returning no failures and a task that leaves PENDING for lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to that registered instance's ARN.

Emulator: replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — nothing in that sequence is served. The scenario's first graded wait is `_wait_container_instance_active(ecs, cluster, ...)`, polling ListContainerInstances(cluster=<cluster>, status='ACTIVE') for an agent-connected instance; the budget is spent with that list still empty (the check's own failure text for this wait is 'no ACTIVE, agent-connected container instance registered to <cluster> within <n>s'), so RunTask is never issued and the task's launchType, containerInstanceArn and RUNNING status are never read. Hypothesis (not stated by the model or the recording): the CFN-created capacity provider's auto scaling group launches no instance that registers with the cluster. Open issues 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md and 20261218T111255Z-ecs-3-net-new-causes-updategateway-answers-accessdeniedexception.md describe this same CFN capacity-provider path but do not carry this check's current replay key (the suite marked it neither OWNED nor ALREADY FILED); a triager may merge this with them.

Why:     a client cannot use a capacity provider it just provisioned: the stack reports success while the cluster has no capacity, so every RunTask/CreateService that names the provider's strategy either never places or hangs waiting for capacity that never appears, and infrastructure-as-code that gates on an ACTIVE container instance stalls instead of proceeding.

Fix:     the ECS capacity-provider provisioning path behind a CloudFormation-created AWS::ECS::CapacityProvider / ClusterCapacityProviderAssociations — the ASG-backed instance launch and its RegisterContainerInstance/agentConnected bookkeeping that ListContainerInstances(status='ACTIVE') reads, and the placement path that must then honour capacityProviderStrategy in RunTask.

Traces:  failing check ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task (verdict mismatch, process killed at the 60 s budget).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed, 172 mismatched, 62 errored, bootstrap_signal false. Service heading `### ecs`: 547/636 (86%), 88 failed — all but this one carry an OWNED marker; this check carries no OWNED / ALREADY FILED marker.

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Expected (AWS): after the stack reaches CREATE_COMPLETE, ListContainerInstances(cluster, status='ACTIVE') returns one agent-connected instance ARN; RunTask with capacityProviderStrategy=[{capacityProvider: <name>, weight: 1}] reports no failures; DescribeTasks shows launchType 'EC2', containerInstanceArn equal to that ARN, and lastStatus 'RUNNING'.
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the run never leaves `_wait_container_instance_active` (ListContainerInstances status='ACTIVE' stays empty), so RunTask is never issued and no assertion is evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with a template containing an ECS cluster, an EC2 Auto Scaling group, an AWS::ECS::CapacityProvider whose AutoScalingGroupProvider points at it, and AWS::ECS::ClusterCapacityProviderAssociations binding the provider to the cluster; wait for CREATE_COMPLETE.
3. Poll ListContainerInstances(cluster=<cluster>, status='ACTIVE') for an agent-connected instance ARN. Observed: the list stays empty for the whole budget and the run is killed.
4. (Never reached) RegisterTaskDefinition and RunTask with capacityProviderStrategy=[{capacityProvider: <provider>, weight: 1}], then DescribeTasks and assert launchType 'EC2', containerInstanceArn equal to the registered instance and lastStatus 'RUNNING'.
