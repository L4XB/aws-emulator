Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected
Issue-Key: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected|run#27|AssertionError|assert listed == set(held), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 5db253167561c46acd3cbe5622864d02cbec5197

# cloudcontrol__glue__iam__lakeformation: ListResources on AWS::LakeFormation::PrincipalPermissions with a valid Resource model lists no grants, though Lake Formation holds them

> _Note: this issue was identified against the code base at commit `5db253167561c46acd3cbe5622864d02cbec5197`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
Cause 1 of 1: Cloud Control's LIST handler for AWS::LakeFormation::PrincipalPermissions never projects the grants Lake Formation actually holds — with a well-formed ResourceModel it answers an empty page.

AWS: recorded behavior only — the Cloud Control Smithy model (com.amazonaws.cloudcontrol#CloudApiService) types ListResources' ResourceDescriptions as opaque per-type JSON and says nothing about any one type's contents, so the recording is the requirement. The recording shows that once a principal holds a Lake Formation permission on a database, ListResources(TypeName="AWS::LakeFormation::PrincipalPermissions", ResourceModel={"Resource": {"Database": {"CatalogId": <account>, "Name": <database>}}}) returns one ResourceDescription per held grant, each with Properties carrying a ResourceIdentifier naming that same Database and a PrincipalIdentifier whose DataLakePrincipalIdentifier is the grantee — i.e. the set of principals Cloud Control lists equals the set lakeformation.ListPermissions reports for the same Resource, and a grant revoked through RevokePermissions disappears from the Cloud Control listing. HTTP status is 200 on both sides; the divergence is wholly in the body.

Emulator: answers 200 with ResourceDescriptions == [] and no NextToken while Lake Formation's own ListPermissions reports 2 principals on the very same database (the role the check granted CREATE_TABLE to, plus the catalog's own principal). The two front-door refusals this check asserts first (no ResourceModel at all, and a Database model lacking Name) are now produced correctly, so only the listing itself is wrong. This is the residual of the fixed issue 20261216T225108Z-cloudcontrol-glue-iam-lakeformation-cloud-control-listresources-for-aws-lakeformation-principalpermissions-answers.md, whose fix added the refusals but left the handler reading nothing; the open issue 20261220T122848Z-cloudcontrol-glue-iam-lakeformation-cloudcontrol-listresources-validates-only-the-top-level-of.md covers only nested model VALIDATION and does not cover this empty result.

Why: Cloud Control is the uniform resource API — a caller that enumerates Lake Formation grants through it (drift detection, policy audits, IaC reconciliation) is told the database has no grants at all, so a permission that exists is reported as absent and a revoke is indistinguishable from the steady state.

Fix: the AWS::LakeFormation::PrincipalPermissions list handler in the Cloud Control provider — it must resolve grants out of the Lake Formation store for the Resource named in ResourceModel instead of returning an empty page, and project each grant's ResourceIdentifier/PrincipalIdentifier properties.

Traces: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected.

## Evidence
Check cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected, assertion at line 137 (assert listed == set(held)):

  AssertionError: Cloud Control lists 0 principals on the database, Lake Formation 2; the role listed by Cloud Control: False

The earlier assertions in the same check passed, which pins the divergence: ListResources with NO ResourceModel is correctly refused InvalidRequestException "Missing or invalid ResourceModel property in AWS::LakeFormation::PrincipalPermissions list handler request input.Required property:  (#: required key [Resource] not found)", a Database model lacking Name is correctly refused with the "(#/Resource/Database: required key [Name] not found)" variant, and the listing on a not-yet-created database correctly answers ([], None). Only the populated listing is empty.

## Steps to Reproduce
1. Boot the emulator and replay cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected.
2. Minimal repro: create an IAM role trusted for glue.amazonaws.com; glue.create_database(DatabaseInput={'Name': <db>}); lakeformation.grant_permissions(Principal={'DataLakePrincipalIdentifier': <role arn>}, Resource={'Database': {'CatalogId': <account>, 'Name': <db>}}, Permissions=['CREATE_TABLE']).
3. Confirm lakeformation.list_permissions(Resource={'Database': {...}}) reports the grant.
4. Call cloudcontrol.list_resources(TypeName='AWS::LakeFormation::PrincipalPermissions', ResourceModel=json.dumps({'Resource': {'Database': {'CatalogId': <account>, 'Name': <db>}}})) — AWS returns one ResourceDescription per held grant; the emulator returns ResourceDescriptions == [].
