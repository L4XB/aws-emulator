Issue-Source: trace-sweep-divergence
Issue-Trace: athena-spark-session-start-inspect-terminate
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-spark-session-start-inspect-terminate athena-spark-connect-session-endpoint-and-status-lifecycle athena-notebook-session-listing-and-presigned-url athena-spark-session-executor-listing
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetSession|2xx->2xx|$.MonitoringConfiguration
Issue-Key: athena|GetSession|2xx->2xx|$.SessionARN
Issue-Key: athena|GetSession|2xx->2xx|$.Statistics
Issue-Key: athena|GetSession|2xx->2xx|$.Status.StateChangeReason
Issue-Key: athena|StartSession|2xx->2xx|$.SessionARN
Issue-Key: athena|StartSession|2xx->2xx|$.SessionId
Issue-Key: athena|GetSessionStatus|2xx->2xx|$.SessionARN
Issue-Key: athena|GetSessionStatus|2xx->2xx|$.Status.StateChangeReason
Issue-Key: athena|GetSessionStatus|2xx->2xx|$.Status.EndDateTime
Issue-Key: athena|ListSessions|2xx->2xx|$.Sessions[*].Status.StateChangeReason
Issue-Key: athena|ListSessions|2xx->2xx|$.Sessions[*]
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# athena: Spark session responses omit SessionARN, StateChangeReason and the rest of the session status surface

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSession

## Description
EIGHT causes, all in the Athena Spark session read path. Athena is bootstrapped and answers 200 on every one of these steps; the divergence is in what the session response carries. The shared fault is that the emulator's session projection populates only a minimal subset of the session record: the session ARN is never emitted, the status's human-readable reason and end time are never emitted, the session-level statistics/monitoring sub-structures are never emitted, and a session that has reached a terminal state drops out of the listing altogether.

Note: open issue 20261209T040306Z-athena-a-terminated-spark-session-does-not-reach.md is about the terminal STATE not being reached inside a window. It does NOT cover these: here the State is right and the sibling members of SessionStatus are absent.

Cause 1 of 8: GetSession omits SessionARN, MonitoringConfiguration, Statistics and Status.StateChangeReason.
AWS: Smithy: GetSession (GET /sessions/{SessionId}, 200) returns SessionId, Description, WorkGroup, EngineVersion, EngineConfiguration, NotebookVersion, MonitoringConfiguration, SessionConfiguration, Status (SessionStatus) and Statistics (SessionStatistics). SessionStatus.StateChangeReason is documented as "The reason for the session state change (for example, canceled because the session was terminated)" (@length 1..1024). SessionARN is not in the on-disk model, so for that member: recorded behavior only - the recording shows AWS returning a session ARN of the form arn:aws:athena:<region>:<account>:workgroup/<workGroupName>/session/<sessionId>. The recording also shows MonitoringConfiguration present as {"ManagedLoggingConfiguration":{"Enabled":true}} and Statistics present (as an empty structure while no DPU time has accrued), and Status.StateChangeReason set to "Session is in idle state" for a session in IDLE state.
Emulator: returns 200 but with SessionARN, MonitoringConfiguration, Statistics and Status.StateChangeReason all absent from the body.
Why: a client that resolves the session's ARN for tagging, IAM or cross-reference gets nothing to resolve; a client that surfaces why a session is in its current state has no text to show; a client reading Statistics to report DPU consumption sees a missing structure rather than a zero-valued one and must special-case it.
Fix: the GetSession handler and the session-to-response projection/serializer in the athena service crate - the session record must carry an ARN derived from region/account/workgroup/sessionId, a monitoring configuration defaulted from the workgroup, a statistics structure, and a state-change reason maintained alongside State.
Traces: athena-spark-session-start-inspect-terminate#task#5 (and task#10 in the same fixture).

Cause 2 of 8: StartSession omits SessionARN.
AWS: Smithy: StartSession (POST /workgroups/{WorkGroup}/sessions, 200) models SessionId and State only; SessionARN is recorded behavior only - the recording shows AWS returning the session ARN in the StartSession response alongside SessionId and State.
Emulator: returns 200 with SessionId and State but no SessionARN.
Why: the caller that just created the session cannot obtain its ARN at creation and has no other response member carrying it.
Fix: the StartSession handler's response construction in the athena service crate - emit the ARN it assigns to the new session record.
Traces: athena-spark-connect-session-endpoint-and-status-lifecycle#task#4.

Cause 3 of 8: StartSession omits SessionARN on the spark-session fixture too, and its SessionId fails the recorded shape assertion.
AWS: as cause 2. Smithy: StartSession output SessionId is @length 1..256; the recording asserts the id by shape, not by literal value - the concrete id in the recording is a per-run value and not a requirement.
Emulator: returns 200, SessionARN absent; the SessionId it returns was additionally flagged against the recorded shape for this step.
Fix: same component as cause 2; while fixing, confirm the generated SessionId form matches the shape the recorded responses assert.
Traces: athena-spark-session-start-inspect-terminate#task#4.

Cause 4 of 8: GetSessionStatus omits SessionARN and Status.StateChangeReason for an idle session.
AWS: Smithy: GetSessionStatus (GET /sessions/{SessionId}/status, 200) returns SessionId and Status (SessionStatus, whose StateChangeReason is "The reason for the session state change"). SessionARN on this response is recorded behavior only - the recording shows the same arn:aws:athena:<region>:<account>:workgroup/<workGroupName>/session/<sessionId> form. For a session in IDLE state the recorded StateChangeReason is the fixed text "Session is in idle state" (no variable parts).
Emulator: returns 200 with both members absent.
Why: a client polling status to decide whether to submit a calculation cannot distinguish "idle because it has never run anything" from any other reason, and loses the ARN.
Fix: the GetSessionStatus handler and the shared SessionStatus serializer in the athena service crate.
Traces: athena-spark-connect-session-endpoint-and-status-lifecycle#task#5 (and task#8 in the same fixture).

Cause 5 of 8: GetSessionStatus omits Status.EndDateTime.
AWS: Smithy: SessionStatus.EndDateTime is "The date and time that the session ended" (timestamp). Recorded behavior: the member is PRESENT in the recorded response, serialized as epoch seconds; the particular numeric value in that recording is a recorded value, not a requirement - the requirement is that the member is emitted whenever the session record has an end time.
Emulator: the member is absent from the body entirely.
Why: a client computing session duration or deciding a session has finished reads a missing member instead of a timestamp.
Fix: the SessionStatus serializer in the athena service crate - emit EndDateTime from the session record rather than skipping it.
Traces: athena-notebook-session-listing-and-presigned-url#task#7 (also athena-spark-session-executor-listing#task#6).

Cause 6 of 8: GetSessionStatus omits Status.StateChangeReason after the session was terminated on request.
AWS: Smithy: SessionStatus.StateChangeReason is "The reason for the session state change (for example, canceled because the session was terminated)". Recorded behavior for a session terminated by an explicit TerminateSession call: the fixed text "Session was terminated per request" (no variable parts).
Emulator: returns 200 with Status.StateChangeReason absent.
Why: a client cannot tell a user-requested termination apart from a failure or an idle-timeout termination, which is the only thing this member exists to convey.
Fix: the TerminateSession state transition in the athena service crate must record the reason text on the session, and the SessionStatus serializer must emit it.
Traces: athena-notebook-session-listing-and-presigned-url#task#12 (also athena-spark-session-executor-listing#task#11).

Cause 7 of 8: ListSessions omits Status.StateChangeReason on each listed session.
AWS: Smithy: ListSessions (GET /workgroups/{WorkGroup}/sessions, 200) returns Sessions, a list of session summaries each carrying Status (SessionStatus) including StateChangeReason. Recorded behavior for an idle session: "Session is in idle state".
Emulator: returns 200 with Sessions[*].Status.StateChangeReason absent.
Why: the same loss as cause 4, on the listing path a console or CLI uses to render every session at once.
Fix: the ListSessions handler must build each summary through the same SessionStatus serializer fixed in causes 4-6.
Traces: athena-spark-session-start-inspect-terminate#task#6.

Cause 8 of 8: ListSessions drops a session once it has reached TERMINATED, returning an empty Sessions list.
AWS: Smithy: ListSessions takes an optional StateFilter (SessionState) - the filter is opt-in, so an unfiltered call lists sessions in every state, and SessionState includes TERMINATED ("The session and its resources are no longer running"). The recording shows the terminated session still listed, with Status.State "TERMINATED", Status.StateChangeReason "Termination requested by user", StartDateTime/EndDateTime present, plus Description and EngineVersion.
Emulator: returns 200 with no entry for that session at all (Sessions[0] missing).
Why: a client that terminates a session and then lists to confirm the terminal state sees the session vanish instead of reporting TERMINATED, so termination is indistinguishable from the session never having existed; any audit or reconciliation pass over ListSessions loses finished sessions.
Fix: the ListSessions query over session state in the athena service crate - sessions in terminal states must remain listable and only be excluded when StateFilter says so.
Traces: athena-spark-session-start-inspect-terminate#task#12.

## Evidence
Cause 1 - athena-spark-session-start-inspect-terminate#task#5, GetSession, 200 vs 200: $.MonitoringConfiguration missing (expected {'ManagedLoggingConfiguration': {'Enabled': True}}, got None); $.SessionARN missing (expected the arn:aws:athena:<region>:<account>:workgroup/<wg>/session/<sessionId> form, got None); $.Statistics missing (expected {}, got None); $.Status.StateChangeReason missing (expected 'Session is in idle state', got None). Same cluster also covers task#10.
Cause 2 - athena-spark-connect-session-endpoint-and-status-lifecycle#task#4, StartSession, 200 vs 200: $.SessionARN missing (expected a shaped ARN, got None).
Cause 3 - athena-spark-session-start-inspect-terminate#task#4, StartSession, 200 vs 200: $.SessionARN missing (expected arn:aws:athena:<region>:<account>:workgroup/<wg>/session/<shaped>, got None); $.SessionId value_mismatch against the recorded shape assertion.
Cause 4 - athena-spark-connect-session-endpoint-and-status-lifecycle#task#5, GetSessionStatus, 200 vs 200: $.SessionARN missing; $.Status.StateChangeReason missing (expected 'Session is in idle state', got None). Cluster also covers task#8.
Cause 5 - athena-notebook-session-listing-and-presigned-url#task#7, GetSessionStatus, 200 vs 200: $.Status.EndDateTime missing (member present in the recording, got None). Cluster also covers athena-spark-session-executor-listing#task#6.
Cause 6 - athena-notebook-session-listing-and-presigned-url#task#12, GetSessionStatus, 200 vs 200: $.Status.StateChangeReason missing (expected 'Session was terminated per request', got None). Cluster also covers athena-spark-session-executor-listing#task#11.
Cause 7 - athena-spark-session-start-inspect-terminate#task#6, ListSessions, 200 vs 200: $.Sessions[0].Status.StateChangeReason missing (expected 'Session is in idle state', got None).
Cause 8 - athena-spark-session-start-inspect-terminate#task#12, ListSessions, 200 vs 200: $.Sessions[0] missing - the recording lists the terminated session with Description, EngineVersion {Category Spark, Effective/Selected 'Apache Spark version 3.5'}, Status {State 'TERMINATED', StateChangeReason 'Termination requested by user', StartDateTime/EndDateTime shaped}; the emulator returned no element. Session ids, ARAccount ids and timestamps in these recordings are per-run values, not requirements.

## Steps to Reproduce
1. athena:CreateWorkGroup for a Spark-enabled workgroup.
2. athena:StartSession in that workgroup with an EngineConfiguration - observe the 200 body has no SessionARN (causes 2, 3).
3. athena:GetSession on the returned SessionId - observe SessionARN, MonitoringConfiguration, Statistics and Status.StateChangeReason are all absent (cause 1).
4. athena:GetSessionStatus on it while IDLE - observe SessionARN and Status.StateChangeReason ('Session is in idle state' on AWS) absent (cause 4), and Status.EndDateTime absent (cause 5).
5. athena:ListSessions for the workgroup with no StateFilter - observe Sessions[*].Status.StateChangeReason absent (cause 7).
6. athena:TerminateSession, then athena:GetSessionStatus - observe Status.StateChangeReason ('Session was terminated per request' on AWS) absent (cause 6).
7. athena:ListSessions again with no StateFilter - observe the terminated session is missing from Sessions entirely instead of being listed with State 'TERMINATED' (cause 8).
