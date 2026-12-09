Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-matchmaking-accept-match-completes-ticket
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-matchmaking-accept-match-completes-ticket gamelift-standalone-matchmaking-ticket-start-stop-describe gamelift-start-match-backfill-queue-mode-without-game-session-rejected
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DescribeMatchmaking|2xx->2xx|$.TicketList[*].Players[*].PlayerAttributes
Issue-Key: gamelift|DescribeMatchmaking|2xx->2xx|$.TicketList[*].Players[*].Team
Issue-Key: gamelift|DescribeMatchmaking|2xx->2xx|$.TicketList[*].StartTime
Issue-Key: gamelift|DescribeMatchmaking|2xx->2xx|$.TicketList[*].Status
Issue-Key: gamelift|StartMatchmaking|2xx->2xx|$.MatchmakingTicket.Players[*].PlayerAttributes
Issue-Key: gamelift|StartMatchmaking|2xx->2xx|$.MatchmakingTicket.StartTime
Issue-Key: gamelift|DescribeMatchmaking|2xx->2xx|$.TicketList[*].EndTime
Issue-Key: gamelift|DeleteMatchmakingConfiguration|2xx->4xx|status
Issue-Key: gamelift|DeleteMatchmakingRuleSet|2xx->4xx|status
Issue-Key: gamelift|StartMatchmaking|2xx->4xx|$.MatchmakingTicket
Issue-Key: gamelift|StartMatchmaking|2xx->4xx|status
Issue-Key: gamelift|DescribeMatchmaking|2xx->2xx|$.TicketList[*].StatusMessage
Issue-Key: gamelift|StopMatchmaking|2xx->4xx|$
Issue-Key: gamelift|StopMatchmaking|2xx->4xx|status
Issue-Key: gamelift|DescribeMatchmaking|2xx->4xx|$.TicketList
Issue-Key: gamelift|DescribeMatchmaking|2xx->4xx|$.TicketList[*].Status
Issue-Key: gamelift|DescribeMatchmaking|2xx->4xx|status
Issue-Commit: 3ffd32581848534cb82f356bcc33d7ce72e4d316

# GameLift FlexMatch tickets never leave SEARCHING and matchmaking reads/deletes are refused

> _Note: this issue was identified against the code base at commit `3ffd32581848534cb82f356bcc33d7ce72e4d316`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMatchmaking

## Description
GameLift's FlexMatch surface is a dead end in the emulator: a ticket is created and then never advances, the ticket body drops modeled members, and several follow-on matchmaking calls that AWS answers 200 are refused with 400. Nine divergence clusters, one root area (the matchmaking ticket state machine and its serializer).

Cause 1 of 9: DescribeMatchmaking never reports REQUIRES_ACCEPTANCE. AWS: with a matchmaking configuration that requires player acceptance, a ticket moves SEARCHING -> REQUIRES_ACCEPTANCE once a match is proposed, and each Player in the proposed match carries its assigned `Team` (Smithy: MatchmakingTicket.Status -> MatchmakingConfigurationStatus enum [CANCELLED, COMPLETED, FAILED, PLACING, QUEUED, REQUIRES_ACCEPTANCE, SEARCHING, TIMED_OUT]; its doc: "REQUIRES_ACCEPTANCE -- A match has been proposed and the players must accept the match"; Player.Team doc: "Name of the team that the player is assigned to in a match ... Team information is added after a match has been successfully completed"). Emulator: Status stays 'SEARCHING' through 40 polls, $.TicketList[0].Players[0].Team and .PlayerAttributes are absent. Why: AcceptMatch-based client flows can never proceed -- the client waits for REQUIRES_ACCEPTANCE forever. Fix: the matchmaking ticket state machine in gamelift's matchmaking state/handlers. Traces: gamelift-matchmaking-accept-match-completes-ticket#task#4.

Cause 2 of 9: StartMatchmaking omits Players[].PlayerAttributes. AWS: the returned MatchmakingTicket echoes the submitted Player objects, including `PlayerAttributes` as the (possibly empty) map `{}` (Smithy: Player.PlayerAttributes -> PlayerAttributeMap). Also StartTime fails the recorded shaped-value check (see the fleet/alias issue for the same timestamp formatting fault). Emulator: $.MatchmakingTicket.Players[0].PlayerAttributes missing (None) where `{}` is required. Why: a client that reads back the attributes it submitted (to confirm rule-set keys) finds the member absent, and strongly-typed SDKs surface a null map. Fix: the StartMatchmaking response serializer / ticket construction. Traces: gamelift-matchmaking-accept-match-completes-ticket#task#3 (cluster also covers gamelift-standalone-matchmaking-ticket-start-stop-describe#task#3).

Cause 3 of 9: an accepted match never completes. AWS: after AcceptMatch accepts for all players, the ticket advances to PLACING and then COMPLETED, gaining `EndTime` and the game-session connection info (Smithy: MatchmakingTicket.Status doc "COMPLETED -- Players have been matched and a game session is ready"; EndTime doc "Time stamp indicating when the matchmaking request stopped being processed due to successful completion, timeout, or cancellation"). Emulator: Status stays 'SEARCHING' after 40 polls; $.TicketList[0].EndTime, .Players[0].Team and .Players[0].PlayerAttributes all absent. Why: the whole accept-match flow is unusable -- no connection information is ever produced. Fix: the matchmaking ticket state machine (AcceptMatch -> ticket completion). Traces: gamelift-matchmaking-accept-match-completes-ticket#task#6.

Cause 4 of 9: DeleteMatchmakingConfiguration refuses a configuration this fixture created. AWS: 200 with an empty body (Smithy: DeleteMatchmakingConfigurationOutput has no members; its client errors are InvalidRequestException/NotFoundException/TaggingFailedException/UnsupportedRegionException). Emulator: HTTP 400. Why: teardown cannot delete its own matchmaking configuration, so the name stays allocated and a later create of the same name conflicts. Fix: the DeleteMatchmakingConfiguration handler's precondition check (Hypothesis: it refuses while tickets reference the configuration -- AWS does not require the tickets to be gone). Traces: gamelift-matchmaking-accept-match-completes-ticket#teardown#9.

Cause 5 of 9: DeleteMatchmakingRuleSet refuses a rule set this fixture created. AWS: 200 with an empty body (Smithy: DeleteMatchmakingRuleSetOutput has no members). Emulator: HTTP 400. Why: same leak -- the rule-set name is never reclaimable. Fix: the DeleteMatchmakingRuleSet handler's in-use check (Hypothesis: it reports the rule set still in use because cause 4 left the configuration behind; both must be re-tested together). Traces: gamelift-matchmaking-accept-match-completes-ticket#teardown#10.

Cause 6 of 9: a repeat StartMatchmaking is refused. AWS: recorded behavior only -- re-issuing StartMatchmaking within the fixture answers 200 with a MatchmakingTicket in `SEARCHING` status carrying TicketId, ConfigurationName, ConfigurationArn and the echoed Players (Smithy: StartMatchmaking's only client errors are InvalidRequestException/NotFoundException/UnsupportedRegionException). Emulator: HTTP 400 and no MatchmakingTicket member at all. Why: the common client pattern of re-requesting matchmaking for a known ticket id fails hard instead of returning the searching ticket. Fix: the StartMatchmaking handler's ticket-id/existing-ticket precondition. Traces: gamelift-standalone-matchmaking-ticket-start-stop-describe#task#4.

Cause 7 of 9: a cancelled ticket loses StatusMessage and PlayerAttributes. AWS: after a successful StopMatchmaking the ticket reads Status CANCELLED with `StatusMessage` = "Cancelled by request." (fixed text for the stop-by-request case; Smithy: MatchmakingTicket.StatusMessage doc "Additional information about the current status") and the Player entries still carry `PlayerAttributes` ({} when none were supplied). Emulator: $.TicketList[0].StatusMessage missing, $.TicketList[0].Players[0].PlayerAttributes missing; EndTime also fails the shaped-value check. Why: a client cannot distinguish a user-requested cancellation from a timeout or a failed acceptance, which is exactly what StatusMessage exists to say. Fix: the DescribeMatchmaking serializer plus the StopMatchmaking state transition that must record the status message. Traces: gamelift-standalone-matchmaking-ticket-start-stop-describe#task#6.

Cause 8 of 9: StopMatchmaking on an already-cancelled ticket is rejected instead of succeeding. AWS: 200 with an empty body -- cancelling a ticket that is already CANCELLED is accepted (Smithy: StopMatchmakingOutput has no members). Emulator: HTTP 400 with body {"__type": "InvalidRequestException", "Message": "Matchmaking ticket <ticketId> is in CANCELLED status and cannot be cancelled."} -- an invented message (its only variable part is the request's ticket id) for a case AWS does not reject. Why: idempotent cancellation is a normal retry path; clients that retry StopMatchmaking after a timeout get a hard failure. Fix: the StopMatchmaking handler's status precondition. Traces: gamelift-standalone-matchmaking-ticket-start-stop-describe#task#7 (cluster also covers gamelift-start-match-backfill-queue-mode-without-game-session-rejected#task#6).

Cause 9 of 9: DescribeMatchmaking answers 400 instead of a ticket list. AWS: 200 with `TicketList` holding the requested ticket(s) -- here a CANCELLED backfill ticket with ConfigurationName/ConfigurationArn, StatusMessage "Cancelled by request.", StartTime/EndTime, Players (PlayerAttributes {} plus the assigned Team) and GameSessionConnectionInfo. DescribeMatchmaking models NO NotFoundException at all (Smithy: errors are InternalServiceException/InvalidRequestException/UnsupportedRegionException), so a read of an existing ticket must never be a 4xx. Emulator: HTTP 400, $.TicketList absent, so the fixture's poll for Status CANCELLED never resolves. Why: a polling client -- the documented way to track a matchmaking request -- gets a fatal client error instead of ticket state. Fix: the DescribeMatchmaking handler (it must serve tickets from matchmaking state and return 200 with TicketList). Traces: gamelift-start-match-backfill-queue-mode-without-game-session-rejected#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 9 clusters:
1. DescribeMatchmaking gamelift-matchmaking-accept-match-completes-ticket#task#4 (200->200): $.TicketList[0].Status expected 'REQUIRES_ACCEPTANCE', got 'SEARCHING' (poll: not in ['REQUIRES_ACCEPTANCE'] after 40 attempts); $.TicketList[0].Players[0].Team expected 'crew', got None; $.TicketList[0].Players[0].PlayerAttributes expected {}, got None.
2. StartMatchmaking ...#task#3 (200->200): $.MatchmakingTicket.Players[0].PlayerAttributes expected {}, got None; StartTime shaped-value mismatch.
3. DescribeMatchmaking ...#task#6 (200->200): Status expected 'COMPLETED', got 'SEARCHING' after 40 polls; EndTime, Players[0].Team, Players[0].PlayerAttributes missing.
4. DeleteMatchmakingConfiguration ...#teardown#9: status expected 200, got 400.
5. DeleteMatchmakingRuleSet ...#teardown#10: status expected 200, got 400.
6. StartMatchmaking gamelift-standalone-matchmaking-ticket-start-stop-describe#task#4: status expected 200, got 400; $.MatchmakingTicket missing (expected a SEARCHING ticket with ConfigurationName/ConfigurationArn/Players/TicketId).
7. DescribeMatchmaking ...#task#6 (200->200): $.TicketList[0].StatusMessage expected 'Cancelled by request.', got None; Players[0].PlayerAttributes expected {}, got None; EndTime shaped-value mismatch.
8. StopMatchmaking ...#task#7: status expected 200 with empty body {}, got 400 {'__type': 'InvalidRequestException', 'Message': 'Matchmaking ticket <id> is in CANCELLED status and cannot be cancelled.'}.
9. DescribeMatchmaking gamelift-start-match-backfill-queue-mode-without-game-session-rejected#task#7: status expected 200, got 400; $.TicketList missing (expected one CANCELLED ticket with StatusMessage 'Cancelled by request.', Team, GameSessionConnectionInfo); poll for 'CANCELLED' unresolved after 20 attempts.
Model: MatchmakingConfigurationStatus enum includes REQUIRES_ACCEPTANCE/PLACING/COMPLETED/CANCELLED; DescribeMatchmaking binds no NotFoundException; StopMatchmakingOutput, DeleteMatchmakingConfigurationOutput and DeleteMatchmakingRuleSetOutput are all empty structures.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay simparity-wire-aws-v1.
2. Replay gamelift-matchmaking-accept-match-completes-ticket: StartMatchmaking (task#3) then poll DescribeMatchmaking (task#4) -- the ticket stays SEARCHING and Players lack Team/PlayerAttributes; after AcceptMatch, task#6 never reaches COMPLETED and EndTime never appears; teardown#9/#10 then fail with 400 on DeleteMatchmakingConfiguration / DeleteMatchmakingRuleSet.
3. Replay gamelift-standalone-matchmaking-ticket-start-stop-describe: the repeat StartMatchmaking (task#4) returns 400 instead of a SEARCHING ticket; DescribeMatchmaking (task#6) omits StatusMessage 'Cancelled by request.' and PlayerAttributes; StopMatchmaking on the already-cancelled ticket (task#7) returns 400 instead of 200.
4. Replay gamelift-start-match-backfill-queue-mode-without-game-session-rejected step task#7: DescribeMatchmaking returns 400 with no TicketList instead of 200 with the CANCELLED ticket.
