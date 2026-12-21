Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete|_error#13|AssertionError|raise AssertionError(f"{what}: the call was accepted, expected a refusal: {result!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 663a23f6f1872870c123c53f1c11686772673f0d

# DynamoDB UpdateTable accepts a second vector-index create while another vector index is still CREATING instead of refusing LimitExceededException

> _Note: this issue was identified against the code base at commit `663a23f6f1872870c123c53f1c11686772673f0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Cause 1 of 1: UpdateTable does not enforce the one-online-index-operation-at-a-time rule for VectorIndexUpdates.

AWS: UpdateTable models LimitExceededException (client error, HTTP 400) — Smithy: UpdateTable errors = [InternalServerError, InvalidEndpointException, LimitExceededException, ResourceInUseException, ResourceNotFoundException]; input member VectorIndexUpdates targets VectorIndexUpdateList. Recorded behavior: while a vector index on a table is still in its create/backfill lifecycle, a further UpdateTable that creates (or deletes) a DIFFERENT online index on that same table is refused with HTTP 400, Error.Code 'LimitExceededException' and Error.Message 'Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table'. That message is entirely fixed text for this error class — it carries no request- or state-derived values — so it must be reproduced verbatim. The refusal leaves the table's index set unchanged: a following DescribeTable still reports only the first index. Once the first index has left resource allocation (DescribeTable reports Backfilling true or IndexStatus ACTIVE) the self-delete of that same index IS accepted and reports IndexStatus DELETING.

Emulator: the second UpdateTable is ACCEPTED. It answers 200 with TableDescription.TableStatus 'UPDATING' and VectorIndexes listing BOTH indexes — the first with IndexStatus 'ACTIVE' and the newly requested one with IndexStatus 'CREATING' — so no LimitExceededException is raised at all and the table's index set is mutated by a call AWS refuses. Hypothesis: the emulator settles a freshly created vector index to ACTIVE immediately rather than holding it in a CREATING/resource-allocation phase, so there is no in-flight online-index operation for a concurrency guard to observe; no such guard appears to exist either way.

Why: a client that serializes online index changes by catching LimitExceededException and retrying (the documented and SDK-idiomatic pattern) sees the emulator accept concurrent index builds that real DynamoDB rejects. Code written and tested against the emulator will hit an unexpected 400 LimitExceededException on real AWS, and conversely tests that assert the refusal (and that the refused call left the index set unchanged) cannot pass against the emulator. Index-lifecycle state machines also diverge: callers that wait for CREATING -> Backfilling -> ACTIVE never observe the transitional states.

Fix: the UpdateTable handler's VectorIndexUpdates path — it needs a pre-condition that rejects the update with LimitExceededException and the message above whenever any index on the target table is already in an in-flight create/delete state, plus the table-state machine that keeps a newly created vector index in CREATING (and reports Backfilling) rather than settling it to ACTIVE within the same request.

Traces: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete.

Note: open issue 20261029T180026Z-dynamodb-global-tables-replica-auto-scaling-indexed-query.md covers vector-index operations answering 501 NotImplemented; this is a different cause — here the operation IS implemented and answers 200 where AWS refuses.

## Evidence
Check: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete

Expected (AWS): the second UpdateTable, issued immediately after the UpdateTable that created vector index 'vidx-a' while vidx-a is still CREATING, is refused:
  HTTP 400
  Error.Code = 'LimitExceededException'
  Error.Message = 'Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table'  (fixed text, no variable parts)
and DescribeTable afterwards still lists exactly ['vidx-a'].

Actual (emulator): the call succeeded. Harness assertion:
  AssertionError: UpdateTable adding vidx-b while vidx-a is building: the call was accepted, expected a refusal: {'TableDescription': {... 'TableStatus': 'UPDATING', ... 'VectorIndexes': [{'IndexName': 'vidx-a', ..., 'IndexStatus': 'ACTIVE', ...}, {'IndexName': 'vidx-b', ..., 'DistanceFunction': 'COSINE', 'IndexStatus': 'CREATING', ...}]}}

Two observable divergences in that one response: (a) no LimitExceededException, and (b) the first index already reports IndexStatus 'ACTIVE' immediately after its create was requested, so it never occupies the CREATING/resource-allocation phase the limit is defined over. (Table name, ARNs, TableId and timestamps in the response are per-run values and are not part of the requirement.)

## Steps to Reproduce
1. CreateTable with KeySchema [{pk, HASH}], AttributeDefinitions [{pk, S}], BillingMode PAY_PER_REQUEST; wait for ACTIVE.
2. PutItem 40 items, each with attribute 'emb' = L of 4 N values.
3. UpdateTable with VectorIndexUpdates=[{Create: {IndexName: 'vidx-a', VectorAttribute: {AttributeName: 'emb'}, Dimensions: 4, DistanceFunction: 'EUCLIDEAN', Projection: {ProjectionType: 'ALL'}}}]. Observe the response reports vidx-a IndexStatus CREATING.
4. IMMEDIATELY call UpdateTable again with VectorIndexUpdates=[{Create: {IndexName: 'vidx-b', VectorAttribute: {AttributeName: 'emb'}, Dimensions: 4, DistanceFunction: 'COSINE', Projection: {ProjectionType: 'ALL'}}}].
   Expected: HTTP 400 LimitExceededException, message 'Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table'.
   Actual: HTTP 200 with both vidx-a (ACTIVE) and vidx-b (CREATING) in TableDescription.VectorIndexes.
5. DescribeTable: expected VectorIndexes == ['vidx-a'] only; the emulator now reports both.
