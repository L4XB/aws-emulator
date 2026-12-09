Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__resource-explorer-2.deploy-rex-default-view-association-moves-between-views-then-cleared-when-dropped cloudformation__resource-explorer-2.deploy-rex-local-index-reads-back-retags-in-place-then-deleted-with-stack cloudformation__resource-explorer-2.deploy-rex-view-free-text-filter-string-rejected cloudformation__resource-explorer-2.deploy-rex-view-reads-back-filters-update-in-place-then-gone-when-dropped
Issue-Key: cloudformation__resource-explorer-2|GetIndex|ResourceNotFoundException
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# Resource Explorer: GetIndex answers ResourceNotFoundException after a CloudFormation stack created the region's index

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
Cause 1 of 1: an AWS::ResourceExplorer2::Index created by CloudFormation is not visible to GetIndex, which refuses with a not-found error.
AWS: once an index exists in the region (whether created directly or by a stack), GetIndex returns HTTP 200 with the index's Arn, Type and State. `ResourceNotFoundException` with `Index not found in Region <region>` is the answer only when the account has no index in that region; the region name in the message comes from the request's region.
Emulator: GetIndex raises `ResourceNotFoundException` — `Index not found in Region us-west-2` — in all four checks, including right after the stack that creates the index, so the index CloudFormation provisioned is invisible to the data plane.
Why: a client cannot confirm its index exists, cannot read its ARN or state, and every Resource Explorer flow that begins with GetIndex (creating a view, associating a default view, searching) is blocked. The stack reports success while the service denies the resource exists, so the two views of the account disagree.
Fix: the Resource Explorer index state shared between the AWS::ResourceExplorer2::Index resource provider and the GetIndex handler (the provider must register the index in the per-region index state the handler reads).
Traces: all four failing checks in trace_ids.

## Evidence
Expected: GetIndex returns HTTP 200 with the index Arn/Type/State for the index the stack created.
Actual: `botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetIndex operation: Index not found in Region us-west-2` in all four checks (default-view association, local index read-back/retag, view free-text filter refusal, view filter update).

## Steps to Reproduce
1. Replay the four checks in trace_ids.
2. CreateStack with an AWS::ResourceExplorer2::Index resource and wait for CREATE_COMPLETE.
3. Call GetIndex; observe ResourceNotFoundException `Index not found in Region us-west-2` instead of the index's details.
