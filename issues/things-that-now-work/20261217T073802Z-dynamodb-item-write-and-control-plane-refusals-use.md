Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.bulk-put-items-unknown-performance-tier-rejected dynamodb.batch-write-item-lsi-sort-key-over-1024-bytes-rejected-whole dynamodb.update-item-lsi-sort-key-over-1024-bytes-rejected dynamodb.transact-write-items-lsi-sort-key-over-1024-bytes-rejected dynamodb.update-expression-301-additions-rejected-while-301-assignments-apply dynamodb.update-item-aliased-bracketed-name-is-a-literal-top-level-attribute dynamodb.update-item-aliased-bracketed-name-in-two-clauses-overlap-rejected dynamodb.update-item-condition-arithmetic-operand-rejected dynamodb.update-table-gsi-key-attribute-name-length-bounds-rejected dynamodb.update-table-gsi-throughput-equal-to-current-rejected dynamodb.restore-from-backup-global-index-override-absent-from-backup-rejected dynamodb.transact-write-items-action-cap-outranks-a-missing-table dynamodb.transact-write-items-condition-checks-count-toward-the-action-cap-rejected dynamodb.execute-statement-index-select-past-gsi-read-capacity-names-index-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.bulk-put-items-unknown-performance-tier-rejected|run#18|AssertionError|assert got == want, f"an unknown PerformanceTier was refused with {got!r}, expected {want!r}"
Issue-Key: dynamodb.batch-write-item-lsi-sort-key-over-1024-bytes-rejected-whole|run#13|AssertionError|assert got == expected, f"a 1025-byte LSI sort key in a batch: expected {expected!r}, got {got!r}"
Issue-Key: dynamodb.update-item-lsi-sort-key-over-1024-bytes-rejected|run#17|AssertionError|assert got == expected, f"a 1025-byte LSI sort key: expected {expected!r}, got {got!r}"
Issue-Key: dynamodb.transact-write-items-lsi-sort-key-over-1024-bytes-rejected|run#12|AssertionError|assert got == expected, f"a 1025-byte LSI sort key in a transaction: expected {expected!r}, got {got!r}"
Issue-Key: dynamodb.update-expression-301-additions-rejected-while-301-assignments-apply|run#11|AssertionError|assert got == _OVER_CAP, f"301 additions answered {got!r}, expected {_OVER_CAP!r}"
Issue-Key: dynamodb|UpdateItem|ValidationException
Issue-Key: dynamodb.update-item-condition-arithmetic-operand-rejected|run#11|AssertionError|assert (code, message) == ("ValidationException", expected), (
Issue-Key: dynamodb.update-table-gsi-key-attribute-name-length-bounds-rejected|_refused#20|AssertionError|raise AssertionError(f"the index create was expected to be refused, but AWS answered {answer!r}")
Issue-Key: dynamodb.update-table-gsi-throughput-equal-to-current-rejected|run#10|AssertionError|assert got == ("ValidationException", expected_first), (
Issue-Key: dynamodb.restore-from-backup-global-index-override-absent-from-backup-rejected|run#16|AssertionError|assert got == ("ValidationException", _MESSAGE), f"an override adding an index answered {got!r}"
Issue-Key: dynamodb.transact-write-items-action-cap-outranks-a-missing-table|run#15|AssertionError|assert got == ("ValidationException", OVER_CAP_MESSAGE), (
Issue-Key: dynamodb.transact-write-items-condition-checks-count-toward-the-action-cap-rejected|run#16|AssertionError|assert got == (
Issue-Key: dynamodb.execute-statement-index-select-past-gsi-read-capacity-names-index-rejected|run#23|AssertionError|assert got == ("ProvisionedThroughputExceededException", _INDEX_THROTTLE_TEXT), (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# dynamodb: item-write and control-plane refusals use the wrong message, error class or no refusal at all (10 causes)

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateItem

## Description
THIS BUNDLE CONTAINS 10 CAUSES. Each cause below must be closed before this issue is submitted; the failing check ids for each cause are named with it.

Cause 1 of 10: an enum-constraint ValidationException lists the value set in model order instead of sorted.
Failing check ids: dynamodb.bulk-put-items-unknown-performance-tier-rejected.
AWS: Smithy BulkOperationPerformanceTier is an enum whose values are STANDARD and ACCELERATED; AWS's enum-constraint message lists the admissible set in sorted order: "1 validation error detected: Value '<supplied>' at 'performanceTier' failed to satisfy constraint: Member must satisfy enum value set: [ACCELERATED, STANDARD]" (the member path and the bracketed set are fixed text; the value comes from the request).
Emulator: the set is emitted in model declaration order — "... Member must satisfy enum value set: [STANDARD, ACCELERATED]".
Why: tests and tooling that match AWS's refusal text for an enum violation do not match; the same ordering defect is already filed for another enum in 20261215T050005Z-dynamodb-the-conditionaloperator-enum-constraint-validationexception-lists-the.md, which does not carry this check id.
Fix: the enum-constraint clause of the request-validation message builder (sort the value set).
Traces: the check id above.

Cause 2 of 10: an over-long LSI sort key is refused with the aggregate-range-key message instead of the index-key size message, and inside a transaction with the wrong error class.
Failing check ids: dynamodb.batch-write-item-lsi-sort-key-over-1024-bytes-rejected-whole, dynamodb.update-item-lsi-sort-key-over-1024-bytes-rejected, dynamodb.transact-write-items-lsi-sort-key-over-1024-bytes-rejected.
AWS: recorded behavior only for the text (Constraints: an index key attribute value is bounded at 1024 bytes for a sort key): a write whose item carries an LSI sort key value over 1024 bytes is refused ValidationException "One or more parameter values were invalid: Size limit exceeded for Index Key <attribute> Actual Size: <n> bytes Max Size: 1024 bytes IndexName: <index>" — the attribute name, the actual size and the index name come from the request and the table's schema, the rest is fixed text. Inside TransactWriteItems the same violation is a per-action cancellation: Smithy TransactWriteItems models TransactionCanceledException, and AWS answers it with "Transaction cancelled, please refer cancellation reasons for specific reasons [None, ValidationError]" and a CancellationReasons entry carrying Code ValidationError and that message for the offending action.
Emulator: all three surfaces answer ValidationException "One or more parameter values were invalid: Aggregated size of all range keys has exceeded the size limit of 1024 bytes" — a different violation, naming neither the attribute, the actual size nor the index; and TransactWriteItems answers a top-level ValidationException with no CancellationReasons instead of TransactionCanceledException.
Why: the caller cannot tell which item attribute or which index is over the bound, and a transactional client that keys on TransactionCanceledException/CancellationReasons to find the offending action sees an undifferentiated top-level error.
Fix: index-key size validation in the item-write path (PutItem/UpdateItem/BatchWriteItem) and its per-action wrapping in the TransactWriteItems handler.
Traces: the three check ids above.

Cause 3 of 10: the UpdateExpression operator count counts two operators per ADD-style addition.
Failing check ids: dynamodb.update-expression-301-additions-rejected-while-301-assignments-apply.
AWS: recorded behavior only: an UpdateExpression over the operator ceiling is refused ValidationException "1 validation error detected: Invalid UpdateExpression: The expression contains too many operators; operator count: <n>", where <n> is the number of operators the expression actually contains — 301 for 301 additions.
Emulator: the same request is refused with "operator count: 602" — every addition is counted twice.
Why: the count is the diagnostic the caller uses to shrink the expression; a doubled count misstates how far over the limit the request is, and the same doubling will mis-trigger the ceiling for expressions AWS accepts.
Fix: the UpdateExpression operator counter in expression parsing/validation.
Traces: the check id above.

Cause 4 of 10: an ExpressionAttributeName whose value contains brackets is parsed as a document path instead of a literal attribute name.
Failing check ids: dynamodb.update-item-aliased-bracketed-name-is-a-literal-top-level-attribute, dynamodb.update-item-aliased-bracketed-name-in-two-clauses-overlap-rejected.
AWS: recorded behavior only (Expressions.ExpressionAttributeNames): the substitution of an expression attribute name is the literal attribute name, not a path fragment — an alias defined as {"#lit": "slots[0]"} names a top-level attribute spelled 'slots[0]'. SET through it adds that top-level attribute and leaves the list 'slots' untouched; because they are different paths, one expression may name both #lit and slots[0], and attribute_exists(#lit) / a ProjectionExpression over #lit address the literal attribute.
Emulator: the alias is re-parsed as a path, so UpdateItem answers ValidationException "1 validation error detected: Invalid UpdateExpression: Two document paths overlap with each other; must remove or rewrite one of these paths; path one: [slots, [0]], path two: [slots, [0]]" even for the single-clause SET, and both checks fault on that refusal.
Why: an attribute whose name contains brackets can only be addressed through an alias; treating the substitution as a path makes such attributes unreachable and refuses expressions AWS accepts.
Fix: expression-attribute-name substitution in the expression parser — a substituted name is a terminal attribute name and is not re-parsed.
Traces: the two check ids above.

Cause 5 of 10: arithmetic in a ConditionExpression is refused as function misuse instead of a syntax error.
Failing check ids: dynamodb.update-item-condition-arithmetic-operand-rejected.
AWS: recorded behavior only: ConditionExpression has no arithmetic, so an operand like 'size(line_items) + :one > :two' or 'amount_n - :one > :two' is a parse failure: ValidationException "1 validation error detected: Invalid ConditionExpression: Syntax error; token: \"<token>\", near: \"<near>\"" — the token ('+', '-') and the near-context are taken from the submitted expression, the rest is fixed text.
Emulator: it answers "1 validation error detected: Invalid ConditionExpression: The function is not allowed to be used this way in an expression; function: size" — a different diagnosis that does not apply at all to the 'amount_n - :one' form.
Why: the message points the caller at the size() function rather than at the unsupported operator, so the expression cannot be repaired from the error.
Fix: ConditionExpression parsing — an arithmetic operator must fail as a syntax error with its token and context.
Traces: the check id above.

Cause 6 of 10: a GSI key attribute name over 255 UTF-8 bytes is accepted.
Failing check ids: dynamodb.update-table-gsi-key-attribute-name-length-bounds-rejected.
AWS: recorded behavior only (Constraints): an index key attribute name is bounded at 255 UTF-8 bytes as well as 255 characters; a name of 128 multi-byte characters (256 UTF-8 bytes) is refused ValidationException "Attribute name size has exceeded the maximum size (in utf-8 bytes) of 255" and no index is created.
Emulator: UpdateTable accepts it — the response is 200 with TableStatus UPDATING and a GlobalSecondaryIndexes entry whose RANGE key is the 128-character multi-byte name, IndexStatus CREATING.
Why: the byte bound is what the storage layer enforces; accepting the name builds an index AWS would never create, so a template or script that works against the emulator fails against AWS.
Fix: attribute-name validation for index key schemas in UpdateTable/CreateTable — measure UTF-8 bytes as well as characters.
Traces: the check id above.

Cause 7 of 10: the no-op GSI throughput refusal words its clauses differently from AWS.
Failing check ids: dynamodb.update-table-gsi-throughput-equal-to-current-rejected.
AWS: recorded behavior only: an UpdateTable that sets a GSI's provisioned throughput to its current value is refused ValidationException "The provisioned throughput for the index <index> will not change. The requested value equals the current value. Current ReadCapacityUnits provisioned for index <index>: <n>. Requested ReadCapacityUnits: <n>. Current WriteCapacityUnits provisioned for index <index>: <n>. Requested WriteCapacityUnits: <n>. ..." — the index name is repeated in each 'provisioned for index <index>' clause and the numbers come from the table's state and the request.
Emulator: the clauses read "Current ReadCapacityUnits provisioned for the index: 1." / "Current WriteCapacityUnits provisioned for the index: 1." — 'the index' instead of the index's name.
Why: the refusal is the signal a client uses to recognise a no-op update; a message that drops the index name cannot identify which index of several was the no-op.
Fix: the UpdateTable no-op throughput refusal message.
Traces: the check id above.

Cause 8 of 10: RestoreTableFromBackup refuses an index-adding override with an emulator-authored message.
Failing check ids: dynamodb.restore-from-backup-global-index-override-absent-from-backup-rejected.
AWS: recorded behavior only: Smithy RestoreTableFromBackup takes GlobalSecondaryIndexOverride, and a restore cannot add an index the source table never had — AWS refuses it ValidationException "Invalid Request: Index <index> does not match a secondary index that existed in the source table and cannot be created during the restore operation" (the index name comes from the request) and creates no target table.
Emulator: it answers ValidationException "Invalid GlobalSecondaryIndexOverride: the backup records no global secondary index named <index>" — an emulator-authored sentence.
Why: the status and class are right but the text is not AWS's, so message-matching clients and docs diverge.
Fix: the RestoreTableFromBackup override validation message.
Traces: the check id above.

Cause 9 of 10: the 100-action TransactWriteItems cap refusal dumps the deserialized request instead of AWS's constraint sentence, including on the precedence paths.
Failing check ids: dynamodb.transact-write-items-action-cap-outranks-a-missing-table, dynamodb.transact-write-items-condition-checks-count-toward-the-action-cap-rejected.
AWS: Smithy TransactWriteItems.TransactItems is a list with @length min 1 max 100, so a 101-action transaction — including one that also names a missing table, and one made of 99 Puts plus 2 ConditionChecks — is refused ValidationException "1 validation error detected: Value at 'TransactItems' failed to satisfy constraint: Member must have length less than or equal to 100" and nothing else is evaluated.
Emulator: the message echoes the whole deserialized list as a server-side object dump — "1 validation error detected: Value '[TransactWriteItem(conditionCheck=null, put=Put(item={pk=AttributeValue(s=..., n=null, b=null, ...)}, tableName=..., ...)), ...]' failed to satisfy constraint: ..." — leaking internal field names and producing a multi-kilobyte error body.
Why: the error body is unbounded in the size of the request and exposes internal type names; a client matching AWS's sentence never matches. (The open issue 20261215T164728Z-dynamodb-2-net-new-causes-the-transact-items.md reports the same dump for the plain cap checks and does not carry these two precedence check ids.)
Fix: the list-length constraint clause of the request-validation message builder for TransactItems — emit the member path with no value echo.
Traces: the two check ids above.

Cause 10 of 10: throughput exceeded on a global secondary index is reported with the table-level message.
Failing check ids: dynamodb.execute-statement-index-select-past-gsi-read-capacity-names-index-rejected.
AWS: recorded behavior only: a read that exceeds a GSI's provisioned read capacity is refused ProvisionedThroughputExceededException with "The level of configured provisioned throughput for one or more global secondary indexes of the table was exceeded. Consider increasing your provisioning level for the under-provisioned global secondary indexes with the UpdateTable API" — fixed text that names the index dimension.
Emulator: it answers the table-level sentence "The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API."
Why: an operator reading the refusal raises table capacity, which does not relieve an under-provisioned index, so the throttling persists.
Fix: the throttling refusal message selection in the read path — distinguish an index limiter from the table limiter.
Traces: the check id above.

## Evidence
Behavioral suite replay, service dynamodb: 1737/1824 (95%), 87 failed. Per cause:

Cause 1 — expected "... enum value set: [ACCELERATED, STANDARD]", got "... enum value set: [STANDARD, ACCELERATED]".
Cause 2 — expected ('ValidationException', 'One or more parameter values were invalid: Size limit exceeded for Index Key <attr> Actual Size: 1025 bytes Max Size: 1024 bytes IndexName: <index>'), got ('ValidationException', 'One or more parameter values were invalid: Aggregated size of all range keys has exceeded the size limit of 1024 bytes') on BatchWriteItem and UpdateItem; in TransactWriteItems expected ('TransactionCanceledException', 'Transaction cancelled, please refer cancellation reasons for specific reasons [None, ValidationError]', [{'Code': 'None'}, {'Code': 'ValidationError', 'Message': 'One or more parameter values were invalid: Size limit exceeded for Index Key <attr> Actual Size: 1025 bytes Max Size: 1024 bytes IndexName: <index>'}]), got ('ValidationException', 'One or more parameter values were invalid: Aggregated size of all range keys has exceeded the size limit of 1024 bytes', None).
Cause 3 — expected 'operator count: 301', got 'operator count: 602'.
Cause 4 — botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the UpdateItem operation: 1 validation error detected: Invalid UpdateExpression: Two document paths overlap with each other; must remove or rewrite one of these paths; path one: [slots, [0]], path two: [slots, [0]] (and the same for [shelf, [2]] in the two-clause check).
Cause 5 — expected '1 validation error detected: Invalid ConditionExpression: Syntax error; token: "+", near: ") + :one"', got '1 validation error detected: Invalid ConditionExpression: The function is not allowed to be used this way in an expression; function: size'.
Cause 6 — AssertionError: the index create was expected to be refused, but AWS answered HTTP 200 with TableStatus 'UPDATING' and a GlobalSecondaryIndexes entry whose RANGE key is the 128-character 'é…' name, IndexStatus 'CREATING'.
Cause 7 — expected '... Current ReadCapacityUnits provisioned for index by-region: 1. ...', got '... Current ReadCapacityUnits provisioned for the index: 1. ...'.
Cause 8 — expected ('ValidationException', 'Invalid Request: Index by-spine does not match a secondary index that existed in the source table and cannot be created during the restore operation'), got ('ValidationException', 'Invalid GlobalSecondaryIndexOverride: the backup records no global secondary index named by-spine').
Cause 9 — expected "1 validation error detected: Value at 'TransactItems' failed to satisfy constraint: Member must have length less than or equal to 100", got "1 validation error detected: Value '[TransactWriteItem(conditionCheck=null, put=Put(item={pk=AttributeValue(s=pair-000, n=null, b=null, iNT=null, …)}, tableName=…, …)), …]' …" (the item values are per-run).
Cause 10 — expected ('ProvisionedThroughputExceededException', 'The level of configured provisioned throughput for one or more global secondary indexes of the table was exceeded. Consider increasing your provisioning level for the under-provisioned global secondary indexes with the UpdateTable API'), got ('ProvisionedThroughputExceededException', 'The level of configured provisioned throughput for the table was exceeded. Consider increasing your provisioning level with the UpdateTable API.').

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: StartBulkPutItems with PerformanceTier='TURBO' and read the ValidationException message.
3. Cause 2: create a table with an LSI, then PutItem via BatchWriteItem, UpdateItem and TransactWriteItems with a 1025-byte LSI sort key value; read the error code, message and CancellationReasons.
4. Cause 3: UpdateItem with an UpdateExpression of 301 ADD-style additions and read the operator count in the refusal.
5. Cause 4: put an item with a list attribute 'slots', then UpdateItem with UpdateExpression 'SET #lit = :tag' and ExpressionAttributeNames {'#lit': 'slots[0]'}.
6. Cause 5: UpdateItem with ConditionExpression 'size(line_items) + :one > :two' (and 'amount_n - :one > :two').
7. Cause 6: UpdateTable creating a GSI whose sort key name is 128 'é' characters (256 UTF-8 bytes).
8. Cause 7: create a GSI at 1 RCU / 1 WCU and UpdateTable it to the same 1/1.
9. Cause 8: back a table up, then RestoreTableFromBackup with a GlobalSecondaryIndexOverride naming an index the source table never had.
10. Cause 9: TransactWriteItems with 101 actions (one naming a missing table; and 99 Puts plus 2 ConditionChecks).
11. Cause 10: provision a GSI at low read capacity and ExecuteStatement a SELECT over that index past its capacity.
12. Or replay the check ids in trace_ids.
