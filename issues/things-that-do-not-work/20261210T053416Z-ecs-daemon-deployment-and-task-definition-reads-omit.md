Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-daemon-describe-revisions-delete
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-daemon-describe-revisions-delete ecs-service-deployment-pause-hook-continue ecs-task-set-epoch-millisecond-timestamps ecs-gateway-resources-of-an-idle-gateway ecs-gateway-route-listing-refusals
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|DescribeDaemonDeployments|2xx->2xx|$.daemonDeployments[*].circuitBreaker.status
Issue-Key: ecs|DescribeDaemonDeployments|2xx->2xx|$.daemonDeployments[*].circuitBreaker.threshold
Issue-Key: ecs|DescribeDaemonDeployments|2xx->2xx|$.daemonDeployments[*].deploymentConfiguration
Issue-Key: ecs|DescribeDaemonDeployments|2xx->2xx|$.daemonDeployments[*].sourceDaemonRevisions[*]
Issue-Key: ecs|DescribeDaemonRevisions|2xx->2xx|$.daemonRevisions[*].fargateTaskSizeStrategy
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.deployments[*].scale.value
Issue-Key: ecs|UpdateService|2xx->2xx|$.service.deployments[*].stabilityStatus
Issue-Key: ecs|DescribeServiceDeployments|2xx->2xx|$.serviceDeployments[*].sourceServiceRevisions[*].requestedProductionTrafficWeight
Issue-Key: ecs|DescribeServiceDeployments|2xx->2xx|$.serviceDeployments[*].sourceServiceRevisions[*].requestedTestTrafficWeight
Issue-Key: ecs|DescribeServiceDeployments|2xx->2xx|$.serviceDeployments[*].targetServiceRevision.requestedProductionTrafficWeight
Issue-Key: ecs|DescribeServiceDeployments|2xx->2xx|$.serviceDeployments[*].targetServiceRevision.requestedTestTrafficWeight
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].events[*]
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].runStatus
Issue-Key: ecs|DescribeServices|2xx->2xx|$.services[*].taskSets[*].serviceArn
Issue-Key: ecs|CreateGateway|2xx->2xx|$.gatewayArn
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[*]
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa

# ECS daemon, deployment and task-definition reads omit modeled fields and mint short ARNs

> _Note: this issue was identified against the code base at commit `fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDaemonDeployments

## Description
Seven net-new ECS causes found by the wire replay of this checkout. They are bundled because they are all response-shaping defects in the ecs crate's serializers and the state behind them, but they are SEVEN independent root causes and all seven must be closed before this issue is submitted.

Cause 1 of 7: DescribeDaemonDeployments reports a daemon deployment with no configuration, no source revisions and a disabled circuit breaker.
AWS: Smithy com.amazonaws.ecs#DescribeDaemonDeployments -> DaemonDeployment carries circuitBreaker (DaemonCircuitBreaker: failureCount, status of DaemonDeploymentRollbackMonitorsStatus, threshold), deploymentConfiguration (DaemonDeploymentConfiguration: drainPercent 0.0..100.0, bakeTimeInMinutes default 0, alarms) and sourceDaemonRevisions (DaemonDeploymentRevisionDetailList - the revisions being replaced, one entry per capacity provider with its running/draining/without-daemon instance counts). A deployment created with a circuit breaker reports that breaker's own status and threshold, echoes back the deployment configuration it was created with, and lists the revisions it replaces.
Emulator: circuitBreaker.status is 'DISABLED' and circuitBreaker.threshold is 0 (the shape's defaults) regardless of what the daemon was created with, deploymentConfiguration is omitted entirely, and sourceDaemonRevisions is omitted.
Why: these are the fields a client reads to know whether the rollout is being monitored, how fast it drains instances, how long it bakes, and what it is replacing. With DISABLED/0 and the configuration absent, a caller concludes the deployment has no safety controls and cannot observe or wait on the rollout it configured.
Fix: the DescribeDaemonDeployments serializer and the daemon-deployment record in the ecs crate's state - persist the deployment's circuit-breaker state/threshold and deploymentConfiguration at create time, track the replaced revisions, and serialize all three.
Traces: ecs-daemon-describe-revisions-delete#task#15.

Cause 2 of 7: DescribeDaemonRevisions omits the revision's fargateTaskSizeStrategy.
AWS: recorded behavior only - this checkout's com.amazonaws.ecs#DaemonRevision shape does not model the member, and the recording shows DescribeDaemonRevisions answering 200 with daemonRevisions[].fargateTaskSizeStrategy = 'UPSIZE', i.e. the strategy the daemon revision was registered with is echoed back on every read of that revision.
Emulator: the member is absent from the revision body.
Why: a client that reads back a daemon revision to confirm the task-size strategy it asked for sees nothing and cannot distinguish 'not set' from 'not supported'.
Fix: the DescribeDaemonRevisions serializer and the daemon-revision record in the ecs crate's state - carry the strategy from the create/register request and serialize it.
Traces: ecs-daemon-describe-revisions-delete#task#17.

Cause 3 of 7: UpdateService's new deployment reports a zero scale and never settles.
AWS: the service's deployment entry carries scale (a floating-point percentage of the desired task count) and stabilityStatus, which is STEADY_STATE once runningCount equals the computed desired count, pendingCount is 0 and all tasks report healthy; otherwise STABILIZING. For the deployment created by this update, AWS reports scale.value 100.0 and stabilityStatus STEADY_STATE.
Emulator: scale.value 0.0 and stabilityStatus 'STABILIZING' in the same response.
Why: scale 0 says the deployment is to carry none of the service's tasks, and STABILIZING says it has not converged - so a client waiting for the update to settle waits on a deployment that claims to be empty and unsettled even though its tasks are running.
Fix: the UpdateService handler's deployment record and its serializer in the ecs crate - set the new deployment's scale from the service's desired count and compute stabilityStatus from the deployment's running/pending counts.
Traces: ecs-service-deployment-pause-hook-continue#task#6.

Cause 4 of 7: DescribeServiceDeployments omits the traffic weights of every service revision.
AWS: Smithy com.amazonaws.ecs#ServiceRevisionSummary models requestedProductionTrafficWeight and requestedTestTrafficWeight (Double) alongside the task counts, and they appear on both sourceServiceRevisions[] and targetServiceRevision. During a deployment the source revision holds the production/test weight it still serves (100.0 here) and the target revision holds the weight it has been given so far (0.0 here).
Emulator: all four members are absent from the serviceDeployments body.
Why: the weights are the only way a client can tell how far traffic has shifted between revisions; absent, a caller cannot implement or verify a weighted/blue-green progression and cannot distinguish 'no traffic yet' from 'not reported'.
Fix: the DescribeServiceDeployments serializer and the service-revision records in the ecs crate's state - track the requested production/test weights per revision and serialize them (including the 0.0 values, which are meaningful).
Traces: ecs-service-deployment-pause-hook-continue#task#8 (and #task#11, same cluster).

Cause 5 of 7: DescribeServices omits the service's event stream and run status, and its task set names a short service ARN.
AWS: Smithy com.amazonaws.ecs#Service models events (ServiceEvents - the latest service events, each with id, createdAt and message); for a service that converges with a task set, AWS emits '(service <serviceName>) has reached a steady state.' and '(service <serviceName>, taskSet <taskSetId>) updated state to STEADY_STATE.' - fixed text with the service name and task-set id taken from state. TaskSet.serviceArn is documented as 'the ARN of the service the task set exists in', and an ECS service ARN has the form arn:<partition>:ecs:<region>:<account>:service/<clusterName>/<serviceName>. A runStatus of 'SteadyState' on the service is recorded behavior only (this checkout's Service shape does not model it); the recording shows it present once the service is steady.
Emulator: events is absent (no steady-state or task-set transition event is ever emitted), runStatus is absent, and taskSets[].serviceArn is minted as arn:aws:ecs:<region>:<account>:service/<serviceName> with the cluster-name segment missing.
Why: the event stream is the documented way to diagnose why a service is not converging, and runStatus is the summary a client polls; with both absent a caller has no steady-state signal. The short task-set serviceArn is of the wrong shape, so anything that parses it for the cluster, or round-trips it into another ECS/IAM/CloudFormation call, is handed an ARN AWS would not emit.
Fix: service-event emission and the DescribeServices serializer in the ecs crate, plus the service-ARN minting used for TaskSet.serviceArn in its state - include the cluster-name segment.
Traces: ecs-task-set-epoch-millisecond-timestamps#task#9.

Cause 6 of 7: CreateGateway mints a gatewayArn with no gateway-id segment.
AWS: Smithy com.amazonaws.ecs#CreateGateway -> CreateGatewayResponse.gatewayArn, documented only as the ARN of the gateway, so recorded behavior only: a gateway ARN has the form arn:<partition>:ecs:<region>:<account>:gateway/<gatewayName>/<gatewayId>, where <gatewayId> is a 36-character id the service mints per gateway. The name alone is not the resource identifier.
Emulator: answers 200 with gatewayArn arn:aws:ecs:<region>:<account>:gateway/<gatewayName> - the trailing /<gatewayId> segment is simply absent, and every later gateway read echoes the same short form.
Why: the ARN is the client's handle on the gateway; anything that parses it for the gateway id, or round-trips it into the gateway describe/list/association/route calls, IAM resource policies or CloudFormation references, gets a value of the wrong shape.
Fix: gateway ARN minting in the ecs crate's state (the helper CreateGateway calls, and the stored gateway record every reader serializes) - generate and persist a per-gateway id and append it as the last ARN segment. The open behavioral issue 20261209T114320Z-ecs-3-net-new-causes-gateway-arns-carry.md describes the same ARN defect from the behavioral suite but carries none of this wire fixture's replay key, so this step must be re-replayed before either is closed.
Traces: ecs-gateway-resources-of-an-idle-gateway#setup#3 (and ecs-gateway-route-listing-refusals#setup#3, same cluster).

Cause 7 of 7: a registered task definition's requiresAttributes names the wrong docker-remote-api capability version.
AWS: Smithy com.amazonaws.ecs#RegisterTaskDefinition -> TaskDefinition.requiresAttributes is the set of container-instance attributes the definition requires, derived by ECS from the features the definition actually uses; the first entry is the com.amazonaws.ecs.capability.docker-remote-api.<version> the definition's container features demand, and the same list is echoed by DescribeTaskDefinition. For the definition registered here AWS derives com.amazonaws.ecs.capability.docker-remote-api.1.21.
Emulator: emits com.amazonaws.ecs.capability.docker-remote-api.1.18 for the same definition, on both the register response and the describe read - the version looks fixed rather than derived from the definition's features.
Why: requiresAttributes is what the scheduler matches against container-instance attributes, so an understated version lets a definition be placed on instances that cannot run it, and a client that reads the list to check agent-version requirements is told the wrong minimum.
Fix: requiresAttributes derivation in the ecs crate's RegisterTaskDefinition handler (and the stored task-definition record DescribeTaskDefinition serializes) - compute the docker-remote-api version from the definition's features instead of emitting a constant.
Traces: ecs-task-set-epoch-millisecond-timestamps#task#4 (RegisterTaskDefinition) and ecs-task-set-epoch-millisecond-timestamps#task#8 (DescribeTaskDefinition).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (1804/1920 steps passed, 45 divergence clusters). None of the clusters below is blocked by an unimplemented-operation stub or owned by an open issue's replay key. All answered 200 on both sides; only the body diverges.

Cause 1 - ecs-daemon-describe-revisions-delete#task#15, DescribeDaemonDeployments:
  $.daemonDeployments[0].circuitBreaker.status: expected 'MONITORING_COMPLETE', got 'DISABLED'.
  $.daemonDeployments[0].circuitBreaker.threshold: expected 3, got 0.
  $.daemonDeployments[0].deploymentConfiguration: expected {'bakeTimeInMinutes': 0, 'drainPercent': 25.0}, got None.
  $.daemonDeployments[0].sourceDaemonRevisions[0]: expected one entry carrying capacityProviders[].arn with drainingInstanceCount/runningInstanceCount/withoutDaemonInstanceCount plus the totals, got None.
Cause 2 - ecs-daemon-describe-revisions-delete#task#17, DescribeDaemonRevisions:
  $.daemonRevisions[0].fargateTaskSizeStrategy: expected 'UPSIZE', got None.
Cause 3 - ecs-service-deployment-pause-hook-continue#task#6, UpdateService:
  $.service.deployments[1].scale.value: expected 100.0, got 0.0.
  $.service.deployments[1].stabilityStatus: expected 'STEADY_STATE', got 'STABILIZING'.
Cause 4 - ecs-service-deployment-pause-hook-continue#task#8 (also #task#11), DescribeServiceDeployments:
  $.serviceDeployments[0].sourceServiceRevisions[0].requestedProductionTrafficWeight: expected 100.0, got None.
  $.serviceDeployments[0].sourceServiceRevisions[0].requestedTestTrafficWeight: expected 100.0, got None.
  $.serviceDeployments[0].targetServiceRevision.requestedProductionTrafficWeight: expected 0.0, got None.
  $.serviceDeployments[0].targetServiceRevision.requestedTestTrafficWeight: expected 0.0, got None.
Cause 5 - ecs-task-set-epoch-millisecond-timestamps#task#9, DescribeServices:
  $.services[0].events[0]: expected a steady-state event with message '(service <serviceName>) has reached a steady state.', got None.
  $.services[0].events[1]: expected '(service <serviceName>, taskSet <taskSetId>) updated state to STEADY_STATE.', got None.
  $.services[0].runStatus: expected 'SteadyState', got None.
  $.services[0].taskSets[0].serviceArn: expected arn:aws:ecs:<region>:<account>:service/<clusterName>/<serviceName>, got arn:aws:ecs:<region>:<account>:service/<serviceName> (cluster segment missing).
  (The event ids and createdAt values are per-run and were not asserted; the message text and the ARN shape are.)
Cause 6 - ecs-gateway-resources-of-an-idle-gateway#setup#3 (also ecs-gateway-route-listing-refusals#setup#3), CreateGateway:
  $.gatewayArn: expected arn:aws:ecs:<region>:<account>:gateway/<gatewayName>/<36-char gateway id>, got arn:aws:ecs:<region>:<account>:gateway/<gatewayName>. (The id in the recording is a per-run value; the requirement is the extra segment.)
Cause 7 - ecs-task-set-epoch-millisecond-timestamps#task#4 (RegisterTaskDefinition) and #task#8 (DescribeTaskDefinition):
  $.taskDefinition.requiresAttributes[0]: expected {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.21'}, got {'name': 'com.amazonaws.ecs.capability.docker-remote-api.1.18'}.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay ecs-daemon-describe-revisions-delete - create a daemon with a circuit breaker (threshold 3) and a deploymentConfiguration (drainPercent 25.0, bakeTimeInMinutes 0), then ecs DescribeDaemonDeployments(daemonDeploymentArns=[<arn>]) at step task#15 and read circuitBreaker, deploymentConfiguration and sourceDaemonRevisions.
3. Cause 2: in the same fixture, ecs DescribeDaemonRevisions(daemonRevisionArns=[<arn>]) at task#17 and read fargateTaskSizeStrategy.
4. Cause 3: replay ecs-service-deployment-pause-hook-continue to task#6 - ecs UpdateService that starts a new deployment, then read service.deployments[1].scale.value and .stabilityStatus.
5. Cause 4: in the same fixture at task#8, ecs DescribeServiceDeployments(serviceDeploymentArns=[<arn>]) and read the requested production/test traffic weights of sourceServiceRevisions[0] and targetServiceRevision.
6. Cause 5: replay ecs-task-set-epoch-millisecond-timestamps to task#9 - ecs DescribeServices(cluster=<cluster>, services=[<svc>]) and read events, runStatus and taskSets[0].serviceArn.
7. Cause 6: ecs CreateGateway(name=<name>, ...) (step setup#3 of ecs-gateway-resources-of-an-idle-gateway) and read gatewayArn.
8. Cause 7: in ecs-task-set-epoch-millisecond-timestamps, ecs RegisterTaskDefinition (task#4) then DescribeTaskDefinition (task#8) and read requiresAttributes[0].name.
9. Re-replay each fixture/step named in Traces to confirm.
