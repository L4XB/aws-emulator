Issue-Source: trace-sweep-divergence
Issue-Trace: ram-list-permissions-type-filter-values
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ram-list-permissions-type-filter-values
Issue-Shape-Id: com.amazonaws.ram#AmazonResourceSharing
Issue-Key: ram|ListPermissions|2xx->2xx|$.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-a4fc65e1"].resourceOwner
Issue-Finder-Service: com.amazonaws.ram#AmazonResourceSharing
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing
Issue-Commit: 2a30d60d1015029a72860cacc449e12a167436e6

# ram ListPermissions permission summaries carry no resourceOwner enum member

> _Note: this issue was identified against the code base at commit `2a30d60d1015029a72860cacc449e12a167436e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPermissions

## Description
1 cause.

Cause 1 of 1: the ListPermissions response projection emits every ResourceSharePermissionSummary without the resourceOwner member, so a client cannot tell a managed permission its own account owns from one shared in by another account (fixture ram-list-permissions-type-filter-values, step task#3).

AWS: Smithy com.amazonaws.ram#AmazonResourceSharing. ListPermissions output ListPermissionsResponse.permissions -> ResourceSharePermissionList of ResourceSharePermissionSummary. Smithy: ResourceSharePermissionSummary.resourceOwner targets the enum com.amazonaws.ram#ResourceOwner (values SELF, OTHER-ACCOUNTS), documented 'The owner of the permission. This can be one of the following values: SELF - The permission is owned by the current account; OTHER-ACCOUNTS - The permission is owned by another account and shared with the current account.' The member is therefore part of every projected summary, and its value is derived from state: SELF when the permission's owning account is the calling account, OTHER-ACCOUNTS when the permission is owned by another account and shared in. The recording shows a CUSTOMER_MANAGED permission created by the calling account being listed with resourceOwner 'SELF'; the permission name and ARN in the recording are generated per-run probe values and are not part of the requirement.

Emulator: answers 200 and returns the permission with arn, name, version, defaultVersion, isResourceTypeDefault, permissionType, resourceType, restrictToServiceLinkedShares, status, creationTime and lastUpdatedTime all matching, but the summary carries NO resourceOwner member at all. Replay detail: $.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-a4fc65e1"].resourceOwner: missing (expected 'SELF', got None). There is no status or error-code divergence: expected 200, actual 200.

Why: resourceOwner is the member that tells a client whether it owns a managed permission, and ownership is what decides whether the client may create a new version of it, make it the resource-type default, or only consume it. With the member absent an SDK deserializes resourceOwner as null/None, so a client enumerating permissions and branching or filtering on ownership either misclassifies permissions it created in its own account as foreign, or fails outright on the missing field. Falling back to GetPermission does not recover it: that detail projection omits resourceOwner too (open issue 20261218T020231Z-ram-resource-type-catalog-resourceowner-projection-and-mutually.md covers the GetPermission side).

Fix: the ListPermissions handler's ResourceSharePermissionSummary projection / response serializer in the ram service crate - populate resourceOwner from the stored permission record's owning account (SELF when it equals the caller's account, OTHER-ACCOUNTS otherwise), in the same place the summary's arn, name, permissionType and status are projected. The same ownership source feeds the GetPermission detail projection.

Related open issues 20261218T052922Z-ram-listpermissions-omits-resourceowner-on-every-permission-summary.md, 20261218T185615Z-ram-listpermissions-omits-resourceowner-on-permission-summaries.md and 20261219T074128Z-ram-listpermissions-response-serializer-drops-the-resourcesharepermissionsummary-resourceowner.md describe the same omission, but each carries a replay key naming a DIFFERENT per-run generated permission ARN than this run's, so none of them owns this step's replay key - replay reports this cluster with owned_by: none and the member is still absent. Because the divergence key embeds the generated ARN, this cause will keep replaying unowned until the serializer is fixed; a fixer closing it should close the three related issues with it.

Traces: ram-list-permissions-type-filter-values#task#3.

## Evidence
Cause 1 - fixture ram-list-permissions-type-filter-values, step task#3, service ram, operation ListPermissions, verdict mismatch, expected status 200 / actual status 200.
Replay detail: $.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-a4fc65e1"].resourceOwner: missing (expected 'SELF', got None).
Replay divergence_key: service=ram|ListPermissions|status=200->200|keys=$.permissions[arn="arn:aws:ram:us-west-2:000000000000:permission/sim2real-probe-ram-lp-a4fc65e1"].resourceOwner; owned_by: none; stub_path: none; affected_count 1.
The ARN embedded in that key is this run's generated probe permission and is NOT the requirement. The requirement is that every ResourceSharePermissionSummary returned in permissions[] carries resourceOwner, valued SELF for a permission owned by the calling account and OTHER-ACCOUNTS for one owned by another account and shared in.
Smithy cited: com.amazonaws.ram#AmazonResourceSharing ListPermissions (output ListPermissionsResponse, permissions -> ResourceSharePermissionList of ResourceSharePermissionSummary); ResourceSharePermissionSummary member resourceOwner -> com.amazonaws.ram#ResourceOwner, enum values SELF and OTHER-ACCOUNTS, with the ownership semantics quoted above.

## Steps to Reproduce
1. POST /createpermission to create a CUSTOMER_MANAGED managed permission in the calling account (the fixture creates one on resourceType ssm:Parameter with a valid policyTemplate).
2. POST /listpermissions, unfiltered or filtered by permissionType CUSTOMER_MANAGED, so the new permission is returned.
3. Inspect the permissions[] entry for that permission. Observed: HTTP 200 and an entry carrying arn/name/version/permissionType/resourceType/status but no resourceOwner member. Expected: the entry carries resourceOwner = 'SELF', because the calling account owns the permission.
4. Replay fixture ram-list-permissions-type-filter-values, step task#3, to confirm the fix.
