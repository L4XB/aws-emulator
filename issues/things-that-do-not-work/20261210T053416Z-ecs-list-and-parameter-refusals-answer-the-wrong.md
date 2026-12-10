Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-cluster-association-listing-refusals
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-cluster-association-listing-refusals ecs-gateway-route-listing-refusals ecs-list-gateway-routes-status-item-ceiling ecs-list-gateways-status-filter-item-ceiling ecs-list-container-instances-status-enum-edge ecs-list-daemon-task-definitions-filter-enum-edges ecs-register-daemon-task-definition-namespace-mode-enum-edges ecs-update-service-gateway-connector-count-edge ecs-service-deployment-pause-hook-continue
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->4xx|$.__type
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->4xx|$.message
Issue-Key: ecs|ListGatewayRoutes|4xx->4xx|$.__type
Issue-Key: ecs|ListGatewayRoutes|4xx->4xx|$.message
Issue-Key: ecs|ListGateways|4xx->4xx|$.__type
Issue-Key: ecs|ListGateways|4xx->4xx|$.message
Issue-Key: ecs|ListContainerInstances|4xx->4xx|$.message
Issue-Key: ecs|ListContainerInstances|4xx->4xx|$.__type
Issue-Key: ecs|ListDaemonTaskDefinitions|4xx->4xx|$.message
Issue-Key: ecs|RegisterDaemonTaskDefinition|4xx->4xx|$.message
Issue-Key: ecs|UpdateService|4xx->4xx|$.message
Issue-Key: ecs|ContinueServiceDeployment|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa

# ECS list and parameter refusals answer the wrong exception type and an emulator-authored message

> _Note: this issue was identified against the code base at commit `fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayClusterAssociations

## Description
Nine net-new ECS causes found by the wire replay of this checkout. They are bundled because they are all refusal-shaping defects in the ecs crate's validation layer, but they are NINE independent root causes and all nine must be closed before this issue is submitted. The open issue 20261208T075404Z-ecs-refusals-carry-the-wrong-exception-type-and.md covers the inactive-cluster task launch and the subnet-lookup message only; it carries none of the replay keys below and none of these behaviours.

Cause 1 of 9: ListGatewayClusterAssociations refuses an out-of-range maxResults with the wrong exception type and message.
AWS: Smithy com.amazonaws.ecs#ListGatewayClusterAssociations is @paginated with pageSize maxResults (BoxedInteger) and models ClientException (HTTP 400). The recorded refusal is 400, code ClientException, message 'maxResults must be between 1 and 100' - the whole sentence is fixed text, and 1/100 are the operation's page-size bounds, not values from the request.
Emulator: 400 InvalidParameterException 'Max results can not be lesser than 1'.
Why: the code is the branch a client switches on; ClientException and InvalidParameterException are distinct modelled errors, so retry/report logic takes the wrong path, and the message names neither the member nor the bounds AWS states.
Fix: the ListGatewayClusterAssociations handler's maxResults validation in the ecs crate - raise ClientException with AWS's sentence.
Traces: ecs-gateway-cluster-association-listing-refusals#task#5 (and #task#7, #task#10, same cluster).

Cause 2 of 9: ListGatewayRoutes refuses an out-of-enum status filter value with the wrong exception type and message.
AWS: Smithy com.amazonaws.ecs#ListGatewayRoutes.status targets GatewayRouteStatusList (@length max 7, uniqueItems) of GatewayRouteStatus [ACTIVE, CREATE_IN_PROGRESS, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED]; the operation models ClientException (400). The recorded refusal is 400 ClientException 'Invalid status filter value: RUNNING' - fixed text 'Invalid status filter value: ' followed by the rejected value taken verbatim from the request.
Emulator: 400 InvalidParameterException 'status should be one of [ACTIVE,CREATE_FAILED,CREATE_IN_PROGRESS,DELETE_FAILED,DELETE_IN_PROGRESS,UPDATE_FAILED,UPDATE_IN_PROGRESS]' - a sentence AWS never emits, which does not echo the offending value.
Fix: the ListGatewayRoutes status-filter validation in the ecs crate (the shared enum-refusal helper that composes 'X should be one of [...]').
Traces: ecs-gateway-route-listing-refusals#task#9 (and ecs-list-gateway-routes-status-item-ceiling#task#4, same cluster).

Cause 3 of 9: ListGateways refuses an out-of-enum status filter value the same way.
AWS: Smithy com.amazonaws.ecs#ListGateways.status targets GatewayStatusList (@length max 5, uniqueItems) of GatewayStatus [ACTIVE, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETED]; models ClientException (400). Recorded: 400 ClientException 'Invalid status filter value: INACTIVE' (same template as Cause 2, with the request's value).
Emulator: 400 InvalidParameterException 'status should be one of [ACTIVE,DELETED,UPDATE_COMPLETE,UPDATE_FAILED,UPDATE_IN_PROGRESS]'.
Fix: the ListGateways status-filter validation in the ecs crate.
Traces: ecs-list-gateways-status-filter-item-ceiling#task#4.

Cause 4 of 9: ListContainerInstances' invalid-status message is emulator-authored.
AWS: Smithy com.amazonaws.ecs#ListContainerInstances.status targets ContainerInstanceStatus [ACTIVE, DRAINING, REGISTERING, DEREGISTERING, REGISTRATION_FAILED]; models InvalidParameterException (400). Recorded: 400 with message 'Container instances status should be one of [ACTIVE,DRAINING,REGISTERING,DEREGISTERING,REGISTRATION_FAILED]' - fixed text 'Container instances status should be one of [', the enum's values in the model's declaration order, then ']'.
Emulator: 'status should be one of [ACTIVE,DEREGISTERING,DRAINING,REGISTERING,REGISTRATION_FAILED]' - wrong subject ('status' instead of 'Container instances status') and the values alphabetised rather than in the enum's order.
Fix: the ListContainerInstances status validation in the ecs crate.
Traces: ecs-list-container-instances-status-enum-edge#task#1.

Cause 5 of 9: ListContainerInstances validates the status filter before resolving the cluster, so a missing cluster is never reported.
AWS: ListContainerInstances models ClusterNotFoundException (400) as well as InvalidParameterException; for a request naming a cluster that does not exist, the recorded refusal is 400 ClusterNotFoundException 'Cluster not found.' (the whole message is fixed text) - the cluster is resolved first.
Emulator: 400 InvalidParameterException with the status-enum sentence from Cause 4, so the caller is told its status value is wrong instead of that the cluster does not exist.
Why: the two refusals mean opposite things. A client handling ClusterNotFoundException creates or re-points the cluster; told InvalidParameterException it 'fixes' a parameter that was fine and loops.
Fix: ordering in the ListContainerInstances handler - resolve the cluster (and raise ClusterNotFoundException) before validating the optional status filter.
Traces: ecs-list-container-instances-status-enum-edge#task#2.

Cause 6 of 9: ListDaemonTaskDefinitions' invalid-revision message is emulator-authored.
AWS: Smithy com.amazonaws.ecs#ListDaemonTaskDefinitions.revision targets DaemonTaskDefinitionRevisionFilter, whose only value is LAST_REGISTERED; models InvalidParameterException (400). Recorded: 400 'Invalid revision provided, valid option is LAST_REGISTERED' - all fixed text.
Emulator: 400 'revision should be one of [LAST_REGISTERED]'.
Fix: the ListDaemonTaskDefinitions revision validation in the ecs crate.
Traces: ecs-list-daemon-task-definitions-filter-enum-edges#task#3 (and #task#5, same cluster).

Cause 7 of 9: RegisterDaemonTaskDefinition's invalid-pidMode message is emulator-authored and does not echo the value.
AWS: Smithy com.amazonaws.ecs#RegisterDaemonTaskDefinition.pidMode targets DaemonPidMode; models InvalidParameterException (400). Recorded: 400 with message '<value> is not a valid value for pidMode on a daemon task definition. The value must be one of [shared,none]' - the leading token is the rejected value from the request ('host' in the recording), the rest is fixed text ending in the allowed lowercase values.
Emulator: 400 'pid mode should be one of [none,shared]'.
Fix: the RegisterDaemonTaskDefinition pidMode validation in the ecs crate.
Traces: ecs-register-daemon-task-definition-namespace-mode-enum-edges#task#2 (and #task#3, same cluster).

Cause 8 of 9: UpdateService's too-many-gatewayConnectors refusal leaks a generic Smithy constraint sentence.
AWS: Smithy com.amazonaws.ecs#UpdateService.gatewayConnectors targets GatewayConnectorList with @length max 1; models InvalidParameterException (400). Recorded: 400 'Only one gatewayConnector is supported' - all fixed text.
Emulator: 400 "1 validation error detected: Value '2 items' at 'gatewayConnectors' failed to satisfy constraint: Member must have length less than or equal to 1" - the framework's generic constraint text, not ECS's sentence.
Fix: the UpdateService gatewayConnectors validation in the ecs crate - refuse with AWS's message instead of falling through to the generic length-constraint reporter.
Traces: ecs-update-service-gateway-connector-count-edge#task#4.

Cause 9 of 9: ContinueServiceDeployment refuses an unusable hookId as a format error instead of an unavailable hook.
AWS: Smithy com.amazonaws.ecs#ContinueServiceDeployment takes required serviceDeploymentArn and hookId and models InvalidParameterException (400). Recorded: 400 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN' - all fixed text; AWS does not publish a hookId syntax requirement here.
Emulator: 400 'Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}' - it invents a format rule and reports a syntax failure.
Why: a client told its hookId is malformed rebuilds the id, while AWS is telling it the hook is already completed or belongs to another deployment - so the caller must stop retrying and re-read the deployment's lifecycleHookDetails.
Fix: the ContinueServiceDeployment handler's hookId resolution in the ecs crate - look the hookId up against the deployment's hooks and refuse with AWS's message when it is absent, completed or not associated.
Traces: ecs-service-deployment-pause-hook-continue#task#9.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (1804/1920 steps passed, 45 divergence clusters). None of the nine clusters below is blocked by an unimplemented-operation stub or owned by an open issue's replay key. All are HTTP 400 on both sides; only the code and/or message diverge.

Cause 1 - ecs-gateway-cluster-association-listing-refusals#task#5 (also task#7, task#10), ListGatewayClusterAssociations:
  Expected: ('ClientException', 'maxResults must be between 1 and 100'); Actual: ('InvalidParameterException', 'Max results can not be lesser than 1').
Cause 2 - ecs-gateway-route-listing-refusals#task#9 (also ecs-list-gateway-routes-status-item-ceiling#task#4), ListGatewayRoutes:
  Expected: ('ClientException', 'Invalid status filter value: RUNNING'); Actual: ('InvalidParameterException', 'status should be one of [ACTIVE,CREATE_FAILED,CREATE_IN_PROGRESS,DELETE_FAILED,DELETE_IN_PROGRESS,UPDATE_FAILED,UPDATE_IN_PROGRESS]').
Cause 3 - ecs-list-gateways-status-filter-item-ceiling#task#4, ListGateways:
  Expected: ('ClientException', 'Invalid status filter value: INACTIVE'); Actual: ('InvalidParameterException', 'status should be one of [ACTIVE,DELETED,UPDATE_COMPLETE,UPDATE_FAILED,UPDATE_IN_PROGRESS]').
Cause 4 - ecs-list-container-instances-status-enum-edge#task#1, ListContainerInstances:
  Expected message: 'Container instances status should be one of [ACTIVE,DRAINING,REGISTERING,DEREGISTERING,REGISTRATION_FAILED]'; Actual: 'status should be one of [ACTIVE,DEREGISTERING,DRAINING,REGISTERING,REGISTRATION_FAILED]'.
Cause 5 - ecs-list-container-instances-status-enum-edge#task#2, ListContainerInstances:
  Expected: ('ClusterNotFoundException', 'Cluster not found.'); Actual: ('InvalidParameterException', 'status should be one of [ACTIVE,DEREGISTERING,DRAINING,REGISTERING,REGISTRATION_FAILED]').
Cause 6 - ecs-list-daemon-task-definitions-filter-enum-edges#task#3 (also task#5), ListDaemonTaskDefinitions:
  Expected message: 'Invalid revision provided, valid option is LAST_REGISTERED'; Actual: 'revision should be one of [LAST_REGISTERED]'.
Cause 7 - ecs-register-daemon-task-definition-namespace-mode-enum-edges#task#2 (also task#3), RegisterDaemonTaskDefinition:
  Expected message: 'host is not a valid value for pidMode on a daemon task definition. The value must be one of [shared,none]' ('host' is the request's value); Actual: 'pid mode should be one of [none,shared]'.
Cause 8 - ecs-update-service-gateway-connector-count-edge#task#4, UpdateService:
  Expected message: 'Only one gatewayConnector is supported'; Actual: "1 validation error detected: Value '2 items' at 'gatewayConnectors' failed to satisfy constraint: Member must have length less than or equal to 1".
Cause 9 - ecs-service-deployment-pause-hook-continue#task#9, ContinueServiceDeployment:
  Expected message: 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'; Actual: 'Invalid hookId: hookId must follow the format: ecs-{hookType}-{id}'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: ecs ListGatewayClusterAssociations(maxResults=0) -> expect 400 ClientException 'maxResults must be between 1 and 100'.
3. Cause 2: ecs ListGatewayRoutes(gateway=<gw>, status=['RUNNING']) -> expect 400 ClientException 'Invalid status filter value: RUNNING'.
4. Cause 3: ecs ListGateways(status=['INACTIVE']) -> expect 400 ClientException 'Invalid status filter value: INACTIVE'.
5. Cause 4: ecs ListContainerInstances(cluster=<existing cluster>, status=<value outside ContainerInstanceStatus>) -> expect AWS's 'Container instances status should be one of [...]' wording in the model's enum order.
6. Cause 5: ecs ListContainerInstances(cluster=<cluster that does not exist>, status=<any value>) -> expect 400 ClusterNotFoundException 'Cluster not found.'
7. Cause 6: ecs ListDaemonTaskDefinitions(revision=<value other than LAST_REGISTERED>) -> expect 'Invalid revision provided, valid option is LAST_REGISTERED'.
8. Cause 7: ecs RegisterDaemonTaskDefinition(family=<f>, containerDefinitions=[...], pidMode='host') -> expect 'host is not a valid value for pidMode on a daemon task definition. The value must be one of [shared,none]'.
9. Cause 8: ecs UpdateService(service=<svc>, gatewayConnectors=[<two entries>]) -> expect 'Only one gatewayConnector is supported'.
10. Cause 9: ecs ContinueServiceDeployment(serviceDeploymentArn=<arn>, hookId=<id not associated with it>) -> expect 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'.
11. Re-replay the fixtures/steps named in Traces for each cause to confirm.
