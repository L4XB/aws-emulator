Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__identitystore.deploy-identitystore-group-display-name-taken-rejects-api-duplicate cloudformation__identitystore.deploy-identitystore-group-duplicate-display-name-rejected cloudformation__identitystore.deploy-identitystore-group-membership-round-trip-then-membership-and-stack-delete cloudformation__identitystore.deploy-identitystore-group-round-trip-update-and-stack-delete
Issue-Key: cloudformation__identitystore|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register AWS::IdentityStore::Group or AWS::IdentityStore::GroupMembership, so every Identity Store stack is refused

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains neither AWS::IdentityStore::Group nor AWS::IdentityStore::GroupMembership.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>, ...]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry itself is not in the Smithy model (recorded behavior only) — the recordings show the group and membership provisioned, updated and removed with the stack, and the duplicate-display-name cases refused by Identity Store with its own error.
Emulator: every CreateStack carrying one of these types is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::IdentityStore::Group]` or `[AWS::IdentityStore::Group, AWS::IdentityStore::GroupMembership]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot manage IAM Identity Center groups and memberships through CloudFormation at all. The template is rejected during validation, so the group round trip, the membership round trip, and both duplicate-display-name refusals are unreachable.
Fix: the CloudFormation resource-type registry and CreateStack/UpdateStack template validator, plus AWS::IdentityStore::Group and AWS::IdentityStore::GroupMembership provisioning handlers wired to the identitystore service state.
Traces: all four failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the Identity Store group/membership reach CREATE_COMPLETE (or the duplicate case is refused by Identity Store).
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::IdentityStore::Group]` (x3) and `... [AWS::IdentityStore::Group, AWS::IdentityStore::GroupMembership]`.

## Steps to Reproduce
1. Replay the four checks in trace_ids.
2. CreateStack with a template declaring an AWS::IdentityStore::Group (optionally plus AWS::IdentityStore::GroupMembership).
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]` instead of a StackId.
