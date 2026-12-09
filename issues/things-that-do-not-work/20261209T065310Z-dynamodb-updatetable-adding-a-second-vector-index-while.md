Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete|_error#13|AssertionError|raise AssertionError(f"{what}: the call was accepted, expected a refusal: {result!r}")
Issue-Commit: ecbeca7dd842c6a55bc809606e39d3da9d04c1a4

# dynamodb: UpdateTable adding a second vector index while another is CREATING is accepted instead of refused LimitExceededException (only 1 online index operation per table)

> _Note: this issue was identified against the code base at commit `ecbeca7dd842c6a55bc809606e39d3da9d04c1a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
This issue carries 1 net-new root cause in the DynamoDB control plane. The single failing check below is not reported by the suite as ALREADY FILED or OWNED.

Cause 1 of 1: UpdateTable with VectorIndexUpdates[].Create naming a NEW vector index, issued while a DIFFERENT vector index on the same table is still CREATING, is accepted (HTTP 200) and a second index is added, instead of being refused 400 LimitExceededException for exceeding the one-online-index-operation-at-a-time limit.
Failing check id for this cause: dynamodb.vector-index-creating-blocks-other-index-but-accepts-self-delete.

AWS: Smithy: UpdateTable declares LimitExceededException among its errors (client error, HTTP 400, httpError defaulted), with the shape documented as "Too many operations for a given subscriber" and the service placing explicit ceilings on simultaneous table/index operations. DynamoDB allows only one online index operation (create or delete) to be in flight per table: a second UpdateTable that creates or deletes another index while one index is still being built is refused 400 LimitExceededException with the message "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table". That message is entirely fixed text for this error class — it carries no request- or state-derived values. The refusal must leave the table's index set unchanged, so the immediately following DescribeTable still lists only the first index.

Emulator: the second UpdateTable is answered HTTP 200. The returned TableDescription reports TableStatus=UPDATING and a VectorIndexes list containing BOTH indexes — the first with IndexStatus=ACTIVE and the second, just-requested one with IndexStatus=CREATING and Backfilling=true. No LimitExceededException is ever produced, so the per-table concurrent-online-index guard is simply absent from the VectorIndexUpdates Create branch. Because the refusal never happens, the rest of the lifecycle the check exercises (the index-set-unchanged DescribeTable, the accepted self-delete once the first index leaves resource allocation, and the ValidationException "The table does not have the specified index: <index-name>" from SearchVectors against the removed index) is never reached and remains unverified.

Why: a client that serializes its index builds by catching LimitExceededException and retrying never exercises that path — the emulator accepts the overlapping request and the client then observes two indexes building at once, a table state AWS never serves. Conversely, provisioning code that legitimately relies on the limit to detect a concurrency bug sees a false success, and capacity/schema-management logic written against the real limit is dead code here.

Fix: the UpdateTable handler's VectorIndexUpdates Create branch (and the shared online-index admission check it should use alongside GlobalSecondaryIndexUpdates) — before mutating table state, reject the request with LimitExceededException when any index on the target table is already in a CREATING or DELETING state. The serializer must emit the 400 LimitExceededException with the fixed subscriber-limit message.

Related open issue on the same surface that the suite does NOT report as owning this check (its Cause 4 covers the opposite direction — DELETING a still-CREATING vector index should be refused ResourceInUseException — not the concurrent-create limit filed here), and which should be closed together with this one: 20261202T041207Z-dynamodb-4-net-new-causes-an-index-bearing.md.

Traces: the failing check id listed above, as an example.

## Evidence
Cause 1 — Expected: the second UpdateTable(TableName=<t>, VectorIndexUpdates=[{Create:{IndexName:<i2>, VectorAttribute:{AttributeName:<attr>}, Dimensions:4, DistanceFunction:COSINE, Projection:{ProjectionType:ALL}}}]) issued while index <i1> is still CREATING is refused HTTP 400, Error.Code "LimitExceededException", Error.Message "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table" (all fixed text for this class — no request or state values appear in it), and DescribeTable immediately afterwards still lists exactly the one index <i1>.

Actual: HTTP 200. AssertionError: "UpdateTable adding vidx-b while vidx-a is building: the call was accepted, expected a refusal: {'TableDescription': {... 'TableStatus': 'UPDATING', ... 'VectorIndexes': [{'IndexName': 'vidx-a', ... 'IndexStatus': 'ACTIVE', ...}, {'IndexName': 'vidx-b', ... 'DistanceFunction': 'COSINE', 'IndexStatus': 'CREATING', 'Backfilling': True, ...}]}}" — i.e. a second index was created and reported CREATING/Backfilling alongside the first. (Table name, table/index ARNs, TableId, timestamps and the index names shown are per-run values, not requirements; the requirement is the 400 / LimitExceededException / fixed message and the unchanged index set.)

## Steps to Reproduce
1. CreateTable with BillingMode=PAY_PER_REQUEST, KeySchema=[{pk, HASH}], AttributeDefinitions=[{pk, S}]; wait for ACTIVE.
2. PutItem a few items each carrying a 4-element list attribute "emb" of N values.
3. UpdateTable(TableName=<t>, VectorIndexUpdates=[{Create:{IndexName:"vidx-a", VectorAttribute:{AttributeName:"emb"}, Dimensions:4, DistanceFunction:"EUCLIDEAN", Projection:{ProjectionType:"ALL"}}}]) and confirm the response reports vidx-a with IndexStatus=CREATING.
4. Immediately issue a second UpdateTable(TableName=<t>, VectorIndexUpdates=[{Create:{IndexName:"vidx-b", VectorAttribute:{AttributeName:"emb"}, Dimensions:4, DistanceFunction:"COSINE", Projection:{ProjectionType:"ALL"}}}]) while vidx-a is still CREATING. Observed: HTTP 200 with both indexes in VectorIndexes. Expected: 400 LimitExceededException "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously per table", with DescribeTable still listing only vidx-a.
5. Or replay the check id in trace_ids.
