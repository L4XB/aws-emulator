Issue-Source: trace-sweep-divergence
Issue-Trace: emr-cluster-ui-link-and-spark-connect-sessions
Issue-Step: task#23
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-cluster-ui-link-and-spark-connect-sessions
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|ListSessions|2xx->2xx|$.Sessions[*].ServerUrl
Issue-Key: elasticmapreduce|GetSession|2xx->2xx|$.Session.ServerUrl
Issue-Key: elasticmapreduce|GetSession|2xx->2xx|$.Session.StateChangeReason
Issue-Key: elasticmapreduce|ListSessions|2xx->2xx|$.Sessions[*].StateChangeReason
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR Spark Connect session reads omit ServerUrl and the termination StateChangeReason

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSessions

## Description
This issue bundles 3 net-new root causes in the EMR crate (service token `elasticmapreduce`) that share ONE fault: the Spark Connect session record does not carry two members AWS always serializes — the session's `ServerUrl` and, once the session has been terminated, its `StateChangeReason` — so both the list and the single-session read answer 200 with those members absent.

AWS (common): Smithy (com.amazonaws.emr#ElasticMapReduce) Session{Id required, ClusterId required, Name, Arn required, State required (SUBMITTED|STARTING|STARTED|IDLE|BUSY|TERMINATING|TERMINATED|FAILED), StateChangeReason ("A human-readable message describing the most recent state change"), ReleaseLabel, ..., ServerUrl ("The Spark Connect server URL for the session. Use this URL with the Credentials returned by GetSessionEndpoint to connect directly to the session over VPC peering"), Tags}. ListSessions -> Sessions: SessionList; GetSession -> Session required.

Cause 1 of 3: ListSessions omits `ServerUrl` on a live session.
AWS: recorded behavior — a started session's summary carries `ServerUrl`, asserted by SHAPE (the recorded value is per-environment and redacted to `<shaped-not-asserted>`): a Spark Connect server URL.
Emulator: `Sessions[0].ServerUrl` is absent (None).
Why: `ServerUrl` is the endpoint a Spark Connect client dials; with it absent from the listing a client that enumerates sessions cannot connect to any of them, and must fall back to a per-session read that is equally empty.
Fix: the session record and ListSessions' projection in the EMR crate — mint and serialize a Spark Connect server URL for every session that reaches a started state.
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#23.

Cause 2 of 3: GetSession omits both `ServerUrl` and the termination `StateChangeReason`.
AWS: recorded behavior — after the caller terminates the session, GetSession reports `Session.StateChangeReason` = `User requested termination` (fixed text for a caller-initiated termination, no variable part) and still carries `ServerUrl` (shape-asserted).
Emulator: both members absent (None).
Why: `StateChangeReason` is the only explanation of why a session left its running state — a client cannot distinguish a user termination from an idle-timeout or a failure, which is exactly the signal session-supervision logic branches on.
Fix: the session state machine (stamp the reason on each transition) and GetSession's projection in the EMR crate.
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#26.

Cause 3 of 3: ListSessions shows the same two omissions after termination.
AWS: recorded behavior — the terminated session's summary in the listing carries `ServerUrl` and `StateChangeReason` = `User requested termination`.
Emulator: both absent. Listed separately because a fixer must re-replay the post-termination listing too: a fix in GetSession's projection alone leaves ListSessions diverging.
Fix: ListSessions' projection (plus the state fix of cause 2).
Traces: emr-cluster-ui-link-and-spark-connect-sessions#task#27.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). All 3 clusters are net-new: empty `stub_path`, empty `owned_by`; all are 200->200 body divergences in fixture emr-cluster-ui-link-and-spark-connect-sessions.

1. task#23 ListSessions: `$.Sessions[0].ServerUrl: missing (expected '<shaped-not-asserted>', got None)`; divergence_key service=elasticmapreduce|ListSessions|status=200->200|keys=$.Sessions[0].ServerUrl.
2. task#26 GetSession: `$.Session.ServerUrl: missing (expected '<shaped-not-asserted>', got None)`, `$.Session.StateChangeReason: missing (expected 'User requested termination', got None)`.
3. task#27 ListSessions: `$.Sessions[0].ServerUrl: missing (expected '<shaped-not-asserted>', got None)`, `$.Sessions[0].StateChangeReason: missing (expected 'User requested termination', got None)`.

The expected `ServerUrl` is asserted by shape because its host is environment-specific; the defect is that no value is serialized at all. `User requested termination` is fixed text.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`), fixture emr-cluster-ui-link-and-spark-connect-sessions:
1. task#23 — ListSessions on a cluster with a started Spark Connect session; assert each summary carries a `ServerUrl`.
2. task#26 — after terminating the session, GetSession; assert `Session.ServerUrl` is present and `Session.StateChangeReason` == `User requested termination`.
3. task#27 — ListSessions again; assert the terminated session's summary carries both `ServerUrl` and the same `StateChangeReason`.
