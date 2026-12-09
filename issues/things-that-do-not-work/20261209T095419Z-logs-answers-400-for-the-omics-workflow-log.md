Issue-Source: trace-sweep-divergence
Issue-Trace: omics-run-batch-cancel-process-and-delete-runs
Issue-Step: teardown#23
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-run-batch-cancel-process-and-delete-runs omics-workflow-run-completes-and-deletes omics-run-batch-processed-then-deleted
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: logs|DeleteLogStream|2xx->4xx|status
Issue-Key: logs|DescribeLogStreams|2xx->4xx|status
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# logs answers 400 for the omics workflow log group and its run streams

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLogStream

## Description
CloudWatch Logs requests against the HealthOmics workflow log group answer 400 where AWS answers 200. Two causes, one per operation.

Cause 1 of 2: DeleteLogStream answers 400 for a run's log stream in the omics workflow log group.
AWS: Smithy: DeleteLogStream takes logGroupName and logStreamName (both required) and returns an empty 200 body on success; its modeled client errors (ResourceNotFoundException, InvalidParameterException, ValidationException, OperationAbortedException) are all HTTP 400 for this awsJson protocol. The recorded response for deleting the log stream a completed workflow run created under the '/aws/omics/WorkflowLog' group is HTTP 200 with an empty body.
Emulator: answers HTTP 400 for the same request - i.e. it reports a client error where AWS deletes the stream.
Why: a teardown or log-rotation client that deletes a run's streams fails and, because the 400 class is non-retryable, aborts; state is left behind.
Hypothesis: the emulator's omics run never creates the '/aws/omics/WorkflowLog' group or its 'run/<runId>' streams (the same gap that makes GetRun omit logLocation, filed in the omics run/batch issue), so logs resolves the target as missing and returns ResourceNotFoundException. The requirement here is that a stream the run created is deletable with 200.
Fix: the DeleteLogStream handler's resolution against log-group/stream state, together with whatever creates the run's log streams.
Traces: omics-run-batch-cancel-process-and-delete-runs#teardown#23 (cluster also covers teardown#24..#27 and omics-workflow-run-completes-and-deletes#teardown#13..#15).

Cause 2 of 2: DescribeLogStreams answers 400 for the omics workflow log group.
AWS: Smithy: DescribeLogStreams takes logGroupName/logGroupIdentifier plus an optional logStreamNamePrefix and returns 200 with a logStreams list (empty when nothing matches the prefix); ResourceNotFoundException is 400. The recorded response for the '/aws/omics/WorkflowLog' group is HTTP 200.
Emulator: answers HTTP 400 for every one of the eight describe calls in the teardown sweep.
Why: a client enumerating a run's log streams cannot page them at all; paginators raise instead of yielding an empty page.
Hypothesis: as cause 1 - the log group backing omics runs is absent in emulator state.
Fix: the DescribeLogStreams handler / log-group state, together with the omics run path that should create the group and its streams.
Traces: omics-run-batch-processed-then-deleted#teardown#32 (cluster also covers teardown#34, #36, #38, #40, #42, #44, #46).

## Evidence
Cause 1: DeleteLogStream - expected status 200, got 400 (8 affected steps across omics-run-batch-cancel-process-and-delete-runs teardown#23..#27 and omics-workflow-run-completes-and-deletes teardown#13..#15).
Cause 2: DescribeLogStreams - expected status 200, got 400 (8 affected steps, omics-run-batch-processed-then-deleted teardown#32..#46).

## Steps to Reproduce
1. Replay omics-run-batch-cancel-process-and-delete-runs and inspect teardown#23: DeleteLogStream against the run's stream in /aws/omics/WorkflowLog returns 400 instead of 200.
2. Replay omics-run-batch-processed-then-deleted and inspect teardown#32: DescribeLogStreams against /aws/omics/WorkflowLog returns 400 instead of 200.
