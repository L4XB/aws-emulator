Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-service-awsvpc-subnet-count-limit
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-service-awsvpc-subnet-count-limit ecs-start-task-propagate-tags-enum-edge
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|CreateService|4xx->4xx|$.message
Issue-Key: ecs|StartTask|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 3e867866af13ca549dba1d9044d715d163d0423b

# ECS refusal messages name the wrong value: StartTask propagateTags wording and the CreateService subnet-lookup failure

> _Note: this issue was identified against the code base at commit `3e867866af13ca549dba1d9044d715d163d0423b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Two net-new ECS causes found by the wire replay of this checkout. They are bundled because both are the ecs crate's client-refusal message composition (right status, right exception type, wrong message content), but they are TWO independent root causes in two different handlers and BOTH must be closed before this issue is submitted.

Neighbouring open issues touch the same crate but carry neither of these replay keys and neither of these behaviours: 20261210T053416Z-ecs-list-and-parameter-refusals-answer-the-wrong.md (wrong exception type / emulator-authored wording for ListContainerInstances, ListGateways, ListGatewayRoutes, ListDaemonTaskDefinitions, ContinueServiceDeployment, UpdateService gatewayConnectors), and 20261209T114320Z-ecs-3-net-new-causes-gateway-arns-carry.md, whose Cause 2 is the propagateTags refusal of UpdateGateway (enum [NONE, GATEWAY]) — a different operation, a different enum and a different AWS message from Cause 2 below.

Cause 1 of 2: CreateService's awsvpc subnet-lookup refusal names the first subnet in the request instead of the first subnet that does not exist.
AWS: Smithy com.amazonaws.ecs#CreateService.networkConfiguration -> NetworkConfiguration.awsvpcConfiguration -> AwsVpcConfiguration.subnets (required StringList, documented "The IDs of the subnets associated with the task or service. There's a limit of 16 subnets that can be specified."); CreateService models InvalidParameterException (HTTP 400). Beyond that the model says nothing about the message, so recorded behavior only: ECS resolves the requested subnets through EC2 and, when one of them is unknown, refuses with HTTP 400 InvalidParameterException and message "Error retrieving subnet information for [<subnet ids>]: The subnet ID '<id>' does not exist (ErrorCode: InvalidSubnetID.NotFound)". Fixed text: "Error retrieving subnet information for [", then "]: The subnet ID '", then "' does not exist (ErrorCode: InvalidSubnetID.NotFound)". Variable parts: the bracketed list is EVERY subnet id of the request, in request order; the QUOTED id is the first id in that list that the account's EC2 state does not know — not the first id of the list. In the recorded step the request names sixteen subnet ids of which the first eight exist and AWS quotes the ninth; the specific ids are this run's values, the requirement is that the quoted id is the first NON-EXISTENT one.
Emulator: answers HTTP 400 InvalidParameterException with the same bracketed list but quotes the FIRST id of the request ('subnet-00000000000000001' in the recorded step) — an id that does exist — so the message blames an existing subnet.
Why: the quoted id is the only actionable content of this refusal. A client (or a CloudFormation/CDK deploy surfacing the ECS message) uses it to decide which subnet to create, fix or drop; told that an existing subnet is missing, it repairs the wrong resource, or concludes its EC2 state is corrupt, and the actually-missing subnet is never reported.
Fix: the CreateService handler's awsvpc networkConfiguration validation in the ecs crate — iterate the request's subnet ids against EC2 subnet state and interpolate the first id that fails the lookup, rather than subnets[0], into AWS's message template.
Traces: ecs-service-awsvpc-subnet-count-limit#task#4.

Cause 2 of 2: StartTask refuses an out-of-enum propagateTags with an emulator-authored sentence.
AWS: Smithy com.amazonaws.ecs#StartTask.propagateTags targets com.amazonaws.ecs#PropagateTags, whose values are [TASK_DEFINITION, SERVICE, NONE]; StartTask models InvalidParameterException (HTTP 400). The recorded refusal is HTTP 400, code InvalidParameterException, message "Invalid value for propagateTags" — the whole sentence is fixed text; AWS interpolates neither the offending value nor the enum's members here.
Emulator: answers HTTP 400 InvalidParameterException with message 'propagate tags should be one of [NONE,SERVICE,TASK_DEFINITION]' — a sentence AWS never emits, naming the member in lowercased, space-separated prose and appending a bracketed value list AWS does not include.
Why: the status and code already match, so the message is the only signal distinguishing this refusal; clients, operator runbooks and log matchers that key on AWS's exact text get no match, and a generic enum-refusal helper that rewrites every member name this way makes every ECS enum refusal differ from AWS at once.
Fix: the StartTask handler's propagateTags validation in the ecs crate — stop routing this member through the shared "<member> should be one of [...]" enum-refusal helper and emit AWS's wording for this operation's member instead.
Traces: ecs-start-task-propagate-tags-enum-edge#task#3.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 167 fixtures, 1920 steps, 1809 passed, score 94.2%, 42 divergence clusters. The two clusters below are the only net-new ones for ecs that are neither blocked by an unimplemented-operation stub nor owned by an open issue's replay key.

Cause 1 — fixture ecs-service-awsvpc-subnet-count-limit, step task#4, operation CreateService, expected status 400, actual status 400 (status and $.__type match; $.message diverges):
  Expected (AWS): "Error retrieving subnet information for [subnet-00000000000000001, ... , subnet-00000000000000010]: The subnet ID 'subnet-00000000000000009' does not exist (ErrorCode: InvalidSubnetID.NotFound)"
  Actual (emulator): "Error retrieving subnet information for [subnet-00000000000000001, ... , subnet-00000000000000010]: The subnet ID 'subnet-00000000000000001' does not exist (ErrorCode: InvalidSubnetID.NotFound)"
  The bracketed list is byte-identical; only the quoted id differs — AWS quotes the first id the account does not have, the emulator quotes the request's first id. (The ids themselves are this run's generated values.)

Cause 2 — fixture ecs-start-task-propagate-tags-enum-edge, step task#3, operation StartTask, expected status 400, actual status 400 ($.__type InvalidParameterException matches; $.message diverges):
  Expected (AWS): 'Invalid value for propagateTags'
  Actual (emulator): 'propagate tags should be one of [NONE,SERVICE,TASK_DEFINITION]'

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay wire corpus simparity-wire-aws-v1.
2. Cause 1: create a cluster, register a task definition with networkMode awsvpc, create a handful of real subnets, then call ecs CreateService(cluster=<cluster>, serviceName=<name>, taskDefinition=<td>, launchType=FARGATE, networkConfiguration={awsvpcConfiguration:{subnets:[<the existing subnet ids> + several ids that do not exist]}}). Read $.message of the 400: the emulator quotes the FIRST subnet id of the request, AWS quotes the first id that does not exist. Re-replay ecs-service-awsvpc-subnet-count-limit#task#4 to confirm.
3. Cause 2: register a container instance in a cluster and call ecs StartTask(cluster=<cluster>, containerInstances=[<ci>], taskDefinition=<td>, propagateTags='<value outside [TASK_DEFINITION, SERVICE, NONE]>'). The emulator answers 400 InvalidParameterException 'propagate tags should be one of [NONE,SERVICE,TASK_DEFINITION]'; AWS answers 400 InvalidParameterException 'Invalid value for propagateTags'. Re-replay ecs-start-task-propagate-tags-enum-edge#task#3 to confirm.
