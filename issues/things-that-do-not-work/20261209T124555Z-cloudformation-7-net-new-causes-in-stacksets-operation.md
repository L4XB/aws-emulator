Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.delete-stack-instances-operation-id-replay-is-idempotent cloudformation.update-stack-instances-replayed-operation-id-runs-once cloudformation.stackset-operation-results-two-filters-rejected cloudformation.deploy-hook-default-version-moves-the-registry-default-by-version-id-then-by-arn cloudformation.deploy-hook-default-version-naming-an-unregistered-version-rejected cloudformation.deploy-hook-default-version-owned-by-a-live-stack-rejected-for-a-second-stack cloudformation.deploy-hook-type-config-configures-an-activated-guard-hook-that-then-gates-named-stacks cloudformation.deploy-module-consumer-without-auto-expand-capability-rejected cloudformation.deploy-module-version-registers-a-module-that-a-stack-expands-then-deprecates-on-delete cloudformation.deploy-resource-default-version-moves-the-registry-default-and-an-update-moves-it-back cloudformation.deploy-resource-default-version-naming-an-unregistered-version-rejected cloudformation.list-type-registrations-type-arn-length-limit cloudformation.stack-refactor-refused-for-stack-with-stack-policy cloudformation.stack-refactor-refused-when-it-empties-a-stack
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DeleteStackInstances|OperationIdAlreadyExistsException
Issue-Key: cloudformation|UpdateStackInstances|OperationIdAlreadyExistsException
Issue-Key: cloudformation|DetectStackSetDrift|InvalidOperationException
Issue-Key: cloudformation.deploy-hook-default-version-moves-the-registry-default-by-version-id-then-by-arn|until#18|Timeout|time.sleep(2)
Issue-Key: cloudformation.deploy-hook-default-version-naming-an-unregistered-version-rejected|run#12|AssertionError|assert status == "ROLLBACK_COMPLETE", f"stack naming version {absent_id!r} ended {status!r}"
Issue-Key: cloudformation.deploy-hook-default-version-owned-by-a-live-stack-rejected-for-a-second-stack|until#19|Timeout|time.sleep(2)
Issue-Key: cloudformation.deploy-hook-type-config-configures-an-activated-guard-hook-that-then-gates-named-stacks|stack_outputs#22|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation.deploy-module-consumer-without-auto-expand-capability-rejected|stack_outputs#13|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation.deploy-module-version-registers-a-module-that-a-stack-expands-then-deprecates-on-delete|stack_outputs#15|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation.deploy-resource-default-version-moves-the-registry-default-and-an-update-moves-it-back|run#21|AssertionError|assert outputs["PickRef"] == type_arn, (
Issue-Key: cloudformation.deploy-resource-default-version-naming-an-unregistered-version-rejected|run#19|AssertionError|assert status == "ROLLBACK_COMPLETE", (
Issue-Key: cloudformation.list-type-registrations-type-arn-length-limit|run#12|AssertionError|assert (code, message.replace(over_limit, "<arn>")) == (
Issue-Key: cloudformation.stack-refactor-refused-for-stack-with-stack-policy|run#16|AssertionError|assert (reason or "").startswith(named), (
Issue-Key: cloudformation.stack-refactor-refused-when-it-empties-a-stack|run#13|AssertionError|assert (reason or "").startswith(named), (
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation: 7 net-new causes in StackSets operation-id replay, drift detection, the type registry (hooks/modules/resource versions) and stack-refactor refusals

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteStackInstances

## Description
Seven net-new root causes in CloudFormation itself. Several open issues already own other cloudformation checks (e.g. 20261102T101202Z-cloudformation-9-net-new-root-causes-intrinsics-fn.md, 20261107T085452Z-cloudformation-8-net-new-behavioral-causes-stack-outputs.md, 20261119T151106Z-cloudformation-3-net-new-causes-aws-cloudformation-changeset.md); none of them covers the causes below.

Cause 1 of 7: a replayed StackSet instance OperationId is refused instead of being idempotent.
AWS: DeleteStackInstances and UpdateStackInstances are idempotent on OperationId — replaying the same OperationId returns the original operation's id and runs the work once. `OperationIdAlreadyExistsException` is for a *different* operation reusing an id.
Emulator: both calls raise `OperationIdAlreadyExistsException` — `Operation with Id <operation-id> already exists` (fixed text `Operation with Id ` + the request's OperationId + ` already exists`).
Why: a client that retries a StackSet instance call after a timeout (the documented reason OperationId exists) gets a hard failure instead of the original operation, so safe retries become visible errors and the instance set is left half-managed.
Fix: the StackSets operation-id bookkeeping in the DeleteStackInstances and UpdateStackInstances handlers (match the recorded request and replay its result).
Traces: cloudformation.delete-stack-instances-operation-id-replay-is-idempotent, cloudformation.update-stack-instances-replayed-operation-id-runs-once.

Cause 2 of 7: DetectStackSetDrift refuses a stack set that has instances.
AWS: DetectStackSetDrift on a stack set with stack instances starts a drift-detection operation and returns its OperationId; `InvalidOperationException` with `StackSet <name> has no stack instances to detect drift on` is only for a stack set with none.
Emulator: raises `InvalidOperationException: StackSet <stack-set-name> has no stack instances to detect drift on` for a stack set that does have instances (the name is taken from the request).
Why: a client cannot detect drift on a stack set at all, and the operation-results filtering the check then exercises is unreachable.
Fix: the DetectStackSetDrift handler's instance lookup / the StackSets instance state it reads.
Traces: cloudformation.stackset-operation-results-two-filters-rejected.

Cause 3 of 7: hook default-version handling never settles and accepts an unregistered version.
AWS: SetTypeDefaultVersion moves the registry default by version id and by type ARN, and a stack naming a hook version that was never registered fails and rolls back (ROLLBACK_COMPLETE). A hook default version owned by a live stack is refused for a second stack.
Emulator: two of these checks never reach a terminal state inside the 60s budget, and the stack naming an unregistered version settles at `CREATE_COMPLETE` instead of rolling back.
Why: a client cannot manage hook versions — deploys hang, and a typo in a version id silently "succeeds" with no hook attached, so the guard the hook exists for never runs.
Fix: the CloudFormation type-registry handlers for hooks (SetTypeDefaultVersion / RegisterType) and the AWS::CloudFormation::HookDefaultVersion resource provider's completion and validation.
Traces: cloudformation.deploy-hook-default-version-moves-the-registry-default-by-version-id-then-by-arn, cloudformation.deploy-hook-default-version-naming-an-unregistered-version-rejected, cloudformation.deploy-hook-default-version-owned-by-a-live-stack-rejected-for-a-second-stack.

Cause 4 of 7: stack Outputs for hook-type-config and module stacks carry no OutputValue.
AWS: DescribeStacks returns each declared Output with both OutputKey and OutputValue.
Emulator: the Output entry has no `OutputValue` member at all, so reading it raises KeyError.
Why: a client reading a stack output (the normal way to learn a registered module/hook configuration arn) gets a response missing a modelled member; any consumer of the output breaks.
Fix: the DescribeStacks Outputs serializer / the stack-output resolution for these resource types.
Traces: cloudformation.deploy-hook-type-config-configures-an-activated-guard-hook-that-then-gates-named-stacks, cloudformation.deploy-module-consumer-without-auto-expand-capability-rejected, cloudformation.deploy-module-version-registers-a-module-that-a-stack-expands-then-deprecates-on-delete.

Cause 5 of 7: AWS::CloudFormation::ResourceDefaultVersion's Ref is a CloudFormation-style physical id, and an unregistered version is accepted.
AWS: Ref on AWS::CloudFormation::ResourceDefaultVersion returns the type ARN (`arn:<partition>:cloudformation:<region>:<account>:type/resource/<TypeNameWithSlashesReplaced>`), and a stack naming a resource version that was never registered fails and rolls back.
Emulator: Ref is `<stack-name>-<LogicalId>-<suffix>` (a minted CloudFormation physical id, not a type ARN), and the stack naming an unregistered version settles at `CREATE_COMPLETE` instead of ROLLBACK_COMPLETE.
Why: a client that passes the Ref to SetTypeDefaultVersion/DescribeType gets an id CloudFormation cannot resolve, and a wrong version id deploys silently with the registry default unchanged.
Fix: the AWS::CloudFormation::ResourceDefaultVersion resource provider's physical-id construction and its version validation.
Traces: cloudformation.deploy-resource-default-version-moves-the-registry-default-and-an-update-moves-it-back, cloudformation.deploy-resource-default-version-naming-an-unregistered-version-rejected.

Cause 6 of 7: ListTypeRegistrations' TypeArn length-limit message is malformed.
AWS: an over-long TypeArn is refused with code `ValidationError` and a message of the documented constraint form `1 validation error detected: Value '<value>' at 'typeArn' failed to satisfy constraint: Member must have length less than or equal to 1024` — the fixed text is that sentence and the value is echoed from the request.
Emulator: the message omits the `1 validation error detected: Value '` prefix and truncates the echoed value to `...' [1025 bytes]`, producing `ZZZ...' at 'typeArn' failed to satisfy constraint: Member must have length less than or equal to 1024`.
Why: a client that parses the standard "N validation error(s) detected" preamble, or reads the offending value out of the message, cannot handle this refusal.
Fix: the ListTypeRegistrations input validator's constraint-violation message formatter.
Traces: cloudformation.list-type-registrations-type-arn-length-limit.

Cause 7 of 7: a refused stack refactor carries no reason.
AWS: CreateStackRefactor refuses a refactor involving a stack that has a stack policy, and one that would empty a stack, with a StatusReason naming the stack — `Stacks [<stack-name>] ...` and `<stack-arn>: ...` respectively (fixed prefix plus the stack name/arn from the request).
Emulator: the refusal's reason is `None` — no StatusReason at all.
Why: a client cannot tell why the refactor was refused, and automation that matches on the reason has nothing to match.
Fix: the CreateStackRefactor/stack-refactor validation path's StatusReason population.
Traces: cloudformation.stack-refactor-refused-for-stack-with-stack-policy, cloudformation.stack-refactor-refused-when-it-empties-a-stack.

## Evidence
Cause 1 — `botocore.errorfactory.OperationIdAlreadyExistsException: An error occurred (OperationIdAlreadyExistsException) when calling the DeleteStackInstances operation: Operation with Id dsi-d0bb2bb887e8 already exists`; same for UpdateStackInstances with `Operation with Id update-...`.
Cause 2 — `botocore.errorfactory.InvalidOperationException: ... when calling the DetectStackSetDrift operation: StackSet sim2real-behav-ssfilt-... has no stack instances to detect drift on`.
Cause 3 — `Error: Check timed out after 60.0s` (x2); `AssertionError: stack naming version '00000002' ended 'CREATE_COMPLETE'`.
Cause 4 — `KeyError: 'OutputValue'` (x3).
Cause 5 — `AssertionError: Ref is 'sim2real-cfnrdv-...-Pick-15E9A134C6F4', expected the type ARN 'arn:aws:cloudformation:us-west-2:000000000000:type/resource/Sim2real...-Rdv-Gadget'`; `AssertionError: stack naming version 00000009 ended 'CREATE_COMPLETE', expected ROLLBACK_COMPLETE`.
Cause 6 — `AssertionError: a 1025-character ARN was refused with ('ValidationError', "ZZZZ...' [1025 bytes]' at 'typeArn' failed to satisfy constraint: Member must have length less than or equal to 1024")`.
Cause 7 — `AssertionError: refusal reason should start 'Stacks [sim2real-rfpol-guarded-src-...] ', got None`; `AssertionError: refusal reason should start 'arn:aws:cloudformation:us-west-2:000000000000:stack/sim2real-rfempty-solesrc-.../...: ', got None`.

## Steps to Reproduce
1. Replay the fourteen checks in trace_ids.
2. Cause 1: call DeleteStackInstances (or UpdateStackInstances) with an explicit OperationId, then call it again with the same OperationId and identical input.
3. Cause 2: create a stack set, add stack instances, then call DetectStackSetDrift.
4. Cause 3: register a hook type and two versions, deploy AWS::CloudFormation::HookDefaultVersion, then deploy one naming an unregistered version.
5. Cause 4: deploy a stack whose Outputs reference a hook-type-config / module resource and read DescribeStacks Outputs.
6. Cause 5: deploy AWS::CloudFormation::ResourceDefaultVersion and read its Ref; then deploy one naming an unregistered version.
7. Cause 6: call ListTypeRegistrations with a 1025-character TypeArn.
8. Cause 7: call CreateStackRefactor against a stack carrying a stack policy, and one that would empty a stack; read the refusal reason.
