Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote
Issue-Key: dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote|run#28|AssertionError|assert got == want, f"the SELECT returned {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: ec416a5e92ec1838733971c8228d211e3f023f18

# dynamodb__stepfunctions: the aws-sdk:dynamodb:executeStatement task result spells AttributeValue members BOOL/NULL/SS instead of the SDK member names Bool/Nul/Ss

> _Note: this issue was identified against the code base at commit `ec416a5e92ec1838733971c8228d211e3f023f18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Cause 1 of 1: a Step Functions Task whose Resource is an AWS SDK integration, arn:aws:states:::aws-sdk:dynamodb:executeStatement, returns the selected item with the DynamoDB WIRE member names for the boolean, null and string-set attribute types, where AWS's SDK integrations return the SDK's own member names. Failing check: dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote.
  AWS: Smithy (com.amazonaws.dynamodb): AttributeValue is a union whose members are S, N, B, SS, NS, BS, M, L, NULL and BOOL — that is the spelling of the DynamoDB data plane, and the one the check's PutItem writes and GetItem reads back. The aws-sdk:* Step Functions integrations do not pass the service's JSON through; they re-serialize the SDK response object, so its members appear under the SDK's PascalCased member names. Recorded behavior for this task: the ExecuteStatement result's Items carry S, N, L and M unchanged, but the boolean comes back as 'Bool', the null as 'Nul' and the string set as 'Ss' — i.e. {'paid': {'Bool': true}}, {'note': {'Nul': true}}, {'labels': {'Ss': [...]}} — while the same attributes are written and read as BOOL/NULL/SS through the DynamoDB API itself.
  Emulator: the task result keeps the wire spelling: the SELECT returned {'qty': {'N': '12.5'}, 'paid': {'BOOL': True}, 'lines': {'L': [...]}, 'pk': {'S': 'basket-7'}, 'ship': {'M': {...}}, 'note': {'NULL': True}} where 'paid' must be {'Bool': True} and 'note' must be {'Nul': True} (and 'labels' must arrive under 'Ss'). The S, N, L and M members match; the status is SUCCEEDED and the row selected is the right one, so only the member naming of the BOOL/NULL/SS types in the SDK-integration result diverges.
  Why: every state machine that reads a PartiQL SELECT through the SDK integration and then addresses a boolean, a null or a string set — the documented path '$.Items[0].<attr>.Bool' and its siblings — resolves nothing, so the downstream state fails with States.Runtime (the JSONPath 'could not be found in the input') or silently carries a payload the next state cannot interpret; a workflow developed against AWS breaks on the emulator and vice versa.
  Fix: the AttributeValue rendering used by the Step Functions aws-sdk:dynamodb:* service-integration result (ExecuteStatement, BatchExecuteStatement and the other aws-sdk DynamoDB actions), which must map the union's BOOL/NULL/SS/NS/BS members to the SDK member names Bool/Nul/Ss/Ns/Bs on the way out while S, N, B, M and L keep theirs.
  CAUTION — do not fix this by renaming in the shared serializer: open issue 20261231T192622Z-dynamodb-stepfunctions-stepfunctions-the-dynamodb-service-integration-serializes-the-attributevalue.md reports the OPPOSITE requirement for the OPTIMIZED integrations (arn:aws:states:::dynamodb:getItem/putItem/... must return BOOL/NULL because they pass the DynamoDB response through unchanged). The two integration families are recorded with different spellings; the naming must be decided per integration family, and that issue carries neither this check nor this operation.
  Traces: dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (2862/2943 passed, bootstrap_signal false). Service heading '### dynamodb__stepfunctions', check dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote, verdict [mismatch]:

  AssertionError: the SELECT returned {'qty': {'N': '12.5'}, 'paid': {'BOOL': True}, 'lines': {'L': [{'S': 'apple'}, {'N': '3'}]}, 'pk': {'S': 'basket-7'}, 'ship': {'M': {'city': {'S': 'Springfield'}, 'zip': {'N': '1234'}}}, 'note': {'NULL': True}}, expected {'pk': {'S': 'basket-7'}, 'qty': {'N': '12.5'}, 'paid': {'Bool': True}, 'note': {'Nul': True}, 'lines': {'L': [{'S': 'apple'}, {'N': '3'}]}, 'ship': {'M': {'city': {'S': 'Springfield'}, 'zip': {'N': '1234'}}}}

Expected vs actual: the only differences are the attribute-value member names of the boolean and the null attribute — expected 'Bool' and 'Nul', got 'BOOL' and 'NULL'. The item's key, numbers, list and map are per-check request values and round-trip correctly. The check's next assertion (the string set must arrive as the single member 'Ss') was not reached, but it is the same mapping.

Cross-check inside the same check: the item is written with PutItem and read back with GetItem through the DynamoDB API using BOOL/NULL/SS without complaint, the state machine's execution status is SUCCEEDED, and a SELECT of an absent key returns []. The divergence is introduced only by the aws-sdk:dynamodb:executeStatement task result.

Smithy reference used: com.amazonaws.dynamodb#AttributeValue is a union with members S, N, B, SS, NS, BS, M, L, NULL, BOOL (the wire spelling the data plane uses).

## Steps to Reproduce
1. CreateTable(TableName=<t>, BillingMode PAY_PER_REQUEST, KeySchema pk HASH, AttributeDefinitions pk S) and wait for it to exist.
2. PutItem an item mixing the types, e.g. {'pk': {'S': 'basket-7'}, 'qty': {'N': '12.5'}, 'paid': {'BOOL': true}, 'note': {'NULL': true}, 'lines': {'L': [{'S': 'apple'}, {'N': '3'}]}, 'ship': {'M': {'city': {'S': 'Springfield'}, 'zip': {'N': '1234'}}}, 'labels': {'SS': ['fresh', 'local']}}, plus a second item at another key.
3. Create a role trusted by states.amazonaws.com allowing dynamodb:PartiQLSelect on the table ARN.
4. Create an EXPRESS state machine with one Task: Resource 'arn:aws:states:::aws-sdk:dynamodb:executeStatement', Parameters {Statement: 'SELECT * FROM "<t>" WHERE pk = ?', 'Parameters.$': '$.params', ConsistentRead: true}, ResultSelector {'items.$': '$.Items'}.
5. StartSyncExecution with input {'params': [{'S': 'basket-7'}]}. The execution SUCCEEDs (already right); inspect items[0]: the boolean must be under 'Bool', the null under 'Nul' and the string set under 'Ss', while S/N/L/M keep their names. Observe the emulator returning 'BOOL', 'NULL' (and 'SS').
6. Regression guard: an OPTIMIZED integration Task (Resource 'arn:aws:states:::dynamodb:getItem') over the same item must STILL return 'BOOL'/'NULL'/'SS' — see open issue 20261231T192622Z.
7. Re-replay dynamodb__stepfunctions.sdk-execute-statement-select-returns-the-typed-item-the-table-api-wrote.
