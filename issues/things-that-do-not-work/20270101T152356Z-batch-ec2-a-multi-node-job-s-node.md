Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance
Issue-Key: batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance|_node_task_definition#61|ValueError|[described] = ecs.describe_tasks(cluster=cluster, tasks=[task])["tasks"]
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.ec2#AmazonEC2
Issue-Commit: f68823a11f94930708da638394237625560f5d68

# batch__ec2: a multi-node job's node child reports a container.taskArn that ECS DescribeTasks cannot resolve — DescribeTasks answers an empty tasks list

> _Note: this issue was identified against the code base at commit `f68823a11f94930708da638394237625560f5d68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobs

## Description
Cause 1 of 1: for a multinode-type Batch job that ran and SUCCEEDED on a MANAGED/EC2 compute environment, DescribeJobs on the node child ('<jobId>#0') reports a container.taskArn, but ECS DescribeTasks against that compute environment's ecsClusterArn with that task ARN answers with an EMPTY `tasks` list, so the ECS task Batch claims to have placed does not exist in ECS state. Failing check id: batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) documents ContainerDetail$taskArn as "The Amazon Resource Name (ARN) of the Amazon ECS task that's associated with the container job. Each container attempt receives a task ARN when they reach the STARTING status." Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models DescribeTasks with input {cluster, tasks(required), include} and output {tasks: Tasks, failures: Failures}; a task ARN that the cluster knows is returned in `tasks` (carrying taskDefinitionArn, lastStatus, etc.), and one it does not know is reported in `failures` with an identifying reason rather than silently omitted from both. In AWS, a task that has STOPPED remains describable for a retention window after it stops, so reading the taskDefinitionArn of the task that ran a just-completed Batch node job is a supported read: the value Batch publishes in container.taskArn is a real, describable ECS task ARN in the cluster the compute environment reports as ecsClusterArn.

Emulator: the node child describes with a container.taskArn, and the ECS DescribeTasks call for exactly that ARN in exactly that cluster returns zero entries in `tasks` (the check unpacks one task and raises `ValueError: not enough values to unpack (expected 1, got 0)`). Either Batch mints a taskArn for which no ECS task is ever created, or the task is dropped from ECS state the moment the job ends; either way the two services disagree about a task ARN one of them published.

Why: a client that joins Batch to ECS through container.taskArn — to read the taskDefinitionArn Batch registered, to inspect containers/stopped reason, or to clean up the task definitions Batch created for a multi-node job — gets nothing back and cannot tell a finished task from a nonexistent one. The documented Batch→ECS correlation handle is unusable, and tooling that cleans up or audits Batch-created ECS resources silently finds none.

Fix: the Batch multi-node job execution path (node-child placement) and the ECS task state it registers — a node child that reaches STARTING must create a corresponding ECS task in the compute environment's ecsClusterArn cluster that DescribeTasks resolves (with its taskDefinitionArn) while the job is retained; and if a task ARN genuinely is unknown to the cluster, ECS DescribeTasks must report it under `failures` rather than returning it in neither list.

Traces: batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance.

## Evidence
Check batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance, verdict error:

  File "check_batch__ec2_multinode_job_for_a_type_the_environment_cannot_launch_gets_no_instance.py", line 374, in run
    placed = _node_task_definition(batch, ecs, env["ecsClusterArn"], control_id)
  File "...", line 211, in _node_task_definition
    [described] = ecs.describe_tasks(cluster=cluster, tasks=[task])["tasks"]
  ValueError: not enough values to unpack (expected 1, got 0)

Context from the same check: the control multinode job for the environment's own instance type was already asserted to have ended SUCCEEDED (that assertion passed), and DescribeJobs for the node child '<jobId>#0' returned a container with a taskArn (a missing member would have raised KeyError, not this unpack error).

Expected (AWS): ecs DescribeTasks(cluster=<compute environment's ecsClusterArn>, tasks=[<node child's container.taskArn>]) returns exactly one entry in `tasks`, whose taskDefinitionArn matches arn:aws[a-z-]*:ecs:<region>:<account>:task-definition/<family>:<revision> — the task definition Batch registered for the node range. A task ARN the cluster does not know is reported in `failures`, not omitted from both lists.
Actual (emulator): `tasks` is empty (length 0) and the task ARN Batch published resolves to nothing.

## Steps to Reproduce
1. Create a MANAGED/EC2 compute environment (instanceTypes=[c6i.large]) and an ENABLED job queue attached to it; wait for both VALID and note the environment's ecsClusterArn from DescribeComputeEnvironments.
2. Register a multinode job definition with numNodes=1, mainNode=0 and a nodeRangeProperties[0].container pinned to instanceType c6i.large.
3. batch submit-job against that queue and poll DescribeJobs until the parent job is SUCCEEDED.
4. DescribeJobs with jobs=["<jobId>#0"] and read container.taskArn (it is present).
5. ecs describe-tasks --cluster <ecsClusterArn> --tasks <that taskArn>.
6. Observe `tasks` comes back empty (and the ARN appears in no `failures` entry either), so the node child's taskDefinitionArn cannot be read.
7. Equivalently: replay behavioral check batch__ec2.multinode-job-for-a-type-the-environment-cannot-launch-gets-no-instance.
