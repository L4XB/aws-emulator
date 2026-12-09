Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-claim-game-server-without-game-server-group-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-claim-game-server-without-game-server-group-rejected gamelift-deregister-game-server-unknown-group-refused gamelift-describe-game-session-placement-id-grammar-rejected gamelift-describe-instances-anywhere-fleet-by-arn-and-instance-id-rejected gamelift-register-game-server-unknown-group-refused gamelift-runtime-configuration-update-on-anywhere-fleet gamelift-update-game-server-unknown-group-refused
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|ClaimGameServer|4xx->4xx|$.Message
Issue-Key: gamelift|ClaimGameServer|4xx->4xx|$.__type
Issue-Key: gamelift|DeregisterGameServer|4xx->4xx|$.Message
Issue-Key: gamelift|DeregisterGameServer|4xx->4xx|$.__type
Issue-Key: gamelift|DescribeGameSessionPlacement|4xx->4xx|$.Message
Issue-Key: gamelift|DescribeGameSessionPlacement|4xx->4xx|$.__type
Issue-Key: gamelift|DescribeInstances|4xx->4xx|$.Message
Issue-Key: gamelift|DescribeInstances|4xx->4xx|$.__type
Issue-Key: gamelift|RegisterGameServer|4xx->4xx|$.Message
Issue-Key: gamelift|RegisterGameServer|4xx->4xx|$.__type
Issue-Key: gamelift|UpdateRuntimeConfiguration|4xx->4xx|$.Message
Issue-Key: gamelift|UpdateRuntimeConfiguration|4xx->4xx|$.__type
Issue-Key: gamelift|UpdateGameServer|4xx->4xx|$.Message
Issue-Key: gamelift|UpdateGameServer|4xx->4xx|$.__type
Issue-Commit: 3ffd32581848534cb82f356bcc33d7ce72e4d316

# GameLift input-constraint violations answer ValidationException with no Message instead of InvalidRequestException

> _Note: this issue was identified against the code base at commit `3ffd32581848534cb82f356bcc33d7ce72e4d316`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ClaimGameServer

## Description
Seven GameLift operations reject a request that violates a modeled input constraint with the WRONG error shape: the emulator answers HTTP 400 with `{"__type": "ValidationException"}` and NO `Message` member at all, where GameLift answers HTTP 400 with `__type` `InvalidRequestException` and a `Message` carrying AWS's standard constraint-violation text. ValidationException is not even bound to these operations in the GameLift model, so no GameLift client can match it.

The shared requirement for every cause below --
AWS: status 400; `__type` = `InvalidRequestException` (Smithy: it is the only client error that covers malformed input on all seven ops; the GameLift model binds NO ValidationException to any of them -- ClaimGameServer errors are ConflictException/InternalServiceException/InvalidRequestException/NotFoundException/OutOfCapacityException/UnauthorizedException, and the other six are the same family). `Message` fixed text: "<N> validation error[s] detected: " followed by one clause per violation joined with "; ", each clause being "Value at '<member-path>' failed to satisfy constraint: <constraint phrase>". Variable parts come from the REQUEST and the MODEL, never from a recording: `<N>` is the number of violations ("1 validation error detected" singular, "2 validation errors detected" plural), `<member-path>` is the offending member's wire path in lowerCamelCase (nested members dotted, e.g. `runtimeConfiguration.serverProcesses`), and `<constraint phrase>` is taken from that member's modeled constraint -- "Member must satisfy regular expression pattern: <@pattern>", "Member must have length greater than or equal to <min>", "Member must have length less than or equal to <max>", "Member must have value greater than or equal to <min>", "Member must satisfy enum value set: [<values, comma-separated>]". All violations in one request are reported in ONE response, not just the first.
Emulator: `__type` `ValidationException`, `Message` absent entirely (replay reports `$.Message: missing ... got None`).
Why: a client that catches `InvalidRequestException` (every AWS SDK models that error for these calls) sees an unmodeled error instead and surfaces it as a generic/unknown service error; and because `Message` is omitted, nothing tells the caller WHICH member was rejected or why, so SDK error messages are empty and operator triage is impossible.
Fix: gamelift's shared input-validation layer and its error serializer -- validation must raise the operation's modeled InvalidRequestException and render the standard multi-violation message body, instead of a generic ValidationException with no Message.

Cause 1 of 7: ClaimGameServer with a `GameServerGroupName` that violates @pattern. Expected `InvalidRequestException` + "1 validation error detected: Value at 'gameServerGroupName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([a-zA-Z0-9-\.]+|arn:.*:gameservergroup\/[a-zA-Z0-9-\.]+)$" (Smithy: ClaimGameServer.GameServerGroupName -> GameServerGroupNameOrArn, @length 1..256, that @pattern). Got ValidationException, no Message. Fixture gamelift-claim-game-server-without-game-server-group-rejected step task#2 (cluster also covers task#3, task#4).

Cause 2 of 7: DeregisterGameServer with a too-short `GameServerId`. Expected "1 validation error detected: Value at 'gameServerId' failed to satisfy constraint: Member must have length greater than or equal to 3" (Smithy: DeregisterGameServer.GameServerId -> GameServerId, @length min 3 max 128). Got ValidationException, no Message. Fixture gamelift-deregister-game-server-unknown-group-refused step task#2.

Cause 3 of 7: DescribeGameSessionPlacement with an over-long `PlacementId`. Expected "1 validation error detected: Value at 'placementId' failed to satisfy constraint: Member must have length less than or equal to 48" (Smithy: DescribeGameSessionPlacement.PlacementId -> IdStringModel, @length 1..48). Got ValidationException, no Message. Fixture gamelift-describe-game-session-placement-id-grammar-rejected step task#2 (cluster also covers task#3).

Cause 4 of 7: DescribeInstances with `Limit` below its range minimum. Expected "1 validation error detected: Value at 'limit' failed to satisfy constraint: Member must have value greater than or equal to 1" (Smithy: DescribeInstances.Limit -> PositiveInteger, @range min 1). Got ValidationException, no Message. Fixture gamelift-describe-instances-anywhere-fleet-by-arn-and-instance-id-rejected step task#5.

Cause 5 of 7: RegisterGameServer with an `InstanceId` that breaks TWO constraints at once -- this cause also proves the emulator cannot aggregate violations. Expected "2 validation errors detected: Value at 'instanceId' failed to satisfy constraint: Member must have length greater than or equal to 19; Value at 'instanceId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^i-[0-9a-zA-Z]{17}$" (Smithy: RegisterGameServer.InstanceId -> GameServerInstanceId, @length 19..19, that @pattern). Got ValidationException, no Message. Fixture gamelift-register-game-server-unknown-group-refused step task#2.

Cause 6 of 7: UpdateRuntimeConfiguration with an empty `RuntimeConfiguration.ServerProcesses` list -- note the nested, dotted member path. Expected "1 validation error detected: Value at 'runtimeConfiguration.serverProcesses' failed to satisfy constraint: Member must have length greater than or equal to 1" (Smithy: UpdateRuntimeConfiguration.RuntimeConfiguration is required; its ServerProcesses list carries @length min 1). Got ValidationException, no Message. Fixture gamelift-runtime-configuration-update-on-anywhere-fleet step task#7.

Cause 7 of 7: UpdateGameServer with an `UtilizationStatus` outside the enum. Expected "1 validation error detected: Value at 'utilizationStatus' failed to satisfy constraint: Member must satisfy enum value set: [AVAILABLE, UTILIZED]" (Smithy: UpdateGameServer.UtilizationStatus -> GameServerUtilizationStatus enum). Got ValidationException, no Message. Fixture gamelift-update-game-server-unknown-group-refused step task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 7 divergence clusters, all status 400->400 with body divergence:
- ClaimGameServer (gamelift-claim-game-server-without-game-server-group-rejected#task#2): $.__type expected 'InvalidRequestException', got 'ValidationException'; $.Message expected "1 validation error detected: Value at 'gameServerGroupName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([a-zA-Z0-9-\.]+|arn:.*:gameservergroup\/[a-zA-Z0-9-\.]+)$", got None.
- DeregisterGameServer (gamelift-deregister-game-server-unknown-group-refused#task#2): same __type swap; $.Message expected "1 validation error detected: Value at 'gameServerId' failed to satisfy constraint: Member must have length greater than or equal to 3", got None.
- DescribeGameSessionPlacement (gamelift-describe-game-session-placement-id-grammar-rejected#task#2): $.Message expected "1 validation error detected: Value at 'placementId' failed to satisfy constraint: Member must have length less than or equal to 48", got None.
- DescribeInstances (gamelift-describe-instances-anywhere-fleet-by-arn-and-instance-id-rejected#task#5): $.Message expected "1 validation error detected: Value at 'limit' failed to satisfy constraint: Member must have value greater than or equal to 1", got None.
- RegisterGameServer (gamelift-register-game-server-unknown-group-refused#task#2): $.Message expected "2 validation errors detected: Value at 'instanceId' failed to satisfy constraint: Member must have length greater than or equal to 19; Value at 'instanceId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^i-[0-9a-zA-Z]{17}$", got None.
- UpdateRuntimeConfiguration (gamelift-runtime-configuration-update-on-anywhere-fleet#task#7): $.Message expected "1 validation error detected: Value at 'runtimeConfiguration.serverProcesses' failed to satisfy constraint: Member must have length greater than or equal to 1", got None.
- UpdateGameServer (gamelift-update-game-server-unknown-group-refused#task#2): $.Message expected "1 validation error detected: Value at 'utilizationStatus' failed to satisfy constraint: Member must satisfy enum value set: [AVAILABLE, UTILIZED]", got None.
Model check (services/service-com-amazonaws-gamelift-gamelift/smithy-model/com-amazonaws-gamelift-gamelift.json): none of the seven operations binds a ValidationException; each binds InvalidRequestException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay fixture gamelift-claim-game-server-without-game-server-group-rejected step task#2: POST GameLift.ClaimGameServer with a GameServerGroupName that violates ^([a-zA-Z0-9-\.]+|arn:.*:gameservergroup\/[a-zA-Z0-9-\.]+)$.
3. Observe HTTP 400 with body {"__type":"ValidationException"} and no Message member; AWS returns __type InvalidRequestException with Message "1 validation error detected: Value at 'gameServerGroupName' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>".
4. Repeat for the other six bundled steps listed in trace_ids (DeregisterGameServer, DescribeGameSessionPlacement, DescribeInstances, RegisterGameServer, UpdateRuntimeConfiguration, UpdateGameServer) -- including RegisterGameServer, which must report BOTH instanceId violations in one "2 validation errors detected" message.
