Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.deleted-appliance-stays-readable-as-deleted
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.deleted-appliance-stays-readable-as-deleted|run#24|AssertionError|assert got == ("ConflictException",
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: f64af79e3b69eb2334fd8d09bc710ff2efaf72a8

# backup-external UpdateAppliance on a DELETED appliance returns a generic ConflictException message instead of AWS's "Cannot update appliance <id>: appliance is in state DELETED; must be AVAILABLE."

> _Note: this issue was identified against the code base at commit `f64af79e3b69eb2334fd8d09bc710ff2efaf72a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAppliance

## Description
One net-new root cause in backup-external, grounded in the behavioral check listed below. The two already-filed/owned clusters for this service (20261216T194918Z-backup-external-createappliance-... and 20261217T051028Z-backup-external-validationexception-messages-...) cover CreateAppliance and ValidationException wording; neither covers the ConflictException raised by UpdateAppliance against an already-deleted appliance, so this is filed separately.

Cause 1 of 1: UpdateAppliance's state-conflict refusal is worded as a generic "request conflicts with the current state" sentence keyed on the appliance ARN, not as AWS's operation-specific sentence keyed on the appliance id.

AWS: Smithy: UpdateAppliance (PATCH /appliances/appliance/{ApplianceArn}) models ConflictException with httpError 409 among its errors; the model does not prescribe message text, so the required text is recorded behavior only. The recording shows AWS refusing an UpdateAppliance against an appliance whose ApplianceManagementStatus is DELETED with HTTP 409, error code ConflictException, and the message template:
  "Cannot update appliance {applianceId}: appliance is in state {state}; must be AVAILABLE."
Fixed text: "Cannot update appliance ", ": appliance is in state ", "; must be AVAILABLE.". Variable parts: {applianceId} is the 36-character appliance id taken from the request's ApplianceArn (the segment after ":appliance:", NOT the whole ARN), and {state} is the appliance's current ApplianceManagementStatus from the emulator's own state (DELETED in the recorded case). The status code (409) and error code (ConflictException) already match.

Emulator: for the same call it answers ConflictException with
  "The request conflicts with the current state of the specified resource: appliance {fullArn} has an appliance management status of {state}, and an appliance can be updated only before it is deleted."
i.e. a different fixed sentence, the FULL ARN where AWS uses only the appliance id, and a trailing clause AWS does not emit. The replay recorded the emulator's answer as ('ConflictException', 'The request conflicts with the current state of the specified resource: appliance arn:aws:backup-external:<region>:<account>:appliance:<id> has an appliance management status of DELETED, and an appliance can be updated only before it is deleted.').

Why: a client that matches on the refusal message — a retry/branching wrapper, a log-scraping runbook, or a test that asserts the documented sentence — does not recognise the emulator's refusal as the "appliance is in state X; must be AVAILABLE" condition. The emulator also leaks the full ARN into a message AWS scopes to the appliance id, so message-derived identifiers differ from AWS's. The lifecycle before the refusal (create, GetActivationCredentials, rename, delete, re-read as DELETED with DeletedAt, idempotent second delete) all behaved correctly — only this refusal's wording diverges.

Fix: the UpdateAppliance handler's state-conflict branch and the shared conflict-message helper it calls (`appliance_state_conflict`) — the message must be built per-operation from the appliance ID and current ApplianceManagementStatus, not from a shared generic template plus the full ARN. Note the same helper is used by other operations' conflict branches; those callers' wording (e.g. GetActivationCredentials, which this check also asserts as "Cannot get activation credentials for appliance {applianceId}: appliance is in state {state}.") must be checked against AWS's per-operation sentence rather than converged on one generic string.

Traces: backup-external.deleted-appliance-stays-readable-as-deleted (assertion at check line 198/1851, after the full delete lifecycle passed).

## Evidence
Check: backup-external.deleted-appliance-stays-readable-as-deleted

Expected (AWS, from the recording), on UpdateAppliance(ApplianceArn=<arn of a DELETED appliance>, ApplianceName=...):
  HTTP 409
  Code:    ConflictException
  Message: "Cannot update appliance <applianceId>: appliance is in state DELETED; must be AVAILABLE."
           (fixed text as above; <applianceId> = the 36-char id segment of the request's ApplianceArn, state = the record's ApplianceManagementStatus)

Actual (emulator):
  Code:    ConflictException
  Message: "The request conflicts with the current state of the specified resource: appliance arn:aws:backup-external:<region>:<account>:appliance:<applianceId> has an appliance management status of DELETED, and an appliance can be updated only before it is deleted."

AssertionError reported by the replay:
  renaming the deleted appliance gave ('ConflictException', 'The request conflicts with the current state of the specified resource: appliance arn:aws:backup-external:us-west-2:000000000000:appliance:<id> has an appliance management status of DELETED, and an appliance can be updated only before it is deleted.')

Source of the diverging text: services/service-com-amazonaws-backupexternal-backupexternal/src/ops/update_appliance.rs lines 176-185 (the `appliance.is_leaving()` branch calling `appliance_state_conflict(&appliance.arn, &appliance.management_status, "an appliance can be updated only before it is deleted")`).

## Steps to Reproduce
1. CreateAppliance with EnvironmentType=EC2, a valid ApplianceIamRoleArn, NodeFaultTolerance=1 and a NetworkConfiguration; note the returned ApplianceArn and its 36-char appliance id.
2. UpdateAppliance(ApplianceArn=arn, ApplianceName=<new name>) — succeeds while PENDING.
3. DeleteAppliance(ApplianceArn=arn) and poll GetAppliance until ApplianceManagementStatus == "DELETED".
4. Call UpdateAppliance(ApplianceArn=arn, ApplianceName=<another name>) again.
5. Observe the ClientError: the code is ConflictException (correct) but the Message is the generic full-ARN sentence instead of "Cannot update appliance <applianceId>: appliance is in state DELETED; must be AVAILABLE."
(Re-replay backup-external.deleted-appliance-stays-readable-as-deleted to confirm; it also asserts the GetActivationCredentials conflict sentence immediately afterwards.)
