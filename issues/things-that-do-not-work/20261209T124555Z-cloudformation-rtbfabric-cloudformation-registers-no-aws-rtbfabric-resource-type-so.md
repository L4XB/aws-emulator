Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rtbfabric.deploy-cfn-requester-gateway-arn-set-in-template-rejected cloudformation__rtbfabric.deploy-rtbfabric-link-error-log-sampling-above-100-change-set-rejected cloudformation__rtbfabric.deploy-rtbfabric-link-reads-back-from-both-gateways-then-stack-delete-removes-it cloudformation__rtbfabric.deploy-rtbfabric-responder-gateway-stack-round-trip-then-delete
Issue-Key: cloudformation__rtbfabric|CreateStack|ValidationError
Issue-Key: cloudformation__rtbfabric|CreateChangeSet|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation registers no AWS::RTBFabric::* resource type, so every RTB Fabric stack and change set is refused

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains none of AWS::RTBFabric::RequesterGateway, AWS::RTBFabric::ResponderGateway or AWS::RTBFabric::Link.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>, ...]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry is not in the Smithy model (recorded behavior only) — the recordings show the gateways and the link provisioned, read back from both gateways and removed with the stack, the read-only gateway ARN in the template refused, and the over-100 error-log sampling refused at change-set time.
Emulator: CreateStack and CreateChangeSet are refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [...]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot model RTB Fabric gateways or links in CloudFormation at all. The refusal happens during template validation, so the link round trip, the read-only-ARN refusal and the change-set-time sampling refusal are all unreachable, and even a change set cannot be planned.
Fix: the CloudFormation resource-type registry and the CreateStack/CreateChangeSet/UpdateStack template-validation stage, plus AWS::RTBFabric::* provisioning handlers wired to the rtbfabric service state.
Traces: all four failing checks in trace_ids.

## Evidence
Expected: CreateStack/CreateChangeSet accept the template and the RTB Fabric resources reach a terminal status.
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::RTBFabric::RequesterGateway]`, `... [AWS::RTBFabric::RequesterGateway, AWS::RTBFabric::ResponderGateway]`, `... [AWS::RTBFabric::ResponderGateway]`, and `... when calling the CreateChangeSet operation: ... [AWS::RTBFabric::Link]`.

## Steps to Reproduce
1. Replay the four checks in trace_ids.
2. CreateStack with a template declaring an AWS::RTBFabric::RequesterGateway / ResponderGateway, and CreateChangeSet with an AWS::RTBFabric::Link.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]`.
