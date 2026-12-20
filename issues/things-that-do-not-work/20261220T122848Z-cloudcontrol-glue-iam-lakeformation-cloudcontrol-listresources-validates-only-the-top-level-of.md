Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected
Issue-Key: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, the call answered {answer!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: 5dec78e22d76f9a913b8238707777eb05d9100d8

# cloudcontrol: ListResources validates only the top level of ResourceModel — a list-handler model missing a nested required property is answered with an empty 200 instead of InvalidRequestException

> _Note: this issue was identified against the code base at commit `5dec78e22d76f9a913b8238707777eb05d9100d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
One cause.

Attribution note: the suite lists this check under the combined heading `cloudcontrol__glue__iam__lakeformation`, which is the service token carried here. get_bootstrap_status() reports no pending bootstraps; the diverging response is produced by the Cloud Control API (ListResources).

Cause 1 of 1: Cloud Control ListResources checks only that the top-level required property of a type's list-handler model is present. A ResourceModel that supplies it but omits a property required deeper in the schema is accepted and answered with an empty result set, where AWS refuses it.

AWS: Smithy com.amazonaws.cloudcontrol#ListResources takes required TypeName and an optional ResourceModel (target Properties, a JSON document, @length 1-262144) and models InvalidRequestException with httpError 400. For a type whose list handler declares required properties, AWS validates the supplied ResourceModel against that handler's schema before listing anything and refuses an incomplete model with InvalidRequestException. For AWS::LakeFormation::PrincipalPermissions the list handler requires `Resource`, and `Resource/Database` in turn requires `Name`; the refusal message is "Missing or invalid ResourceModel property in <TypeName> list handler request input.Required property:  (#<json-pointer>: required key [<member>] not found)". Its fixed text is "Missing or invalid ResourceModel property in ", " list handler request input.Required property:  (#", ": required key [", "] not found)"; the variable parts are the TypeName from the request, the JSON pointer to the object that is incomplete, and the name of the missing key — here "#/Resource/Database" and "Name". Validation is schema-driven, so it is not limited to the root object: the same message form with pointer "#" and key "Resource" is what an entirely absent ResourceModel earns. Recorded behavior only for the exact wording; the requirement that nested required keys are enforced is the list handler's schema.

Emulator: the root-level case is handled correctly — ListResources with no ResourceModel at all is refused InvalidRequestException with "Missing or invalid ResourceModel property in AWS::LakeFormation::PrincipalPermissions list handler request input.Required property:  (#: required key [Resource] not found)". But ListResources with ResourceModel {"Resource": {"Database": {"CatalogId": "<account>"}}} — Database present, its required Name absent — is answered HTTP 200 with {"TypeName": "AWS::LakeFormation::PrincipalPermissions", "ResourceDescriptions": []} and no NextToken.

Why: a client that builds the list model programmatically and drops a nested key receives an authoritative-looking empty list rather than a refusal. "No principal holds a grant on this database" and "your request was malformed" are indistinguishable, so an authorization audit, a permission-reconciler or a drift detector reads the absence of grants as fact and can revoke or skip remediation on the strength of a request AWS never would have run. The same silent-empty answer also hides client bugs that AWS surfaces immediately at 400.

Fix: the ResourceModel validation in Cloud Control's ListResources handler — it must validate the supplied document against the type's list-handler schema recursively, reporting the first missing required key with its JSON pointer in the modeled InvalidRequestException, rather than checking only the schema's root required list.

Traces: cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1: 757/1018 passed.

[mismatch] cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected
check line 93: got = _refusal(lambda: cc.list_resources(TypeName=_TYPE, ResourceModel=json.dumps({"Resource": {"Database": {"CatalogId": ctx.account}}})))
  AssertionError: expected a refusal, the call answered {'TypeName': 'AWS::LakeFormation::PrincipalPermissions', 'ResourceDescriptions': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}

Expected (AWS): HTTP 400, Code 'InvalidRequestException', Message 'Missing or invalid ResourceModel property in AWS::LakeFormation::PrincipalPermissions list handler request input.Required property:  (#/Resource/Database: required key [Name] not found)'.
Actual (emulator): HTTP 200, body {"TypeName": "AWS::LakeFormation::PrincipalPermissions", "ResourceDescriptions": []}, no error.

The root-level variant immediately before it passes: ListResources(TypeName=AWS::LakeFormation::PrincipalPermissions) with no ResourceModel is refused InvalidRequestException 'Missing or invalid ResourceModel property in AWS::LakeFormation::PrincipalPermissions list handler request input.Required property:  (#: required key [Resource] not found)'. So presence checking exists but stops at the schema root.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 behavioral suite.
2. Run check cloudcontrol__glue__iam__lakeformation.cloudcontrol-list-principal-permissions-without-handler-model-rejected, or by hand:
   a. cloudcontrol ListResources with TypeName="AWS::LakeFormation::PrincipalPermissions" and no ResourceModel — observe the correct 400 InvalidRequestException naming required key [Resource] at pointer '#'.
   b. cloudcontrol ListResources with TypeName="AWS::LakeFormation::PrincipalPermissions" and ResourceModel='{"Resource": {"Database": {"CatalogId": "<account-id>"}}}' (Database present, Name omitted).
3. Observe HTTP 200 with an empty ResourceDescriptions list; expected HTTP 400 InvalidRequestException with message 'Missing or invalid ResourceModel property in AWS::LakeFormation::PrincipalPermissions list handler request input.Required property:  (#/Resource/Database: required key [Name] not found)'.
