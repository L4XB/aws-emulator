Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup__cloudformation.deploy-backup-legal-hold-future-to-date-rejected backup__cloudformation.deploy-backup-legal-hold-round-trip-then-canceled-on-stack-delete
Issue-Key: backup__cloudformation|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register AWS::Backup::LegalHold, so legal-hold stacks are refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry does not contain AWS::Backup::LegalHold.
AWS: a template declaring a type in CloudFormation's resource specification is accepted and provisioned; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` / HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException and `ValidationError` is CloudFormation's common 400; the registry itself is not modelled (recorded behavior only) — the recordings show the legal hold provisioned and then CANCELED on stack delete, and the bad-date template rolled back for its own property reason.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::Backup::LegalHold]`; the fixed text is `Template format error: Unrecognized resource types: [` + the comma-joined type names + `]`, the names echoed from the request template.
Why: a client cannot create a Backup legal hold through CloudFormation at all, and cannot observe the hold being canceled when the stack is deleted — the template is rejected before any resource is attempted.
Fix: the CloudFormation resource-type registry / template-validation stage plus an AWS::Backup::LegalHold provisioning handler wired to the backup service state.
Traces: both failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId; the legal hold reaches CREATE_COMPLETE (control) or the stack rolls back naming the invalid future ToDate (negative).
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Backup::LegalHold]`.

## Steps to Reproduce
1. Replay the checks in trace_ids.
2. CreateStack with a template declaring an AWS::Backup::LegalHold resource.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [AWS::Backup::LegalHold]` instead of a StackId.
