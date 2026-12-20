Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected cloudcontrol__logs.cloudcontrol-patch-of-lakeformation-principal-permissions-rejected-while-log-group-patch-applies cloudcontrol__logs.cloudcontrol-log-stream-without-name-gets-generated-name cloudcontrol__logs.get-resource-log-group-arn-identifier-rejected
Issue-Key: cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected|_error_of#8|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answered!r}")
Issue-Key: cloudcontrol__logs.cloudcontrol-patch-of-lakeformation-principal-permissions-rejected-while-log-group-patch-applies|run#14|AssertionError|assert refused == expected, f"expected {expected!r}, the patch was answered {refused!r}"
Issue-Key: cloudcontrol__logs|CreateResource|InvalidRequestException
Issue-Key: cloudcontrol__logs.get-resource-log-group-arn-identifier-rejected|run#14|AssertionError|assert got == ("InvalidRequestException", _INVALID_ARN), (
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol__logs: four net-new causes — unsupported LIST/UPDATE actions are not refused, a generated log-stream name is refused, and a log group ARN identifier is misreported

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
FOUR net-new root causes. A fixer must close all four. Model citations are from services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json.

Cause 1 of 4: ListResources on a type with no list handler answers an empty page instead of refusing.
AWS: AWS::LakeFormation::TagAssociation has no list handler, so ListResources is refused with UnsupportedActionException (Smithy: com.amazonaws.cloudcontrol#UnsupportedActionException, errorKind client, @httpError 405; the recorded wire status for this service is 400) and Message "Resource type AWS::LakeFormation::TagAssociation does not support LIST action" — fixed text apart from the TypeName copied from the request and the action word.
Emulator: HTTP 200 with {'TypeName': 'AWS::LakeFormation::TagAssociation', 'ResourceDescriptions': []}.
Why: "this type cannot be listed" is reported as "the account holds none", so inventory and cleanup tooling act on a false negative and never learn the type must be enumerated another way.
Fix: the ListResources action gate, which must consult the type schema's handlers before building a page.
Traces: cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected.

Cause 2 of 4: UpdateResource on a type with no update handler reaches a handler and reports not-found.
AWS: AWS::LakeFormation::PrincipalPermissions has no update handler, so UpdateResource is refused with UnsupportedActionException "Resource type AWS::LakeFormation::PrincipalPermissions does not support UPDATE action" before any identifier lookup, and the refusal opens no resource request.
Emulator: ResourceNotFoundException "AWS::LakeFormation::PrincipalPermissions Handler returned status FAILED: Resource of type 'AWS::LakeFormation::PrincipalPermissions' with identifier '<account>|<name>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)".
Why: "this type cannot be updated" is reported as "your resource does not exist" — diagnostically opposite. A caller re-creates a grant that is already there, and clients branching on UnsupportedActionException never take that branch.
Fix: the same action gate, applied in UpdateResource ahead of handler dispatch.
Traces: cloudcontrol__logs.cloudcontrol-patch-of-lakeformation-principal-permissions-rejected-while-log-group-patch-applies.

Cause 3 of 4: a log stream created from a LogGroupName alone is refused instead of being given a generated name.
AWS: LogStreamName is a create-only property that Cloud Control generates when the desired state omits it (the same way CloudFormation names an unnamed resource). The create succeeds, the ProgressEvent Identifier is '<log group name>|<generated stream name>' with the generated part made of URL-safe characters, CloudWatch Logs lists exactly that one stream in the group, and GetResource reads Properties {"LogGroupName": <group>, "LogStreamName": <generated>}.
Emulator: the create is refused outright with InvalidRequestException "Invalid request provided: LogStreamName must be a non-empty scalar of at most 1024 characters to identify the resource".
Why: omitting a name is the normal way to let the service name a resource; refusing it means a caller must mint names itself for every create, and a template or desired state written against AWS fails against the emulator.
Fix: the AWS::Logs::LogStream create handler, which must generate the create-only name when it is absent rather than require it as an identifier.
Traces: cloudcontrol__logs.cloudcontrol-log-stream-without-name-gets-generated-name.

Cause 4 of 4: a log group ARN supplied as Identifier is spliced into a name-prefix filter.
AWS: a log group's primary identifier is its name; its ARN is not an identifier, and the read handler refuses it as an invalid ARN: InvalidRequestException with Message "AWS::Logs::LogGroup Handler returned status FAILED: Invalid resourceArn (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)" — fixed text apart from the type name and the generated request id, attempt count and token.
Emulator: InvalidRequestException "AWS::Logs::LogGroup Handler returned status FAILED: 1 validation error detected: Value at 'logGroupNamePrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\.\\-_/#A-Za-z0-9]+ (HandlerErrorCode: InvalidRequest, RequestToken: <token>)".
Why: the message blames a member ('logGroupNamePrefix') the caller never sent, so a caller that passed an ARN where the name belongs is not told so; it also leaks the internal DescribeLogGroups call shape and omits the Service/Status Code/Request ID a caller needs to correlate the downstream failure.
Fix: identifier parsing in the AWS::Logs::LogGroup read/update handler, ahead of the downstream describe call.
Traces: cloudcontrol__logs.get-resource-log-group-arn-identifier-rejected.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1). Group names, stream names, identifiers, request ids and tokens below are per-run fill-ins of the template.

Cause 1 — cloudcontrol__logs.cloudcontrol-list-of-lakeformation-tag-associations-without-resource-model-rejected: "the call was expected to be refused but answered {'TypeName': 'AWS::LakeFormation::TagAssociation', 'ResourceDescriptions': [], ... 'HTTPStatusCode': 200}".

Cause 2 — cloudcontrol__logs.cloudcontrol-patch-of-lakeformation-principal-permissions-rejected-while-log-group-patch-applies: expected ('UnsupportedActionException', 'Resource type AWS::LakeFormation::PrincipalPermissions does not support UPDATE action'); got ('ResourceNotFoundException', "AWS::LakeFormation::PrincipalPermissions Handler returned status FAILED: Resource of type 'AWS::LakeFormation::PrincipalPermissions' with identifier '000000000000|sim2real-xsvc-lfpp-376ddb5fff24' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)").

Cause 3 — cloudcontrol__logs.cloudcontrol-log-stream-without-name-gets-generated-name: botocore.errorfactory.InvalidRequestException when calling CreateResource: "Invalid request provided: LogStreamName must be a non-empty scalar of at most 1024 characters to identify the resource", for DesiredState '{"LogGroupName": "<group>"}'.

Cause 4 — cloudcontrol__logs.get-resource-log-group-arn-identifier-rejected: expected ('InvalidRequestException', "AWS::Logs::LogGroup Handler returned status FAILED: Invalid resourceArn (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)"); got ('InvalidRequestException', "AWS::Logs::LogGroup Handler returned status FAILED: 1 validation error detected: Value at 'logGroupNamePrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\.\\-_/#A-Za-z0-9]+ (HandlerErrorCode: InvalidRequest, RequestToken: <token>)". The check masks per-run request ids, attempt counts and tokens before comparing.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), logs = boto3.client("logs", endpoint_url=<emulator>).

Cause 1: cc.list_resources(TypeName="AWS::LakeFormation::TagAssociation") → must be UnsupportedActionException "Resource type AWS::LakeFormation::TagAssociation does not support LIST action"; observed HTTP 200 with an empty ResourceDescriptions.
Cause 2: cc.update_resource(TypeName="AWS::LakeFormation::PrincipalPermissions", Identifier="<account>|<name>", PatchDocument='[{"op":"replace","path":"/Permissions","value":["SELECT"]}]') → must be UnsupportedActionException "... does not support UPDATE action" and open no resource request; observed ResourceNotFoundException from a handler.
Cause 3: logs.create_log_group(logGroupName="<group>"), then cc.create_resource(TypeName="AWS::Logs::LogStream", DesiredState='{"LogGroupName":"<group>"}') → must succeed with Identifier '<group>|<generated name>', logs.describe_log_streams must list exactly that stream, and GetResource must read {"LogGroupName": <group>, "LogStreamName": <generated>}; observed InvalidRequestException refusing the create.
Cause 4: with that group live, cc.get_resource(TypeName="AWS::Logs::LogGroup", Identifier=<the group's logGroupArn>) → must be InvalidRequestException "... Invalid resourceArn (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>) (HandlerErrorCode: InvalidRequest, RequestToken: <token>)"; observed a logGroupNamePrefix pattern violation.
