Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-cluster-association-listing-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-cluster-association-listing-refusals ecs-list-daemon-task-definitions-filter-enum-edges ecs-service-deployment-pause-hook-continue ecs-update-service-gateway-connector-count-edge
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|$.__type
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|$.message
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|status
Issue-Key: ecs|ListDaemonTaskDefinitions|4xx->2xx|$.__type
Issue-Key: ecs|ListDaemonTaskDefinitions|4xx->2xx|$.message
Issue-Key: ecs|ListDaemonTaskDefinitions|4xx->2xx|status
Issue-Key: ecs|ContinueServiceDeployment|4xx->2xx|$.__type
Issue-Key: ecs|ContinueServiceDeployment|4xx->2xx|$.message
Issue-Key: ecs|ContinueServiceDeployment|4xx->2xx|status
Issue-Key: ecs|UpdateService|4xx->2xx|$.__type
Issue-Key: ecs|UpdateService|4xx->2xx|$.message
Issue-Key: ecs|UpdateService|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa

# ECS accepts invalid pagination, filter and lifecycle requests that AWS refuses with 400

> _Note: this issue was identified against the code base at commit `fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayClusterAssociations

## Description
Four net-new ECS causes found by the wire replay of this checkout. They are bundled because they are all missing refusals in the ecs crate's validation layer, but they are FOUR independent root causes and all four must be closed before this issue is submitted.

Cause 1 of 4: ListGatewayClusterAssociations accepts a maxResults outside the operation's page-size bounds.
AWS: Smithy com.amazonaws.ecs#ListGatewayClusterAssociations is @paginated with pageSize maxResults and models ClientException (HTTP 400). A maxResults outside 1..100 is refused: 400, code ClientException, message 'maxResults must be between 1 and 100' (all fixed text; the bounds are the operation's, not the request's).
Emulator: answers HTTP 200 with a normal listing body and no error member at all - the out-of-range page size is silently honoured or ignored.
Why: a client that mis-computes a page size gets a successful answer whose page size it cannot trust, so a paginated walk silently reads a different number of items than it asked for instead of being told to fix the request.
Fix: the ListGatewayClusterAssociations handler's maxResults validation in the ecs crate (see also the wrong-code/message variant of this same check filed as 'ECS list and parameter refusals answer the wrong exception type and an emulator-authored message', Cause 1).
Traces: ecs-gateway-cluster-association-listing-refusals#task#3 (and #task#11, same cluster).

Cause 2 of 4: ListDaemonTaskDefinitions accepts the status/revision filter combination AWS rejects.
AWS: Smithy com.amazonaws.ecs#ListDaemonTaskDefinitions takes status (DaemonTaskDefinitionStatusFilter [ACTIVE, DELETE_IN_PROGRESS, ALL]) and revision (DaemonTaskDefinitionRevisionFilter [LAST_REGISTERED]) and models InvalidParameterException (400). status=ALL is only valid together with revision=LAST_REGISTERED; otherwise the request is refused 400 InvalidParameterException 'ALL status can only be used with LAST_REGISTERED revision' (all fixed text).
Emulator: answers 200 with a listing and no __type/message, so the cross-member rule is not enforced at all.
Why: the caller believes it received 'all daemon task definitions' for a filter combination AWS never serves, and the listing it acts on is not the one AWS would have produced.
Fix: cross-member validation in the ListDaemonTaskDefinitions handler in the ecs crate - reject status=ALL unless revision is LAST_REGISTERED.
Traces: ecs-list-daemon-task-definitions-filter-enum-edges#task#6.

Cause 3 of 4: ContinueServiceDeployment accepts a continue on a deployment in a terminal state.
AWS: Smithy com.amazonaws.ecs#ContinueServiceDeployment takes required serviceDeploymentArn and hookId and models InvalidParameterException (400). A deployment whose status is terminal (SUCCESSFUL, STOPPED, ROLLBACK_SUCCESSFUL and the other end states of ServiceDeploymentStatus) cannot be continued: 400 InvalidParameterException 'Continuing a service deployment is not allowed for service deployment in terminal states.' (all fixed text).
Emulator: answers 200 with no __type/message, reporting a successful continue of a deployment that has already finished.
Why: the client believes the paused deployment resumed. It then waits for a lifecycle transition that will never come, and any 'did my continue take effect' check reads a stale terminal deployment as if it were progressing.
Fix: the ContinueServiceDeployment handler's state guard in the ecs crate - read the deployment's status and refuse terminal ones with AWS's message.
Traces: ecs-service-deployment-pause-hook-continue#task#12.

Cause 4 of 4: UpdateService accepts a gatewayConnector naming a portName that is not in the task definition's portMappings.
AWS: Smithy com.amazonaws.ecs#UpdateService.gatewayConnectors targets GatewayConnectorList (@length max 1) and the operation models InvalidParameterException (400). A connector whose port name does not appear among the service's task definition portMappings names is refused: 400 InvalidParameterException "portName '<name>' not found in task definition portMappings" - fixed text "portName '" then the port name taken from the request, then "' not found in task definition portMappings".
Emulator: answers 200, updating the service with a connector that points at a port the task definition does not expose.
Why: the misconfiguration is accepted and only surfaces later as a gateway that routes to nothing, instead of being refused at the call that introduced it; a client has no signal that its portName is wrong.
Fix: the UpdateService gatewayConnectors validation in the ecs crate - resolve each connector's portName against the service's task definition portMappings and refuse with AWS's message when it is absent.
Traces: ecs-update-service-gateway-connector-count-edge#task#5.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (1804/1920 steps passed, 45 divergence clusters). None of the four clusters below is blocked by an unimplemented-operation stub or owned by an open issue's replay key. In every one AWS answered 400 with a modelled error and the emulator answered 200 with no error members.

Cause 1 - ecs-gateway-cluster-association-listing-refusals#task#3 (also #task#11), ListGatewayClusterAssociations:
  Expected: status 400, $.__type 'ClientException', $.message 'maxResults must be between 1 and 100'. Actual: status 200, both members missing.
Cause 2 - ecs-list-daemon-task-definitions-filter-enum-edges#task#6, ListDaemonTaskDefinitions:
  Expected: status 400, $.__type 'InvalidParameterException', $.message 'ALL status can only be used with LAST_REGISTERED revision'. Actual: status 200, both members missing.
Cause 3 - ecs-service-deployment-pause-hook-continue#task#12, ContinueServiceDeployment:
  Expected: status 400, $.__type 'InvalidParameterException', $.message 'Continuing a service deployment is not allowed for service deployment in terminal states.' Actual: status 200, both members missing.
Cause 4 - ecs-update-service-gateway-connector-count-edge#task#5, UpdateService:
  Expected: status 400, $.__type 'InvalidParameterException', $.message "portName 'web' not found in task definition portMappings" ('web' is the port name the request carried). Actual: status 200, both members missing.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: ecs ListGatewayClusterAssociations(gateway=<gw>, maxResults=101) -> expect 400 ClientException 'maxResults must be between 1 and 100'; the emulator answers 200.
3. Cause 2: ecs ListDaemonTaskDefinitions(family=<f>, status='ALL') without revision='LAST_REGISTERED' -> expect 400 InvalidParameterException 'ALL status can only be used with LAST_REGISTERED revision'.
4. Cause 3: drive a service deployment to a terminal state, then ecs ContinueServiceDeployment(serviceDeploymentArn=<that deployment>, hookId=<its hook>) -> expect 400 InvalidParameterException 'Continuing a service deployment is not allowed for service deployment in terminal states.'
5. Cause 4: ecs UpdateService(service=<svc>, gatewayConnectors=[{portName:'web', ...}]) where the service's task definition declares no portMapping named 'web' -> expect 400 InvalidParameterException "portName 'web' not found in task definition portMappings".
6. Re-replay the fixtures/steps named in Traces for each cause to confirm.
