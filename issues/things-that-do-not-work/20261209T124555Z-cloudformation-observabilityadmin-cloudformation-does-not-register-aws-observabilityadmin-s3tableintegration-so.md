Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__observabilityadmin.deploy-s3-table-integration-round-trip-then-stack-delete cloudformation__observabilityadmin.deploy-second-s3-table-integration-in-account-rejected
Issue-Key: cloudformation__observabilityadmin|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register AWS::ObservabilityAdmin::S3TableIntegration, so both S3 table-integration stacks are refused

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry does not contain AWS::ObservabilityAdmin::S3TableIntegration.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry itself is not in the Smithy model (recorded behavior only) — the recordings show the integration provisioned, read back and removed with the stack, and a second integration in the same account refused by Observability Admin's own singleton rule.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::ObservabilityAdmin::S3TableIntegration]`; the fixed text is `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot configure the Observability Admin S3 table integration through CloudFormation, and the account-level "only one integration" refusal is unreachable because no stack is ever created.
Fix: the CloudFormation resource-type registry and the CreateStack/UpdateStack template validator, plus an AWS::ObservabilityAdmin::S3TableIntegration provisioning handler wired to the observabilityadmin service state.
Traces: both failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the integration reaches CREATE_COMPLETE (the second one being refused by Observability Admin).
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::ObservabilityAdmin::S3TableIntegration]` in both checks.

## Steps to Reproduce
1. Replay the two checks in trace_ids.
2. CreateStack with a template declaring an AWS::ObservabilityAdmin::S3TableIntegration resource.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [AWS::ObservabilityAdmin::S3TableIntegration]`.
