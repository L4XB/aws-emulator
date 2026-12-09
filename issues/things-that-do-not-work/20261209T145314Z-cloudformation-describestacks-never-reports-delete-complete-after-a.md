Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-import-stack-as-provisioned-product
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-import-stack-as-provisioned-product
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: cloudformation|DescribeStacks|2xx->2xx|$
Issue-Key: cloudformation|DescribeStacks|2xx->2xx|$.DescribeStacksResponse.DescribeStacksResult.Stacks.member.DeletionTime
Issue-Related: 20261029T171940Z-cloudformation-change-set-previews-operation-events-and-the.md
Issue-Related: 20261103T171935Z-cloudformation-never-validates-a-stack-policy-so-invalid.md
Issue-Commit: 4964d6072d5789161d70a3073722fc26ab8157d1

# CloudFormation DescribeStacks never reports DELETE_COMPLETE after a stack is deleted

> _Note: this issue was identified against the code base at commit `4964d6072d5789161d70a3073722fc26ab8157d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
One net-new wire divergence in the emulated AWS CloudFormation service (sdkId cloudformation): a stack that has been deleted is still described as CREATE_COMPLETE, so a client polling DescribeStacks for deletion to finish never observes a terminal state and the replay poll was capped at 60s.

Cause 1 of 1: after DeleteStack, DescribeStacks keeps reporting the stack as created instead of transitioning it to DELETE_COMPLETE with a DeletionTime and a DELETE_STACK last operation.
AWS: Smithy: DeleteStack (StackName required) returns an empty output and models only TokenAlreadyExistsException, i.e. the deletion is asynchronous and its progress is observed through DescribeStacks. DescribeStacks returns Stacks (list of Stack); Stack.StackStatus is a required enum whose values include DELETE_IN_PROGRESS and DELETE_COMPLETE, Stack.DeletionTime is a timestamp documented "The time the stack was deleted", and Stack.LastOperations is a list describing "the most recent operations performed on this stack". The recording shows that once the delete completes, DescribeStacks for that stack name returns StackStatus DELETE_COMPLETE, a DeletionTime (a timestamp, which the corpus marks shaped-not-asserted because the clock value is per-run), and LastOperations whose member has OperationType DELETE_STACK with an OperationId; the other members (StackId, StackName, Description, Outputs, Tags, DriftInformation) are unchanged.
Emulator: the same request keeps returning StackStatus 'CREATE_COMPLETE' with no DeletionTime and LastOperations.member.OperationType 'CREATE_STACK', so the replay's wait-for-deletion poll ran to its 60s cap without ever seeing a terminal delete state.
Why: deletion is unobservable. Every client that deletes a stack waits on DescribeStacks (that is what the DeleteStack waiters in the AWS SDKs and the CLI do) and this emulator makes that wait hang until the caller's own timeout, then report the stack as still created. Anything built on "delete, then wait, then recreate" — including Service Catalog's own import/terminate flows that drive CloudFormation underneath — stalls or proceeds against a stack it believes still exists, and a client that keys cleanup off DeletionTime or off the DELETE_STACK entry in LastOperations never sees either.
Fix: the stack lifecycle in the CloudFormation state machine — DeleteStack must advance the stack record to DELETE_IN_PROGRESS and then DELETE_COMPLETE, stamp DeletionTime, and append a DELETE_STACK entry to LastOperations; the DescribeStacks serializer must project those fields (DeletionTime included) for a deleted stack rather than continuing to emit the creation-time snapshot.
Traces: servicecatalog-import-stack-as-provisioned-product#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200; 435 steps, 364 passed, 63 mismatched, 8 blocked, score 83.7%, 28 divergence clusters). The cluster is verdict=mismatch, service=cloudformation, expected 200 / actual 200, with EMPTY stub_path and EMPTY owned_by, i.e. net-new. cloudformation is bootstrapped (service-com-amazonaws-cloudformation-cloudformation is in get_bootstrap_status().bootstrapped).

servicecatalog-import-stack-as-provisioned-product#task#12, DescribeStacks (awsQuery, DescribeStacksResponse/DescribeStacksResult/Stacks/member):
  $: poll capped at 60s — the step polled DescribeStacks waiting for the deleted stack's terminal state and never reached it
  $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.StackStatus: expected 'DELETE_COMPLETE', got 'CREATE_COMPLETE'
  $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.DeletionTime: expected a timestamp ('<shaped-not-asserted>'), absent from the emulator's response
  $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.LastOperations.member.OperationType: expected 'DELETE_STACK', got 'CREATE_STACK'
  (the rest of the member matched: StackId, StackName, Description 'one string parameter', Outputs, Tags, RollbackConfiguration, DeploymentConfig, DriftInformation; the emulator additionally emitted CreationTime and EnableTerminationProtection, which are not part of the divergence)

Model evidence (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json, via smithy_query): DeleteStack input StackName required, output empty, errors = TokenAlreadyExistsException only; DescribeStacks output Stacks (list of Stack), no modeled errors; Stack.StackStatus required enum with values including DELETE_IN_PROGRESS and DELETE_COMPLETE; Stack.DeletionTime timestamp "The time the stack was deleted"; Stack.LastOperations "Information about the most recent operations performed on this stack".

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (cloudformation is bootstrapped: service-com-amazonaws-cloudformation-cloudformation is in get_bootstrap_status().bootstrapped).
2. Replay fixture servicecatalog-import-stack-as-provisioned-product up to step task#12: create a CloudFormation stack with one string parameter and one output, import it as a Service Catalog provisioned product, then DeleteStack it (or terminate the provisioned product, which deletes the stack).
3. Poll DescribeStacks with that StackName. Observe that every response reports StackStatus 'CREATE_COMPLETE' with no DeletionTime and LastOperations.member.OperationType 'CREATE_STACK'; the step's wait is capped at 60s without the stack ever reaching DELETE_COMPLETE.
4. Expected: once deletion finishes, DescribeStacks returns StackStatus DELETE_COMPLETE, a DeletionTime timestamp, and a LastOperations member with OperationType DELETE_STACK.
5. Full sweep: replay_wire_corpus() reproduces the cluster; re-replay servicecatalog-import-stack-as-provisioned-product#task#12 to confirm the fix.
