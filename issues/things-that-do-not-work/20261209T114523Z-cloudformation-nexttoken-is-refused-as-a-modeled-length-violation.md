Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-list-change-sets-next-token-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-list-change-sets-next-token-length-bound cloudformation-describe-stacks-next-token-length-edge cloudformation-list-resource-scans-next-token-length-edge cloudformation-list-stack-refactors-page-size-and-unissued-token cfn-list-stack-instance-resource-drifts-page-bounds cfn-list-stack-instances-page-bounds cloudformation-list-stack-refactor-actions-page-size-and-unknown-refactor cloudformation-stackset-autodeployment-targets-page-bounds list-stack-set-operation-results-id-and-token-bounds cfn-describe-stack-events-next-token-length-bound
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ListChangeSets|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|DescribeStacks|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListResourceScans|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackRefactors|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackInstanceResourceDrifts|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|ListStackInstanceResourceDrifts|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackInstanceResourceDrifts|4xx->4xx|status
Issue-Key: cloudformation|ListStackInstances|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|ListStackInstances|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackInstances|4xx->4xx|status
Issue-Key: cloudformation|ListStackRefactorActions|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|ListStackRefactorActions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackRefactorActions|4xx->4xx|status
Issue-Key: cloudformation|ListStackSetAutoDeploymentTargets|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackSetOperationResults|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|ListStackSetOperationResults|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ListStackSetOperationResults|4xx->4xx|status
Issue-Key: cloudformation|DescribeStackEvents|2xx->4xx|$.DescribeStackEventsResponse
Issue-Key: cloudformation|DescribeStackEvents|2xx->4xx|status
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# nextToken is refused as a modeled length violation instead of AWS's invalid-token refusal (10 causes)

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChangeSets

## Description
This bundle carries TEN causes with one root: the paginated read handlers run a Smithy-style @length pre-check on NextToken and answer a constrained-member ValidationError, where AWS instead treats the token as an opaque continuation token — refusing it with its own invalid-token message, or not reaching the token at all because the named resource is resolved first. All ten must be closed before submitting.

Shared fault
AWS: Smithy models NextToken as @length min 1 max 1024 (com.amazonaws.cloudformation#NextToken), but the recorded responses show AWS does NOT surface that bound as '1 validation error detected: Value '<token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024'. For an unusable token AWS answers its own per-operation invalid-token refusal (400 ValidationError), whose message is '<token> is not a valid NextToken' on the change-set/stack/refactor list paths, 'The NextToken value is invalid.' on ListResourceScans, and 'NextToken is not valid' on ListStackSetOperations — fixed text with the submitted token as the only variable part where the wording includes it. And where the request also names a resource that does not exist, AWS resolves the resource FIRST: 404 StackSetNotFoundException 'StackSet <name> not found', 404 StackRefactorNotFoundException 'Stack refactor [<id>] does not exist', 404 OperationNotFoundException 'Operation not found', or 400 ValidationError 'Auto-deployment targets are only available for service-managed stack sets'.
Emulator: every one of these paths answers 400 ValidationError with the generic constrained-member sentence on 'nextToken', pre-empting both the invalid-token wording and the resource/semantic refusal — so four clusters lose a 404 and its error code entirely, and one request AWS accepts (200) is refused.
Why: a paginating client cannot tell 'this page token is stale/garbage' from 'this stack set does not exist' — it sees 400 ValidationError where AWS returned 404 StackSetNotFoundException / StackRefactorNotFoundException / OperationNotFoundException, so retry-vs-fail logic and not-found handling both take the wrong branch; and a caller passing a maximum-length token that AWS honours gets a hard refusal instead of its page.
Fix: the list handlers' pagination-token decoding and the ordering of input validation — drop the @length pre-check on NextToken, resolve the named stack set / refactor / operation and the operation's own semantic pre-conditions first, then reject an unissued token with that operation's invalid-token message.

Cause 1 of 10: ListChangeSets. AWS: 400 ValidationError '<1025-char token> is not a valid NextToken'. Emulator: '1 validation error detected: Value '<token>... [1025 bytes]' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024'. Fixture cfn-list-change-sets-next-token-length-bound, step task#4.

Cause 2 of 10: DescribeStacks. AWS: '<token> is not a valid NextToken'. Emulator: the nextToken length sentence. Fixture cloudformation-describe-stacks-next-token-length-edge, step task#1 (cluster also covers task#3).

Cause 3 of 10: ListResourceScans. AWS: 'The NextToken value is invalid.' Emulator: the nextToken length sentence. Fixture cloudformation-list-resource-scans-next-token-length-edge, step task#1 (cluster also covers task#2).

Cause 4 of 10: ListStackRefactors. AWS: '<token> is not a valid NextToken'. Emulator: the nextToken length sentence. Fixture cloudformation-list-stack-refactors-page-size-and-unissued-token, step task#3.

Cause 5 of 10: ListStackInstanceResourceDrifts against a stack set that does not exist. AWS: 404, Error.Code 'StackSetNotFoundException', message 'StackSet <stackSetName> not found'. Emulator: 400 'ValidationError' with the nextToken length sentence. Fixture cfn-list-stack-instance-resource-drifts-page-bounds, step task#1.

Cause 6 of 10: ListStackInstances against a stack set that does not exist. AWS: 404 StackSetNotFoundException 'StackSet <stackSetName> not found'. Emulator: 400 ValidationError nextToken length. Fixture cfn-list-stack-instances-page-bounds, step task#1.

Cause 7 of 10: ListStackRefactorActions for an unknown refactor. AWS: 404 'StackRefactorNotFoundException', 'Stack refactor [<stackRefactorId>] does not exist'. Emulator: 400 ValidationError nextToken length. Fixture cloudformation-list-stack-refactor-actions-page-size-and-unknown-refactor, step task#3.

Cause 8 of 10: ListStackSetAutoDeploymentTargets on a self-managed stack set. AWS: 400 ValidationError 'Auto-deployment targets are only available for service-managed stack sets'. Emulator: 400 ValidationError nextToken length — the semantic refusal is never reached. Fixture cloudformation-stackset-autodeployment-targets-page-bounds, step task#4.

Cause 9 of 10: ListStackSetOperationResults for an operation id that does not exist. AWS: 404 'OperationNotFoundException', 'Operation not found'. Emulator: 400 ValidationError nextToken length. Fixture list-stack-set-operation-results-id-and-token-bounds, step task#4.

Cause 10 of 10: DescribeStackEvents with a token at the boundary. AWS: 200 with the full StackEvents page. Emulator: 400 ValidationError nextToken length — an accepted request is refused. Fixture cfn-describe-stack-events-next-token-length-bound, step task#3 (cluster also covers task#4).

Traces: the ten fixture/step pairs above.

## Evidence
Cause 1 (cfn-list-change-sets-next-token-length-bound#task#4, expected 400 / actual 400):
expected Message = 'Pgggg…(1025 chars)…gggg is not a valid NextToken'
actual   Message = "1 validation error detected: Value 'Pgggg…... [1025 bytes]' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 1024"

Cause 5 (cfn-list-stack-instance-resource-drifts-page-bounds#task#1): expected status 404, actual 400; expected Error.Code 'StackSetNotFoundException', actual 'ValidationError'; expected Message 'StackSet <stackSetName> not found', actual the nextToken length sentence.
Cause 6 (cfn-list-stack-instances-page-bounds#task#1): expected 404 StackSetNotFoundException 'StackSet <stackSetName> not found', actual 400 ValidationError nextToken length.
Cause 7 (cloudformation-list-stack-refactor-actions-page-size-and-unknown-refactor#task#3): expected 404 StackRefactorNotFoundException 'Stack refactor [<id>] does not exist', actual 400 ValidationError nextToken length.
Cause 9 (list-stack-set-operation-results-id-and-token-bounds#task#4): expected 404 OperationNotFoundException 'Operation not found', actual 400 ValidationError nextToken length.
Cause 8 (cloudformation-stackset-autodeployment-targets-page-bounds#task#4): expected 400 'Auto-deployment targets are only available for service-managed stack sets', actual 400 nextToken length sentence.
Cause 10 (cfn-describe-stack-events-next-token-length-bound#task#3): expected status 200 with $.DescribeStackEventsResponse.DescribeStackEventsResult.StackEvents populated, actual status 400 and no DescribeStackEventsResponse at all.
Cause 3 (cloudformation-list-resource-scans-next-token-length-edge#task#1): expected 'The NextToken value is invalid.', actual the nextToken length sentence.

Smithy: com.amazonaws.cloudformation#NextToken is a string with @length min 1 max 1024 and is used by every one of these inputs, yet no recorded AWS response reports it as a constrained-member ValidationError.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay cfn-list-change-sets-next-token-length-bound step task#4 (ListChangeSets with a 1025-character NextToken) and compare $.ErrorResponse.Error.Message with the recorded '<token> is not a valid NextToken'.
3. Replay cfn-list-stack-instances-page-bounds step task#1 and cfn-list-stack-instance-resource-drifts-page-bounds step task#1 (a non-existent stack set plus an over-long NextToken): the recorded responses are 404 StackSetNotFoundException, the emulator answers 400 ValidationError on nextToken.
4. Replay cloudformation-list-stack-refactor-actions-page-size-and-unknown-refactor#task#3, list-stack-set-operation-results-id-and-token-bounds#task#4 and cloudformation-stackset-autodeployment-targets-page-bounds#task#4 for the other pre-empted refusals.
5. Replay cfn-describe-stack-events-next-token-length-bound#task#3: the recorded response is 200 with a full StackEvents page; the emulator answers 400.
