Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms__cloudformation.deploy-cfn-cleanrooms-analysis-template-round-trip-update-and-delete cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete cleanrooms__cloudformation.deploy-cfn-cleanrooms-privacy-budget-template-round-trip-update-and-delete cleanrooms__cloudformation.deploy-cfn-cleanrooms-second-differential-privacy-budget-template-rejected cleanrooms__cloudformation.deploy-configured-table-allowed-column-absent-from-glue-rejected cleanrooms__cloudformation.deploy-configured-table-round-trip-rule-drop-and-stack-delete
Issue-Key: cleanrooms__cloudformation|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation registers no AWS::CleanRooms::* resource type, so every Clean Rooms stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains none of AWS::CleanRooms::AnalysisTemplate, AWS::CleanRooms::ConfiguredTable, AWS::CleanRooms::ConfiguredTableAssociation or AWS::CleanRooms::PrivacyBudgetTemplate.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` under code `ValidationError` / HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException and `ValidationError` is CloudFormation's common 400; the registry is not in the model (recorded behavior only) — the recordings show these resources provisioned, updated and deleted, and the second differential-privacy budget template refused for its own reason.
Emulator: CreateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [...]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot build an AWS Clean Rooms collaboration through CloudFormation at all. Nothing in the template is attempted, so the configured-table / association / analysis-template / privacy-budget round trips and the Glue-column and duplicate-budget refusals are all unreachable.
Fix: the CloudFormation resource-type registry and CreateStack/UpdateStack template validator, plus AWS::CleanRooms::* provisioning handlers wired to the cleanrooms service state.
Traces: all six failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the Clean Rooms resources reach a terminal stack status.
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::CleanRooms::AnalysisTemplate]` and the variants `[AWS::CleanRooms::ConfiguredTableAssociation]`, `[AWS::CleanRooms::PrivacyBudgetTemplate]` (x2), `[AWS::CleanRooms::ConfiguredTable]` (x2).

## Steps to Reproduce
1. Replay the six checks in trace_ids.
2. CreateStack with a template declaring any AWS::CleanRooms::* resource.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]` instead of a StackId.
