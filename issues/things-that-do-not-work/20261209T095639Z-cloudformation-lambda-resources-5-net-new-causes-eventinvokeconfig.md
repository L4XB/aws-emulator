Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.deploy-event-invoke-config-function-name-change-moves-the-config cloudformation__lambda.deploy-event-invoke-config-move-onto-configured-function-rejected cloudformation__lambda.deploy-lambda-alias-template-written-aliasarn-ignored-getatt-invokes-created-alias cloudformation__lambda.deploy-lambda-code-signing-config-arn-set-in-template-rejected cloudformation__lambda.deploy-lambda-code-signing-config-id-set-in-template-rejected cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-arn-rejected-at-execution-twin-attaches-minted-arn cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-id-rejected-twin-getatt-reports-minted-id cloudformation__lambda.deploy-lambda-event-invoke-config-tags-property-rejected cloudformation__lambda.deploy-lambda-eventinvokeconfig-tags-property-rejected-untagged-twin-in-tagged-stack-deploys
Issue-Key: cloudformation__lambda.deploy-event-invoke-config-function-name-change-moves-the-config|run#21|AssertionError|assert (config["Action"], config["Replacement"]) == ("Modify", "True"), (
Issue-Key: cloudformation__lambda.deploy-event-invoke-config-move-onto-configured-function-rejected|run#11|AssertionError|assert blocked["StackStatus"] == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__lambda.deploy-lambda-alias-template-written-aliasarn-ignored-getatt-invokes-created-alias|run#12|AssertionError|assert stack["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation__lambda.deploy-lambda-code-signing-config-arn-set-in-template-rejected|run#10|AssertionError|assert stack["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: lambda|GetCodeSigningConfig|ValidationException
Issue-Key: cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-arn-rejected-at-execution-twin-attaches-minted-arn|run#12|AssertionError|assert good["StackStatus"] == "CREATE_COMPLETE", f"the control ended {good['StackStatus']!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-id-rejected-twin-getatt-reports-minted-id|run#12|AssertionError|assert minted_arn == f"{prefix}{minted_id}", (
Issue-Key: cloudformation__lambda.deploy-lambda-event-invoke-config-tags-property-rejected|run#17|AssertionError|assert (cs["Status"], cs["ExecutionStatus"]) == ("FAILED", "UNAVAILABLE"), (
Issue-Key: cloudformation__lambda.deploy-lambda-eventinvokeconfig-tags-property-rejected-untagged-twin-in-tagged-stack-deploys|run#8|AssertionError|assert (bad_cs["Status"], bad_cs["ExecutionStatus"]) == ("FAILED", "UNAVAILABLE"), (
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# CloudFormation Lambda resources: 5 net-new causes - EventInvokeConfig create-only properties and Tags, CodeSigningConfig GetAtt values, Alias AliasArn rejected

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Five net-new root causes in CloudFormation's AWS::Lambda::* resource handlers. Each is numbered with its own failing check ids.

Cause 1 of 5: AWS::Lambda::EventInvokeConfig's FunctionName is not create-only.
AWS: FunctionName (like Qualifier) is a create-only property of AWS::Lambda::EventInvokeConfig, so a change set that changes it plans Action 'Modify' with Replacement 'True' and the update replaces the config (new one created on the new target, old one deleted).
Emulator: the change set plans Action 'Modify' with Replacement 'False', i.e. an in-place update.
Why: a client reading the change set is told no replacement will happen; the config is then left on the wrong function (or the old one is never removed), and CDK/CLI plan review is wrong.
Fix: the AWS::Lambda::EventInvokeConfig resource schema's create-only property list in the change-set planner.
Traces: cloudformation__lambda.deploy-event-invoke-config-function-name-change-moves-the-config

Cause 2 of 5: moving an EventInvokeConfig onto a function that already has one is not refused.
AWS: a function/qualifier pair has at most one event-invoke config; an update that points a second AWS::Lambda::EventInvokeConfig at an already-configured function fails (the Lambda call is refused with ResourceConflictException) and the stack ends UPDATE_ROLLBACK_COMPLETE.
Emulator: the update succeeds and the stack ends UPDATE_COMPLETE.
Why: two stack resources silently own one Lambda config; whichever wrote last wins and a delete of either removes the other's settings, with no error at deploy time.
Fix: the EventInvokeConfig handler's conflict check (and the underlying PutFunctionEventInvokeConfig uniqueness rule).
Traces: cloudformation__lambda.deploy-event-invoke-config-move-onto-configured-function-rejected

Cause 3 of 5: AWS::Lambda::Alias rejects a template that writes the read-only AliasArn.
AWS: AliasArn is a read-only attribute of AWS::Lambda::Alias; a template that also writes it is accepted, the written value is ignored, and GetAtt AliasArn returns the ARN of the alias the service created - the stack reaches CREATE_COMPLETE.
Emulator: the stack ends ROLLBACK_COMPLETE, so the deploy fails.
Why: templates that carry an AliasArn property (common in generated/round-tripped templates) cannot be deployed at all.
Fix: the AWS::Lambda::Alias handler's property handling - ignore read-only attributes present in the template instead of failing the resource.
Traces: cloudformation__lambda.deploy-lambda-alias-template-written-aliasarn-ignored-getatt-invokes-created-alias

Cause 4 of 5: the code-signing-config identifiers minted for AWS::Lambda::CodeSigningConfig are not Lambda CSC identifiers.
AWS: a code-signing config's id is 'csc-' plus 17 lowercase alphanumerics and its ARN is arn:<partition>:lambda:<region>:<account>:code-signing-config:csc-<17 chars> - exactly the pattern Lambda's own validation enforces (the refusal text the emulator itself produces quotes it: 'Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:lambda:...:code-signing-config:csc-[a-z0-9]{17}'). GetAtt CodeSigningConfigArn is therefore the ARN whose last segment is GetAtt CodeSigningConfigId, and a function that names that ARN deploys to CREATE_COMPLETE.
Emulator: the value it mints is the stack/logical-resource name (e.g. '<stack>-Signer-<suffix>', and an ARN with a '/code-signing-config/<name>' segment), so its own Lambda validation then refuses it: the control stacks end ROLLBACK_COMPLETE with "Resource handler returned message: \"1 validation error detected: Value '<minted arn>' at 'codeSigningConfigArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ...\"", GetCodeSigningConfig refuses the minted id with the same ValidationException, and GetAtt CodeSigningConfigArn is not the ARN of GetAtt CodeSigningConfigId.
Why: no stack that creates a code-signing config and attaches it to a function can deploy, and the two GetAtt values are mutually inconsistent, so templates that pass one to another API fail.
Fix: the AWS::Lambda::CodeSigningConfig handler's identifier minting (and the Lambda CreateCodeSigningConfig id/ARN generator it should delegate to). The related refusal of a valid signing-profile-bearing config is open as 20261118T165433Z-cloudformation-lambda-signer-cloudformation-refuses-a-valid-aws-lambda-codesigningconfig-whose.md; this identifier-shape cause is distinct.
Traces: cloudformation__lambda.deploy-lambda-code-signing-config-arn-set-in-template-rejected, cloudformation__lambda.deploy-lambda-code-signing-config-id-set-in-template-rejected, cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-arn-rejected-at-execution-twin-attaches-minted-arn, cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-id-rejected-twin-getatt-reports-minted-id

Cause 5 of 5: a Tags property on AWS::Lambda::EventInvokeConfig is accepted.
AWS: AWS::Lambda::EventInvokeConfig has no Tags property; a change set that declares one fails schema validation - CreateChangeSet leaves the change set Status 'FAILED' with ExecutionStatus 'UNAVAILABLE' and a StatusReason naming the invalid property - while the untagged twin in a tagged stack deploys normally.
Emulator: the change set reads ('CREATE_COMPLETE', 'AVAILABLE') and is executable.
Why: a template AWS rejects is deployed, so the stack's shape diverges from what the same template produces on AWS and the tags are silently dropped.
Fix: the AWS::Lambda::EventInvokeConfig resource schema (reject unknown properties) in the change-set validator.
Traces: cloudformation__lambda.deploy-lambda-event-invoke-config-tags-property-rejected, cloudformation__lambda.deploy-lambda-eventinvokeconfig-tags-property-rejected-untagged-twin-in-tagged-stack-deploys

## Evidence
Cause 1: AssertionError: planned 'Modify' with Replacement 'False' (expected Modify/True).
Cause 2: AssertionError: moving onto an occupied function ended 'UPDATE_COMPLETE' (expected UPDATE_ROLLBACK_COMPLETE).
Cause 3: AssertionError: a template writing AliasArn ended 'ROLLBACK_COMPLETE' (expected CREATE_COMPLETE).
Cause 4: AssertionError: the control stack ended 'ROLLBACK_COMPLETE': {'Worker': 'Resource handler returned message: "1 validation error detected: Value \'arn:aws:lambda:us-west-2:<acct>:code-signing-config/<stack>-Signer-<suffix>\' at \'codeSigningConfigArn\' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*)?:lambda:...:code-signing-config:csc-[a-z0-9]{17} ..."'}; botocore ValidationException on GetCodeSigningConfig for codeSigningConfigArn '<stack>-Signing-<suffix>'; AssertionError: GetAtt CodeSigningConfigArn is not the code-signing-config ARN of GetAtt CodeSigningConfigId '<stack>-Policy-<suffix>'.
Cause 5: AssertionError: the tagged plan reads ('CREATE_COMPLETE', 'AVAILABLE') and AssertionError: a tagged invoke config left the change set ('CREATE_COMPLETE', 'AVAILABLE'); expected ('FAILED', 'UNAVAILABLE').

## Steps to Reproduce
Cause 1: deploy an AWS::Lambda::EventInvokeConfig, then CreateChangeSet changing its FunctionName and read the change's Action/Replacement.
Cause 2: deploy two functions, one with an event-invoke config, then update the stack to point the config at the already-configured function.
Cause 3: deploy an AWS::Lambda::Alias whose template also sets AliasArn.
Cause 4: deploy AWS::Lambda::CodeSigningConfig + AWS::Lambda::Function with CodeSigningConfigArn: !GetAtt Csc.CodeSigningConfigArn; also call lambda GetCodeSigningConfig with GetAtt CodeSigningConfigId.
Cause 5: CreateChangeSet for an AWS::Lambda::EventInvokeConfig carrying a Tags property and read Status/ExecutionStatus.
