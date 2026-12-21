Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__sts.create-function-naming-a-layer-whose-get-layer-version-is-denied-rejected iam__lambda__sts.create-function-with-a-layer-denied-get-layer-version-rejected iam__lambda__sts.layer-attach-rejected-while-get-layer-version-is-denied-on-that-layer iam__lambda__sts.update-adding-a-layer-whose-get-layer-version-is-denied-rejected iam__lambda__sts.lambda-layer-condition-key-refuses-an-update-adding-an-unlisted-layer iam__lambda__sts.layer-outside-the-lambda-layer-condition-rejected-on-update iam__lambda__sts.create-function-without-layers-rejected-by-a-layer-gate-with-a-null-guard
Issue-Key: iam__lambda__sts.create-function-naming-a-layer-whose-get-layer-version-is-denied-rejected|_refusal#17|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: iam__lambda__sts.create-function-with-a-layer-denied-get-layer-version-rejected|_refused#23|AssertionError|raise AssertionError(f"the call should have been refused, it returned {accepted!r}")
Issue-Key: iam__lambda__sts.layer-attach-rejected-while-get-layer-version-is-denied-on-that-layer|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: iam__lambda__sts.update-adding-a-layer-whose-get-layer-version-is-denied-rejected|_code_and_message#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {out!r}")
Issue-Key: lambda|UpdateFunctionConfiguration|AccessDeniedException
Issue-Key: iam__lambda__sts.create-function-without-layers-rejected-by-a-layer-gate-with-a-null-guard|_retry_while#17|Timeout|time.sleep(min(2 * 2 ** attempt, 8))
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# Lambda does not authorize GetLayerVersion on layers named in CreateFunction/UpdateFunctionConfiguration, and IAM Allows carrying the lambda:Layer condition never match

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunctionConfiguration

## Description
Three net-new root causes in the IAM gating of Lambda layer attachment. Each is numbered with its own failing check ids.

Cause 1 of 3: attaching a layer the caller may not read is accepted.
AWS: CreateFunction and UpdateFunctionConfiguration require the caller to hold lambda:GetLayerVersion on every layer version named in Layers; when the caller's policy denies it for one of them the call is refused with AccessDeniedException (403) - 'User: <caller arn> is not authorized to perform: lambda:GetLayerVersion on resource: <layer version arn> because no identity-based policy allows the lambda:GetLayerVersion action' - and no function/configuration change is made (Smithy: lambda CreateFunction/UpdateFunctionConfiguration input member Layers; the authorization is per layer version).
Emulator: the calls succeed - CreateFunction answers 201 with the held layer listed in Layers, and UpdateFunctionConfiguration answers 200 having attached it.
Why: the layer-read permission boundary does not exist in the emulator: a principal can attach (and so read, at runtime, the contents of) any layer version in the account, and a negative test of that boundary passes where AWS refuses.
Fix: the lambda CreateFunction/UpdateFunctionConfiguration handlers' authorization step - evaluate lambda:GetLayerVersion for the caller against each named layer version before accepting the request.
Traces: iam__lambda__sts.create-function-naming-a-layer-whose-get-layer-version-is-denied-rejected, iam__lambda__sts.create-function-with-a-layer-denied-get-layer-version-rejected, iam__lambda__sts.layer-attach-rejected-while-get-layer-version-is-denied-on-that-layer, iam__lambda__sts.update-adding-a-layer-whose-get-layer-version-is-denied-rejected

Cause 2 of 3: an IAM Allow whose Condition uses the lambda:Layer key never matches, so the permitted update is refused.
AWS: lambda:Layer is a request condition key on lambda:UpdateFunctionConfiguration (and CreateFunction) holding the layer version ARNs in the request; a policy that allows UpdateFunctionConfiguration with Condition ForAllValues:StringEquals lambda:Layer = [<allowed layer arns>] permits an update whose layers are all listed and refuses one that adds an unlisted layer with AccessDeniedException naming lambda:UpdateFunctionConfiguration.
Emulator: even the permitted update is refused - 'An error occurred (AccessDeniedException) when calling the UpdateFunctionConfiguration operation: User: <assumed role arn> is not authorized to perform: lambda:UpdateFunctionConfiguration on resource: <function arn> because no identity-based policy allows the lambda:UpdateFunctionConfiguration action' - i.e. the conditioned statement is treated as absent, so the policy allows nothing.
Why: the message claims no policy allows the action when one does, so an operator debugging the refusal is sent down the wrong path; any policy using lambda:Layer is unusable and the condition's discriminating behaviour (allowed vs unlisted layer) cannot be observed.
Fix: the IAM policy evaluator's condition-key support for lambda:Layer (populate the request context for the Lambda layer keys and match ForAllValues/StringEquals against it) rather than failing the statement.
Traces: iam__lambda__sts.lambda-layer-condition-key-refuses-an-update-adding-an-unlisted-layer, iam__lambda__sts.layer-outside-the-lambda-layer-condition-rejected-on-update

Cause 3 of 3: the null-guard layer-gate scenario never completes.
AWS: a CreateFunction with no Layers, gated by a policy whose condition has a null guard (Null: lambda:Layer true/false), is decided immediately - allowed or refused with AccessDeniedException.
Emulator: no response is produced inside the budget ('Error: Check timed out after 60.0s').
Why: the caller hangs instead of receiving a decision.
Fix: the same authorization path as cause 2, for a request that carries no layer keys at all (the Null condition operator).
Traces: iam__lambda__sts.create-function-without-layers-rejected-by-a-layer-gate-with-a-null-guard

## Evidence
Cause 1: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'Layers': [{'Arn': 'arn:aws:lambda:...:layer:<free>:1', ...}, {'Arn': 'arn:aws:lambda:...:layer:<held>:1', ...}], ...} (CreateFunction) and AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'Layers': [...]} (UpdateFunctionConfiguration). Expected 403 AccessDeniedException naming lambda:GetLayerVersion on the held layer version.
Cause 2: botocore.exceptions.ClientError: An error occurred (AccessDeniedException) when calling the UpdateFunctionConfiguration operation: User: arn:aws:sts::<acct>:assumed-role/<role>/<session> is not authorized to perform: lambda:UpdateFunctionConfiguration on resource: arn:aws:lambda:us-west-2:<acct>:function:<fn> because no identity-based policy allows the lambda:UpdateFunctionConfiguration action - raised for the update the policy's lambda:Layer condition explicitly allows.
Cause 3: Error: Check timed out after 60.0s.

## Steps to Reproduce
Cause 1: publish two layer versions; create a role whose policy allows lambda:GetLayerVersion on only one; as that role call CreateFunction with both layers, and UpdateFunctionConfiguration adding the denied one. Both must be refused with 403 AccessDeniedException.
Cause 2: create a role allowing lambda:UpdateFunctionConfiguration with Condition ForAllValues:StringEquals {lambda:Layer: [<layer A arn>]}; as that role update the function to Layers [A] (must succeed) and to Layers [A, B] (must be refused).
Cause 3: same policy with a Null: lambda:Layer guard; call CreateFunction with no Layers and observe no answer.
