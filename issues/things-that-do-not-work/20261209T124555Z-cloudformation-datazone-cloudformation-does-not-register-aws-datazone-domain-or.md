Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__datazone.deploy-datazone-blueprint-configuration-by-blueprint-id-rejected cloudformation__datazone.deploy-datazone-custom-service-environment-round-trip-then-child-and-stack-delete cloudformation__datazone.deploy-datazone-environment-unenabled-blueprint-rejected
Issue-Key: cloudformation__datazone|UpdateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register AWS::DataZone::Domain or AWS::DataZone::Project, so DataZone stacks are refused at CreateStack/UpdateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry does not contain AWS::DataZone::Domain or AWS::DataZone::Project.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>, ...]` with code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack/UpdateStack model InsufficientCapabilitiesException and TokenAlreadyExistsException (CreateStack additionally AlreadyExists/LimitExceeded), with `ValidationError` as CloudFormation's common 400 code; the registry is not in the Smithy model (recorded behavior only) — the recordings show the DataZone domain and project provisioned and the blueprint/environment negatives rolled back for their own reasons.
Emulator: CreateStack and UpdateStack are refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::DataZone::Domain]` or `[AWS::DataZone::Domain, AWS::DataZone::Project]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot stand up a DataZone domain or project in CloudFormation, so the blueprint-configuration, custom-service-environment and unenabled-blueprint behaviours are unreachable — the template never validates and the stack cannot be created or evolved.
Fix: the CloudFormation resource-type registry / the CreateStack-UpdateStack template-validation stage, plus AWS::DataZone::Domain and AWS::DataZone::Project provisioning handlers wired to the datazone service state. The open issue 20261109T135938Z-cloudformation-datazone-createstack-refuses-every-aws-datazone-resource.md owns the environment-action/profile/owner checks; these three checks are not carried by it.
Traces: all three failing checks in trace_ids.

## Evidence
Expected: CreateStack/UpdateStack accept the template and the DataZone domain and project reach CREATE_COMPLETE.
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the UpdateStack operation: Template format error: Unrecognized resource types: [AWS::DataZone::Domain]` (x2) and `... when calling the UpdateStack operation: Template format error: Unrecognized resource types: [AWS::DataZone::Domain, AWS::DataZone::Project]`.

## Steps to Reproduce
1. Replay the three checks in trace_ids.
2. CreateStack (or UpdateStack) with a template declaring an AWS::DataZone::Domain, optionally with an AWS::DataZone::Project.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]`.
