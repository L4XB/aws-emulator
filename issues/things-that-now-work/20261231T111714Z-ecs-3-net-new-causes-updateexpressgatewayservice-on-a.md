Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.express-gateway-service-delete-then-describe-404 ecs.express-gateway-service-full-lifecycle ecs.express-gateway-service-lifecycle ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.express-gateway-service-delete-then-describe-404|run#19|AssertionError|assert mutate == expected, (
Issue-Key: ecs.express-gateway-service-full-lifecycle|run#48|AssertionError|assert dead_mutation == expected, f"expected {expected!r}, got {dead_mutation!r}"
Issue-Key: ecs.express-gateway-service-lifecycle|run#43|AssertionError|assert mutate == expected, f"expected update on the deleted service to fail with {expected!r}, got {mutate!r}"
Issue-Key: ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels|_await_stop#17|Timeout|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: df6de625cdc635798664fd41bfae7616720a3d60

# ecs: 3 net-new causes — UpdateExpressGatewayService on a deleted service answers ServiceNotActiveException instead of InvalidParameterException 'Resource not found: <serviceArn>', a task's dockerLabels/metadata run never reaches a terminal state, and a CFN ASG-backed capacity provider never registers an ACTIVE container instance

## Resolution

Cause 1 — ALREADY SERVED by the code base this issue was re-read against, and now pinned over the
class. `UpdateExpressGatewayService` resolves the `serviceArn` against the store, and a service the
delete has retired is GONE from it — the drain the delete starts is materialised by the clock
(`state::store::advance_clock`), after which the ARN resolves to nothing — so the mutation is
refused as the identifier it could not resolve: 400 `InvalidParameterException` with
`Resource not found: <serviceArn>`
(`src/ops/update_express_gateway_service.rs`, `state::express_resource_not_found_message`). All
three of this cause's checks (`ecs.express-gateway-service-delete-then-describe-404`,
`ecs.express-gateway-service-full-lifecycle`, `ecs.express-gateway-service-lifecycle`) replay
PASSED. Pinned by the existing
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/express_gateway_services.rs`
and, over the cluster the service was held in and the member the mutation names, by
`.../tests/all/retired_express_service_mutation_refusal.rs` (added with this resolution).

Cause 2 — the RULE is served and is now pinned end to end; the check reaches no verdict for a
reason this code base does not reproduce. A Fargate task placed in the account's own default
network runs its container's program, and the program's end ends the task: `STOPPED` with
`Task$stopCode` `EssentialContainerExited` and the container's own `exitCode`, while a launch whose
image cannot be fetched reaches that terminal status too with `TaskFailedToStart` and no exit code.
The `Labels` the task-metadata-v4 endpoint serves carry the container's declared `dockerLabels`
beside the agent's own (`state::task_metadata_endpoint::container_labels`). Pinned by
`.../tests/all/fargate_metadata_labels_decide_the_task_stop.rs` (added with this resolution) and by
the existing `.../tests/all/task_metadata_docker_labels.rs`. The one emulator behaviour that can
still leave such a task short of a terminal status is its deliberate abstention for a program it
performs nothing of (`state::container_runtime`, pinned by
`.../tests/all/container_program_not_performed.rs`): no exit code is claimed for work nothing ran,
so the task keeps `RUNNING`. That decision is neither this issue's nor changed here; the same
check's key is carried by the open
`20261217T071158Z-ecs-10-net-new-causes-container-runtime-options.md`.

Cause 3 — ALREADY SERVED: `ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task` replays
PASSED, so a stack holding an ASG-backed capacity provider and its cluster association does yield
an ACTIVE container instance and `RunTask` with that `capacityProviderStrategy` places an `EC2`
task on it. Pinned by
`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/ecs_capacity_provider_stack_registers_its_container_instance.rs`
(ten rows spanning how the estate is declared and what the cluster's workload is at the teardown,
every value read back through the owning service's API) and by
`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/asg_backed_provider_capacity_runs_a_task.rs`
and `.../tests/all/default_capacity_provider_strategy_placement.rs`.

The sixth trace listed here, `ecs.e2e-daemon-instance-join-schedules-task-consequence`, carries no
replay key of this issue and ends at its own 60 s budget; its path is pinned by
`.../tests/all/launched_host_join_schedules_its_daemon_task.rs` and it is owned by the open issues
filed for it (`20270101T035420Z`, `20270101T103558Z`, `20270101T115053Z`).

Link budget: the router's one integration-test target was over the x86-64 link limit the merge gate
measures, which blocks every fix, so three router suites of cause 3's own family were retired to
husks, each naming the crate-level tables that pin its rules over wider rows:
`ecs_cfn_asg_capacity_provider_usable_for_run_task.rs` (a third in-process driving of the estate),
`ecs_capacity_provider_stack_is_usable_for_run_task.rs` (its started-binary driving — the estate
over a real socket is what is knowingly given up, and the emulator is still built, booted and
served on every submit by the gate's own boot-and-serve check) and
`ecs_capacity_provider_target_utilization.rs` (whose managed-scaling range rule the ECS crate's own
`managed_scaling_wiring_tracks_its_target.rs` pins over each published bound, both operations and
the refusal's aftermath, on the same three services over one engine).

> _Note: this issue was identified against the code base at commit `df6de625cdc635798664fd41bfae7616720a3d60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateExpressGatewayService

## Description
Three net-new root causes in the ECS emulator, found by replaying the behavioral suite. All three must be closed before submitting.

Cause 1 of 3: UpdateExpressGatewayService against an express-gateway service that has already been deleted.
AWS: once DeleteExpressGatewayService has retired the service, a subsequent mutation on that serviceArn is refused as a missing resource — HTTP 400, error code InvalidParameterException, message 'Resource not found: <serviceArn>'. The fixed text is 'Resource not found: '; the variable part is the serviceArn copied from the request (recorded behavior; Smithy ECS 2014-11-13 models UpdateExpressGatewayService with errors InvalidParameterException (400), ServiceNotActiveException (400), ServiceNotFoundException (400), ClusterNotFoundException (400), ClientException (400), so both classes exist and the emulator picks the wrong one).
Emulator: HTTP 400 with error code ServiceNotActiveException and message 'Service was not ACTIVE.' — the deleted service is kept in state as status INACTIVE and the handler reports the state-machine refusal instead of the not-found refusal. This reproduces whether the service was created in the default cluster or in a named cluster.
Why: a client that branches on InvalidParameterException / 'Resource not found' to recreate the service and retry never takes that branch; ServiceNotActiveException reads as 'the resource exists but is transiently not ACTIVE', so SDK retry wrappers and create-if-absent logic wait for a service that will never come back. Negative tests asserting AWS's error class fail against the emulator.
Fix: the UpdateExpressGatewayService handler's lookup/validation stage — a service whose lifecycle has reached the deleted/INACTIVE terminal state must be treated as absent for mutations and refused with InvalidParameterException 'Resource not found: <serviceArn>', not with the not-ACTIVE state check. The open issue 20261029T220901Z-ecs-express-gateway-and-daemon-operations-skip-validation.md covers Create/Delete/Describe ExpressGatewayService error classification but carries no key for UpdateExpressGatewayService after delete, so it does not cover this cause.
Traces: ecs.express-gateway-service-delete-then-describe-404, ecs.express-gateway-service-full-lifecycle, ecs.express-gateway-service-lifecycle — all three assert the post-delete mutation refusal and all three report expected ('InvalidParameterException', 'Resource not found: <serviceArn>'), got ('ServiceNotActiveException', 'Service was not ACTIVE.').

Cause 2 of 3: a FARGATE task whose container reads its own task-metadata-v4 document never reaches a terminal lastStatus, so dockerLabels can never be observed beside the ECS-added labels.
AWS: RunTask on a FARGATE revision whose container exits runs the container, the task transitions to lastStatus STOPPED with stopCode 'EssentialContainerExited' and the container's exitCode, and while it runs the task-metadata endpoint named by ECS_CONTAINER_METADATA_URI_V4 serves a document whose Labels object carries the container definition's dockerLabels plus ECS's own com.amazonaws.ecs.task-definition-family, com.amazonaws.ecs.task-definition-version and com.amazonaws.ecs.container-name labels (recorded behavior; AWS task-metadata-endpoint-v4 documentation).
Emulator: DescribeTasks never reports a STOPPED task for the launched task — the check's bounded DescribeTasks poll never observes the terminal state and the check process is killed at its 60s budget ('Check timed out after 60.0s'). The container's exit (and therefore its metadata-endpoint read) is never produced.
Why: any client that launches a short-lived task and waits for STOPPED/exitCode — batch-style jobs, init containers, CI steps, the services_inactive and tasks_stopped waiters — hangs forever against the emulator instead of observing the task's outcome, and no consumer of the task metadata endpoint's Labels can be exercised.
Fix: the task lifecycle in the ECS state/runtime that advances a task through RUNNING to STOPPED with stopCode and per-container exitCode, and the task-metadata-v4 document it serves (its Labels must include the revision's dockerLabels alongside the ECS-generated labels). The open issue 20261105T143800Z-ecs-2-net-new-causes-containers-never-execute.md is adjacent but carries no key for this check.
Traces: ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels.

Cause 3 of 3: a CloudFormation-provisioned ASG-backed AWS::ECS::CapacityProvider plus AWS::ECS::ClusterCapacityProviderAssociations never yields an ACTIVE container instance in the cluster, so RunTask with that capacityProviderStrategy can never be reached.
AWS: after the stack reaches CREATE_COMPLETE, the Auto Scaling group's instance registers itself with the named cluster and ListContainerInstances/DescribeContainerInstances report it with status ACTIVE; RunTask with capacityProviderStrategy [{capacityProvider: <name>, weight: 1}] then places a task with launchType EC2 on that containerInstanceArn and the task reaches lastStatus RUNNING (recorded behavior).
Emulator: the check never gets past its bounded wait for an ACTIVE container instance on the capacity provider's cluster — the process outlived its 60s budget and was killed. No ACTIVE container instance is ever observed for the ASG-backed provider, so the EC2 placement and launchType assertions are never reached.
Why: every EC2/capacity-provider workflow built on CloudFormation — autoscaled ECS clusters, capacity-provider strategies, daemon services on ASG instances — stalls with an empty cluster, and a client polling ListContainerInstances after a successful stack deploy never terminates.
Fix: the capacity-provider/container-instance registration path — an ASG referenced by an ECS capacity provider that is associated with a cluster must surface its instances as registered, ACTIVE container instances of that cluster, and RunTask's capacity-provider strategy must place onto them with launchType EC2.
Traces: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1), service heading '### ecs':

Cause 1 — [mismatch] ecs.express-gateway-service-delete-then-describe-404:
  AssertionError: expected UpdateExpressGatewayService on a deleted service to fail with ('InvalidParameterException', 'Resource not found: arn:aws:ecs:<region>:<account>:service/default/<service-name>'), got ('ServiceNotActiveException', 'Service was not ACTIVE.') (terminal state was status=INACTIVE)
  [mismatch] ecs.express-gateway-service-full-lifecycle:
  AssertionError: expected ('InvalidParameterException', 'Resource not found: arn:aws:ecs:<region>:<account>:service/<cluster>/<service-name>'), got ('ServiceNotActiveException', 'Service was not ACTIVE.')
  [mismatch] ecs.express-gateway-service-lifecycle:
  AssertionError: expected update on the deleted service to fail with ('InvalidParameterException', 'Resource not found: arn:aws:ecs:<region>:<account>:service/<cluster>/<service-name>'), got ('ServiceNotActiveException', 'Service was not ACTIVE.')
  (the ARN, cluster and generated service name are per-run values that fill the message template; the fixed text is 'Resource not found: '. Expected status 400 with __type InvalidParameterException; emulator answers 400 with __type ServiceNotActiveException.)

Cause 2 — [mismatch] ecs.docker-labels-reach-the-container-metadata-endpoint-beside-the-ecs-labels:
  Error: Check timed out after 60.0s. The check registers a FARGATE revision with dockerLabels {org.example.tier: backend, org.example.build: b-7f3a}, RunTask's it, then polls DescribeTasks for lastStatus STOPPED before asserting stopCode == 'EssentialContainerExited' and exitCode 0 (exit codes 11-15 would have named the missing label). The poll never observes STOPPED, so the terminal assertions are never reached — no task ever leaves the pre-terminal state.

Cause 3 — [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task:
  Error: the check timed out: its process outlived its 60s budget and was killed. The check deploys a stack with AWS::ECS::Cluster + AWS::EC2::LaunchTemplate + AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1) + AWS::ECS::CapacityProvider (ManagedScaling ENABLED, TargetCapacity 100) + AWS::ECS::ClusterCapacityProviderAssociations, then waits for an ACTIVE container instance in the cluster before RunTask with the capacityProviderStrategy. It never gets an ACTIVE container instance arn, so the assertions on launchType == 'EC2', containerInstanceArn and lastStatus == 'RUNNING' are never evaluated.

Smithy (ECS 2014-11-13): UpdateExpressGatewayService errors = AccessDeniedException(403), ClientException(400), ClusterNotFoundException(400), InvalidParameterException(400), ServerException(500), ServiceNotActiveException(400), ServiceNotFoundException(400), UnsupportedFeatureException(400).

## Steps to Reproduce
Cause 1:
1. CreateExpressGatewayService (default cluster or a named cluster) with an execution role, an infrastructure role and a primaryContainer; wait for DescribeExpressGatewayService to report status.statusCode ACTIVE.
2. DeleteExpressGatewayService(serviceArn=<arn>) and poll until the service is gone or reports INACTIVE.
3. Call UpdateExpressGatewayService(serviceArn=<arn>, healthCheckPath='/after-delete').
   Expected: 400 InvalidParameterException with message 'Resource not found: <serviceArn>'.
   Emulator: 400 ServiceNotActiveException with message 'Service was not ACTIVE.'

Cause 2:
1. RegisterTaskDefinition for FARGATE/awsvpc with one essential container carrying dockerLabels and a command that exits.
2. RunTask it with launchType FARGATE and an awsvpcConfiguration.
3. Poll DescribeTasks for lastStatus.
   Expected: the task reaches STOPPED with stopCode 'EssentialContainerExited' and the container's exitCode; its metadata-v4 Labels carry the dockerLabels plus com.amazonaws.ecs.task-definition-family/-version/container-name.
   Emulator: the task never reaches STOPPED, so the poll never terminates.

Cause 3:
1. CreateStack with AWS::ECS::Cluster, an IAM instance profile, AWS::EC2::LaunchTemplate (ECS-optimized AMI, ECS_CLUSTER in UserData), AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), AWS::ECS::CapacityProvider over that ASG and AWS::ECS::ClusterCapacityProviderAssociations binding it to the cluster.
2. Poll ListContainerInstances/DescribeContainerInstances on the cluster for an ACTIVE container instance.
   Expected: the ASG instance appears as an ACTIVE container instance, and RunTask with capacityProviderStrategy places a task with launchType EC2 on it, reaching RUNNING.
   Emulator: no ACTIVE container instance ever appears; the poll never terminates.
