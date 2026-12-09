Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-start-game-session-placement-reused-id-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-start-game-session-placement-reused-id-rejected gamelift-stop-game-session-placement-not-pending-rejected
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|StartGameSessionPlacement|4xx->4xx|$.Message
Issue-Key: gamelift|StartGameSessionPlacement|2xx->2xx|$.GameSessionPlacement.StartTime
Issue-Key: gamelift|StopGameSessionPlacement|2xx->2xx|$.GameSessionPlacement.EndTime
Issue-Key: gamelift|StopGameSessionPlacement|2xx->2xx|$.GameSessionPlacement.StartTime
Issue-Key: gamelift|DescribeGameSessionPlacement|2xx->2xx|$.GameSessionPlacement.EndTime
Issue-Key: gamelift|DescribeGameSessionPlacement|2xx->2xx|$.GameSessionPlacement.StartTime
Issue-Key: gamelift|StopGameSessionPlacement|4xx->4xx|$.Message
Issue-Commit: 3ffd32581848534cb82f356bcc33d7ce72e4d316

# GameLift game session placement conflict and state errors use invented messages

> _Note: this issue was identified against the code base at commit `3ffd32581848534cb82f356bcc33d7ce72e4d316`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartGameSessionPlacement

## Description
The game-session-placement paths return the right status and error code but the emulator writes its own sentences instead of GameLift's, and every placement timestamp fails the recorded shaped-value check. Five clusters, in the placement handlers and the shared timestamp serializer.

Cause 1 of 5 (representative): StartGameSessionPlacement with a placement id that already exists. AWS: 400 with __type InvalidRequestException and Message "Reservation id <placementId> already exists" -- fixed text "Reservation id " + the request's PlacementId + " already exists", with NO trailing period and using GameLift's internal noun "Reservation" rather than "game session placement" (Smithy: StartGameSessionPlacement binds InvalidRequestException, httpError 400; PlacementId -> IdStringModel, required, @length 1..48, @pattern ^[a-zA-Z0-9-]+$; the wording itself is recorded behavior only -- the model documents no message text). Emulator: 400/InvalidRequestException with Message "A game session placement with id <placementId> already exists; a placement id identifies one placement request." -- entirely different fixed text. Why: callers and operators that match or log GameLift's message (the only way to tell a duplicate placement id from another InvalidRequestException, since the error code is shared) see text AWS never emits. Fix: the StartGameSessionPlacement handler's duplicate-id branch message. Traces: gamelift-start-game-session-placement-reused-id-rejected#task#5.

Cause 2 of 5: StopGameSessionPlacement on a placement that is not PENDING. AWS: 400 with __type InvalidRequestException and Message "Only reservations in PENDING state may be cancelled. Reservation <placementId> in <currentStatus> state" -- fixed text is the sentence "Only reservations in PENDING state may be cancelled." followed by "Reservation " + the request's PlacementId + " in " + the placement's CURRENT status from emulator state (CANCELLED in this recording) + " state", again with no trailing period (Smithy: StopGameSessionPlacement binds InvalidRequestException; GameSessionPlacement.Status -> GameSessionPlacementState; message wording is recorded behavior only). Emulator: Message "Game session placement <placementId> is in <status> status and cannot be cancelled." Why: same -- the message is the only discriminator for this state conflict, so retry/branch logic keyed on it never fires. Fix: the StopGameSessionPlacement handler's status-precondition message. Traces: gamelift-stop-game-session-placement-not-pending-rejected#task#4.

Cause 3 of 5: StartGameSessionPlacement success body timestamp. AWS: GameSessionPlacement.StartTime is a Timestamp documented as "a number expressed in Unix time as milliseconds (for example \"1469498468.057\")", i.e. epoch seconds with millisecond precision. Emulator: renders it with 7 fractional digits (sub-millisecond), which fails the corpus' shaped-value assertion. Hypothesis: the excess precision is the respect in which the value is out of shape -- the per-run instant is not a requirement. Why: a client parsing GameLift timestamps against the documented millisecond form reads an out-of-shape number. Fix: the shared gamelift timestamp serializer (same root as the fleet/alias timestamp issue). Traces: gamelift-start-game-session-placement-reused-id-rejected#task#2 (cluster also covers gamelift-stop-game-session-placement-not-pending-rejected#task#2).

Cause 4 of 5: StopGameSessionPlacement success body timestamps -- same timestamp rendering fault on $.GameSessionPlacement.StartTime and $.GameSessionPlacement.EndTime. Fix: the shared timestamp serializer. Traces: gamelift-start-game-session-placement-reused-id-rejected#task#3 (cluster also covers gamelift-stop-game-session-placement-not-pending-rejected#task#3).

Cause 5 of 5: DescribeGameSessionPlacement body timestamps -- same fault on $.GameSessionPlacement.StartTime and $.GameSessionPlacement.EndTime on the read path, confirming it is the serializer and not one handler. Fix: the shared timestamp serializer. Traces: gamelift-start-game-session-placement-reused-id-rejected#task#4 (cluster also covers gamelift-start-game-session-placement-reused-id-rejected#task#6 and gamelift-stop-game-session-placement-not-pending-rejected#task#6).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 5 clusters:
1. StartGameSessionPlacement gamelift-start-game-session-placement-reused-id-rejected#task#5 (400->400): $.Message expected 'Reservation id <placementId> already exists', got 'A game session placement with id <placementId> already exists; a placement id identifies one placement request.' (__type InvalidRequestException matched).
2. StopGameSessionPlacement gamelift-stop-game-session-placement-not-pending-rejected#task#4 (400->400): $.Message expected 'Only reservations in PENDING state may be cancelled. Reservation <placementId> in CANCELLED state', got 'Game session placement <placementId> is in CANCELLED status and cannot be cancelled.'
3. StartGameSessionPlacement ...#task#2 (200->200): $.GameSessionPlacement.StartTime shaped-value mismatch (got 1796807127.0432384 -- 7 fractional digits).
4. StopGameSessionPlacement ...#task#3 (200->200): $.GameSessionPlacement.StartTime and .EndTime shaped-value mismatch.
5. DescribeGameSessionPlacement ...#task#4 (200->200, 3 steps): $.GameSessionPlacement.StartTime and .EndTime shaped-value mismatch.
Model: StartGameSessionPlacement/StopGameSessionPlacement/DescribeGameSessionPlacement each bind InvalidRequestException (client, 400); GameSessionPlacement.StartTime doc "Format is a number expressed in Unix time as milliseconds (for example \"1469498468.057\")".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. Replay gamelift-start-game-session-placement-reused-id-rejected: StartGameSessionPlacement (task#2), StopGameSessionPlacement (task#3), DescribeGameSessionPlacement (task#4) -- each success body renders placement StartTime/EndTime with sub-millisecond precision; then re-issue StartGameSessionPlacement with the same PlacementId (task#5) and compare the Message against 'Reservation id <placementId> already exists'.
3. Replay gamelift-stop-game-session-placement-not-pending-rejected step task#4: StopGameSessionPlacement on a CANCELLED placement must answer 'Only reservations in PENDING state may be cancelled. Reservation <placementId> in CANCELLED state'.
