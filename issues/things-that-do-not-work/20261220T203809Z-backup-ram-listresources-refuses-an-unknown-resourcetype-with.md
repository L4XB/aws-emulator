Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__ram.ram-list-resources-unknown-backup-resource-type-rejected
Issue-Key: backup__ram.ram-list-resources-unknown-backup-resource-type-rejected|run#9|AssertionError|assert got == ("InvalidParameterException", f"Invalid resource type: {bogus}"), (
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 67584d23ccbaf776d4479880791ef9cc09c98009

# backup__ram: ListResources refuses an unknown resourceType with InvalidResourceTypeException and emulator-authored prose instead of AWS's InvalidParameterException 'Invalid resource type: <type>'

> _Note: this issue was identified against the code base at commit `67584d23ccbaf776d4479880791ef9cc09c98009`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
One net-new root cause, surfaced now that RAM ListResources is no longer a scaffold stub (the positive path of this check — listing the shared air-gapped vault with resourceType='backup:BackupVault' — succeeds; only the refusal path diverges).

Cause 1 of 1: RAM ListResources classifies an unrecognised resourceType filter as InvalidResourceTypeException and words the message itself, where AWS refuses with InvalidParameterException and the fixed sentence 'Invalid resource type: <resourceType>'.
AWS: Smithy ListResources (POST /listresources, HTTP 200) takes resourceType as a free String filter and models both InvalidParameterException (awsQueryError InvalidParameter, httpError 400) and InvalidResourceTypeException (awsQueryError InvalidResourceType.Unknown, httpError 400); the model does not say which one guards an unknown filter value. Recorded behavior: a resourceType naming a 'service:Resource' pair RAM does not publish as shareable (here a Backup resource type that does not exist) is refused HTTP 400 with Error.Code 'InvalidParameterException' and Error.Message 'Invalid resource type: <resourceType>' — the fixed text is 'Invalid resource type: ' and the only variable part is the resourceType value echoed verbatim from the request. No value from a single run (no ARN, share id, account or region) belongs in that message.
Emulator: the same request is refused with Error.Code 'InvalidResourceTypeException' and the message "resourceType '<resourceType>' is not a resource type that this service can share; ListResourceTypes reports the resource types it can" — a different error shape plus emulator-authored prose (the value is quoted, and the trailing 'ListResourceTypes reports the resource types it can' clause is not AWS text).
Why: a client branches on Error.Code to tell a bad filter value from the other 400 classes RAM can raise on this operation; it catches RAM's InvalidParameterException (the code AWS actually sends here) and that catch never fires, so the handler falls through to a generic error path or retries. An operator or test matching RAM's documented sentence sees a message AWS never produces.
Fix: ListResources' resourceType filter validation in the RAM crate's handler — raise the operation's InvalidParameterException with AWS's 'Invalid resource type: <resourceType>' sentence instead of InvalidResourceTypeException with the hand-written explanation.
Traces: backup__ram.ram-list-resources-unknown-backup-resource-type-rejected.

Relation to already-filed work: open issue '20261216T231525Z-backup-ram-listresources-is-an-unimplemented-scaffold-stub.md' (which owns the other failing backup__ram check) predicted in its cause 1 that an unknown resourceType should be refused with InvalidResourceTypeException — the recording shows that prediction is wrong, and this issue carries the recorded code and wording. The fixed issue '20261219T195849Z-ram-ssm-listresources-is-an-unimplemented-scaffold-stub.md' stood the operation up; its fix is not being reopened here (the success path answers correctly and AWS also refuses this request) — only the refusal's code and message diverge. Open issues '20261218T020231Z-ram-refusal-error-codes-and-messages-diverge-from.md' and '20261218T020231Z-ram-resource-type-catalog-resourceowner-projection-and-mutually.md' cover other RAM operations' refusal wording and the ListResourceTypes catalog; neither carries this check or this operation.

## Evidence
backup__ram.ram-list-resources-unknown-backup-resource-type-rejected (mismatch):
AssertionError: filtering by backup:RecoveryPointVault was answered ('InvalidResourceTypeException', "resourceType 'backup:RecoveryPointVault' is not a resource type that this service can share; ListResourceTypes reports the resource types it can")
Expected (code, message) == ('InvalidParameterException', 'Invalid resource type: <resourceType>') — fixed text 'Invalid resource type: ' followed by the resourceType exactly as supplied in the request; the check's run supplied 'backup:RecoveryPointVault'.
The control immediately before it passes: list_resources(resourceOwner='SELF', resourceType='backup:BackupVault', resourceShareArns=[<share>]) returns exactly the shared air-gapped vault with type 'backup:BackupVault', so the divergence is confined to the unknown-resource-type refusal, not to the listing itself.

## Steps to Reproduce
1. Create a logically air-gapped backup vault (backup.create_logically_air_gapped_backup_vault) and wait for VaultState AVAILABLE.
2. Share it: ram.create_resource_share(resourceArns=[<vaultArn>], allowExternalPrincipals=False); wait for the resource association to reach ASSOCIATED.
3. Control: ram.list_resources(resourceOwner='SELF', resourceType='backup:BackupVault', resourceShareArns=[<shareArn>]) -> 200 listing the vault (passes today).
4. ram.list_resources(resourceOwner='SELF', resourceType='backup:RecoveryPointVault', resourceShareArns=[<shareArn>]) and read Error.Code / Error.Message -> emulator answers 400 InvalidResourceTypeException "resourceType '<type>' is not a resource type that this service can share; ListResourceTypes reports the resource types it can" instead of 400 InvalidParameterException 'Invalid resource type: <type>'.
