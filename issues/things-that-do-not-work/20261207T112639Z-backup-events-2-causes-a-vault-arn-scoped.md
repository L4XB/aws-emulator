Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__events.eventbridge-rule-scoped-to-specific-backup-vault-arn backup__events.eventbridge-rule-missing-target-permission-backup-job-event-not-invoked
Issue-Key: backup__events.eventbridge-rule-scoped-to-specific-backup-vault-arn|_poll_sqs_for_target_and_leak#18|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Key: backup__events.eventbridge-rule-missing-target-permission-backup-job-event-not-invoked|_wait_for_message#8|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=remaining)
Issue-Commit: 89abd1516a7e91d7ae861203e082dded39bb89cd

# backup__events: 2 causes — a vault-ARN-scoped rule never receives the native 'Backup Job State Change' event, and the EventBridge→Lambda-target invoke-permission gate produces no delivery either way

> _Note: this issue was identified against the code base at commit `89abd1516a7e91d7ae861203e082dded39bb89cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBackupJob / PutTargets / PutEvents

## Description
This issue carries 2 net-new root causes in AWS Backup's EventBridge delivery surface. Neither failing check is marked ALREADY FILED or OWNED by the suite on this replay, so neither carries an open issue's replay key. Open issues naming neighbouring causes of the same family, which a fixer should read first but which do NOT cover these two checks on this build: 20261115T205809Z-backup-events-2-net-new-causes-a-vault.md (same two scenarios recorded at an earlier commit; its replay keys no longer bind these checks, so the suite leaves them unowned) and 20261122T064544Z-backup-events-the-failed-backup-job-state-change--r2.md (the FAILED-state-scoped sibling check, which IS owned and is excluded from this issue).

Cause 1 of 2: a real StartBackupJob publishes no native 'Backup Job State Change' event, so a rule whose pattern filters on one backup vault's ARN inside the event detail never delivers to its SQS target and the detail-level vault scoping of the rule is not observable at all.
AWS: Smithy (backup, com-amazonaws-backup-cryocontrollerusermanager): StartBackupJob PUT /backup-jobs -> 200, required BackupVaultName (pattern ^[a-zA-Z0-9\-\_]{2,50}$), ResourceArn, IamRoleArn; output BackupJobId, RecoveryPointArn, CreationDate; modeled errors InvalidParameterValueException / InvalidRequestException / LimitExceededException / MissingParameterValueException / ResourceNotFoundException (400) and ServiceUnavailableException (500). The EventBridge envelope itself is in neither service's model, so for the event it is recorded behavior only: each state transition of an accepted backup job is published on the default bus of the vault's Region with source="aws.backup", detail-type="Backup Job State Change" and a detail carrying at least backupJobId (the id StartBackupJob returned) and backupVaultArn (the ARN of the vault the job was started in). An ENABLED rule with EventPattern {"source":["aws.backup"],"detail-type":["Backup Job State Change"],"detail":{"backupVaultArn":[<target vault arn>]}} and an SQS target whose queue policy grants events.amazonaws.com sqs:SendMessage under Condition ArnEquals aws:SourceArn=<rule arn> receives the envelope of a job in that vault unchanged, and receives nothing for an otherwise identical job started in a different vault. Job ids, vault ARNs, table ARNs and timestamps are per-run values; the requirement is the envelope's fixed source and detail-type, the presence of the two detail members, and the exact-match scoping on detail.backupVaultArn.
Emulator: no envelope of either kind is ever observed. The check's shared 220 s observation window makes no progress and the runner reports '[mismatch] backup__events.eventbridge-rule-scoped-to-specific-backup-vault-arn — Error: Check timed out after 60.0s'. No AWS call is refused and no status or error code diverges; the determinable fact is that neither the positive assertion ("event for the exact target vault ARN must be delivered") nor the negative one ("event for a different vault ARN must not be delivered") is reachable, because nothing is delivered. Hypothesis (stated by neither the model nor the recording, and the first thing to measure): the publication side is missing rather than the matcher, since the sibling FAILED-state check fails the same way; a fixer should instrument whether the job transitions are emitted at all before touching pattern matching.
Why: a client that scopes a rule to one vault's ARN to drive per-vault automation (notification, compliance hand-off, downstream copy) sees the rule never fire, and cannot distinguish "no job ran" from "the event was never published"; worse, a negative test over another vault's ARN passes vacuously, so an over-broad rule would also go unnoticed.
Traces: backup__events.eventbridge-rule-scoped-to-specific-backup-vault-arn.
Fix: the backup crate's backup-job lifecycle/state-machine must emit the job's state transitions as an 'aws.backup' / 'Backup Job State Change' event (detail including backupJobId and backupVaultArn) onto the default event bus, and the EventBridge rule-match + SQS target dispatch leg must carry the matched envelope to the rule's target promptly.

Cause 2 of 2: an EventBridge rule with a Lambda target produces no observable invocation either before or after the function's invoke permission is granted, so the resource-policy gate on target invocation is unverifiable.
AWS: recorded behavior only — no Smithy member or modeled error covers target invocation. A rule matching a custom-source entry ({"source":["sim2real.backup"],"detail-type":["Backup Job State Change"],"detail":{"state":["COMPLETED"]}}) with a Lambda function target must NOT invoke the function while the function's resource policy carries no lambda:InvokeFunction grant for principal events.amazonaws.com scoped to that rule's ARN, and MUST invoke it after lambda AddPermission(StatementId=<id>, Action=lambda:InvokeFunction, Principal=events.amazonaws.com, SourceArn=<rule arn>) grants it; the invoked handler then forwards the event's detail marker onward. The marker values and names are per-run; the requirement is the two-sided outcome — no invocation without the grant, an invocation within a normal convergence window with it.
Emulator: the scenario makes no progress and is cut off: '[mismatch] backup__events.eventbridge-rule-missing-target-permission-backup-job-event-not-invoked — Error: Check timed out after 60.0s'. Nothing is refused; the positive control after AddPermission ("positive control: Lambda was not invoked even after granting the invoke permission") is never reached, so neither half of the permission gate is observed.
Why: a client cannot tell whether EventBridge honours a Lambda target's resource policy. Both failure modes are serious and both are currently invisible: an unauthorized rule that silently invokes the function is an authorization bypass, and an authorized rule that never invokes it is silent delivery loss.
Traces: backup__events.eventbridge-rule-missing-target-permission-backup-job-event-not-invoked.
Fix: the EventBridge rule-target dispatch path for Lambda targets — it must evaluate the target function's resource policy (principal events.amazonaws.com, SourceArn = the rule ARN) and invoke only when permitted, and must invoke promptly once AddPermission has granted it.

## Evidence
Suite report, '### backup__events' (53/56, 3 failed; the third failure is OWNED and excluded here):

Cause 1 — '[mismatch] backup__events.eventbridge-rule-scoped-to-specific-backup-vault-arn — Error: Check timed out after 60.0s'.
Expected (AWS, recorded): exactly one SQS message whose body is an EventBridge envelope with source=="aws.backup", detail-type=="Backup Job State Change", detail.backupJobId == the BackupJobId returned by StartBackupJob for the target vault, and detail.backupVaultArn == the vault ARN named in the rule pattern; and NO message for the job started in the other vault.
Actual (emulator): no message of either kind arrives within the 220 s shared window; the run is killed at the harness cap with no verdict. The suite's own negative branch therefore cannot be graded either.

Cause 2 — '[mismatch] backup__events.eventbridge-rule-missing-target-permission-backup-job-event-not-invoked — Error: Check timed out after 60.0s'.
Expected (AWS, recorded): first window — no marker message (the Lambda target is not invoked while its resource policy grants events.amazonaws.com nothing for that rule ARN); after lambda AddPermission(Action=lambda:InvokeFunction, Principal=events.amazonaws.com, SourceArn=<rule arn>) — a marker message whose 'marker' equals the detail.backupJobId of the latest PutEvents attempt.
Actual (emulator): no delivery is observed in either phase; the check is cut off at the harness cap before the positive control, so the gate is ungraded.

In both causes no HTTP status, error code or error message diverged — every API call was accepted; the divergence is that the asynchronous delivery AWS performs never happens inside a client's convergence window.

## Steps to Reproduce
Cause 1:
1. dynamodb.CreateTable twice (PAY_PER_REQUEST, single HASH key 'pk'), wait for ACTIVE on both (two tables, so neither on-demand job is rejected for same-resource contention).
2. backup.CreateBackupVault twice — a target vault and an 'other' vault; note both BackupVaultArn values.
3. iam.CreateRole trusting backup.amazonaws.com for sts:AssumeRole and AttachRolePolicy arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup.
4. sqs.CreateQueue; sqs.SetQueueAttributes with a Policy allowing events.amazonaws.com sqs:SendMessage on the queue ARN, Condition ArnEquals aws:SourceArn=<rule arn>.
5. events.PutRule(State=ENABLED, EventPattern={"source":["aws.backup"],"detail-type":["Backup Job State Change"],"detail":{"backupVaultArn":[<target vault arn>]}}); events.PutTargets(Rule=<r>, Targets=[{Id:"sqs-target", Arn:<queue arn>}]).
6. backup.StartBackupJob for (other vault, other table) and then for (target vault, target table) with the service role — both accepted 200.
7. sqs.ReceiveMessage in a loop (WaitTimeSeconds=10) — AWS: one envelope for the target job, none for the other. Emulator: nothing arrives; re-replay backup__events.eventbridge-rule-scoped-to-specific-backup-vault-arn.

Cause 2:
1. sqs.CreateQueue; iam.CreateRole trusting lambda.amazonaws.com with AWSLambdaBasicExecutionRole plus an inline sqs:SendMessage grant on the queue ARN.
2. lambda.CreateFunction (python3.12) whose handler forwards event['detail']['backupJobId'] to the queue; wait function_active.
3. events.PutRule(State=ENABLED, EventPattern={"source":["sim2real.backup"],"detail-type":["Backup Job State Change"],"detail":{"state":["COMPLETED"]}}); events.PutTargets(Rule=<r>, Targets=[{Id:"target-1", Arn:<function arn>}]).
4. events.PutEvents one matching entry with a fresh marker in detail.backupJobId; poll the queue — expect NO marker (no invoke permission yet).
5. lambda.AddPermission(StatementId="AllowEventBridgeInvoke", Action="lambda:InvokeFunction", Principal="events.amazonaws.com", SourceArn=<rule arn>).
6. events.PutEvents again with a fresh marker and poll — AWS: the marker arrives. Emulator: nothing arrives in either phase; re-replay backup__events.eventbridge-rule-missing-target-permission-backup-job-event-not-invoked.
