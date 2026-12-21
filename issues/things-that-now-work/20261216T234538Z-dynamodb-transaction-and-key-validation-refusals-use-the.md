Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-items-without-the-partition-key-refused
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-items-without-the-partition-key-refused dynamodb-partiql-transaction-member-refusals-and-cancellations dynamodb-partiql-transaction-exists-checks-and-sort-key-predicates dynamodb-partiql-transaction-member-refusal-order dynamodb-partiql-update-with-an-empty-set-clause dynamodb-partiql-update-and-delete-where-key-rules dynamodb-transact-get-items-rejects-empty-and-magnitude-overflow-key dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries dynamodb-getitem-number-partition-key-magnitude-limits dynamodb-malformed-table-names-listed-with-other-violations dynamodb-transaction-failure-class-discrimination dynamodb-key-attribute-filters-projections-and-update-paths-on-table-and-indexes
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$.CancellationReasons
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$.Message
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$.__type
Issue-Key: dynamodb|ExecuteTransaction|4xx->4xx|$.CancellationReasons
Issue-Key: dynamodb|ExecuteTransaction|4xx->4xx|$.Message
Issue-Key: dynamodb|ExecuteTransaction|4xx->4xx|$.__type
Issue-Key: dynamodb|ExecuteTransaction|4xx->4xx|$.CancellationReasons[*].Message
Issue-Key: dynamodb|ExecuteTransaction|4xx->2xx|$.__type
Issue-Key: dynamodb|ExecuteTransaction|4xx->2xx|$.message
Issue-Key: dynamodb|ExecuteTransaction|4xx->2xx|status
Issue-Key: dynamodb|ExecuteTransaction|4xx->4xx|$.message
Issue-Key: dynamodb|ExecuteStatement|4xx->4xx|$.__type
Issue-Key: dynamodb|TransactGetItems|4xx->4xx|$.message
Issue-Key: dynamodb|GetItem|4xx->4xx|$.message
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*].Item
Issue-Key: dynamodb|GetItem|2xx->4xx|$.Item
Issue-Key: dynamodb|GetItem|2xx->4xx|status
Issue-Related: 20261211T222119Z-dynamodb-request-validation-messages-wrong-error-template-wrong.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# dynamodb: transaction and key-validation refusals use the wrong error class, member index and message (10 causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactWriteItems

## Description
Ten net-new wire causes across the transactional and key-validation paths. The emulator reports a per-member transaction failure as a flat ValidationException instead of AWS's TransactionCanceledException with CancellationReasons, picks the wrong member and the wrong reason when it does refuse, words several messages itself, and refuses two reads AWS serves. There are 10 causes to close.

Cause 1 of 10: a TransactWriteItems member whose item lacks the partition key is refused as a validation error, not cancelled.
  AWS: 400 TransactionCanceledException ($.__type 'com.amazonaws.dynamodb.v20120810#TransactionCanceledException'), $.Message 'Transaction cancelled, please refer cancellation reasons for specific reasons [ValidationError]' and $.CancellationReasons [{'Code': 'ValidationError', 'Message': 'One or more parameter values were invalid: Missing the key pk in the item'}]. Fixed text: 'Transaction cancelled, please refer cancellation reasons for specific reasons [' + the comma-joined per-member reason codes + ']', and 'One or more parameter values were invalid: Missing the key ' + the missing key attribute name + ' in the item'. Smithy models TransactWriteItems -> TransactionCanceledException{Message, CancellationReasons: CancellationReasonList @length(1..100)}.
  Emulator: 400 'com.amazon.coral.validate#ValidationException' with neither Message nor CancellationReasons.
  Why: a client cannot tell which member of the transaction failed or why - the per-member reason list is the only place that information exists, and SDK retry/branching keys off the exception type.
  Fix: the TransactWriteItems handler's failure path must convert per-member validation failures into cancellation reasons and raise TransactionCanceledException.
  Traces: dynamodb-items-without-the-partition-key-refused#task#10.

Cause 2 of 10: the same class error on ExecuteTransaction.
  AWS: 400 TransactionCanceledException with $.Message 'Transaction cancelled, please refer cancellation reasons for specific reasons [None, ValidationError]' and $.CancellationReasons [{'Code': 'None'}, {'Code': 'ValidationError', 'Message': 'The provided key element does not match the schema'}] - note the successful member still occupies a slot with Code 'None'.
  Emulator: 400 'com.amazon.coral.validate#ValidationException', no Message, no CancellationReasons.
  Why: as cause 1, for PartiQL transactions; the positional alignment of reasons to statements is lost entirely.
  Fix: as cause 1, in the ExecuteTransaction handler (including the 'None' placeholder for members that did not fail).
  Traces: dynamodb-partiql-transaction-member-refusals-and-cancellations#task#9.

Cause 3 of 10: when a cancellation reason IS produced, its message is emulator-worded.
  AWS: $.CancellationReasons[1].Message 'One or more parameter values were invalid: Missing the key sk in the item' - fixed prefix 'One or more parameter values were invalid: Missing the key ', then the missing key attribute name from the request, then ' in the item'.
  Emulator: 'Key attribute should be present in the item: Key sk' - entirely different fixed text.
  Why: a client that matches the documented reason text to decide whether a cancellation is retryable mis-classifies it.
  Fix: the cancellation-reason message template in the transaction handler's validation.
  Traces: dynamodb-partiql-transaction-member-refusals-and-cancellations#task#8.

Cause 4 of 10: a negative-zero decimal under a key root is not refused.
  AWS: 400 ValidationException with message 'Validation failed in TransactStatements[1]: Negative zero decimal is not supported under key root at 1:80:3' - fixed text 'Validation failed in TransactStatements[' + the zero-based member index + ']: Negative zero decimal is not supported under key root at ' + the statement-text position (line:column:length) of the offending literal.
  Emulator: 200 - the transaction commits.
  Why: a key written as -0 is unreachable by the equivalent 0 lookup; AWS prevents the state, the emulator creates it.
  Fix: numeric-literal validation for key positions in the ExecuteTransaction statement validator.
  Traces: dynamodb-partiql-transaction-member-refusals-and-cancellations#task#6.

Cause 5 of 10: the wrong transaction member and the wrong reason are selected.
  AWS: 400 ValidationException 'Validation failed in TransactStatements[0]: EXISTS() must contain a single item read with additional condition'.
  Emulator: 400 ValidationException 'Validation failed in TransactStatements[1]: RETURNING clause is not supported in ExecuteTransaction.' - it names member 1 rather than member 0 and reports a different violation, i.e. members are validated in the wrong order and the first violation AWS reports is not the one surfaced.
  Why: a client fixes the statement the message names and resubmits, only to be refused again on the statement that was actually wrong.
  Fix: member validation order/precedence in the ExecuteTransaction validator - validate members in index order and report the first violation.
  Traces: dynamodb-partiql-transaction-exists-checks-and-sort-key-predicates#task#11 (cluster of 6, also covering dynamodb-partiql-transaction-member-refusal-order#task#6, #task#8, #task#9, dynamodb-partiql-transaction-member-refusals-and-cancellations#task#10 and dynamodb-partiql-update-with-an-empty-set-clause#task#8).

Cause 6 of 10: multiple conditions on one key are reported as a failed condition instead of a validation error.
  AWS: 400 ValidationException ('com.amazon.coral.validate#ValidationException') with message 'Multiple conditions on same key sk. Only single item Update/Insert/Delete are supported' - fixed text 'Multiple conditions on same key ' + the key attribute name from the statement + '. Only single item Update/Insert/Delete are supported'.
  Emulator: 400 'com.amazonaws.dynamodb.v20120810#ConditionalCheckFailedException' with 'The conditional request failed'.
  Why: the two classes mean opposite things - ConditionalCheckFailedException says the data did not match and is normally handled as a business outcome, while the request here is structurally invalid and will never succeed. A client retries forever.
  Fix: WHERE-clause key-predicate validation in the ExecuteStatement handler, ahead of condition evaluation.
  Traces: dynamodb-partiql-update-and-delete-where-key-rules#task#10.

Cause 7 of 10: the numeric-conversion refusal drops its echoed value on TransactGetItems.
  AWS: 400 with message 'The parameter cannot be converted to a numeric value: ' - fixed prefix 'The parameter cannot be converted to a numeric value: ' followed by the offending N value from the request (empty here, because the submitted value was the empty string).
  Emulator: 'The parameter cannot be converted to a numeric value' - the ': ' separator and the echoed value are both absent.
  Why: a client is told a parameter is unconvertible but not which value; and a client matching the documented prefix (which ends in ': ') does not match.
  Fix: the numeric AttributeValue parser's error message template, in the shared key/attribute validation.
  Traces: dynamodb-transact-get-items-rejects-empty-and-magnitude-overflow-key#task#5.

Cause 8 of 10: the same truncated message on GetItem.
  AWS: as cause 7.
  Emulator: as cause 7.
  Why: as cause 7, on the single-item read path.
  Fix: as cause 7 - one template, shared by every operation that parses an N value. (The TransactWriteItems cluster of the same message is already owned by 20261211T222119Z-dynamodb-request-validation-messages-wrong-error-template-wrong.md; the GetItem and TransactGetItems clusters are not.)
  Traces: dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries#task#4 (cluster of 4, also covering dynamodb-getitem-number-partition-key-magnitude-limits#task#10 and dynamodb-malformed-table-names-listed-with-other-violations#task#1, #task#2).

Cause 9 of 10: TransactGetItems omits the Item member for a member whose item does not exist.
  AWS: 200 with $.Responses[0].Item present as an empty map; Smithy models ItemResponse{Item: AttributeMap} and TransactGetItemsOutput.Responses : ItemResponseList @length(1..100), one positional response per request member.
  Emulator: the Responses[0] entry carries no Item member at all.
  Why: a client indexing Responses[i].Item positionally gets a null where AWS gives an empty map, so a 'not found' member is indistinguishable from a malformed response.
  Fix: the TransactGetItems response serializer.
  Traces: dynamodb-transaction-failure-class-discrimination#task#14.

Cause 10 of 10: GetItem with the fixture's key-attribute projection is refused instead of served.
  AWS: 200 with $.Item present as an empty map - the projection is legal and yields no attributes.
  Emulator: 400.
  Why: a legal read is refused outright, so any client that projects only attributes absent from the item fails rather than seeing an empty result.
  Fix: the GetItem handler's projection/path validation must accept the expression and return an empty Item rather than refusing.
  Traces: dynamodb-key-attribute-filters-projections-and-update-paths-on-table-and-indexes#task#54 (cluster also covers task#56 and task#58).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (dynamodb-items-without-the-partition-key-refused#task#10, TransactWriteItems, 400 vs 400): $.__type expected 'com.amazonaws.dynamodb.v20120810#TransactionCanceledException', got 'com.amazon.coral.validate#ValidationException'; $.CancellationReasons missing (expected [{'Code': 'ValidationError', 'Message': 'One or more parameter values were invalid: Missing the key pk in the item'}]); $.Message missing (expected 'Transaction cancelled, please refer cancellation reasons for specific reasons [ValidationError]').
Cause 2 (dynamodb-partiql-transaction-member-refusals-and-cancellations#task#9, ExecuteTransaction, 400 vs 400): $.__type expected TransactionCanceledException, got ValidationException; $.CancellationReasons missing (expected [{'Code': 'None'}, {'Code': 'ValidationError', 'Message': 'The provided key element does not match the schema'}]); $.Message missing (expected 'Transaction cancelled, please refer cancellation reasons for specific reasons [None, ValidationError]').
Cause 3 (same fixture #task#8, 400 vs 400): $.CancellationReasons[1].Message expected 'One or more parameter values were invalid: Missing the key sk in the item', got 'Key attribute should be present in the item: Key sk'.
Cause 4 (same fixture #task#6): status expected 400, got 200; $.__type and $.message missing (expected 'com.amazon.coral.validate#ValidationException' / 'Validation failed in TransactStatements[1]: Negative zero decimal is not supported under key root at 1:80:3').
Cause 5 (dynamodb-partiql-transaction-exists-checks-and-sort-key-predicates#task#11, 400 vs 400): $.message expected 'Validation failed in TransactStatements[0]: EXISTS() must contain a single item read with additional condition', got 'Validation failed in TransactStatements[1]: RETURNING clause is not supported in ExecuteTransaction.'
Cause 6 (dynamodb-partiql-update-and-delete-where-key-rules#task#10, ExecuteStatement, 400 vs 400): $.__type expected 'com.amazon.coral.validate#ValidationException', got 'com.amazonaws.dynamodb.v20120810#ConditionalCheckFailedException'; $.message expected 'Multiple conditions on same key sk. Only single item Update/Insert/Delete are supported', got 'The conditional request failed'.
Cause 7 (dynamodb-transact-get-items-rejects-empty-and-magnitude-overflow-key#task#5, 400 vs 400): $.message expected 'The parameter cannot be converted to a numeric value: ', got 'The parameter cannot be converted to a numeric value'.
Cause 8 (dynamodb-getitem-batchgetitem-key-and-query-filter-n-value-boundaries#task#4, 400 vs 400): same message delta; cluster size 4.
Cause 9 (dynamodb-transaction-failure-class-discrimination#task#14, TransactGetItems, 200 vs 200): $.Responses[0].Item missing (expected {}).
Cause 10 (dynamodb-key-attribute-filters-projections-and-update-paths-on-table-and-indexes#task#54, GetItem): status expected 200, got 400; $.Item missing (expected {}).

Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810): TransactWriteItems and ExecuteTransaction both bind TransactionCanceledException{Message: ErrorMessage, CancellationReasons: CancellationReasonList @length(1..100)} @error(client) @httpError(400); TransactGetItems -> TransactGetItemsOutput{Responses: ItemResponseList @length(1..100)} with ItemResponse{Item: AttributeMap}; ExecuteStatement binds both ConditionalCheckFailedException and the service-common ValidationException.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from it.
2. replay_wire_corpus() and read the clusters keyed service=dynamodb|TransactWriteItems, |ExecuteTransaction, |TransactGetItems, |ExecuteStatement and |GetItem.
3. Representative: fixture dynamodb-items-without-the-partition-key-refused, step task#10 - submit the TransactWriteItems whose member item omits the partition key and check for 400 TransactionCanceledException carrying Message and CancellationReasons instead of a flat ValidationException.
4. Repeat for each fixture#step in trace_ids.
