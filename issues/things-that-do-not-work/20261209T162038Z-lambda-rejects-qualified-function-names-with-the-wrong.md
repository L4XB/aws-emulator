Issue-Source: trace-sweep-divergence
Issue-Trace: function-code-signing-config-attach-rejections
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: function-code-signing-config-attach-rejections function-code-signing-attach-qualifier-and-region-refusals lambda-put-function-code-signing-config-length-bounds function-code-signing-config-detach-rejections function-code-signing-detach-refusals lambda-delete-function-code-signing-config-function-name-pattern lambda-get-function-code-signing-config-function-name-length-bound function-event-invoke-config-list-rejections lambda-get-runtime-management-config-qualifier-and-absent-function lambda-durable-executions-list-name-and-qualifier-pattern-edges lambda-list-durable-executions-function-name-and-qualifier-length-edges lambda-delete-alias-function-name-140-and-alias-name-128-bounds
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|PutFunctionCodeSigningConfig|4xx->2xx|$.Type
Issue-Key: lambda|PutFunctionCodeSigningConfig|4xx->2xx|$.message
Issue-Key: lambda|PutFunctionCodeSigningConfig|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|PutFunctionCodeSigningConfig|4xx->2xx|status
Issue-Key: lambda|PutFunctionCodeSigningConfig|4xx->4xx|$.message
Issue-Key: lambda|GetFunctionCodeSigningConfig|2xx->2xx|$.CodeSigningConfigArn
Issue-Key: lambda|GetFunctionCodeSigningConfig|2xx->2xx|$.FunctionName
Issue-Key: lambda|DeleteFunctionCodeSigningConfig|4xx->2xx|$
Issue-Key: lambda|DeleteFunctionCodeSigningConfig|4xx->2xx|$headers.content-length
Issue-Key: lambda|DeleteFunctionCodeSigningConfig|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|DeleteFunctionCodeSigningConfig|4xx->2xx|status
Issue-Key: lambda|DeleteFunctionCodeSigningConfig|4xx->4xx|$.message
Issue-Key: lambda|GetFunctionCodeSigningConfig|4xx->4xx|$.message
Issue-Key: lambda|ListFunctionEventInvokeConfigs|4xx->2xx|$.Type
Issue-Key: lambda|ListFunctionEventInvokeConfigs|4xx->2xx|$.message
Issue-Key: lambda|ListFunctionEventInvokeConfigs|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|ListFunctionEventInvokeConfigs|4xx->2xx|status
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->2xx|$.message
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lambda|GetRuntimeManagementConfig|4xx->2xx|status
Issue-Key: lambda|ListDurableExecutionsByFunction|4xx->4xx|$.message
Issue-Key: lambda|ListDurableExecutionsByFunction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|ListDurableExecutionsByFunction|4xx->4xx|status
Issue-Key: lambda|DeleteAlias|4xx->4xx|$.message
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda rejects qualified function names with the wrong message, or not at all (10 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFunctionCodeSigningConfig

## Description
Ten net-new root causes, all in how the Lambda emulator handles a functionName that carries a qualifier (a version number or an alias). Either the operation accepts a qualified name AWS refuses, or it refuses it with the emulator's own wording instead of AWS's.

Cause 1 of 10: PutFunctionCodeSigningConfig accepts a qualified functionName.
AWS: a code signing configuration applies to the whole function, so a functionName that names a version or an alias is refused with InvalidParameterValueException, HTTP 400, body {"Type":"User","message":"This operation is permitted on Lambda functions only. Aliases and versions do not support this operation. Please specify either a function name or an unqualified function ARN."} and an x-amzn-errortype header. That message is entirely fixed text with no variable parts (Smithy: PutFunctionCodeSigningConfig input FunctionName target NamespacedFunctionName, whose pattern admits a trailing ':<qualifier>'; errors include InvalidParameterValueException httpError 400).
Emulator: answers HTTP 200 and attaches the configuration.
Why: a client attaches a signing configuration through an alias and believes the alias is covered; on AWS the call fails, so the two environments disagree about which functions are code-signed.
Fix: the qualifier guard in the PutFunctionCodeSigningConfig handler (reject before mutating state).
Traces: function-code-signing-config-attach-rejections#task#6

Cause 2 of 10: the refusal text for a qualified functionName on PutFunctionCodeSigningConfig is the emulator's own prose.
AWS: the fixed text of Cause 1 above.
Emulator: HTTP 400 with "The qualifier '<qualifier>' in 'functionName' names a version or alias, and a code signing configuration applies to the function as a whole, which is what a code package is deployed to" - a sentence AWS never emits; only the qualifier is taken from the request, the rest is invented.
Why: a client or operator matching on AWS's message text (or showing it to a user) sees a message that exists nowhere in AWS.
Fix: the InvalidParameterValueException message for the qualified-name case in the PutFunctionCodeSigningConfig validation.
Traces: function-code-signing-attach-qualifier-and-region-refusals#task#5 (also lambda-put-function-code-signing-config-length-bounds#task#1, #task#4)

Cause 3 of 10: GetFunctionCodeSigningConfig reports a configuration that AWS would never have attached.
AWS: after the refusals above, no code signing configuration is attached, so the read reports no CodeSigningConfigArn/FunctionName for that qualified target.
Emulator: reports CodeSigningConfigArn and FunctionName for the attachment Cause 1 wrongly created.
Why: state the client never legitimately created is observable, so any assertion about which function is signed is wrong. Follow-on of Cause 1, but a separately asserted step.
Fix: same handler as Cause 1 (no state change on a qualified name).
Traces: function-code-signing-config-attach-rejections#task#10 (also function-code-signing-config-detach-rejections#task#8)

Cause 4 of 10: DeleteFunctionCodeSigningConfig accepts a qualified functionName.
AWS: refused with the same InvalidParameterValueException and the same fixed message as Cause 1, HTTP 400, with Type 'User', a content-length and an x-amzn-errortype header (Smithy: DeleteFunctionCodeSigningConfig errors InvalidParameterValueException httpError 400).
Emulator: answers HTTP 204 with an empty body and detaches.
Why: a detach through an alias silently succeeds here and fails on AWS, so code-signing enforcement can be removed in the emulator by a call AWS rejects.
Fix: the qualifier guard in the DeleteFunctionCodeSigningConfig handler.
Traces: function-code-signing-config-detach-rejections#task#7

Cause 5 of 10: the DeleteFunctionCodeSigningConfig qualified-name refusal text is the emulator's own prose.
AWS: the fixed text of Cause 1.
Emulator: HTTP 400 with "The qualifier '<qualifier>' in 'functionName' names a version or alias, and a code signing configuration applies to the function as a whole, which is what a code package is deployed to".
Why: as Cause 2.
Fix: the message for that case in the DeleteFunctionCodeSigningConfig validation.
Traces: function-code-signing-detach-refusals#task#7 (also lambda-delete-function-code-signing-config-function-name-pattern#task#2)

Cause 6 of 10: the GetFunctionCodeSigningConfig qualified-name refusal text is the emulator's own prose.
AWS: the fixed text of Cause 1, HTTP 400.
Emulator: HTTP 400 with the same invented "The qualifier '<qualifier>' in 'functionName' names a version or alias, ..." sentence.
Why: as Cause 2.
Fix: the message for that case in the GetFunctionCodeSigningConfig validation.
Traces: lambda-get-function-code-signing-config-function-name-length-bound#task#2

Cause 7 of 10: ListFunctionEventInvokeConfigs accepts a functionName that carries a qualifier.
AWS: the listing is per function, so a name with a version or alias is refused with InvalidParameterValueException, HTTP 400, body {"Type":"User","message":"The function name must not include a version number or alias."} plus x-amzn-errortype - all fixed text (Smithy: ListFunctionEventInvokeConfigs input FunctionName target NamespacedFunctionName; errors InvalidParameterValueException httpError 400).
Emulator: answers HTTP 200 with a listing.
Why: a paginating client gets a result set for a target AWS refuses, so code that handles the refusal is never exercised and the listing's meaning differs between environments.
Fix: the input validation of the ListFunctionEventInvokeConfigs handler.
Traces: function-event-invoke-config-list-rejections#task#7

Cause 8 of 10: GetRuntimeManagementConfig accepts an alias qualifier.
AWS: refused with HTTP 400 and message "The provided function name <function ARN>:<alias> is invalid. Aliases are not allowed." - fixed text around a variable part that is the caller's own fully qualified function reference (Smithy: GetRuntimeManagementConfig input Qualifier target NumericLatestPublishedOrAliasQualifier; errors InvalidParameterValueException httpError 400).
Emulator: answers HTTP 200 with a runtime management configuration for the alias.
Why: a client reads a runtime-management setting per alias that AWS does not expose, so it can believe aliases carry independent runtime pinning.
Fix: the qualifier validation in the GetRuntimeManagementConfig handler.
Traces: lambda-get-runtime-management-config-qualifier-and-absent-function#task#8

Cause 9 of 10: ListDurableExecutionsByFunction answers the wrong error class for an alias qualifier.
AWS: filtering durable executions by an alias is refused with HTTP 400 and message "Cannot filter by alias" (fixed text, no variable parts) (Smithy: ListDurableExecutionsByFunction errors InvalidParameterValueException httpError 400, ResourceNotFoundException httpError 404).
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message "Function not found" - it resolves the alias-qualified name as a lookup and fails, instead of refusing the filter.
Why: an SDK branching on InvalidParameterValueException versus ResourceNotFoundException takes the wrong branch - it concludes the function does not exist when the function is present and only the filter is illegal.
Fix: the qualifier handling in the ListDurableExecutionsByFunction handler (validate before resolving).
Traces: lambda-durable-executions-list-name-and-qualifier-pattern-edges#task#6 (also lambda-list-durable-executions-function-name-and-qualifier-length-edges#task#4)

Cause 10 of 10: DeleteAlias reports a qualifier conflict with the emulator's own wording.
AWS: when functionName carries a qualifier that does not match the alias given in Name, the call is refused HTTP 400 with message "The derived qualifier from the function name does not match the specified qualifier." - entirely fixed text (Smithy: DeleteAlias input FunctionName target FunctionName whose pattern admits ':<qualifier>', Name target Alias; errors InvalidParameterValueException httpError 400).
Emulator: HTTP 400 with "An alias belongs to a function and is addressed by 'Name', and the qualifier '<qualifier>' in 'functionName' names a published version or an alias" - invented prose with the qualifier interpolated.
Why: as Cause 2; the caller also loses the information that the two qualifiers disagree.
Fix: the InvalidParameterValueException message in the DeleteAlias validation.
Traces: lambda-delete-alias-function-name-140-and-alias-name-128-bounds#task#7

## Evidence
Cause 1: expected status 400 with $.Type 'User', $.message 'This operation is permitted on Lambda functions only. Aliases and versions do not support this operation. Please specify either a function name or an unqualified function ARN.' and an x-amzn-errortype header; got status 200 and none of those fields.
Cause 2: $.message expected 'This operation is permitted on Lambda functions only. ...', got "The qualifier 'nosuchaliasa61072' in 'functionName' names a version or alias, and a code signing configuration applies to the function as a whole, which is what a code package is deployed to" (3 steps clustered).
Cause 3: $.CodeSigningConfigArn expected absent, got 'arn:aws:lambda:<region>:<account>:code-signing-config:csc-<id>'; $.FunctionName expected absent, got the function name.
Cause 4: expected status 400 with body {'Type':'User','message':'This operation is permitted on Lambda functions only. ...'}; got status 204 with an empty body and no content-length/x-amzn-errortype.
Cause 5: $.message got "The qualifier 'nosuchaliasbb2239' in 'functionName' names a version or alias, and a code signing configuration applies to the function as a whole, ..." (2 steps).
Cause 6: $.message got "The qualifier 'qqqq...q' in 'functionName' names a version or alias, ...".
Cause 7: expected status 400 with $.message 'The function name must not include a version number or alias.'; got status 200.
Cause 8: expected status 400 with $.message 'The provided function name arn:aws:lambda:<region>:<account>:function:<name>:current is invalid. Aliases are not allowed.'; got status 200.
Cause 9: expected status 400 with $.message 'Cannot filter by alias'; got status 404, $.message 'Function not found', x-amzn-errortype 'ResourceNotFoundException' (2 steps).
Cause 10: $.message expected 'The derived qualifier from the function name does not match the specified qualifier.', got "An alias belongs to a function and is addressed by 'Name', and the qualifier 'route-kkkk...k' in 'functionName' names a published version or an alias".

## Steps to Reproduce
Replay the wire corpus simparity-wire-aws-v1 and inspect the listed fixture steps. By hand:
1. PutFunctionCodeSigningConfig with FunctionName '<function>:<alias>' -> must be 400 InvalidParameterValueException with the fixed 'This operation is permitted on Lambda functions only...' message; then GetFunctionCodeSigningConfig on the function and confirm nothing was attached.
2. DeleteFunctionCodeSigningConfig and GetFunctionCodeSigningConfig with a qualified FunctionName -> same 400 and message.
3. ListFunctionEventInvokeConfigs with FunctionName '<function>:<alias>' -> 400 'The function name must not include a version number or alias.'
4. GetRuntimeManagementConfig with Qualifier='<alias>' -> 400 'The provided function name <arn>:<alias> is invalid. Aliases are not allowed.'
5. ListDurableExecutionsByFunction with Qualifier='<alias>' -> 400 'Cannot filter by alias' (not 404).
6. DeleteAlias with FunctionName '<function>:<other-alias>' and Name '<alias>' -> 400 'The derived qualifier from the function name does not match the specified qualifier.'
