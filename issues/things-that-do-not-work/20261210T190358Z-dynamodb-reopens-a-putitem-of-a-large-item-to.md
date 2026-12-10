Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-get-item-with-no-read-capacity-for-any-key-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|PutItem|ProvisionedThroughputExceededException
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8deb521c89c252be8371f7b1103210880db2d46b

# REOPENS: a PutItem of a large item to a freshly created 1-WCU PROVISIONED table is still refused ProvisionedThroughputExceededException — no burst capacity

> _Note: this issue was identified against the code base at commit `8deb521c89c252be8371f7b1103210880db2d46b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutItem

## Description
REOPENS 20261129T110836Z-dynamodb-8-net-new-causes-index-creation-never.md: its fix left the call refused.

Cause 1 of 1: a write whose cost exceeds the steady provisioned rate is refused on a table that has just been created and has never been written to, i.e. the table's accrued burst allowance is not available to the write-metering path. (That resolved issue's Cause 2 named this exact check id — dynamodb.batch-get-item-with-no-read-capacity-for-any-key-rejected — and the identical PutItem refusal; the fix did not clear it, so the call is still refused.)

AWS:      Smithy (com.amazonaws.dynamodb#DynamoDB_20120810): PutItem declares ProvisionedThroughputExceededException (errorKind client, httpError 400) whose documented message for this class is 'The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.' — fixed text with no variable part; BatchGetItem declares the same error. The model does not state the metering rule, so for the rule itself this is recorded/documented behavior only: a PROVISIONED table meters consumption against its ProvisionedThroughput plus the capacity it has accrued while idle (DynamoDB's documented burst allowance, up to 300 seconds of unused capacity), so a single ~120 KB PutItem (~120 WCU) issued to a table created moments earlier with ReadCapacityUnits=1 / WriteCapacityUnits=1 is ACCEPTED (HTTP 200) and billed, and ProvisionedThroughputExceededException is returned only once the steady rate AND that accrued burst are spent. The recording shows the whole fixture setup — one key-only item plus three ~120 KB items written back to back into the fresh 1-WCU table — succeeding, which is what lets the check go on to measure read throttling on BatchGetItem.

Emulator: the setup write is refused on every attempt. The SDK's default retry budget is exhausted and botocore raises: ProvisionedThroughputExceededException: An error occurred (ProvisionedThroughputExceededException) when calling the PutItem operation (reached max retries: 3): The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API. So the write-metering state charges the request against the 1 WCU/second steady rate only, with no accrued-burst credit for a table that has been idle since CreateTable; the error code/message/status themselves match AWS, only the accept/refuse decision diverges. The check dies in setup, so none of its graded assertions (the one-unit probe read, the read-side ProvisionedThroughputExceededException with ThrottlingReasons [{reason: TableReadProvisionedThroughputExceeded, resource: <table ARN>}], and the on-demand control table returning every item) is ever reached.

Why:      a client cannot write a large item to a newly provisioned table at all — exactly the first thing every seeding script, migration job, CDK/Terraform post-deploy hook and fixture does. Worse, the refusal is retryable, so the client burns its entire retry budget and then surfaces a throttling error for a request AWS serves on the first attempt; capacity planning and back-pressure code is driven from a boundary that does not exist on AWS. Any test of real read-side throttling is unreachable because its data can never be loaded.

Fix:      the token-bucket / burst accounting in the DynamoDB throughput-metering state consulted by the write handlers (PutItem, and the sibling UpdateItem / BatchWriteItem / TransactWriteItems / ExecuteTransaction paths that share it): a table must start with its burst allowance available at CreateTable and accrue unused capacity while idle, so a single write costing more than one second of provisioned capacity is served from that credit instead of refused. Keep the already-correct code, message and ThrottlingReasons shape for the case where the burst really is spent — note the related fixed issue 20261129T182657Z-cloudwatch-dynamodb-lambda-a-1-wcu-dynamodb-table.md requires that sustained writes past capacity DO still throttle, so restoring burst must not remove enforcement.

Traces:   dynamodb.batch-get-item-with-no-read-capacity-for-any-key-rejected (verdict error).

## Evidence
Failing check (verdict error) dynamodb.batch-get-item-with-no-read-capacity-for-any-key-rejected:

  File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ProvisionedThroughputExceededException: An error occurred (ProvisionedThroughputExceededException) when calling the PutItem operation (reached max retries: 3): The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.

The failing call is the fixture's own setup, _new_table(...) -> ddb.put_item(TableName=table, Item={'k': {'S': k}, 'fill': {'S': 'g'*(120*1024)}}) against the table created with ProvisionedThroughput {ReadCapacityUnits: 1, WriteCapacityUnits: 1} immediately after the table_exists waiter returned.

Expected (AWS): HTTP 200 for each of the four setup writes (one key-only item plus three ~120 KB items) on the just-created 1-RCU/1-WCU table, served from the table's accrued burst capacity; ProvisionedThroughputExceededException only after the steady rate and that burst are exhausted.
Actual (emulator): HTTP 400 ProvisionedThroughputExceededException 'The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.' on the first large write and on all of botocore's retries of it, so the check aborts in setup.

Fixed-issue history: 20261129T110836Z-dynamodb-8-net-new-causes-index-creation-never.md (status fixed) listed this check id in Issue-Trace-Ids and described this refusal as its Cause 2 ('the first write to a freshly created low-capacity table is refused as throttled'); the refusal is unchanged, so that fix left the call refused. Open issue 20261207T160746Z-dynamodb-2-net-new-causes-an-index-bearing.md and open 20261112T231149Z-dynamodb-table-state-never-converges-after-a-throughput.md touch neighbouring throughput/table-state surfaces but carry neither this check id nor this cause, so they do not cover it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. dynamodb CreateTable with AttributeDefinitions [{k, S}], KeySchema [{k, HASH}] and ProvisionedThroughput {ReadCapacityUnits: 1, WriteCapacityUnits: 1}; wait for the table_exists waiter.
3. Immediately PutItem one small item: Item={'k': {'S': 'tiny'}} — this is accepted.
4. Immediately PutItem a ~120 KB item: Item={'k': {'S': 'alpha'}, 'fill': {'S': 'g'*(120*1024)}}. Against AWS this returns HTTP 200 (served from the fresh table's burst allowance); against the emulator it is refused HTTP 400 ProvisionedThroughputExceededException on the first attempt and on every SDK retry, ending in '(reached max retries: 3)'.
5. Repeat for two more ~120 KB items ('bravo', 'charlie'): on AWS all three land, which is the precondition the read-throttling assertions need.
6. Or replay the check id in trace_ids: dynamodb.batch-get-item-with-no-read-capacity-for-any-key-rejected.
