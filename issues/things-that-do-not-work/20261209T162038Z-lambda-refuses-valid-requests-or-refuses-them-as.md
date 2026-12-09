Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-get-alias-function-name-140-and-alias-name-128-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-get-alias-function-name-140-and-alias-name-128-bounds lambda-send-durable-callback-success-callback-id-length-edge recursion-config-put-target-refusals
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetAlias|2xx->4xx|$.AliasArn
Issue-Key: lambda|GetAlias|2xx->4xx|$.Description
Issue-Key: lambda|GetAlias|2xx->4xx|$.FunctionVersion
Issue-Key: lambda|GetAlias|2xx->4xx|$.Name
Issue-Key: lambda|GetAlias|2xx->4xx|$.RevisionId
Issue-Key: lambda|GetAlias|2xx->4xx|status
Issue-Key: lambda|SendDurableExecutionCallbackSuccess|4xx->4xx|$.Type
Issue-Key: lambda|SendDurableExecutionCallbackSuccess|4xx->4xx|$.message
Issue-Key: lambda|SendDurableExecutionCallbackSuccess|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lambda|SendDurableExecutionCallbackSuccess|4xx->4xx|status
Issue-Key: lambda|PutFunctionRecursionConfig|2xx->4xx|$.RecursiveLoop
Issue-Key: lambda|PutFunctionRecursionConfig|2xx->4xx|status
Issue-Key: lambda|GetFunctionRecursionConfig|2xx->2xx|$.RecursiveLoop
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda refuses valid requests, or refuses them as the wrong error class (4 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAlias

## Description
Four net-new root causes where the emulator is stricter than AWS or picks the wrong error class, so a legal call fails.

Cause 1 of 4: GetAlias refuses a request whose identifiers are at the modelled maxima.
AWS: FunctionName may be up to 140 characters and the alias Name up to 128 (Smithy: GetAlias input FunctionName target FunctionName length min 1 max 140, Name target Alias length min 1 max 128 pattern ^(?!^[0-9]+$)([a-zA-Z0-9-_]+)$), so a request at those bounds is served with HTTP 200 and the AliasConfiguration (AliasArn, Name, FunctionVersion, Description, RevisionId).
Emulator: HTTP 400 - the alias is unreachable.
Why: a client using long but legal function and alias names cannot read its own alias; the boundary AWS accepts is rejected.
Fix: the FunctionName/Name length validation in the GetAlias handler (align with the model's bounds).
Traces: lambda-get-alias-function-name-140-and-alias-name-128-bounds#task#6

Cause 2 of 4: SendDurableExecutionCallbackSuccess answers a not-found error where AWS answers a validation error.
AWS: a CallbackId past the modelled bound is refused as a validation failure - HTTP 400 with message "Invalid callback id" and no Type member in the body (fixed text, no variable parts) (Smithy: SendDurableExecutionCallbackSuccess input CallbackId length min 1 max 1024 pattern ^[A-Za-z0-9+/]+={0,2}$; errors InvalidParameterValueException httpError 400, ResourceNotFoundException httpError 404).
Emulator: HTTP 404 with x-amzn-errortype 'ResourceNotFoundException', Type 'User' and message "Callback not found: <the supplied id>" - it looks the id up instead of validating it.
Why: an SDK branching on InvalidParameterValueException versus ResourceNotFoundException takes the wrong branch - a malformed token looks like an expired/unknown callback, which is retried rather than fixed.
Fix: the CallbackId validation in the SendDurableExecutionCallbackSuccess handler (validate before resolving).
Traces: lambda-send-durable-callback-success-callback-id-length-edge#task#2

Cause 3 of 4: PutFunctionRecursionConfig refuses a valid RecursiveLoop update.
AWS: HTTP 200 with {"RecursiveLoop":"Terminate"} for a valid unqualified function name and a legal enum value (Smithy: PutFunctionRecursionConfig input FunctionName target UnqualifiedFunctionName length max 140, RecursiveLoop required enum; success code 200).
Emulator: HTTP 400 and no RecursiveLoop in the body.
Why: the recursion guardrail cannot be set at all through this path, so a function stays on the default setting.
Fix: the input validation of the PutFunctionRecursionConfig handler (it rejects a target AWS accepts).
Traces: recursion-config-put-target-refusals#task#9

Cause 4 of 4: GetFunctionRecursionConfig reports the stale value afterwards.
AWS: after the successful put, the read reports RecursiveLoop 'Terminate'.
Emulator: reports 'Allow' - the default, because the put of Cause 3 was refused.
Why: a client that sets and then verifies the guardrail sees it silently un-set. Follow-on of Cause 3, but a separately asserted step.
Fix: same handler as Cause 3.
Traces: recursion-config-put-target-refusals#task#10

## Evidence
Cause 1: expected status 200 with $.AliasArn 'arn:aws:lambda:<region>:<account>:function:<140-char-bounded name>:<51-char alias>', $.Name the alias, $.FunctionVersion '$LATEST', $.Description '' and a RevisionId; got status 400 with none of those fields.
Cause 2: expected status 400 with $.message 'Invalid callback id' and no $.Type; got status 404 with $.Type 'User', $.message 'Callback not found: QQQ...Q' and x-amzn-errortype 'ResourceNotFoundException'.
Cause 3: expected status 200 with $.RecursiveLoop 'Terminate'; got status 400 and no RecursiveLoop.
Cause 4: $.RecursiveLoop expected 'Terminate', got 'Allow'.

## Steps to Reproduce
1. CreateFunction with a function name at the 140-character bound and CreateAlias with a long (but <=128 char) alias name, then GetAlias -> must answer 200 with the AliasConfiguration.
2. SendDurableExecutionCallbackSuccess with a CallbackId past 1024 characters -> must be 400 'Invalid callback id', not 404 ResourceNotFoundException.
3. PutFunctionRecursionConfig with RecursiveLoop='Terminate' on an existing unqualified function -> must be 200 {'RecursiveLoop': 'Terminate'}; then GetFunctionRecursionConfig -> 'Terminate'.
