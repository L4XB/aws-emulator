Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update
Issue-Key: mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update|run#23|AssertionError|assert written == ["out/first.txt"], (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.mwaaserverless#AmazonMWAAServerless com.amazonaws.s3#AmazonS3
Issue-Commit: 63f1fe8684441aa67e6d292985d4991bfa8c9bc3

# mwaa-serverless__s3: a workflow run reports RunState SUCCESS without executing the Code snapshot, so no task side effect ever lands in S3

> _Note: this issue was identified against the code base at commit `63f1fe8684441aa67e6d292985d4991bfa8c9bc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartWorkflowRun

## Description
One root cause, grounded in the failing check mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update. The suite did not mark this check as covered by any open issue. Two open issues describe the same family but do not carry this check's replay key: 20261229T121558Z-mwaa-serverless-s3-3-net-new-causes-a.md (same group, run-execution gap seen from the S3 side-effect direction) and 20261230T161201Z-mwaa-serverless-secretsmanager-2-net-new-causes-listworkflows.md (same gap observed through the Secrets Manager backend path); 20261202T183718Z-logs-mwaa-serverless-a-started-workflow-run-is.md reports runs that never LEAVE STARTING, which is the opposite symptom. This filing re-grounds the cause on the current replay key.

Cause 1 of 1: StartWorkflowRun/GetWorkflowRun drive a run to a terminal RunState without ever executing the tasks of the definition/Code snapshot, so the run's only externally visible effect — what its tasks write — never happens.
Failing check: mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update
AWS: Smithy (services/service-com-amazonaws-mwaaserverless-amazonmwaaserverless/smithy-model/com-amazonaws-mwaaserverless-amazonmwaaserverless.json): StartWorkflowRun POST /workflows/{WorkflowArn}/runs returns RunId + Status (WorkflowRunStatus) + StartedAt; GetWorkflowRun GET /workflows/{WorkflowArn}/runs/{RunId} returns RunDetail (WorkflowRunDetail), whose RunState is documented as "The current execution state of the workflow run" and whose ErrorMessage "is null if the workflow run completed successfully"; UpdateWorkflow takes DefinitionS3Location (required) and Code and mints a new WorkflowVersion, and GetWorkflow publishes CodeSnapshottedAt. The documented contract (https://docs.aws.amazon.com/mwaa/latest/mwaa-serverless-userguide/custom-code-operators.html) is that the service snapshots the workflow's Code at create/update time: a run executes the snapshotted module's python_callable under the execution role, so the task's boto3 PutObject lands one object per run, and a run started after the S3 code object was overwritten still executes the snapshot captured at creation until UpdateWorkflow re-captures it.
Emulator: the run is accepted, GetWorkflowRun answers HTTP 200 with RunDetail.RunState 'SUCCESS' (the check's RunState assertion passes), but nothing executed: ListObjectsV2 under the out/ prefix returns an empty listing, so the snapshotted callable's PutObject never happened. Because no task runs at all, neither side of the snapshot rule — "the creation snapshot survives an S3 overwrite" and "UpdateWorkflow re-captures it" — is observable.
Why: a client gets a green run with none of its work done. Any pipeline that gates a downstream step on RunState == 'SUCCESS' proceeds over data that was never produced, a broken definition is indistinguishable from a working one, and the documented code-snapshot semantics cannot be exercised or verified against the emulator.
Fix: the workflow-run execution path and terminal-state derivation in the mwaa-serverless service crate's StartWorkflowRun/GetWorkflowRun handlers and run state — a run must load the definition and Code snapshot recorded at create (or the last UpdateWorkflow), execute each declared task under the workflow's RoleArn so its S3 writes land, and derive RunDetail.RunState from the task outcomes instead of reporting SUCCESS unconditionally with no execution.
Traces: the failing check id above.

## Evidence
Failing check mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update (verdict: mismatch). All calls answered HTTP 200; the divergence is a missing side effect, not a status or error code.

  File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_mwaa_serverless__s3_workflow_code_snapshot_ignores_s3_overwrite_until_update.py", line 60, in run
    assert written == ["out/first.txt"], (
  AssertionError: the run before any update should execute the code captured at creation; got []

Sequence actually replayed:
  1. PutObject definitions/python.yaml (one PythonOperator task calling <module>.write_marker) and code/<module>.py whose write_marker does s3.put_object(Bucket=<bucket>, Key='out/first.txt') -> 200, VersionId returned.
  2. CreateWorkflow(DefinitionS3Location, Code.S3Location, RoleArn, LoggingConfiguration) -> 200; GetWorkflow echoes Code and a CodeSnapshottedAt.
  3. The code object is overwritten with a second copy that writes 'out/second.txt' -> 200, a new VersionId.
  4. StartWorkflowRun -> 200; GetWorkflowRun polled to a terminal RunDetail.RunState of 'SUCCESS' with no ErrorMessage.
  5. ListObjectsV2(Bucket=<bucket>, Prefix='out/') -> Contents absent.

Expected (AWS): after step 4 the out/ prefix holds exactly the one key the creation-time snapshot writes (the key the check's first module version names), and after UpdateWorkflow + a second run it holds that key plus the key the overwritten module names, with GetWorkflow's CodeSnapshottedAt advancing across the update.
Actual (emulator): the out/ prefix is empty after a run reported 'SUCCESS'; the object keys and bucket name in the trace are this run's generated values and are not part of the requirement — the requirement is that a SUCCESS run has executed the snapshotted code and its writes are readable.

## Steps to Reproduce
1. s3.CreateBucket(<bucket>); PutBucketVersioning Status=Enabled.
2. iam.CreateRole trusting airflow-serverless.amazonaws.com, allowing s3:GetObject/s3:GetObjectVersion/s3:ListBucket on the bucket and s3:PutObject on <bucket>/out/*; logs.CreateLogGroup(<group>).
3. s3.PutObject(Key='definitions/python.yaml') with a single PythonOperator task whose python_callable is '<module>.write_marker'.
4. s3.PutObject(Key='code/<module>.py') whose write_marker calls s3.put_object(Bucket=<bucket>, Key='out/first.txt', Body=b'first').
5. mwaa-serverless.CreateWorkflow(Name=..., DefinitionS3Location={Bucket,ObjectKey}, Code={S3Location:{Bucket,ObjectKey}}, RoleArn, LoggingConfiguration={LogGroupName:<group>}); GetWorkflow -> note CodeSnapshottedAt.
6. Overwrite code/<module>.py with a copy that writes 'out/second.txt'.
7. StartWorkflowRun(WorkflowArn); poll GetWorkflowRun until RunDetail.RunState is terminal -> 'SUCCESS'.
8. s3.ListObjectsV2(Bucket=<bucket>, Prefix='out/') -> EMPTY, instead of exactly ['out/first.txt'] (the code captured at creation).
9. UpdateWorkflow with the same arguments; GetWorkflow -> CodeSnapshottedAt must advance; StartWorkflowRun again; ListObjectsV2 -> must then hold ['out/first.txt','out/second.txt'], but stays empty.
