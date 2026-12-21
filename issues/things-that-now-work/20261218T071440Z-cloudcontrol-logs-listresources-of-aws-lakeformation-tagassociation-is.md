Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected
Issue-Key: cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected|run#10|AssertionError|assert refused == expected, f"expected {expected!r}, ListResources answered {refused!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6

# cloudcontrol__logs: ListResources of AWS::LakeFormation::TagAssociation is refused with TypeNotFoundException (404) instead of InvalidRequestException naming the missing ResourceModel Resource key

> _Note: this issue was identified against the code base at commit `c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
REOPENS 20261217T020047Z-cloudcontrol-six-net-new-causes-unsupportedactionexception-is-never.md: its fix left the call refused. That issue's Cause 3 was "resource types that exist in AWS's registry are absent from the emulator's registry", observed as TypeNotFoundException "The type '<TypeName>' cannot be found." on ListResources/CreateResource, and it carries the replay key cloudcontrol|ListResources|TypeNotFoundException. It is marked fixed, yet ListResources on AWS::LakeFormation::TagAssociation is still refused with exactly that error.

ONE root cause.

Cause 1 of 1: ListResources for AWS::LakeFormation::TagAssociation is refused as an unknown type instead of being refused for the missing ResourceModel its list handler requires.
AWS: AWS::LakeFormation::TagAssociation is a registered public resource type. Its list handler is parameterised — it enumerates tag associations of one Resource — so a ListResources request that carries no ResourceModel is refused on the request's merits, not on the type's existence. The refusal is InvalidRequestException (Smithy: com.amazonaws.cloudcontrol#InvalidRequestException is a modeled error of ListResources, errorKind client, @httpError 400) with Message "Missing or invalid ResourceModel property in AWS::LakeFormation::TagAssociation list handler request input.Required property:  (#: required key [Resource] not found)". The fixed text is "Missing or invalid ResourceModel property in " + " list handler request input.Required property:  (#: required key [" + "] not found)"; the only variable parts are the TypeName copied verbatim from the request and the name of the required property taken from the type's list-handler schema (here Resource).
Emulator: the call is refused with TypeNotFoundException "The type 'AWS::LakeFormation::TagAssociation' cannot be found." (Smithy: com.amazonaws.cloudcontrol#TypeNotFoundException, errorKind client, @httpError 404) — a different error class, a different status, and a message about the type rather than the request. The positive control in the same check passes: ListResources for AWS::Logs::LogGroup enumerates the account's log group, so the ListResources path itself works.
Why: a caller is told a resource type AWS supports does not exist, so any inventory, drift or cleanup workflow that enumerates LakeFormation tag associations cannot run at all and a caller debugging the call is sent to look for a typo in a type name that is correct. A client that branches on InvalidRequestException to retry with a ResourceModel never takes that branch, and one that treats TypeNotFoundException as permanent gives up on a call that would succeed once the ResourceModel is supplied. The HTTP status also diverges (404 instead of 400), so SDK retry/classification behaviour differs.
Fix: the Cloud Control type-registry seed, which must carry AWS::LakeFormation::TagAssociation with its list handler and that handler's required ResourceModel schema, plus the ListResources request validation that refuses a missing or invalid ResourceModel before type dispatch answers.
Traces: cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected.

Open issues that do NOT cover this and are named for context, not as coverage: 20261217T020047Z-cloudcontrol-logs-four-net-new-causes-unsupported-list.md lists this same check among its trace ids, but its replay key for the check is the earlier _error_of assertion ("the call was expected to be refused but answered ... HTTPStatusCode 200") and its Cause 1 states AWS answers UnsupportedActionException "Resource type AWS::LakeFormation::TagAssociation does not support LIST action" — the emulator no longer answers 200, and the check's own requirement is the InvalidRequestException/ResourceModel refusal above, which that cause's wording would not satisfy. 20261216T225108Z-cloudcontrol-glue-iam-lakeformation-cloud-control-listresources-for-aws-lakeformation-principalpermissions-answers.md covers the sibling type AWS::LakeFormation::PrincipalPermissions answering an empty list, a different type and a different observed behaviour. 20261216T194152Z-cloudcontrolapi-an-unregistered-resource-type-is-not-refused.md covers the mirror image (an UNREGISTERED type that must be refused with TypeNotFoundException).

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1). The log group name below is a per-run fill-in of the template; the type name is the request's own value.

cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected [mismatch]:
  AssertionError: expected ('InvalidRequestException', 'Missing or invalid ResourceModel property in AWS::LakeFormation::TagAssociation list handler request input.Required property:  (#: required key [Resource] not found)'), ListResources answered ('TypeNotFoundException', "The type 'AWS::LakeFormation::TagAssociation' cannot be found.")
  raised at check_cloudcontrol__logs_cloudcontrol_list_of_lakeformation_tag_associations_without_resource_model_rejected.py line 72, `assert refused == expected`.

The positive control immediately before it succeeded: cc.list_resources(TypeName="AWS::Logs::LogGroup") paged through ResourceDescriptions and found the log group the check had just created through the native logs API, so the failure is specific to the LakeFormation type, not to ListResources.

Model citations (services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json): ListResources declares both InvalidRequestException (client, @httpError 400) and TypeNotFoundException (client, @httpError 404) among its errors, and its ResourceModel input member targets Properties (length 1..262144, sensitive) — i.e. the model provides exactly the member whose absence AWS reports here.

## Steps to Reproduce
Boot the emulator. cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), logs = boto3.client("logs", endpoint_url=<emulator>).

1. logs.create_log_group(logGroupName="<group>", tags={"sim2real": "<group>"}).
2. Positive control: page cc.list_resources(TypeName="AWS::Logs::LogGroup") following NextToken — "<group>" must appear among the Identifiers. (This passes today.)
3. cc.list_resources(TypeName="AWS::LakeFormation::TagAssociation") with no ResourceModel.
   Expected: ClientError with Error.Code "InvalidRequestException" at HTTP 400 and Error.Message "Missing or invalid ResourceModel property in AWS::LakeFormation::TagAssociation list handler request input.Required property:  (#: required key [Resource] not found)".
   Observed: ClientError with Error.Code "TypeNotFoundException" and Error.Message "The type 'AWS::LakeFormation::TagAssociation' cannot be found."
4. Cleanup: logs.delete_log_group(logGroupName="<group>").
