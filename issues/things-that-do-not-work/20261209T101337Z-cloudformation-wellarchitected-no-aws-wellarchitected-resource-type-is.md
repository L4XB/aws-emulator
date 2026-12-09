Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__wellarchitected.deploy-lens-publishes-a-custom-lens-a-workload-reviews-then-stack-delete cloudformation__wellarchitected.deploy-lens-risk-rule-with-unknown-risk-level-rejected cloudformation__wellarchitected.deploy-wellarchitected-review-template-round-trip-applies-notes-then-update-and-stack-delete cloudformation__wellarchitected.deploy-wellarchitected-review-template-unknown-lens-rejected cloudformation__wellarchitected.deploy-workload-reads-back-through-well-architected-then-stack-delete cloudformation__wellarchitected.deploy-workload-without-review-owner-rejected
Issue-Key: cloudformation__wellarchitected|CreateStack|ValidationError
Issue-Commit: e2db41a94409c2480f7b8b97323c448b77322545

# cloudformation__wellarchitected: no AWS::WellArchitected::* resource type is registered — CreateStack refuses every Lens / Workload / ReviewTemplate template as "Unrecognized resource types"

> _Note: this issue was identified against the code base at commit `e2db41a94409c2480f7b8b97323c448b77322545`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One cause, one root: CloudFormation's template resource-type registry carries no AWS::WellArchitected::* type, so every template that declares a Well-Architected resource is refused at CreateStack and no Well-Architected estate can be deployed through CloudFormation at all.

Cause 1 of 1: AWS::WellArchitected::Lens, AWS::WellArchitected::Workload and AWS::WellArchitected::ReviewTemplate are not registered resource types.
AWS: recorded behavior only for the registry contents — CloudFormation accepts a template whose Resources declare AWS::WellArchitected::Workload, AWS::WellArchitected::Lens and AWS::WellArchitected::ReviewTemplate; CreateStack returns 200 with a StackId and the stack settles CREATE_COMPLETE, DescribeStackResources reports each logical resource with its own PhysicalResourceId (the workload id, the lens ARN, the review-template ARN) and DeleteStack tears the underlying Well-Architected resources down. A template that violates one of those types' schemas (an unknown risk level in a lens rule, a workload with no ReviewOwner, a review template naming an unknown lens) is refused or rolled back by the resource handler, which is what the three rejection checks in this group assert — none of them can be reached today.
Emulator: CreateStack is refused 400 ValidationError with Message "Template format error: Unrecognized resource types: [<type list>]". The fixed text is "Template format error: Unrecognized resource types: [" + the comma-separated types from the request's template + "]"; the observed lists were [AWS::WellArchitected::Lens, AWS::WellArchitected::Workload], [AWS::WellArchitected::Lens], [AWS::WellArchitected::ReviewTemplate] and [AWS::WellArchitected::Workload] — that message is correct FOR AN UNKNOWN TYPE, the defect is that these three types are not known.
Why: a client that deploys its Well-Architected workloads, custom lenses and review templates as infrastructure-as-code cannot create a stack at all — the very first call fails, so nothing downstream (stack events, drift, Ref/GetAtt of a workload id or lens ARN, stack deletion cleanup) is reachable. The Well-Architected data-plane APIs themselves answer, so the gap is purely CloudFormation's.
Fix: CloudFormation's template resource-type registry and the three resource handlers it dispatches to (create/read/update/delete for Lens, Workload and ReviewTemplate, each mapped onto the existing wellarchitected ImportLens/CreateLensVersion, CreateWorkload and CreateReviewTemplate state), plus the property-schema validation those handlers apply.
Traces: all six checks under the suite heading `cloudformation__wellarchitected` (see trace_ids); each fails on its first CreateStack.

Note on identity: the suite lists these checks under the composite heading `cloudformation__wellarchitected`, which is used verbatim as this issue's service token (matching the existing `cloudformation__<service>` issues such as 20261109T161346Z-cloudformation-gamelift-… ). The defect itself lives in the CloudFormation crate; wellarchitected is the estate the template describes. No existing open issue names AWS::WellArchitected::*.

## Evidence
deploy-lens-publishes-a-custom-lens-a-workload-reviews-then-stack-delete: botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::WellArchitected::Lens, AWS::WellArchitected::Workload]
deploy-lens-risk-rule-with-unknown-risk-level-rejected: … Unrecognized resource types: [AWS::WellArchitected::Lens]
deploy-wellarchitected-review-template-round-trip-applies-notes-then-update-and-stack-delete: … Unrecognized resource types: [AWS::WellArchitected::ReviewTemplate]
deploy-wellarchitected-review-template-unknown-lens-rejected: … Unrecognized resource types: [AWS::WellArchitected::ReviewTemplate]
deploy-workload-reads-back-through-well-architected-then-stack-delete: … Unrecognized resource types: [AWS::WellArchitected::Workload]
deploy-workload-without-review-owner-rejected: … Unrecognized resource types: [AWS::WellArchitected::Workload]
Expected in each case: CreateStack 200 with a StackId, the stack reaching a terminal CREATE_COMPLETE (or, for the three rejection checks, a resource-level failure/rollback raised by the resource handler rather than a template-format refusal).

## Steps to Reproduce
1. Build and boot the emulator, then replay the six `cloudformation__wellarchitected` behavioral checks.
2. Or directly: cloudformation CreateStack with a template whose Resources contain a single AWS::WellArchitected::Workload (Properties: WorkloadName, Description, Environment=PREPRODUCTION, AwsRegions, ReviewOwner, Lenses=[wellarchitected]).
3. Observe 400 ValidationError "Template format error: Unrecognized resource types: [AWS::WellArchitected::Workload]" instead of a StackId. Repeat with AWS::WellArchitected::Lens and AWS::WellArchitected::ReviewTemplate.
