Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected
Issue-Key: backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected|run#24|AssertionError|assert no_change_set == ("InvalidParameterValueException", _missing("ChangeSetName")), (
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e543494b24092bbf572a53fc9fb061bd7ca75afa

# backup__cloudformation: StartRestoreJob's missing-required-metadata refusal uses emulator-authored CloudFormation prose instead of AWS Backup's fixed "Required metadata key(s) '<key>' are missing." sentence

> _Note: this issue was identified against the code base at commit `e543494b24092bbf572a53fc9fb061bd7ca75afa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRestoreJob

## Description
One net-new cause in the AWS Backup restore path for CloudFormation recovery points.

Cause 1 of 1: a StartRestoreJob whose Metadata map omits a key that the recovery point's resource type requires is refused with the right error class but the wrong message text.
AWS: Smithy — StartRestoreJob (PUT /restore-jobs) declares Metadata (map, @required, @sensitive) and ResourceType, and models InvalidParameterValueException (client, HTTP 400) among its errors. The model does not enumerate the per-resource-type required metadata keys, so the refusal wording is recorded behavior only: AWS Backup refuses a restore whose metadata lacks one or more required keys with HTTP 400, error code InvalidParameterValueException, and the two-sentence message "Invalid restore metadata. Required metadata key(s) '<keys>' are missing." In that template the fixed text is "Invalid restore metadata. Required metadata key(s) '" ... "' are missing."; the only variable part is <keys> — the names of the metadata keys that are absent from the request, LOWER-CASED (a restore of a CloudFormation template point sent without ChangeSetName yields 'changesetname'; sent without StackName it yields 'stackname'). The message names the missing key and nothing else — no resource type, no recovery-point ARN.
Emulator: answers HTTP 400 with code InvalidParameterValueException (both correct) but the message is "Invalid restore metadata. Change set name must be provided with restore metadata. Restore metadata validation failed for CloudFormation with recoveryPoint <recovery-point-arn>." — prose the emulator composes itself: a hand-written per-key sentence ("Change set name must be provided with restore metadata.") plus a trailing sentence naming the resource type and echoing the recovery-point ARN, none of which AWS emits for this condition. The required key is never reported in AWS's lower-cased '<key>' form.
Why: the message is the only place AWS states WHICH metadata key is missing — the code is the generic InvalidParameterValueException shared by every bad-parameter refusal. A client (or an operator script) that parses the quoted key list to tell the user what to add, or that string-matches "Required metadata key(s)", gets no match and cannot attribute the failure to a key at all; it instead sees an ARN-bearing sentence that differs on every run and so is unmatchable. A test asserting AWS's wording fails against the emulator even though the call was correctly refused.
Fix: the StartRestoreJob handler's metadata validation (the per-resource-type required-key check that today emits CloudFormation-specific prose) must, for every resource type, collect the required keys that the request's Metadata map omits and build the single InvalidParameterValueException message in AWS's fixed form with the omitted key names lower-cased, dropping the resource-type/recovery-point suffix entirely.
NOTE: open issue 20261216T195158Z-backup-4-net-new-causes-startbackupjob-window-index.md also touches StartRestoreJob, but only its recovery-point-ARN resource-type KIND classification (ERROR_3807 vs ERROR_3806); it says nothing about metadata required-key validation or its message, so it does not cover this cause.
Traces: behavioral check backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1, emulator serving, bootstrap_signal=false).

Check backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected — verdict mismatch:

  AssertionError: restore without ChangeSetName answered ('InvalidParameterValueException', 'Invalid restore metadata. Change set name must be provided with restore metadata. Restore metadata validation failed for CloudFormation with recoveryPoint arn:aws:backup:us-west-2:000000000000:recovery-point:18f2ca4b-b32c-1161-0000-000000000003.')

  expected: ('InvalidParameterValueException', "Invalid restore metadata. Required metadata key(s) 'changesetname' are missing.")
  actual:   ('InvalidParameterValueException', 'Invalid restore metadata. Change set name must be provided with restore metadata. Restore metadata validation failed for CloudFormation with recoveryPoint <arn>.')

The check's own helper states the expected template:
  def _missing(key): return f"Invalid restore metadata. Required metadata key(s) '{key.lower()}' are missing."
and it asserts the same template for the StackName-omitted call on the next line (that assertion is not reached because the ChangeSetName one fails first, so the StackName variant is covered by the same cause).

Status and error code match AWS (HTTP 400 / InvalidParameterValueException); only the message diverges. The recovery-point ARN in the emulator's text is a per-run value and is not part of any requirement — its presence in the message is itself part of the divergence.

Model evidence (services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json):
  StartRestoreJob -> PUT /restore-jobs, code 200; input RecoveryPointArn (ARN, @required), Metadata (map, @required, @sensitive), ResourceType (pattern ^[a-zA-Z0-9\-\_\.]{1,50}$), IamRoleArn, IdempotencyToken, CopySourceTagsToRestoredResource; errors InvalidParameterValueException / InvalidRequestException / MissingParameterValueException / ResourceNotFoundException (all client, HTTP 400). The required metadata keys per resource type are not modelled, so the wording above is recorded behavior only.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay behavioral check backup__cloudformation.restore-cloudformation-template-without-change-set-or-stack-name-rejected, or reproduce by hand:
   a. Create an IAM role trusted by backup.amazonaws.com, a backup vault, and a CloudFormation stack.
   b. StartBackupJob on the stack ARN into that vault; wait for COMPLETED and find the child recovery point whose ResourceType is "CloudFormation".
   c. Call StartRestoreJob with that RecoveryPointArn, ResourceType="CloudFormation", the role ARN, and Metadata={"StackName": "<new-stack-name>"} (ChangeSetName omitted).
3. Expect HTTP 400 InvalidParameterValueException with message "Invalid restore metadata. Required metadata key(s) 'changesetname' are missing."; observe HTTP 400 InvalidParameterValueException with "Invalid restore metadata. Change set name must be provided with restore metadata. Restore metadata validation failed for CloudFormation with recoveryPoint <recovery-point-arn>."
4. Repeat with Metadata={"ChangeSetName": "<name>"} (StackName omitted): expect "Invalid restore metadata. Required metadata key(s) 'stackname' are missing."
