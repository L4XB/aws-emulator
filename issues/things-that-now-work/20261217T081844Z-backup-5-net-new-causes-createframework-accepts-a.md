Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup.framework-identical-controls-new-name-rejected backup.framework-tags-read-through-list-tags backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected backup.vault-notifications-index-events-kept-unlisted-event-rejected backup.vault-notifications-put-replaces-topic-and-events
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: backup.framework-identical-controls-new-name-rejected|_refusal#8|AssertionError|raise AssertionError(f"the request was accepted but should have been refused: {result!r}")
Issue-Key: backup.framework-tags-read-through-list-tags|_refusal#21|AssertionError|raise AssertionError(f"the request was accepted but should have been refused: {result!r}")
Issue-Key: backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected|run#20|AssertionError|assert got == expected, f"a 59-minute start window gave {got!r}, expected {expected!r}"
Issue-Key: backup.vault-notifications-index-events-kept-unlisted-event-rejected|run#19|AssertionError|assert message == expected, f"refusal message was {message!r}"
Issue-Key: backup.vault-notifications-put-replaces-topic-and-events|run#21|AssertionError|assert (code, message) == ("InvalidParameterValueException", "Provided SNS topic ARN is invalid"), (
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: 6992f90482b7d1e8585d3a9d9c6a644a843d1bc9

# backup: 5 net-new causes — CreateFramework accepts a duplicate-controls framework and a reserved aws: tag key, and three refusal messages are emulator-worded (StartWindowMinutes, vault-notification event set, SNSTopicArn)

> _Note: this issue was identified against the code base at commit `6992f90482b7d1e8585d3a9d9c6a644a843d1bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFramework

## Description
Five net-new causes in the backup crate's control-plane validation. Two are requests AWS refuses that the emulator accepts and persists; three are refusals whose status and class are right but whose message text is composed by the emulator rather than worded as AWS words it for that error class. All five must be closed before this issue is submitted.

Cause 1 of 5: CreateFramework accepts a second framework whose controls and control scope duplicate an existing framework's, under a new name.
AWS: Smithy — CreateFramework (POST /audit/frameworks) declares AlreadyExistsException (client, HTTP 400) whose members are Code, Message, CreatorRequestId, Arn, Type, Context. The model does not state the uniqueness rule, so the rule itself is recorded behavior only: a framework is unique by the number and scope of its controls, and a create whose FrameworkControls (including each control's ControlScope) match an existing framework's is refused with AlreadyExistsException, HTTP 400, and the message "A framework with these controls and configurations already exists in this account <account-id>. To create new framework <framework-name>, change the number or scope of the controls." The sentence pair is fixed text; its variable parts are <account-id> (the calling account) and <framework-name> (the FrameworkName of the refused request). Nothing is created: DescribeFramework on that name then answers ResourceNotFoundException "Framework <framework-name> not found in account <account-id>." A create of the same name whose control scope differs is accepted.
Emulator: answers HTTP 200 and returns FrameworkName/FrameworkArn — the duplicate framework is created and reads back, so no refusal, no Code and no Message exist at all.
Why: a client relying on controls-uniqueness gets a second framework AWS would never have created; every later ListFrameworks/DescribeFramework read, and the account's framework quota accounting, diverge from AWS, and a negative test asserting the refusal passes vacuously.
Fix: CreateFramework's validation in the backup crate's create_framework handler — compare the requested FrameworkControls and their ControlScope against the stored frameworks before minting, and build AlreadyExistsException as worded above.
Traces: backup.framework-identical-controls-new-name-rejected.

Cause 2 of 5: CreateFramework accepts FrameworkTags containing a reserved "aws:"-prefixed key.
AWS: Smithy — CreateFramework.FrameworkTags targets stringMap and declares no key pattern, so the reserved-prefix rule is recorded behavior only (AWS's tagging rules reserve the aws: prefix for AWS-assigned tags): the create is refused with InvalidParameterValueException (modeled, HTTP 400, members Code/Message/Type/Context) and the message "Invalid tags for framework <framework-name> on account <account-id>. Learn more (https://docs.aws.amazon.com/general/latest/gr/aws_tagging.html)." — fixed text apart from <framework-name> (the request's FrameworkName) and <account-id> (the calling account). Nothing is created; DescribeFramework on the name answers ResourceNotFoundException "Framework <framework-name> not found in account <account-id>."
Emulator: answers HTTP 200 and returns FrameworkName/FrameworkArn, with the aws:-prefixed tag accepted, so a reserved key enters the emulator's tag state.
Why: a client that depends on AWS protecting the aws: namespace can write a tag AWS forbids; later ListTags reads show a tag real AWS would never hold, and the refusal path is untested.
Fix: CreateFramework's validation — reject reserved tag keys before the framework is minted, answering the InvalidParameterValueException worded above.
Traces: backup.framework-tags-read-through-list-tags.

Cause 3 of 5: StartBackupJob's below-minimum StartWindowMinutes refusal carries an emulator-composed range sentence.
AWS: Smithy — StartBackupJob.StartWindowMinutes targets WindowMinutes (long); its doc states it "must be at least 60 minutes to avoid errors", and the refusal is the modeled InvalidParameterValueException at HTTP 400. AWS words this condition as the fixed two-sentence form "StartWindowMinutes parameter is below minimum value. StartWindowMinutes minimum value is: <minimum> minutes", where only <minimum> is variable (the service's minimum for that member, 60).
Emulator: answers HTTP 400 with the right code InvalidParameterValueException but the message "StartWindowMinutes must be between 60 and 52560000 minutes" — a combined range sentence AWS does not emit for a below-minimum value.
Why: a client that string-matches or surfaces AWS's below-minimum sentence (and the minimum it names) shows text AWS never produces, and cannot distinguish a below-minimum window from an above-maximum one.
Fix: the StartBackupJob handler's window validation (the shared window-minutes rejection helper) — emit the below-minimum sentence for a value under the minimum, separately from the above-maximum case.
Related, not covering: open issue 20261216T195158Z-backup-4-net-new-causes-startbackupjob-window-index.md describes this same divergence from the wire corpus and additionally notes the missing Code/Context members; it does not carry this behavioral check's replay key, so this cause is filed here with that check as its example.
Traces: backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected.

Cause 4 of 5: PutBackupVaultNotifications refuses an unselectable BackupVaultEvents value with the generic enum-constraint violation instead of Backup's event-list sentence.
AWS: Smithy — PutBackupVaultNotifications.BackupVaultEvents is @required and targets a list of the BackupVaultEvent enum; InvalidParameterValueException (HTTP 400) is modeled. AWS words this condition itself: the message is the fixed opening "Please select from the following list of notifications " followed by the selectable event names joined by ", " — the set of names is taken from the service (it grows as Backup adds events) and must include the recovery-point indexing events and exclude the value that was refused. The whole request is refused and the vault's existing subscription (topic and events) is left exactly as it was.
Emulator: answers HTTP 400 InvalidParameterValueException, but the message is the request-boundary constraint text "Value '<value>' at 'backupVaultEvents.<index>.member' failed to satisfy constraint: Member must satisfy enum value set: [BACKUP_JOB_STARTED, ...]" — a member-path-and-bracketed-set rendering AWS does not use for this operation.
Why: a client that parses or displays AWS's sentence (to show the caller which notifications are selectable) sees a different shape entirely — a member path and a bracketed list — and cannot extract the selectable names by AWS's documented wording.
Fix: PutBackupVaultNotifications' validation — classify an unknown event value in the operation's own validation and render Backup's "Please select from the following list of notifications <names>" message, instead of letting the shared enum-constraint walk serialize at the boundary.
Traces: backup.vault-notifications-index-events-kept-unlisted-event-rejected.

Cause 5 of 5: PutBackupVaultNotifications' malformed-topic refusal is re-worded.
AWS: Smithy — SNSTopicArn is @required and targets ARN with no pattern, so the wording is recorded behavior only: a malformed topic ARN is refused with InvalidParameterValueException at HTTP 400 and the wholly fixed message "Provided SNS topic ARN is invalid" (no variable parts, no trailing period).
Emulator: answers HTTP 400 InvalidParameterValueException with the message "Parameter SNSTopicArn is invalid." — the emulator's own member-naming sentence, with a trailing period.
Why: a client matching AWS's sentence does not match, and a user-facing surface shows text AWS never emits for this condition.
Fix: PutBackupVaultNotifications' validation — word the malformed-ARN refusal exactly as AWS does, rather than through the generic "Parameter <member> is invalid." template.
Traces: backup.vault-notifications-put-replaces-topic-and-events.

No open issue covers causes 1, 2, 4 or 5: the open backup entries concern BackupSearch refusal fidelity, GetBackupPlan's post-delete 200, backup__events delivery, the backup-gateway and backup-external crates, backup__ram, backup__efs and backup__kms — none touch CreateFramework or PutBackupVaultNotifications.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout; emulator serving, bootstrap_signal false, 134/162 checks passed.

Cause 1 — check backup.framework-identical-controls-new-name-rejected, verdict mismatch:
  expected: ClientError AlreadyExistsException, Message 'A framework with these controls and configurations already exists in this account <account>. To create new framework <name>_copy, change the number or scope of the controls.'
  actual:   HTTP 200 {'FrameworkName': '<name>_copy', 'FrameworkArn': 'arn:aws:backup:<region>:<account>:framework:<name>_copy-<uuid>'}
  harness: "AssertionError: the request was accepted but should have been refused: {... 'HTTPStatusCode': 200 ...}"

Cause 2 — check backup.framework-tags-read-through-list-tags, verdict mismatch:
  request: CreateFramework FrameworkTags={'sim2real': <check>, 'aws:team': 'ledger'}
  expected: InvalidParameterValueException, Message 'Invalid tags for framework <name>_r on account <account>. Learn more (https://docs.aws.amazon.com/general/latest/gr/aws_tagging.html).'
  actual:   HTTP 200 {'FrameworkName': '<name>_r', 'FrameworkArn': 'arn:aws:backup:<region>:<account>:framework:<name>_r-<uuid>'}

Cause 3 — check backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected, verdict mismatch:
  "a 59-minute start window gave ('InvalidParameterValueException', 'StartWindowMinutes must be between 60 and 52560000 minutes'), expected ('InvalidParameterValueException', 'StartWindowMinutes parameter is below minimum value. StartWindowMinutes minimum value is: 60 minutes')"

Cause 4 — check backup.vault-notifications-index-events-kept-unlisted-event-rejected, verdict mismatch:
  request: PutBackupVaultNotifications BackupVaultEvents=['BACKUP_JOB_STARTED', 'RECOVERY_POINT_INDEX_STARTED']
  expected message shape: 'Please select from the following list of notifications <EVENT>, <EVENT>, ...'
  actual message: "Value 'RECOVERY_POINT_INDEX_STARTED' at 'backupVaultEvents.2.member' failed to satisfy constraint: Member must satisfy enum value set: [BACKUP_JOB_STARTED, BACKUP_JOB_COMPLETED, ... ACCESS_POINT_DISASSOCIATED]"

Cause 5 — check backup.vault-notifications-put-replaces-topic-and-events, verdict mismatch:
  "a malformed topic ARN was refused with 'InvalidParameterValueException': 'Parameter SNSTopicArn is invalid.'" expected ('InvalidParameterValueException', 'Provided SNS topic ARN is invalid')

Model evidence (services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json):
  CreateFramework -> POST /audit/frameworks; FrameworkName @required (length 1-256, pattern ^[a-zA-Z][_a-zA-Z0-9]*$), FrameworkControls @required, FrameworkTags -> stringMap; errors AlreadyExistsException, InvalidParameterValueException, LimitExceededException, MissingParameterValueException (all client, HTTP 400).
  AlreadyExistsException members: Code, Message, CreatorRequestId, Arn, Type, Context. InvalidParameterValueException members: Code, Message, Type, Context.
  PutBackupVaultNotifications -> PUT /backup-vaults/{BackupVaultName}/notification-configuration; SNSTopicArn @required (ARN), BackupVaultEvents @required (list of BackupVaultEvent enum, 37 values ending ACCESS_POINT_DISASSOCIATED).
  StartBackupJob -> PUT /backup-jobs; StartWindowMinutes/CompleteWindowMinutes -> WindowMinutes (long).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite simparity-behavioral-aws-v1.
3. Cause 1: check backup.framework-identical-controls-new-name-rejected — CreateFramework a framework, then CreateFramework under a new name with byte-identical FrameworkControls (same ControlName, ControlInputParameters and ControlScope). Expect HTTP 400 AlreadyExistsException 'A framework with these controls and configurations already exists in this account <account>. To create new framework <new-name>, change the number or scope of the controls.' and DescribeFramework(<new-name>) refusing ResourceNotFoundException; observe HTTP 200 and a created framework.
4. Cause 2: check backup.framework-tags-read-through-list-tags — CreateFramework with FrameworkTags holding an 'aws:'-prefixed key. Expect HTTP 400 InvalidParameterValueException 'Invalid tags for framework <name> on account <account>. Learn more (https://docs.aws.amazon.com/general/latest/gr/aws_tagging.html).'; observe HTTP 200 and a created framework carrying the reserved tag.
5. Cause 3: check backup.start-backup-job-window-lifecycle-and-tag-bounds-rejected — StartBackupJob with StartWindowMinutes=59. Expect message 'StartWindowMinutes parameter is below minimum value. StartWindowMinutes minimum value is: 60 minutes'; observe 'StartWindowMinutes must be between 60 and 52560000 minutes'.
6. Cause 4: check backup.vault-notifications-index-events-kept-unlisted-event-rejected — PutBackupVaultNotifications on an existing vault with BackupVaultEvents=['BACKUP_JOB_STARTED','RECOVERY_POINT_INDEX_STARTED']. Expect HTTP 400 InvalidParameterValueException 'Please select from the following list of notifications <selectable names joined by ", ">'; observe the boundary enum-constraint message naming 'backupVaultEvents.2.member'.
7. Cause 5: check backup.vault-notifications-put-replaces-topic-and-events — PutBackupVaultNotifications with a malformed SNSTopicArn. Expect 'Provided SNS topic ARN is invalid'; observe 'Parameter SNSTopicArn is invalid.'
