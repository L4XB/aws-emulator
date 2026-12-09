Issue-Source: trace-sweep-divergence
Issue-Trace: code-signing-config-oversized-profile-arn-request-too-large
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: code-signing-config-oversized-profile-arn-request-too-large lambda-delete-layer-version-bounds-and-absent-versions list-functions-by-code-signing-config-bounds-marker-and-missing-config lambda-function-lifecycle-crud
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateCodeSigningConfig|4xx->2xx|$.Message
Issue-Key: lambda|CreateCodeSigningConfig|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|CreateCodeSigningConfig|4xx->2xx|status
Issue-Key: lambda|DeleteLayerVersion|4xx->2xx|$
Issue-Key: lambda|DeleteLayerVersion|4xx->2xx|$headers.content-length
Issue-Key: lambda|DeleteLayerVersion|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|DeleteLayerVersion|4xx->2xx|status
Issue-Key: lambda|ListFunctionsByCodeSigningConfig|4xx->2xx|$.message
Issue-Key: lambda|ListFunctionsByCodeSigningConfig|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|ListFunctionsByCodeSigningConfig|4xx->2xx|status
Issue-Key: lambda|CreateFunction|4xx->2xx|$.message
Issue-Related: 20261205T160816Z-lambda-createfunction-accepts-a-capacityproviderconfig-naming-an-absent.md
Issue-Related: 20261206T073437Z-lambda-createfunction-creates-the-function-instead-of-refusing.md
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda accepts four requests AWS refuses, returning success instead of the modelled error (4 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCodeSigningConfig

## Description
Four net-new root causes where a request AWS refuses is accepted by the emulator and answered with the success status, so the refusal path cannot be exercised at all.

Cause 1 of 4: an over-ceiling CreateCodeSigningConfig request body is accepted.
AWS: the request body for this operation is capped, and a body past the ceiling is refused with HTTP 413 and the body {"Message":"Request must be smaller than <ceiling> bytes for the <operation> operation"} plus an x-amzn-errortype header. The fixed text is "Request must be smaller than " ... " bytes for the " ... " operation"; the variable parts are the ceiling in bytes and the operation name (recorded behavior for the exact ceiling - the model does not state it; Smithy: CreateCodeSigningConfig errors InvalidParameterValueException httpError 400, success 201).
Emulator: answers HTTP 201 and mints a code signing configuration from the over-large body.
Why: a client gets a configuration AWS would never have created, and nothing tells it the request was too large; SDK handling of the too-large response is unreachable. (The open behavioral issue 20261209T095639Z-lambda-control-plane-10-net-new-causes-capacity.md covers direct code uploads answered with a bare 413 and the 5120-byte code-signing body from the behavioral corpus; it does not carry this wire step's replay key.)
Fix: the request-body size check in front of the CreateCodeSigningConfig handler and the 413 error serializer.
Traces: code-signing-config-oversized-profile-arn-request-too-large#task#4

Cause 2 of 4: DeleteLayerVersion accepts a VersionNumber below 1.
AWS: refused with InvalidParameterValueException, HTTP 400, body {"Type":"User","message":"Layer Version Cannot be less than 1"} with content-length and x-amzn-errortype headers - entirely fixed text (Smithy: DeleteLayerVersion input VersionNumber required, target LayerVersionNumber; errors InvalidParameterValueException httpError 400; success 204).
Emulator: answers HTTP 204 with an empty body.
Why: an out-of-range version is treated as a successful no-op, so a client deleting the wrong version number is never told its input was invalid.
Fix: the VersionNumber validation in the DeleteLayerVersion handler.
Traces: lambda-delete-layer-version-bounds-and-absent-versions#task#2

Cause 3 of 4: ListFunctionsByCodeSigningConfig accepts a Marker it never issued.
AWS: the Marker is an opaque token the service issued; a foreign token is refused with HTTP 400 and message "Invalid marker value: <the supplied marker>" - fixed text "Invalid marker value: " plus the caller's value (Smithy: ListFunctionsByCodeSigningConfig input Marker httpQuery; errors InvalidParameterValueException httpError 400).
Emulator: answers HTTP 200 with a page.
Why: a client paginating with a corrupted or foreign token silently gets a result set instead of an error, so it concludes it has seen the whole listing. (Related open behavioral issue: 20261209T095639Z-lambda-control-plane-10-net-new-causes-capacity.md Cause 3 covers the same defect on ListCodeSigningConfigs; this operation and this wire step are not covered by it.)
Fix: the pagination-token validation in the ListFunctionsByCodeSigningConfig handler.
Traces: list-functions-by-code-signing-config-bounds-marker-and-missing-config#task#6

Cause 4 of 4: CreateFunction accepts a Role that Lambda cannot assume.
AWS: refused with InvalidParameterValueException, HTTP 400, x-amzn-errortype 'InvalidParameterValueException', body {"Type":"User","message":"The role defined for the function cannot be assumed by Lambda."} - entirely fixed text (Smithy: CreateFunction input Role required target RoleArn; errors InvalidParameterValueException httpError 400).
Emulator: answers HTTP 201 and creates the function.
Why: a function whose execution role has no lambda.amazonaws.com trust relationship is created and appears healthy, so the single most common deployment misconfiguration passes here and fails on AWS.
Fix: the execution-role trust-policy check in the CreateFunction validation.
Traces: lambda-function-lifecycle-crud#task#7

## Evidence
Cause 1: expected status 413 with $.Message 'Request must be smaller than 5120 bytes for the CreateCodeSigningConfig operation' and an x-amzn-errortype header; got status 201 and none of those fields.
Cause 2: expected status 400 with body {'Type': 'User', 'message': 'Layer Version Cannot be less than 1'}; got status 204 with an empty body.
Cause 3: expected status 400 with $.message 'Invalid marker value: <marker>'; got status 200.
Cause 4: expected status 400 with $.Type 'User', $.message 'The role defined for the function cannot be assumed by Lambda.' and x-amzn-errortype 'InvalidParameterValueException'; got status 201.

## Steps to Reproduce
1. CreateCodeSigningConfig with a request body past the operation's byte ceiling (e.g. an oversized signing-profile ARN) -> must be 413 with 'Request must be smaller than <ceiling> bytes for the CreateCodeSigningConfig operation'.
2. DeleteLayerVersion with VersionNumber=0 -> must be 400 'Layer Version Cannot be less than 1'.
3. ListFunctionsByCodeSigningConfig with Marker='<a token never issued>' -> must be 400 'Invalid marker value: <marker>'.
4. CreateFunction with a Role whose trust policy does not allow lambda.amazonaws.com -> must be 400 'The role defined for the function cannot be assumed by Lambda.'
