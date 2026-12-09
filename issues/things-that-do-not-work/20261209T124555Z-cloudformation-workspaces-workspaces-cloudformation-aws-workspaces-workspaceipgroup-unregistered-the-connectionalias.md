Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__workspaces.deploy-workspaces-connection-alias-duplicate-connection-string-rejected cloudformation__workspaces.deploy-workspaces-connection-alias-read-back-then-stack-delete cloudformation__workspaces.deploy-workspaces-ip-group-read-back-update-rules-then-stack-delete cloudformation__workspaces.deploy-workspaces-ip-group-rule-prefix-over-32-rejected cloudformation__workspaces.deploy-workspaces-ip-group-update-to-invalid-rule-rejected-and-rules-kept
Issue-Key: cloudformation__workspaces.deploy-workspaces-connection-alias-duplicate-connection-string-rejected|until#9|AssertionError|raise AssertionError(f"not settled after {timeout_s:.0f}s: {result!r}")
Issue-Key: cloudformation__workspaces.deploy-workspaces-connection-alias-read-back-then-stack-delete|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__workspaces|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# WorkSpaces CloudFormation: AWS::WorkSpaces::WorkspaceIpGroup unregistered, the ConnectionAlias stack never settles, and its Output carries no OutputValue

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three net-new root causes in the WorkSpaces + CloudFormation surface.

Cause 1 of 3: CloudFormation does not register AWS::WorkSpaces::WorkspaceIpGroup.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry is not in the Smithy model (recorded behavior only) — the recordings show the IP group provisioned, its rules updated and removed with the stack, and the invalid-prefix/invalid-rule cases refused by WorkSpaces itself with the original rules kept.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::WorkSpaces::WorkspaceIpGroup]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot manage WorkSpaces IP access-control groups through CloudFormation at all — the template is rejected during validation, so the rule update, the over-/32 prefix refusal and the rules-kept-on-failed-update behaviour are unreachable.
Fix: the CloudFormation resource-type registry and CreateStack/UpdateStack template validator, plus an AWS::WorkSpaces::WorkspaceIpGroup provisioning handler wired to the workspaces service state.
Traces: cloudformation__workspaces.deploy-workspaces-ip-group-read-back-update-rules-then-stack-delete, cloudformation__workspaces.deploy-workspaces-ip-group-rule-prefix-over-32-rejected, cloudformation__workspaces.deploy-workspaces-ip-group-update-to-invalid-rule-rejected-and-rules-kept.

Cause 2 of 3: a stack declaring an AWS::WorkSpaces::ConnectionAlias never reaches a terminal status.
AWS: the stack settles (CREATE_COMPLETE for the first alias, and the duplicate ConnectionString rolls the second stack back with WorkSpaces' own conflict reason).
Emulator: the stack is still non-terminal after 48s with no resource events (`not settled after 48s: []`).
Why: a client deploying a connection alias hangs; waiters never return and the duplicate-connection-string refusal can never be observed.
Fix: the AWS::WorkSpaces::ConnectionAlias resource provider's create/completion signalling.
Traces: cloudformation__workspaces.deploy-workspaces-connection-alias-duplicate-connection-string-rejected.

Cause 3 of 3: the ConnectionAlias stack's Output carries no OutputValue.
AWS: DescribeStacks returns each declared Output with both `OutputKey` and `OutputValue` — here the alias id WorkSpaces minted.
Emulator: the Output entry has no `OutputValue` member, so reading it raises KeyError.
Why: a client that reads the alias id from a stack output (to call DescribeConnectionAliases or to associate the alias) gets a response missing a modelled member.
Fix: the DescribeStacks Outputs serializer / the AWS::WorkSpaces::ConnectionAlias provider's Ref and GetAtt attribute resolution.
Traces: cloudformation__workspaces.deploy-workspaces-connection-alias-read-back-then-stack-delete.

## Evidence
Cause 1 — `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::WorkSpaces::WorkspaceIpGroup]` (x3).
Cause 2 — `AssertionError: not settled after 48s: []`.
Cause 3 — `KeyError: 'OutputValue'`.

## Steps to Reproduce
1. Replay the five checks in trace_ids.
2. Cause 1: CreateStack with an AWS::WorkSpaces::WorkspaceIpGroup resource.
3. Cause 2: CreateStack with an AWS::WorkSpaces::ConnectionAlias and poll DescribeStacks for a terminal status.
4. Cause 3: add an Output referencing the connection alias and read Outputs[0]['OutputValue'] from DescribeStacks.
