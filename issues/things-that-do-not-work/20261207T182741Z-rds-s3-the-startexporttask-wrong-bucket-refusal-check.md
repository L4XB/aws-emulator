Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.rds-export-task-wrong-bucket-negative
Issue-Key: rds__s3.rds-export-task-wrong-bucket-negative|_start_export_task_expect_error#11|Timeout|time.sleep(interval_s)
Issue-Commit: 4ad51879d023d409424dc997cc31f008049677ee

# rds__s3: the StartExportTask wrong-bucket refusal check also reaches no verdict — the snapshot-export provisioning chain never settles, so the IamRoleMissingPermissions refusal on an unauthorized bucket is still unobserved

> _Note: this issue was identified against the code base at commit `4ad51879d023d409424dc997cc31f008049677ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
This issue carries 1 root cause.

Cause 1 of 1: the RDS snapshot-export prerequisite chain (DB instance -> snapshot available -> StartExportTask) never settles inside the per-check budget, so this check is killed before it can observe either the refusal or its positive control. Failing check id for this cause: rds__s3.rds-export-task-wrong-bucket-negative. The open issues 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md and 20261207T122752Z-rds-s3-the-rds-snapshot-export-to-s3--r2.md describe the same stalling chain for other export checks, but neither carries this check's replay key, so this check is still uncovered; close it together with them.

AWS: Smithy com.amazonaws.rds#StartExportTask takes ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId and models IamRoleMissingPermissions among its errors. Recorded behavior: RDS validates the export role against the DESTINATION bucket before starting anything and probes s3:GetBucketLocation first, so a role whose policy grants S3 access only on bucket A, asked to export into an existing bucket B, is refused with error code IamRoleMissingPermissions and the message "The IAM role <IamRoleArn> isn't authorized to call s3:GetBucketLocation on the S3 bucket <S3BucketName>." — fixed text apart from the role ARN and bucket name, both taken verbatim from the request — and nothing is written under <ExportTaskIdentifier>/ in B. The same role/snapshot/KMS key targeting bucket A is ACCEPTED: StartExportTask answers a task whose Status is STARTING, IN_PROGRESS or COMPLETE, and an independent DescribeExportTasks on that identifier reports the same.

Emulator: the check is cut off with "Check timed out after 60.0s" and reaches no assertion, so neither the refusal nor the acceptance is produced. The check spends its whole budget in the prerequisites it must build before the first StartExportTask — create bucket A and bucket B, create a KMS key, create the DB snapshot and wait for it to become available, create and wait for the export role — which is exactly the chain the two open rds__s3 export issues report as never settling. The emulator's status/code/message for the wrong-bucket call are therefore unknown, not merely late.

Why: a client cannot tell an export mis-scoped role from a working one. The destination-bucket authorization probe is the guard that stops a snapshot being exported into a bucket the role cannot reach, and here it is never exercised: callers get no IamRoleMissingPermissions and no accepted task, so the whole negative/positive split of snapshot export is unverifiable against the emulator.

Fix: the RDS snapshot-export chain and its state — DB-snapshot provisioning reaching an available status promptly, and the StartExportTask handler's pre-start validation of IamRoleArn against S3BucketName (probing s3:GetBucketLocation first) returning the modeled IamRoleMissingPermissions with AWS's wording for a bucket the role has no grant on, while an authorized destination yields a task that DescribeExportTasks reports as STARTING/IN_PROGRESS/COMPLETE and that writes nothing into the unauthorized bucket.

Traces: rds__s3.rds-export-task-wrong-bucket-negative (killed at the 60 s per-check cap before its first assertion).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading rds__s3 — this check is not marked ALREADY FILED and not marked OWNED by any open issue.

[mismatch] rds__s3.rds-export-task-wrong-bucket-negative
  Error: Check timed out after 60.0s
  Check intent: "StartExportTask with a role granted only bucket A, targeting existing bucket B, fails with IamRoleMissingPermissions naming s3:GetBucketLocation on B and writes nothing there, while the same role targeting bucket A is accepted and described as started."
  Expected (AWS):
    - StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<bucket B>, IamRoleArn=<role scoped to bucket A>, KmsKeyId=<key>) -> error Code 'IamRoleMissingPermissions', Message "The IAM role <role arn> isn't authorized to call s3:GetBucketLocation on the S3 bucket <bucket B>." (fixed text; role ARN and bucket name come from the request), and no object under '<id>/' in bucket B.
    - the same call against bucket A -> accepted, Status in (STARTING, IN_PROGRESS, COMPLETE), and DescribeExportTasks(ExportTaskIdentifier) reports the same.
  Actual (emulator): no verdict — the check is killed at the 60 s per-check cap while still building its prerequisites (two buckets, a KMS key, a DB snapshot waited to available, the export role), so no status, code or message was produced for either call.

Related open issues covering the same stalling chain for OTHER checks (they do not carry this check's replay key): 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md, 20261207T122752Z-rds-s3-the-rds-snapshot-export-to-s3--r2.md.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Create two S3 buckets (A and B) and a KMS symmetric key; create a DB snapshot and wait for it to become available; create an export role whose S3 grants name only bucket A by ARN.
3. Call rds StartExportTask with S3BucketName=B, IamRoleArn=<the A-scoped role>, KmsKeyId=<key>, SourceArn=<snapshot arn>. AWS refuses with IamRoleMissingPermissions and the message "The IAM role <role arn> isn't authorized to call s3:GetBucketLocation on the S3 bucket B." and writes nothing under '<ExportTaskIdentifier>/' in B.
4. Call the same StartExportTask with S3BucketName=A: AWS accepts it and DescribeExportTasks reports STARTING/IN_PROGRESS/COMPLETE.
5. Against the emulator, step 2 does not complete within the check budget, so the check is killed at 60 s with no verdict.
6. Re-replay rds__s3.rds-export-task-wrong-bucket-negative; it must pass before closing.
