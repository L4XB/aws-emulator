Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mwaa-serverless__s3.create-workflow-definition-version-id-pins-older-object-version mwaa-serverless__s3.start-workflow-run-run-ids-identify-each-runs-s3-output mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update mwaa-serverless__s3.workflow-accepts-unresolvable-operator-class-and-fails-its-run mwaa-serverless__s3.duckdb-default-connection-override-without-aws-type-s3-write-blocked
Issue-Key: mwaa-serverless__s3.create-workflow-definition-version-id-pins-older-object-version|run#17|AssertionError|assert written == ["out/older.csv"], (
Issue-Key: mwaa-serverless__s3.start-workflow-run-run-ids-identify-each-runs-s3-output|run#10|AssertionError|assert len(keys) == len(seen_keys) + 1 and len(added) == 1, (
Issue-Key: mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update|run#23|AssertionError|assert written == ["out/first.txt"], (
Issue-Key: mwaa-serverless__s3.workflow-accepts-unresolvable-operator-class-and-fails-its-run|run#26|AssertionError|assert detail["RunState"] == "FAILED", (
Issue-Key: mwaa-serverless__s3.duckdb-default-connection-override-without-aws-type-s3-write-blocked|run#20|AssertionError|assert override["RunState"] == "FAILED", (
Issue-Finder-Service: com.amazonaws.mwaaserverless#AmazonMWAAServerless
Issue-Trace-Services: com.amazonaws.mwaaserverless#AmazonMWAAServerless com.amazonaws.s3#AmazonS3
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# mwaa-serverless__s3: 3 net-new causes — a workflow run reaches a terminal state without executing its definition (no S3 side effect at all), and a run always reports SUCCESS even when the definition cannot run

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartWorkflowRun

## Description
Three net-new root causes under the mwaa-serverless__s3 group (0/5). Distinct from the open issue 20261202T183718Z-logs-mwaa-serverless-a-started-workflow-run-is.md, which reports runs that never LEAVE 'STARTING' on the logging-configured path: here runs do become terminal, but their definitions are never executed and the terminal state is unconditional.

Shared AWS model reference (services/service-com-amazonaws-mwaaserverless-amazonmwaaserverless/smithy-model/com-amazonaws-mwaaserverless-amazonmwaaserverless.json): WorkflowRunDetail.RunState is "The current execution state of the workflow run", ErrorMessage "is null if the workflow run completed successfully", TaskInstances is "A list of task instance IDs that are part of this workflow run"; DefinitionS3Location documents Bucket, ObjectKey and an optional VersionId ("If you don't specify a version, we use the latest version") and states that the service "takes a snapshot of the definition file at the time of workflow creation"; GetWorkflow publishes CodeSnapshottedAt.

Cause 1 of 3: a run reported terminal performs none of the work its definition declares — a task whose BashOperator writes an object to S3 leaves the bucket empty.
Failing checks: mwaa-serverless__s3.create-workflow-definition-version-id-pins-older-object-version, mwaa-serverless__s3.start-workflow-run-run-ids-identify-each-runs-s3-output, mwaa-serverless__s3.workflow-code-snapshot-ignores-s3-overwrite-until-update
AWS: recorded behavior only — a run executes each task of the snapshotted definition under the execution role, so each run's single task adds exactly one object to the bucket (a key derived from the run, so successive runs are distinguishable), a workflow pinned to an older DefinitionS3Location.VersionId runs that older definition (writing only the older definition's key), and a workflow created before the S3 object was overwritten keeps running the snapshot taken at creation until UpdateWorkflow re-snapshots.
Emulator: the bucket holds nothing after the run reaches a terminal state — 'only the pinned (older) definition should have run, so only out/older.csv is expected; the bucket holds []', 'run 0's single task should add exactly one object while it ran; before [], after []', 'the run before any update should execute the code captured at creation; got []'. Because no task executes, the VersionId pin and the creation-time snapshot semantics are unobservable in either direction.

Cause 2 of 3: a definition whose task names an operator class that cannot be imported runs to SUCCESS instead of failing the run.
Failing check: mwaa-serverless__s3.workflow-accepts-unresolvable-operator-class-and-fails-its-run
AWS: recorded behavior only — CreateWorkflow accepts the definition (the operator class is not resolved at create time), but the run fails: RunDetail.RunState 'FAILED' with a non-null ErrorMessage naming the task that did not complete.
Emulator: RunDetail.RunState 'SUCCESS'.

Cause 3 of 3: a task whose duckdb default connection is overridden without the aws type carries no execution-role credentials, so its S3 write must fail the run; the emulator reports SUCCESS.
Failing check: mwaa-serverless__s3.duckdb-default-connection-override-without-aws-type-s3-write-blocked
AWS: recorded behavior only — the overridden plain duckdb connection has no credential provider, the S3 write is refused, and the run ends RunState 'FAILED'.
Emulator: RunDetail.RunState 'SUCCESS'.

Taken together causes 2 and 3 show the terminal state is not derived from task outcomes at all: it is 'SUCCESS' whatever the definition says, which is the same gap cause 1 exposes from the side-effect direction.

Why: the only externally visible effect of an MWAA Serverless workflow is what its tasks do, so a client gets a green run and an empty bucket. A pipeline that gates a downstream step on RunState == 'SUCCESS' proceeds on data that was never produced; a broken definition (unimportable operator, mis-wired connection) is reported healthy, so a client has no way to detect a deployment that would fail on AWS; and the documented definition-snapshot semantics — VersionId pinning and 'the code captured at creation survives an S3 overwrite until UpdateWorkflow' — cannot be relied on because neither the old nor the new definition ever runs.

Fix: the workflow-run execution path and run-state derivation in the mwaa-serverless service crate — a run must fetch the definition snapshot recorded at creation (honouring DefinitionS3Location.VersionId), execute each declared task under the execution role so its S3 side effects land, populate RunDetail.TaskInstances, and derive the terminal RunState from the task outcomes (FAILED with a non-null ErrorMessage naming the failing task whenever a task cannot be resolved or its command fails), rather than reporting SUCCESS unconditionally.

Traces: the five failing check ids listed per cause above.

## Evidence
Cause 1 — a terminal run with no S3 side effect (3 checks, all calls HTTP 200):
  File "check_mwaa_serverless__s3_create_workflow_definition_version_id_pins_older_object_version.py", line 67, in run
    assert written == ["out/older.csv"], (
  AssertionError: only the pinned (older) definition should have run, so only out/older.csv is expected; the bucket holds []

  File "check_mwaa_serverless__s3_start_workflow_run_run_ids_identify_each_runs_s3_output.py", line 52, in run
    assert len(keys) == len(seen_keys) + 1 and len(added) == 1, (
  AssertionError: run 0's single task should add exactly one object while it ran; before [], after []

  File "check_mwaa_serverless__s3_workflow_code_snapshot_ignores_s3_overwrite_until_update.py", line 60, in run
    assert written == ["out/first.txt"], (
  AssertionError: the run before any update should execute the code captured at creation; got []

Cause 2 — unresolvable operator class runs green:
  File "check_mwaa_serverless__s3_workflow_accepts_unresolvable_operator_class_and_fails_its_run.py", line 74, in run
    assert detail["RunState"] == "FAILED", (
  AssertionError: a task whose operator class cannot be imported should fail the run, got 'SUCCESS'

Cause 3 — credential-less duckdb connection runs green:
  File "check_mwaa_serverless__s3_duckdb_default_connection_override_without_aws_type_s3_write_blocked.py", line 63, in run
    assert override["RunState"] == "FAILED", (
  AssertionError: a plain duckdb default connection carries no execution role credentials, so its S3 write should fail the run; got RunState='SUCCESS'

Expected (AWS) in all five: the run's terminal RunState reflects what the definition's tasks actually did, and each successful task's S3 write is readable with ListObjectsV2 on the output prefix.

Suite context: mwaa-serverless__s3 0/5 (0%), while single-service mwaa-serverless is 23/23 — the gap is the run's actual execution, not the control plane.

## Steps to Reproduce
Common setup: s3.CreateBucket(<bucket>) (versioning enabled for the pinning case); iam.CreateRole trusting airflow-serverless.amazonaws.com allowing s3:GetObject/s3:GetObjectVersion/s3:ListBucket on the definition bucket and s3:PutObject on the output prefix.

Cause 1a (run output): PutObject a one-task YAML whose BashOperator writes one object under out/; CreateWorkflow(DefinitionS3Location={Bucket,ObjectKey}, RoleArn); StartWorkflowRun; poll GetWorkflowRun to a terminal RunState; ListObjectsV2(Bucket, Prefix='out/') -> [] instead of exactly one new key per run.
Cause 1b (VersionId pin): PutObject the definition twice (older writes out/older.csv, newer writes out/newer.csv); CreateWorkflow with DefinitionS3Location.VersionId = the OLDER version id; StartWorkflowRun; ListObjectsV2 -> [] instead of ['out/older.csv'].
Cause 1c (creation snapshot): PutObject definition v1 (writes out/first.txt); CreateWorkflow; overwrite the same key with v2 (writes out/second.txt); StartWorkflowRun before any UpdateWorkflow; ListObjectsV2 -> [] instead of ['out/first.txt'].

Cause 2: PutObject a definition whose task sets operator to a module path that does not exist; CreateWorkflow (accepted); StartWorkflowRun; poll GetWorkflowRun -> RunState 'SUCCESS' instead of 'FAILED' with an ErrorMessage naming the task.

Cause 3: PutObject a definition whose task overrides the duckdb default connection without the aws type and then writes to S3; CreateWorkflow; StartWorkflowRun; poll GetWorkflowRun -> RunState 'SUCCESS' instead of 'FAILED'.
