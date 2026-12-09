Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-anywhere-fleet-capacity
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-anywhere-fleet-capacity gamelift-alias-simple-routing-resolves-anywhere-fleet gamelift-create-player-session-own-anywhere-fleet-no-game-session-rejected gamelift-create-player-sessions-own-anywhere-fleet-no-game-session-rejected gamelift-describe-fleet-deployment-without-container-fleet-rejected gamelift-describe-player-sessions-own-anywhere-fleet-lookup-keys gamelift-describe-runtime-configuration-own-anywhere-fleet gamelift-fleet-deployment-reads-on-anywhere-fleet gamelift-fleet-location-metrics-for-location-outside-fleet gamelift-fleet-port-settings-forms-on-anywhere-fleet gamelift-fleet-utilization-unscoped-lists-anywhere-fleet gamelift-runtime-configuration-update-on-anywhere-fleet gamelift-start-fleet-actions-without-ec2-fleet-rejected gamelift-stop-fleet-actions-without-ec2-fleet-rejected gamelift-update-fleet-capacity-without-ec2-fleet-rejected
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DescribeFleetAttributes|2xx->2xx|$.FleetAttributes[*].AnywhereConfiguration.Cost
Issue-Key: gamelift|DescribeFleetAttributes|2xx->2xx|$.FleetAttributes[*].CreationTime
Issue-Key: gamelift|DescribeFleetAttributes|2xx->2xx|$.FleetAttributes[*].TerminationTime
Issue-Key: gamelift|CreateFleet|2xx->2xx|$.FleetAttributes.CreationTime
Issue-Key: gamelift|CreateAlias|2xx->2xx|$.Alias.CreationTime
Issue-Key: gamelift|CreateAlias|2xx->2xx|$.Alias.LastUpdatedTime
Issue-Key: gamelift|DescribeAlias|2xx->2xx|$.Alias.CreationTime
Issue-Key: gamelift|DescribeAlias|2xx->2xx|$.Alias.LastUpdatedTime
Issue-Key: gamelift|CreateFleet|2xx->2xx|$.FleetAttributes.AnywhereConfiguration.Cost
Issue-Key: gamelift|DescribeFleetAttributes|2xx->2xx|$.FleetAttributes[*].ServerLaunchParameters
Issue-Key: gamelift|DescribeFleetAttributes|2xx->2xx|$.FleetAttributes[*].ServerLaunchPath
Issue-Related: 20261029T183132Z-gamelift-responses-omit-modeled-fields-matchmaking-defaults-terminationtime.md
Issue-Commit: 3ffd32581848534cb82f356bcc33d7ce72e4d316

# GameLift fleet and alias bodies omit modeled members and mis-render Cost, ARN and timestamps

> _Note: this issue was identified against the code base at commit `3ffd32581848534cb82f356bcc33d7ce72e4d316`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFleetAttributes

## Description
The fleet and alias read/write bodies diverge from the modeled shape in four repeating ways: a modeled member is dropped (TerminationTime, ServerLaunchPath, ServerLaunchParameters), a string-typed Cost is re-formatted, the alias ARN carries an account id GameLift does not put there, and every GameLift timestamp fails the recorded shaped-value check. Seven clusters, all in the fleet/alias serializers and fleet state.

Shared sub-faults, stated once --
(a) TerminationTime. AWS: FleetAttributes.TerminationTime is a modeled Timestamp ("A time stamp indicating when this data object was terminated. Format is a number expressed in Unix time as milliseconds (for example \"1469498468.057\")") and the recording carries it on every fleet read. Emulator: the member is absent from the body. Why: a client reading fleet lifecycle gets a null where AWS supplies a value. (An open issue, 20261029T183132Z-gamelift-responses-omit-modeled-fields-matchmaking-defaults-terminationtime.md, owns ONE DescribeFleetAttributes cluster keyed on this member; the clusters below are different fixture steps that it does not carry, so they are filed here and must be re-replayed on their own.)
(b) Timestamp rendering. AWS: GameLift serializes Timestamp members as Unix epoch seconds with millisecond precision -- the member docs for CreationTime/LastUpdatedTime/StartTime/EndTime all say "Format is a number expressed in Unix time as milliseconds (for example \"1469498468.057\")", i.e. three fractional digits. Emulator: emits 6-7 fractional digits (sub-millisecond), and the corpus' shaped-value assertion on those members rejects it. Hypothesis: the excess precision is the respect in which the value fails the shape; the per-run instant itself is not a requirement and is not what is being reported. Why: clients and recorders that parse GameLift timestamps against the documented millisecond form see an out-of-shape number. Fix: the shared timestamp serializer used by the gamelift response encoders.
(c) AliasArn. AWS: "Format is arn:aws:gamelift:<region>::alias/alias-a1234567-b8c9-0d1e-2fa3-b45c6d7e8912. In a GameLift alias ARN, the resource ID matches the alias ID value" (Smithy: Alias.AliasArn -> AliasArn, @pattern ^arn:.*:alias\/alias-\S+$) -- the account-id segment is EMPTY for GameLift alias/fleet/gamesession ARNs (the corpus' recorded game-session ARNs likewise read arn:aws:gamelift:<region>::gamesession/...). Emulator: emits arn:aws:gamelift:<region>:<account-id>:alias/alias-<uuid>, filling the account segment. Why: a client that parses or compares GameLift ARNs, or round-trips one into a request, gets a value AWS would never emit. Fix: the alias ARN construction in the CreateAlias/DescribeAlias handlers (or the shared gamelift ARN builder), which must leave the account segment empty.

Cause 1 of 7 (representative): DescribeFleetAttributes on an Anywhere fleet. AWS: AnywhereConfiguration.Cost is a STRING member (Smithy: Cost -> NonNegativeLimitedLengthDouble, required, @length 1..11, @pattern ^\d{1,5}(?:\.\d{1,5})?$) and the stored string is echoed exactly as supplied by CreateFleet -- the service does not normalise its decimal places. Emulator: returns '0.10' where the fleet was created with '0.1', i.e. re-formats the value to a fixed 2-decimal rendering. Plus sub-faults (a) TerminationTime missing and (b) CreationTime shape. Why: a client comparing the cost it configured against the cost reported back sees a mismatch, and any string-equality or hash over the fleet body breaks. Fix: fleet state must store the Cost string verbatim and the DescribeFleetAttributes/CreateFleet serializer must emit it unchanged. Traces: gamelift-anywhere-fleet-capacity#task#3.

Cause 2 of 7: CreateFleet response -- same Cost re-formatting ('0.1' -> '0.10') on the create path, plus sub-fault (b) on $.FleetAttributes.CreationTime. Fix: the CreateFleet handler/serializer. Traces: gamelift-anywhere-fleet-capacity#setup#2.

Cause 3 of 7: CreateFleet response timestamp -- sub-fault (b) on $.FleetAttributes.CreationTime, on the widest-reaching cluster in the corpus (14 fixture steps share it). Fix: the shared timestamp serializer. Traces: gamelift-alias-simple-routing-resolves-anywhere-fleet#setup#2.

Cause 4 of 7: CreateAlias response -- sub-fault (c) on $.Alias.AliasArn plus sub-fault (b) on $.Alias.CreationTime and $.Alias.LastUpdatedTime. Fix: alias ARN builder + timestamp serializer in the CreateAlias handler. Traces: gamelift-alias-simple-routing-resolves-anywhere-fleet#task#3.

Cause 5 of 7: DescribeAlias response -- sub-fault (b) on $.Alias.CreationTime and $.Alias.LastUpdatedTime (both must also be equal to the values CreateAlias reported for an unmodified alias). Fix: the DescribeAlias serializer. Traces: gamelift-alias-simple-routing-resolves-anywhere-fleet#task#6.

Cause 6 of 7: DescribeFleetAttributes on an Anywhere fleet (unscoped/location/port/deployment reads) -- sub-faults (a) TerminationTime missing and (b) CreationTime shape. Fix: the DescribeFleetAttributes serializer and fleet state. Traces: gamelift-fleet-deployment-reads-on-anywhere-fleet#task#3 (cluster also covers gamelift-fleet-location-metrics-for-location-outside-fleet#task#4, gamelift-fleet-port-settings-forms-on-anywhere-fleet#task#3, gamelift-fleet-utilization-unscoped-lists-anywhere-fleet#task#3).

Cause 7 of 7: DescribeFleetAttributes drops the deprecated-but-modeled launch members. AWS: FleetAttributes.ServerLaunchPath (@length 1..1024, @pattern ^[A-Za-z0-9_:.+\/\\\- ]+$) and FleetAttributes.ServerLaunchParameters (@length 1..1024) are still serialized when the fleet carries them, and the recording reports the values the fleet was created with. Emulator: both members absent, together with sub-faults (a) and (b). Why: a client reading back the fleet configuration it created finds the launch path/parameters gone. Fix: fleet state must retain ServerLaunchPath/ServerLaunchParameters from CreateFleet and the DescribeFleetAttributes serializer must emit them. Traces: gamelift-runtime-configuration-update-on-anywhere-fleet#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 7 clusters, all status 200->200:
1. DescribeFleetAttributes gamelift-anywhere-fleet-capacity#task#3: $.FleetAttributes[0].AnywhereConfiguration.Cost expected '0.1', got '0.10'; $.FleetAttributes[0].TerminationTime missing (expected 0.0, got None); $.FleetAttributes[0].CreationTime shaped-value mismatch (got 1796807192.2707164 -- 7 fractional digits).
2. CreateFleet gamelift-anywhere-fleet-capacity#setup#2: $.FleetAttributes.AnywhereConfiguration.Cost expected '0.1', got '0.10'; CreationTime shaped-value mismatch.
3. CreateFleet gamelift-alias-simple-routing-resolves-anywhere-fleet#setup#2: $.FleetAttributes.CreationTime shaped-value mismatch; affected_count 14 fixture steps.
4. CreateAlias gamelift-alias-simple-routing-resolves-anywhere-fleet#task#3: $.Alias.AliasArn got 'arn:aws:gamelift:us-west-2:000000000000:alias/alias-<uuid>' -- account segment populated, while the model documents arn:aws:gamelift:<region>::alias/alias-<id>; $.Alias.CreationTime and $.Alias.LastUpdatedTime shaped-value mismatch.
5. DescribeAlias gamelift-alias-simple-routing-resolves-anywhere-fleet#task#6: $.Alias.CreationTime, $.Alias.LastUpdatedTime shaped-value mismatch.
6. DescribeFleetAttributes gamelift-fleet-deployment-reads-on-anywhere-fleet#task#3 (4 steps): $.FleetAttributes[0].TerminationTime missing (expected 0.0); CreationTime shaped-value mismatch.
7. DescribeFleetAttributes gamelift-runtime-configuration-update-on-anywhere-fleet#task#3: $.FleetAttributes[0].ServerLaunchParameters missing (expected '-port 7777'), $.FleetAttributes[0].ServerLaunchPath missing (expected '/local/game/server'), TerminationTime missing, CreationTime shaped-value mismatch.
Model (services/service-com-amazonaws-gamelift-gamelift/smithy-model/com-amazonaws-gamelift-gamelift.json): AnywhereConfiguration.Cost required string, @length 1..11, @pattern ^\d{1,5}(?:\.\d{1,5})?$; FleetAttributes.TerminationTime/CreationTime Timestamp with the "Unix time as milliseconds (for example \"1469498468.057\")" doc; Alias.AliasArn @pattern ^arn:.*:alias\/alias-\S+$ documented as arn:aws:gamelift:<region>::alias/alias-...; FleetAttributes.ServerLaunchPath/ServerLaunchParameters present with @length/@pattern constraints.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. Replay gamelift-anywhere-fleet-capacity: CreateFleet (setup#2) with AnywhereConfiguration.Cost '0.1', then DescribeFleetAttributes (task#3) -- both bodies report Cost '0.10', omit TerminationTime, and render CreationTime with 7 fractional digits.
3. Replay gamelift-alias-simple-routing-resolves-anywhere-fleet: CreateAlias (task#3) returns an AliasArn with the account id filled in instead of arn:aws:gamelift:<region>::alias/alias-<id>; DescribeAlias (task#6) repeats the timestamp divergence.
4. Replay gamelift-runtime-configuration-update-on-anywhere-fleet step task#3: DescribeFleetAttributes omits ServerLaunchPath and ServerLaunchParameters that CreateFleet was given.
5. Replay gamelift-fleet-deployment-reads-on-anywhere-fleet step task#3 for the TerminationTime/CreationTime pair on the plain fleet read.
