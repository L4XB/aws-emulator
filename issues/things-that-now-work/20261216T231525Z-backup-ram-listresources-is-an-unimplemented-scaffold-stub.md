Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__ram.air-gapped-vault-shares-through-ram-with-its-compliance-lock backup__ram.ram-list-resources-unknown-backup-resource-type-rejected backup__ram.backup-vault-share-last-vault-permission-removal-rejected
Issue-Key: backup__ram|ListResources|NotImplemented
Issue-Key: backup__ram.backup-vault-share-last-vault-permission-removal-rejected|run#12|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# backup__ram: ListResources is an unimplemented scaffold stub, and the last-permission disassociate refusal omits AWS's "default permission" wording

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
Two root causes exercised by the backup/RAM cross-service checks.

Cause 1 of 2: RAM ListResources answers NotImplemented.
AWS: Smithy: ListResources is bound to the RAM service as POST /listresources with HTTP 200, input ListResourcesRequest (required resourceOwner, optional principal/resourceType/resourceArns/resourceShareArns/nextToken/maxResults 1..500/resourceRegionScope), output ListResourcesResponse {resources, nextToken}, @paginated on nextToken/maxResults, and modeled errors InvalidNextTokenException, InvalidParameterException, InvalidResourceTypeException, MalformedArnException, UnknownResourceException (all 400) plus the 500/503 server errors. In particular, an unknown resourceType is refused 400 InvalidResourceTypeException, not a 501.
Emulator: every call is refused with error code NotImplemented and the message "operation ListResources is scaffolded but not implemented in this emulator" — the handler is an unimplemented scaffold stub.
Why: no client can enumerate the resources in a resource share at all, so the whole share-inventory read path (and every resource-type validation that rides on it) is dead; nothing resolved by the emulator's own stub-filing pass covers it (there is no open ram ListResources stub issue).
Fix: implement the ListResources handler in the RAM crate (resource enumeration over share state, resourceOwner/resourceType/resourceArns/resourceShareArns filtering, nextToken paging, and the InvalidResourceTypeException refusal for an unknown resourceType).
Traces: backup__ram.air-gapped-vault-shares-through-ram-with-its-compliance-lock, backup__ram.ram-list-resources-unknown-backup-resource-type-rejected.

Cause 2 of 2: the DisassociateResourceSharePermission refusal for the last permission of a resource type omits AWS's "default permission" wording.
AWS: Smithy: DisassociateResourceSharePermission errors include InvalidParameterException (400). Recorded behavior: detaching the AWS-managed permission a share's resources still depend on is refused HTTP 400 InvalidParameterException with "The default permission <permissionArn> cannot be disassociated because it is the last permission being used by resources of type <resourceType> in the share." — fixed text, with <permissionArn> taken from the request and <resourceType> from the resource type still using it in the share.
Emulator: the status and code are right, but the message opens "The permission <permissionArn> cannot be disassociated because ..." — it drops the word "default" from AWS's fixed text.
Why: a client matching RAM's refusal sentence (or an operator reading it) does not see AWS's wording, and the message no longer says the blocking permission is the share's DEFAULT permission for that type, which is the part that tells the caller what to do next.
Fix: the DisassociateResourceSharePermission handler's last-permission guard message.
Traces: backup__ram.backup-vault-share-last-vault-permission-removal-rejected.

## Evidence
Cause 1 — botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListResources operation: operation ListResources is scaffolded but not implemented in this emulator. Expected a 200 ListResourcesResponse (and, for an unknown resourceType, a 400 InvalidResourceTypeException).
Cause 2 — AssertionError: detaching the vault's permission was answered ('InvalidParameterException', 'The permission arn:aws:ram::aws:permission/AWSRAMPermissionBackupVaultReadOnly cannot be disassociated because it is the last permission being used by resources of type backup:BackupVault in the share.'); expected ('InvalidParameterException', 'The default permission <permissionArn> cannot be disassociated because it is the last permission being used by resources of type backup:BackupVault in the share.').

## Steps to Reproduce
1. Cause 1: ram.list_resources(resourceOwner='SELF', resourceShareArns=[<share arn>]) — and ram.list_resources(resourceOwner='SELF', resourceType=<an unknown backup resource type>) for the refusal path.
2. Cause 2: create a logically air-gapped backup vault, share it with ram.create_resource_share(resourceArns=[<vaultArn>]), attach a second managed permission with ram.associate_resource_share_permission(..., permissionArn=<AWSRAMDefaultPermissionSubnet>, replace=True), then ram.disassociate_resource_share_permission(resourceShareArn=<share>, permissionArn=<arn:...:ram::aws:permission/AWSRAMPermissionBackupVaultReadOnly>) and read Error.Code/Error.Message.
Re-replay every check id in trace_ids.
