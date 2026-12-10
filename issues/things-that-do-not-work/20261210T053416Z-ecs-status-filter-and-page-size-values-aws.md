Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-gateway-cluster-association-listing-refusals
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-gateway-cluster-association-listing-refusals ecs-list-gateway-cluster-associations-status-item-ceiling ecs-list-gateway-routes-status-item-ceiling ecs-list-gateways-status-filter-item-ceiling ecs-task-definition-family-status-enum-edge
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ListGatewayClusterAssociations|2xx->4xx|$.gatewayClusterAssociations
Issue-Key: ecs|ListGatewayClusterAssociations|2xx->4xx|status
Issue-Key: ecs|ListGatewayRoutes|2xx->4xx|$.gatewayRoutes
Issue-Key: ecs|ListGatewayRoutes|2xx->4xx|status
Issue-Key: ecs|ListGateways|2xx->4xx|$.gateways
Issue-Key: ecs|ListGateways|2xx->4xx|status
Issue-Key: ecs|ListTaskDefinitionFamilies|2xx->4xx|$.families
Issue-Key: ecs|ListTaskDefinitionFamilies|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa

# ECS status-filter and page-size values AWS accepts are refused with 400 instead of listing

> _Note: this issue was identified against the code base at commit `fa9fa8f63cf6d3587425a7c1bc4d4333ba5440aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListGatewayClusterAssociations

## Description
Four net-new ECS causes found by the wire replay of this checkout. They are bundled because they are the same over-strict list-filter validation in the ecs crate, but they are FOUR independent operations' handlers and all four must be closed before this issue is submitted.

Cause 1 of 4: ListGatewayClusterAssociations refuses a status filter AWS accepts.
AWS: Smithy com.amazonaws.ecs#ListGatewayClusterAssociations.status targets GatewayClusterAssociationStatusList, @length max 3 with uniqueItems, over GatewayClusterAssociationStatus whose values are [ACTIVE, DISASSOCIATING, INACTIVE]. A request naming up to three distinct values of that enum is accepted: HTTP 200 with gatewayClusterAssociations present (an empty list when nothing matches) and no nextToken.
Emulator: HTTP 400; the response carries no gatewayClusterAssociations at all. Hypothesis: the handler validates the status list against a hand-written value set that omits INACTIVE (its sibling refusal messages list such hand-written sets), so a filter naming it - including the full three-item ceiling - is rejected.
Why: the empty-but-successful listing is how a client learns 'no associations are in these states'. A 400 instead is indistinguishable from a malformed request, so a caller that filters by status can never enumerate associations and a paginating walk cannot even start.
Fix: the ListGatewayClusterAssociations handler's status-filter validation in the ecs crate - accept every GatewayClusterAssociationStatus value up to the list's @length max and return 200 with the (possibly empty) list.
Traces: ecs-gateway-cluster-association-listing-refusals#task#8 (and #task#9, plus ecs-list-gateway-cluster-associations-status-item-ceiling#task#2, #task#3, #task#4, #task#5 - same cluster).

Cause 2 of 4: ListGatewayRoutes refuses a status filter AWS accepts.
AWS: Smithy com.amazonaws.ecs#ListGatewayRoutes.status targets GatewayRouteStatusList, @length max 7 with uniqueItems, over GatewayRouteStatus [ACTIVE, CREATE_IN_PROGRESS, CREATE_FAILED, UPDATE_IN_PROGRESS, UPDATE_FAILED, DELETE_IN_PROGRESS, DELETE_FAILED]. A request naming up to seven distinct values is accepted: 200 with gatewayRoutes (empty when nothing matches).
Emulator: 400 with no gatewayRoutes member.
Fix: the ListGatewayRoutes status-filter validation in the ecs crate.
Traces: ecs-list-gateway-routes-status-item-ceiling#task#2 (and #task#3, same cluster).

Cause 3 of 4: ListGateways refuses a status filter AWS accepts.
AWS: Smithy com.amazonaws.ecs#ListGateways.status targets GatewayStatusList, @length max 5 with uniqueItems, over GatewayStatus [ACTIVE, UPDATE_IN_PROGRESS, UPDATE_COMPLETE, UPDATE_FAILED, DELETED]. Up to five distinct values are accepted: 200 with gateways (empty when nothing matches).
Emulator: 400 with no gateways member.
Fix: the ListGateways status-filter validation in the ecs crate.
Traces: ecs-list-gateways-status-filter-item-ceiling#task#2 (and #task#3, same cluster).

Cause 4 of 4: ListTaskDefinitionFamilies refuses a status value AWS accepts.
AWS: Smithy com.amazonaws.ecs#ListTaskDefinitionFamilies.status targets TaskDefinitionFamilyStatus with values [ACTIVE, INACTIVE, ALL]; the operation is @paginated over families. Every one of those three values is accepted and answers 200 with the matching family names - ALL returns families that have ACTIVE or INACTIVE revisions.
Emulator: 400 with no families member, so the family is unlistable by status.
Why: ALL/INACTIVE are how a client finds families whose revisions have all been deregistered; refusing them hides every such family and breaks the family listing walk.
Fix: the ListTaskDefinitionFamilies handler's status validation in the ecs crate - accept the full TaskDefinitionFamilyStatus value set and filter instead of refusing.
Traces: ecs-task-definition-family-status-enum-edge#task#7 (and #task#11, #task#12, same cluster).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (1804/1920 steps passed, 45 divergence clusters). None of the four clusters below is blocked by an unimplemented-operation stub or owned by an open issue's replay key. In every one of them AWS answered 200 and the emulator answered 400, so the expected list member is absent from the emulator's body.

Cause 1 - ecs-gateway-cluster-association-listing-refusals#task#8 (cluster also covers #task#9 and ecs-list-gateway-cluster-associations-status-item-ceiling#task#2..#task#5), ListGatewayClusterAssociations:
  Expected: status 200, $.gatewayClusterAssociations = []. Actual: status 400, $.gatewayClusterAssociations missing.
Cause 2 - ecs-list-gateway-routes-status-item-ceiling#task#2 (also #task#3), ListGatewayRoutes:
  Expected: status 200, $.gatewayRoutes = []. Actual: status 400, $.gatewayRoutes missing.
Cause 3 - ecs-list-gateways-status-filter-item-ceiling#task#2 (also #task#3), ListGateways:
  Expected: status 200, $.gateways = []. Actual: status 400, $.gateways missing.
Cause 4 - ecs-task-definition-family-status-enum-edge#task#7 (also #task#11, #task#12), ListTaskDefinitionFamilies:
  Expected: status 200, $.families = [<the fixture's family name>]. Actual: status 400, $.families missing.

(The family name in Cause 4 is this run's generated name; the requirement is the 200 and the families list carrying the family that matches the requested status.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: ecs ListGatewayClusterAssociations(gateway=<gw>, status=['ACTIVE','DISASSOCIATING','INACTIVE']) -> expect 200 with gatewayClusterAssociations (empty if nothing matches); the emulator answers 400.
3. Cause 2: ecs ListGatewayRoutes(gateway=<gw>, status=<all seven GatewayRouteStatus values>) -> expect 200 with gatewayRoutes.
4. Cause 3: ecs ListGateways(status=<all five GatewayStatus values>) -> expect 200 with gateways.
5. Cause 4: register a task definition family, then ecs ListTaskDefinitionFamilies(familyPrefix=<family>, status='ALL') and status='INACTIVE' -> expect 200 with families; the emulator answers 400.
6. Re-replay the fixtures/steps named in Traces for each cause to confirm.
