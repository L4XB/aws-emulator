Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__redshift-data.batch-with-event-publishes-its-status-event-and-a-batch-without-publishes-none events__redshift-data.event-state-tracks-terminal-status-and-a-cancelled-batch-reports-failed
Issue-Key: events__redshift-data.batch-with-event-publishes-its-status-event-and-a-batch-without-publishes-none|run#27|AssertionError|assert envelope.get("resources") == [backing], (
Issue-Key: events__redshift-data.event-state-tracks-terminal-status-and-a-cancelled-batch-reports-failed|run#42|AssertionError|assert states == {sid: [state] for sid, state in want.items()}, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# events__redshift-data: the statement status event names the workgroup ARN instead of the cluster ARN, and a cancelled batch reports ABORTED instead of FAILED (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchExecuteStatement

## Description
Cause 1 of 2: the event envelope's resources carry the wrong ARN for a serverless workgroup.
AWS: recorded behavior only. The 'Redshift Data Statement Status' event for a statement run on a serverless workgroup carries in resources the backing cluster ARN of the form arn:aws:redshift:<region>:<account>:cluster:<cluster name> (the serverless-<account>-<workgroup id> cluster the workgroup runs on), not the workgroup ARN.
Emulator: resources carries arn:aws:redshift-serverless:<region>:<account>:workgroup/<workgroup id>.
Why: a rule or a consumer that filters/joins on the resource ARN of the Redshift cluster the statement ran against matches nothing, and the identifier it does get names a different service namespace.
Failing check: events__redshift-data.batch-with-event-publishes-its-status-event-and-a-batch-without-publishes-none

Cause 2 of 2: a cancelled batch statement reports the wrong terminal state in its event.
AWS: Smithy (com.amazonaws.redshiftdata) StatusString = SUBMITTED | PICKED | STARTED | FINISHED | ABORTED | FAILED | ALL. The recording shows a batch statement that is cancelled while running publishes its status event with state FAILED, while ABORTED is reserved for the statement that never started; the event state otherwise tracks the terminal status (FINISHED for success, FAILED for an erroring statement).
Emulator: the cancelled running batch publishes state 'ABORTED'.
Why: a consumer that distinguishes a cancellation of a running statement from one abandoned before it started — e.g. to decide whether to retry — is given the wrong terminal state.
Failing check: events__redshift-data.event-state-tracks-terminal-status-and-a-cancelled-batch-reports-failed

Fix: the Redshift Data statement-status event builder — the resources ARN it mints for a serverless workgroup, and the terminal-state mapping it applies when a running statement is cancelled.

Traces: the two failing checks named above.

## Evidence
Cause 1 — Expected resources == ['arn:aws:redshift:<region>:<account>:cluster:serverless-<account>-<workgroup id>']. Actual: ['arn:aws:redshift-serverless:us-west-2:000000000000:workgroup/74146bad-45c7-4ea5-95b2-232281e7a560'].
Cause 2 — Expected event state FAILED for the batch cancelled while running (FINISHED / FAILED / FAILED / ABORTED across the four batches). Actual: {...: ['FINISHED'], ...: ['FAILED'], ...: ['ABORTED'], ...: ['ABORTED']} — the cancelled running batch reported ABORTED.

## Steps to Reproduce
1. Create a Redshift Serverless workgroup and subscribe a queue to a rule on the Redshift Data statement status detail-type.
2. BatchExecuteStatement with WithEvent=true on that workgroup and read the event's resources.
3. Start a long-running batch, CancelStatement while it runs, and read the published event's state.
