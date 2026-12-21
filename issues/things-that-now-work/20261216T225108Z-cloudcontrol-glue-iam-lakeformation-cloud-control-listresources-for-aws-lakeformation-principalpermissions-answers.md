Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected
Issue-Key: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected|_refusal#5|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: b698fc55bfeb3f2528b88aed065372c874683937

# Cloud Control ListResources for AWS::LakeFormation::PrincipalPermissions answers an empty list instead of refusing a request with no ResourceModel

> _Note: this issue was identified against the code base at commit `b698fc55bfeb3f2528b88aed065372c874683937`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
Cause 1 of 1 — AWS: the AWS::LakeFormation::PrincipalPermissions list handler requires a ResourceModel naming the resource whose grants are to be listed, so ListResources without one — or with a ResourceModel whose Resource is incomplete — is REFUSED with HTTP 400 `InvalidRequestException`. Its message is the handler's fixed text "Missing or invalid ResourceModel property in AWS::LakeFormation::PrincipalPermissions list handler request input." followed by the schema violation, e.g. "Required property:  (#: required key [Resource] not found)" when ResourceModel is absent and "Required property:  (#/Resource/Database: required key [Name] not found)" when the Database carries no Name — the type name and the JSON-pointer/key part are the variable parts. Emulator: answers HTTP 200 with {'TypeName': 'AWS::LakeFormation::PrincipalPermissions', 'ResourceDescriptions': []}. Why: a caller that forgot the ResourceModel is told there are no grants instead of that its request was invalid, so it concludes a database has no principal permissions when it never asked about one — a silent false negative on an authorization listing. Fix: enforce the type's list-handler ResourceModel schema in the Cloud Control ListResources handler for this type. Traces: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected.

## Evidence
cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected — "expected a refusal, the call answered {'TypeName': 'AWS::LakeFormation::PrincipalPermissions', 'ResourceDescriptions': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}"; the check asserts ('InvalidRequestException', "Missing or invalid ResourceModel property in AWS::LakeFormation::PrincipalPermissions list handler request input.Required property:  (#: required key [Resource] not found)").

## Steps to Reproduce
cloudcontrol.list_resources(TypeName='AWS::LakeFormation::PrincipalPermissions') with no ResourceModel — AWS refuses with InvalidRequestException naming the missing [Resource] key; the emulator answers 200 with an empty ResourceDescriptions list. Repeat with ResourceModel='{"Resource": {"Database": {"CatalogId": "<account>"}}}' (no Name) for the second message.
