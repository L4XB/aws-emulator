Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.update-gateway-rejects-propagate-tags-outside-enum ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence ecs.fargate-added-capability-other-than-sys-ptrace-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.update-gateway-rejects-propagate-tags-outside-enum|run#10|AssertionError|assert got == expected, f"propagateTags={value!r}: expected {expected!r}, got {got}"
Issue-Key: ecs.fargate-added-capability-other-than-sys-ptrace-rejected|_until#17|Timeout|return seen
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# ecs: 3 net-new causes — UpdateGateway answers AccessDeniedException for an absent gateway, and the CFN capacity-provider and Fargate added-capability scenarios never settle

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGateway

## Resolution
Cause 1 FIXED. Cause 2 and cause 3 are NOT addressed by this change — see below.

Cause 1 — the gateway-lookup refusal of `src/ops/update_gateway.rs` no longer decides the class from
the PROVENANCE of the reference alone. What the reference left Amazon ECS to RESOLVE decides it
(`state::…::gateway_absence_is_reported`): a COMPLETE gateway ARN identifies one gateway resource by
itself — partition, Region, account, the gateway's name and the id minted with it — so a call that
acts on one gateway's record and resolves nothing for such a reference reports the absence itself,
the modelled `GatewayNotFoundException` at HTTP 400 carrying this surface's one sentence for that
class with the reference the request carried after it; so does either form of a gateway this account
held and has deleted. A NAME this account merely holds no gateway under, which names a gateway only
once Amazon ECS has resolved it among the ones the caller may see, keeps the conflated
authorization/absence refusal. `DeleteGateway`, the other call that acts on one gateway's record and
is recorded splitting the same two classes, follows the same rule; the read keeps the conflated
refusal for a reference of either form, as it is recorded doing.

Cause 2 is NOT a gateway defect and carries none of this issue's replay keys: the capability it asks
for — a CloudFormation-declared `AWS::ECS::CapacityProvider` over an Auto Scaling group whose
instances register as container instances and then take placements — is implemented and pinned by
`core/router/tests/all/cfn_deployed_managed_scaling_provider_acquires_its_capacity.rs` and
`core/router/tests/all/cloudformation_ec2_capacity_ecs_service_converges.rs`. Nothing refuses the
recorded chain; it does not finish inside the check's 60 s process budget.

Cause 3 is NOT addressed. Its control-plane half is already served —
`state/fargate_features.rs::fargate_capability_not_allowed_message` refuses a FARGATE registration
adding any capability but `SYS_PTRACE` with `ClientException` and `<capability> is not allowed on
Fargate.`, leaving no revision. Its data-plane half needs the recorded container program — a probe
of the container's own Linux capability set — to RUN and exit with the status it computes, which the
in-process container session cannot perform for a probe of a real kernel's capability view.

## Description
Three net-new root causes under the `ecs` heading of this replay. None of the three checks carried an ALREADY FILED or OWNED marker. The open issue 20261217T071158Z-ecs-8-net-new-causes-gateway-refusals-and.md covers other gateway refusals (CreateGateway configuration, DeleteGateway wording, DisassociateGatewayFromCluster) and does NOT carry cause 1's check or its refusal class; 20261108T150857Z-ecs-2-net-new-causes-updatecapacityprovider-is-a.md covers UpdateCapacityProvider, not cause 2's CFN-provisioned provider becoming usable for RunTask.

Cause 1 of 3: UpdateGateway for a gateway ARN that does not exist is refused as an authorization failure instead of a not-found.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) binds UpdateGateway to GatewayNotFoundException (client error, HTTP 400, documented "The specified gateway wasn't found. Check that the gateway name or ARN is correct and that the gateway exists in your account and Region."). Recorded behavior: once propagateTags holds a value inside PropagateGatewayTags (NONE | GATEWAY) the request passes enum validation and reaches the gateway lookup, which refuses it with HTTP 400, code `GatewayNotFoundException` and the message `Gateway not found: <gateway-arn>` — fixed text `Gateway not found: `, variable part the `gateway` ARN copied from the request. AccessDeniedException is also modeled on this operation but as httpError 403, not 400.
Emulator: HTTP 400 with code `AccessDeniedException` and the message `You are not authorized to perform this operation on the specified gateway, or it does not exist.` — a conflated authorization/not-found refusal that is neither AWS's code, nor AWS's message, nor (for AccessDeniedException) AWS's status. The enum-rejection half of the same check passes, so only the absent-gateway path diverges.
Why:      a client that branches on GatewayNotFoundException to create-or-update a gateway never takes that branch; it sees an authorization error for a gateway that is merely absent, and an operator chases non-existent IAM policy instead of a missing gateway. Retry/credential-refresh logic keyed on AccessDeniedException also fires wrongly.
Fix:      the UpdateGateway handler's gateway-lookup path — it must raise GatewayNotFoundException (400) with AWS's `Gateway not found: <arn>` message instead of a blanket AccessDeniedException, and keep AccessDeniedException for genuine authorization failures at its modeled 403.
Traces:   ecs.update-gateway-rejects-propagate-tags-outside-enum.

Cause 2 of 3: a CloudFormation-provisioned ASG-backed AWS::ECS::CapacityProvider never becomes usable for RunTask, so the scenario reaches no verdict.
AWS:      recorded behavior only. The recording deploys a stack containing AWS::ECS::Cluster, an AWS::AutoScaling::AutoScalingGroup (min/max/desired 1) over an ECS-optimized AMI launch template, an AWS::ECS::CapacityProvider with ManagedScaling ENABLED/TargetCapacity 100, and AWS::ECS::ClusterCapacityProviderAssociations; the ASG instance then registers into the cluster, ListContainerInstances(status=ACTIVE)/DescribeContainerInstances report an ACTIVE instance with agentConnected true, and RunTask with that `capacityProviderStrategy` returns a task that leaves PENDING, reads `launchType` EC2, `containerInstanceArn` equal to the ASG-registered instance and `lastStatus` RUNNING.
Emulator: the check is killed at its 60 s budget ("the check timed out: its process outlived its 60s budget and was killed") with nothing graded — the chain never produces an ACTIVE, agent-connected container instance for the capacity provider and never a placed task, so none of the stack-create, instance-registration or placement observables is ever served.
Why:      capacity-provider capacity is unobservable: a client cannot verify that a CFN-declared ASG capacity provider yields EC2 capacity, and RunTask against a capacity provider never resolves to an instance, so every EC2-launch-type workflow built on a provider stalls with no error to act on.
Fix:      the ASG-backed capacity provider reconciliation path — capacity-provider/ASG association to container-instance registration (ACTIVE + agentConnected) and RunTask's capacityProviderStrategy placement onto those instances.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Cause 3 of 3: a Fargate task whose containers probe their Linux capabilities never reaches STOPPED, so the SYS_PTRACE positive control and the NET_ADMIN refusal both reach no verdict.
AWS:      recorded behavior only for the data-plane half (Fargate documents SYS_PTRACE as the only `linuxParameters.capabilities.add` value it accepts). The recording registers an awsvpc/FARGATE 256/512 revision with a `granted` container adding SYS_PTRACE and a dependent `plain` container adding nothing, runs it, and both containers run to completion: DescribeTasks reports lastStatus STOPPED with the granted container's exitCode signalling CapEff holds CAP_SYS_PTRACE and the plain container's signalling it does not. The same revision adding NET_ADMIN instead is refused with code `ClientException` and the message `NET_ADMIN is not allowed on Fargate.` — fixed text ` is not allowed on Fargate.` prefixed by the capability name from the request — and ListTaskDefinitions(familyPrefix=<family>, ACTIVE and INACTIVE) stays empty.
Emulator: the check is killed at its 60 s budget ("Error: Check timed out after 60.0s") — the launched Fargate task never reaches STOPPED, so the capability probes never execute and the subsequent NET_ADMIN registration is never even attempted.
Why:      a client cannot tell whether added Linux capabilities take effect inside a Fargate container, and the one documented Fargate capability restriction is unverifiable; a task definition that real Fargate refuses may be accepted here with no signal.
Fix:      the Fargate task lifecycle (RunTask -> container execution -> STOPPED with per-container exitCode) for `linuxParameters.capabilities`, and RegisterTaskDefinition validation of added capabilities for FARGATE compatibility.
Traces:   ecs.fargate-added-capability-other-than-sys-ptrace-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 876/1109 passed (79.0%), 171 mismatched, 62 errored, bootstrap_signal false. Service heading `### ecs`: 549/636 (86%), 86 failed — 83 of them marked OWNED by an existing issue and skipped; the three below carry no marker.

1: [mismatch] ecs.update-gateway-rejects-propagate-tags-outside-enum
   AssertionError: propagateTags='GATEWAY': expected (400, 'GatewayNotFoundException', 'Gateway not found: <gateway-arn>'), got (400, 'AccessDeniedException', 'You are not authorized to perform this operation on the specified gateway, or it does not exist.')
   (the gateway ARN is masked by the check itself; the same divergence repeats for propagateTags='NONE'. The three out-of-enum values SERVICE/gateway/none are correctly refused with InvalidParameterException, so only the not-found path diverges.)

2: [mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
   Error: the check timed out: its process outlived its 60s budget and was killed.
   Expected (AWS): ListContainerInstances/DescribeContainerInstances report an ACTIVE, agentConnected instance in the stack's cluster, and RunTask with capacityProviderStrategy=[{capacityProvider: <cp>, weight: 1}] returns a task reaching lastStatus RUNNING, launchType 'EC2', containerInstanceArn == that instance.
   Actual (emulator): nothing graded — the waits `_wait_container_instance_active` (600 s cap) and `_wait_task_placed` (180 s cap) never see their condition before the runner kills the process.

3: [mismatch] ecs.fargate-added-capability-other-than-sys-ptrace-rejected
   Error: Check timed out after 60.0s.
   Expected (AWS): DescribeTasks reaches lastStatus STOPPED with the granted container's exitCode reporting CAP_SYS_PTRACE held and the plain container's reporting it absent; then RegisterTaskDefinition adding NET_ADMIN is refused ('ClientException', 'NET_ADMIN is not allowed on Fargate.') and leaves no revision of its family.
   Actual (emulator): nothing graded — the 600 s `_until(... lastStatus == 'STOPPED')` wait never completes, so the refusal assertion is never reached.

## Steps to Reproduce
Cause 1:
1. Boot the emulator from this checkout.
2. Call UpdateGateway with `gateway` set to an ARN of the form arn:aws:ecs:<region>:<account>:gateway/<name>/<uuid> that was never created, `infrastructureRoleArn` set to any role ARN, `configuration={"hostSharedAlb": {"httpDesync": "defensive"}}` and propagateTags="GATEWAY" (then "NONE").
3. Observe HTTP 400 / AccessDeniedException / 'You are not authorized to perform this operation on the specified gateway, or it does not exist.' where AWS answers HTTP 400 / GatewayNotFoundException / 'Gateway not found: <that ARN>'.
4. For contrast, send propagateTags="SERVICE" — the InvalidParameterException refusal is correct, proving only the lookup path diverges.

Cause 2:
1. CreateStack with AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate over the ECS-optimized AMI, an AWS::AutoScaling::AutoScalingGroup (Min/Max/Desired 1), an AWS::ECS::CapacityProvider (AutoScalingGroupProvider with ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations binding the two.
2. Poll ListContainerInstances(cluster, status='ACTIVE') + DescribeContainerInstances for an ACTIVE instance with agentConnected true. Observed: none ever appears.
3. RegisterTaskDefinition (bridge, one 128 MiB container) and RunTask with capacityProviderStrategy naming the provider; poll DescribeTasks for lastStatus RUNNING/STOPPED. Observed: the task never leaves PENDING and the check is killed at its budget.

Cause 3:
1. Create a VPC/subnet/security group with internet egress and an ECS cluster.
2. RegisterTaskDefinition: awsvpc, requiresCompatibilities [FARGATE], cpu 256 / memory 512, container `plain` (no added capabilities) and container `granted` with linuxParameters.capabilities.add=["SYS_PTRACE"] depending on `plain` COMPLETE; each container's command inspects its own CapEff and exits with a distinguishing code.
3. RunTask (launchType FARGATE, assignPublicIp ENABLED) and poll DescribeTasks for lastStatus STOPPED. Observed: STOPPED is never reached, so the per-container exitCodes are never produced.
4. RegisterTaskDefinition the same revision with ["NET_ADMIN"] instead and expect ('ClientException', 'NET_ADMIN is not allowed on Fargate.') with no revision left in the family — never reached in this replay.
