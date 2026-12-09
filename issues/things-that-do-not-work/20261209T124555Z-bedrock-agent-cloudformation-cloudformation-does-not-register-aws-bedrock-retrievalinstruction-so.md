Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent__cloudformation.deploy-retrieval-instruction-name-change-replaces-and-deletes-the-old-one bedrock-agent__cloudformation.deploy-retrieval-instruction-round-trip-update-in-place-then-stack-delete bedrock-agent__cloudformation.deploy-retrieval-instruction-with-no-instruction-field-rejected-and-rolled-back
Issue-Key: bedrock-agent__cloudformation|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register AWS::Bedrock::RetrievalInstruction, so every retrieval-instruction stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry does not contain AWS::Bedrock::RetrievalInstruction.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` / HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, and `ValidationError` is CloudFormation's common 400 code; the registry is not modelled (recorded behavior only) — the recordings show the retrieval instruction provisioned, updated in place, replaced on a name change, and the no-instruction template rolled back for its own property reason.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::Bedrock::RetrievalInstruction]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined type names + `]`, names echoed from the request template.
Why: a client cannot model a Bedrock retrieval instruction in CloudFormation at all — name-change replacement, in-place update and the missing-field refusal are all unreachable because the template never validates.
Fix: the CloudFormation resource-type registry / CreateStack-UpdateStack template validator, plus an AWS::Bedrock::RetrievalInstruction provisioning handler wired to the bedrock-agent service state.
Traces: all three failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the retrieval instruction reaches CREATE_COMPLETE (or rolls back naming the missing instruction field).
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Bedrock::RetrievalInstruction]` in all three checks.

## Steps to Reproduce
1. Replay the three checks in trace_ids.
2. CreateStack with a template declaring an AWS::Bedrock::RetrievalInstruction resource.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [AWS::Bedrock::RetrievalInstruction]`.
