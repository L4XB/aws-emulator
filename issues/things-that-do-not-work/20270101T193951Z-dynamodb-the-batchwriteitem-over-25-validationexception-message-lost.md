Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batch-write-over-25-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batch-write-over-25-rejected|run#15|AssertionError|assert message == expected, f'expected message {expected!r}, got {message!r}'
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: ec13e46cf3093ca532fb7600175fe7c33c8d6497

# dynamodb: the BatchWriteItem over-25 ValidationException message lost AWS's request-model value echo and its Map-value constraint clause pair (regressed to the element-path form)

> _Note: this issue was identified against the code base at commit `ec13e46cf3093ca532fb7600175fe7c33c8d6497`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteItem

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before submitting.

Cause 1 of 1: BatchWriteItem called with 26 WriteRequests for one table is correctly REFUSED (ValidationException, HTTP 400, and nothing is written), and the 25-request control batch is correctly accepted in full, but the ValidationException *message* the emulator renders for the 25-entry cap is a different sentence from the one AWS returns on the direct DynamoDB path. Failing check: dynamodb.batch-write-over-25-rejected. The check is marked neither ALREADY FILED nor OWNED in the replay report.

AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): BatchWriteItem.RequestItems -> BatchWriteItemRequestMap, a map with @length min 1 max 25 whose key targets TableArn (@length 1..1024) and whose VALUE targets WriteRequests, a list with @length min 1 max 25. A 26-element per-table write list breaks that 25 bound on the map VALUE, so AWS refuses 400 ValidationException and words the refusal as the map-value constraint form with a value echo. Its FIXED text is: "1 validation error detected: Value '" <echo> "' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]" — the bracketed clause pair in exactly that order, the member path spelled lower-camel 'requestItems'. Its VARIABLE part is the single <echo>: AWS renders the DESERIALIZED REQUEST MODEL of RequestItems, i.e. {<tableName>=[WriteRequest(putRequest=PutRequest(item={<attrName>=AttributeValue(s=<value>, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), ...]} — one such tuple per submitted WriteRequest in submission order, structure names from the model, every unset member spelled '=null', map braces with '='. The table name, the attribute names and the attribute values inside that echo come from the request; the bounds 25 and 1 come from the model. (The check builds this template itself in _over_limit_message(); the key names in the quoted run are that run's values filling it, not part of the requirement.)

Emulator: for the same 26-request batch it answers the right code (ValidationException) and status (400) and writes nothing, but the message is the element-path, no-echo form: "1 validation error detected: Value at 'RequestItems.<table>.member' failed to satisfy constraint: Member must have length less than or equal to 25". Three divergences: (a) the "Value '<request-model echo>' at " frame is gone, replaced by a bare "Value at "; (b) the member path is 'RequestItems.<table>.member' (PascalCase, per-table element path) where AWS names the map member 'requestItems'; (c) only the maximum clause is stated, where AWS states the bracketed Map-value clause pair holding BOTH the <=25 and the >=1 bounds.

Why: the message is part of the refusal contract. A client, SDK integration test, log scraper or support tool that matches AWS's sentence to learn WHICH input was rejected never finds the "Value '...' at 'requestItems' ... Map value must satisfy constraint: [...]" segment, and cannot recover the rejected request from the echo AWS provides. The code and status are already right, so the refusal is indistinguishable from AWS except in the one field a caller reads.

Fix: the DynamoDB request-constraint validation-message renderer in the dynamodb service crate — the clause builder used by BatchWriteItem input validation for the 25-entry cap on RequestItems/WriteRequests. It must emit the value-echo / 'requestItems' Map-value sentence for this violation site. IMPORTANT for the fixer: a conflicting recorded form exists for the Step Functions aws-sdk:dynamodb:batchWriteItem path and must NOT be traded away — open issue 20261230T081851Z-dynamodb-stepfunctions-dynamodb-the-batchwriteitem-over-25-requests-validationexception-message.md records the element-path, no-echo form for that path, and its check (dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written) PASSES in this run, i.e. the renderer currently emits the element-path form globally. Both forms are recorded AWS behaviour, so the renderer needs both clause shapes keyed to their own validation sites, not one flipped wholesale. Hypothesis: the two forms come from two different validation sites (top-level map-value constraint vs per-element list-length constraint). Regression guards that pass today and must stay passing: the 25-request control batch must still be accepted whole with no UnprocessedItems and its items readable; the refused 26-request batch must still write nothing; code ValidationException and status 400 must stay.

Related but NOT covering this check: 20261230T081851Z-... (open) asks for the opposite form for the Step Functions path and does not carry this check's replay key; 20261230T185525Z-dynamodb-2-net-new-causes-in-validationexception-message.md (open) concerns the BatchWriteItem map-KEY echo rendering, a different violation site.

Traces: dynamodb.batch-write-over-25-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout: 2875/2943 checks passed (97.7%), 61 mismatched, 7 errored, bootstrap_signal false — dynamodb answers, so this is a fidelity defect, not a service that is down. Per-service line: dynamodb 1905/1928 (99%) 23 failed.

[mismatch] dynamodb.batch-write-over-25-rejected, at check line 47:
  assert message == expected, f'expected message {expected!r}, got {message!r}'
  AssertionError: expected message "1 validation error detected: Value '{<table>=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=bw-over-000, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=bw-over-001, ...)}), ... one tuple per submitted entry ...]}' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]"

The emulator's actual message, as the same renderer produces it on the AppSync-mediated paths in this same run (appsync__dynamodb.vtl-batch-delete-item-of-26-keys-rejected-and-table-unchanged, verbatim from the replay output):
  "1 validation error detected: Value at 'RequestItems.<table>.member' failed to satisfy constraint: Member must have length less than or equal to 25"

Everything else in the check passed before this assertion: the 25-item control batch was accepted with no UnprocessedItems and bw-ctrl-000 was readable; the 26-item batch was refused with code ValidationException; and bw-over-000 was absent afterwards, so the refused batch wrote nothing. Only the message text diverges.

Model used (smithy_query, query=shape): BatchWriteItemRequestMap — type map, @length min 1 max 25, key -> TableArn (@length 1..1024), value -> WriteRequests (list, @length min 1 max 25). The 26-entry per-table list breaks that 25 bound on the map value, which is the constraint AWS's "Map value must satisfy constraint: [...]" clause names.

The table name and the 'bw-over-NNN' key values quoted above are that run's values filling the template; the request id and any SDK tail are per-run values and are not part of the requirement.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioural suite (simparity-behavioral-aws-v1) and read the dynamodb section.
1. CreateTable(TableName=<t>, KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}], BillingMode='PAY_PER_REQUEST') and wait for table_exists.
2. Control (passes today): BatchWriteItem(RequestItems={<t>: [25 PutRequest entries with pk='bw-ctrl-000'..'bw-ctrl-024']}) — must be accepted with UnprocessedItems empty and a consistent GetItem on pk='bw-ctrl-000' must return the item.
3. BatchWriteItem(RequestItems={<t>: [26 PutRequest entries with pk='bw-over-000'..'bw-over-025']}) and read Error.Code and Error.Message. Expect Code=ValidationException (correct today) and Message exactly "1 validation error detected: Value '{<t>=[WriteRequest(putRequest=PutRequest(item={pk=AttributeValue(s=bw-over-000, n=null, b=null, iNT=null, dECIMAL=null, dOUBLE=null, sS=null, nS=null, bS=null, iNTSET=null, dECIMALSET=null, dOUBLESET=null, m=null, l=null, nULL=null, bOOL=null)}, workloadProfileName=null), deleteRequest=null), ... one such tuple per submitted entry, in order ...]}' at 'requestItems' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 25, Member must have length greater than or equal to 1]".
4. Observe instead "1 validation error detected: Value at 'RequestItems.<t>.member' failed to satisfy constraint: Member must have length less than or equal to 25" — no value echo, PascalCase per-table element path, and only the maximum clause.
5. Regression guard: a consistent GetItem on pk='bw-over-000' must still return no item (the refused batch writes nothing).
6. Cross-path guard while fixing: dynamodb__stepfunctions.sdk-batch-write-item-task-with-26-requests-rejected-while-25-are-written records the OTHER form (element path, no echo) and passes today — it must keep passing, and the four appsync__dynamodb 26-entry batch checks (which record this echo form) must also pass.
7. Re-replay dynamodb.batch-write-over-25-rejected; it must pass before closing.
