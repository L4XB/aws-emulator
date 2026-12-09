Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lexv2-models.deploy-cfn-lex-bot-alias-keeps-its-version-from-a-direct-delete-rejected cloudformation__lexv2-models.deploy-lex-resource-policy-moved-to-unknown-bot-rejected-keeping-the-original cloudformation__lexv2-models.deploy-lex-resource-policy-new-resource-arn-replaces-the-policy
Issue-Key: cloudformation__lexv2-models.deploy-cfn-lex-bot-alias-keeps-its-version-from-a-direct-delete-rejected|run#30|AssertionError|assert refused == in_use, (
Issue-Key: cloudformation__lexv2-models.deploy-lex-resource-policy-moved-to-unknown-bot-rejected-keeping-the-original|run#17|AssertionError|assert original_physical == f"{bot_arn}/ResourcePolicy", (
Issue-Key: cloudformation__lexv2-models.deploy-lex-resource-policy-new-resource-arn-replaces-the-policy|run#16|AssertionError|assert old_physical == f"{first_arn}/ResourcePolicy", (
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# Lex V2 CloudFormation: AWS::Lex::ResourcePolicy's physical id is a CloudFormation id instead of the resource ARN, and deleting an aliased bot version is refused with the wrong error

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResourcePolicy

## Description
Two net-new root causes in the Lex V2 models + CloudFormation surface. The open issue 20261109T170659Z-cloudformation-lexv2-models-2-net-new-causes-aws.md owns the lex resource-policy read-back check; neither cause below is carried by it.

Cause 1 of 2: AWS::Lex::ResourcePolicy gets a minted CloudFormation physical id instead of the ARN of the resource it protects.
AWS: the physical id (Ref) of AWS::Lex::ResourcePolicy is the ResourceArn the policy is attached to — `arn:<partition>:lex:<region>:<account>:bot/<bot-id>` (or the bot-alias ARN) — which is also what identifies the policy to DescribeResourcePolicy/DeleteResourcePolicy. Recorded behavior only (the CloudFormation resource schema is not in the Smithy model); the recordings show an ARN-shaped physical id.
Emulator: the physical id is `<stack-name>-<LogicalId>-<12 hex>` (e.g. `sim2real-xsvc-lexrp-...-BotPolicy-2C8B7BC6DD98`), which names no Lex resource.
Why: a client cannot identify which bot a stack's resource policy protects, cannot pass the Ref to DescribeResourcePolicy, and cannot tell a replacement (new ResourceArn) from an in-place update — the id changes for reasons unrelated to the policy's target.
Fix: the AWS::Lex::ResourcePolicy resource provider's physical-id construction (use the ResourceArn).
Traces: cloudformation__lexv2-models.deploy-lex-resource-policy-moved-to-unknown-bot-rejected-keeping-the-original, cloudformation__lexv2-models.deploy-lex-resource-policy-new-resource-arn-replaces-the-policy.

Cause 2 of 2: deleting a bot version that a bot alias points at is refused with the wrong error.
AWS: DeleteBotVersion of a version still referenced by an alias is refused, but not with `ConflictException` / `Version <n> of bot <bot-id> is in use by bot alias(es) <alias-id>; delete them first or set skipResourceInUseCheck` — the recording shows a different code/message for this refusal, with the bot id, version and alias ids taken from the request and state.
Emulator: answers `ConflictException` with that message.
Why: a client that branches on the refusal code to decide whether to retry with skipResourceInUseCheck, or to delete the alias first, takes the wrong branch; the CloudFormation path that must keep its version from a direct delete is mis-classified.
Fix: the DeleteBotVersion handler's in-use refusal (code and message) in the lex-models-v2 service.
Traces: cloudformation__lexv2-models.deploy-cfn-lex-bot-alias-keeps-its-version-from-a-direct-delete-rejected.

## Evidence
Cause 1 — `AssertionError: the deployed policy's physical id has the shape 'sim2real-xsvc-lexrpneg-d0310f294479-BotPolicy-C38894BB3C02'` and `AssertionError: the deployed policy's physical id has the shape 'sim2real-xsvc-lexrp-d671e9951cfa-BotPolicy-2C8B7BC6DD98'` (expected the Lex resource ARN).
Cause 2 — `AssertionError: deleting the aliased version answered ('ConflictException', 'Version 1 of bot IV0AYTRP35 is in use by bot alias(es) V23LTPCW5M; delete them first or set skipResourceInUseCheck')`.

## Steps to Reproduce
1. Replay the three checks in trace_ids.
2. Cause 1: deploy an AWS::Lex::Bot plus an AWS::Lex::ResourcePolicy and read the policy resource's PhysicalResourceId/Ref.
3. Cause 2: create a bot, publish a version, create an alias pointing at it, then call DeleteBotVersion on that version and compare the error code and message.
