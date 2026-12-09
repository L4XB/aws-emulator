Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__xray.deploy-xray-resource-policy-non-json-document-rejected cloudformation__xray.deploy-xray-resource-policy-rename-replaces-the-policy cloudformation__xray.deploy-xray-resource-policy-round-trip-then-in-place-update-and-stack-delete
Issue-Key: cloudformation__xray|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register AWS::XRay::ResourcePolicy, so every X-Ray resource-policy stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry does not contain AWS::XRay::ResourcePolicy.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry itself is not in the Smithy model (recorded behavior only) — the recordings show the resource policy provisioned, updated in place, replaced on a rename and removed with the stack, and the non-JSON document refused by X-Ray's own validation.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::XRay::ResourcePolicy]`; the fixed text is `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, the names echoed from the request template.
Why: a client cannot grant cross-account trace ingestion through CloudFormation — the template is rejected during validation, so the policy round trip, the in-place document update, the rename replacement and the invalid-document refusal are all unreachable.
Fix: the CloudFormation resource-type registry and the CreateStack/UpdateStack template-validation stage, plus an AWS::XRay::ResourcePolicy provisioning handler wired to the xray service state.
Traces: all three failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the resource policy reaches CREATE_COMPLETE (or rolls back for X-Ray's own non-JSON document reason).
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::XRay::ResourcePolicy]` in all three checks.

## Steps to Reproduce
1. Replay the three checks in trace_ids.
2. CreateStack with a template declaring an AWS::XRay::ResourcePolicy resource.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [AWS::XRay::ResourcePolicy]` instead of a StackId.
