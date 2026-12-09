Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-filter-attribute-name-length-bounds
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-filter-attribute-name-length-bounds dynamodb-scan-legacy-filter-attribute-name-length-bound dynamodb-export-filter-expression-value-map-key-length dynamodb-export-filter-value-map-key-length-bound dynamodb-replica-auto-scaling-role-arn-length-bounds dynamodb-update-table-replica-auto-scaling-index-role-arn-length dynamodb-get-item-table-name-over-max-length-rejected dynamodb-list-exports-table-arn-with-over-long-table-name-refused dynamodb-search-vectors-index-name-character-set dynamodb-import-table-gsi-key-attribute-name-length-bound dynamodb-import-table-input-format-and-compression-enum-edges
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->4xx|$.Count
Issue-Key: dynamodb|Scan|2xx->4xx|$.Items
Issue-Key: dynamodb|Scan|2xx->4xx|$.ScannedCount
Issue-Key: dynamodb|Scan|2xx->4xx|status
Issue-Key: dynamodb|ExportTableToPointInTime|4xx->4xx|$.__type
Issue-Key: dynamodb|UpdateTableReplicaAutoScaling|4xx->4xx|$.__type
Issue-Key: dynamodb|UpdateTableReplicaAutoScaling|4xx->4xx|$.message
Issue-Key: dynamodb|GetItem|4xx->4xx|$.message
Issue-Key: dynamodb|ListExports|4xx->4xx|$.message
Issue-Key: dynamodb|SearchVectors|4xx->4xx|$.message
Issue-Key: dynamodb|ImportTable|4xx->4xx|$.message
Issue-Related: 20261203T221437Z-dynamodb-4-net-new-causes-request-validation-refusal.md
Issue-Commit: 2cd63db59895ffdbeaef7bb02e30f084dd3ca4df

# DynamoDB request validation: wrong refusal precedence, wrong error class and over-strict rejections

> _Note: this issue was identified against the code base at commit `2cd63db59895ffdbeaef7bb02e30f084dd3ca4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
This issue bundles 7 distinct causes that share one fault: the dynamodb emulator's request-validation layer runs its checks in the wrong order, at the wrong strictness, and frames the resulting ValidationException differently from AWS — so some legal requests are refused, some refusals carry the wrong error class, and the ones that do fire are worded wrongly. All 7 causes must be closed before submitting.

Cause 1 of 7: Scan with a filter on a maximum-length attribute name is refused instead of scanning.
AWS: Smithy: Scan's legacy ScanFilter / FilterExpression attribute names are bounded by the attribute-name limit (the refusal elsewhere in the corpus states 'must be less than 65536 bytes'). Recorded behavior: a Scan whose filter names an attribute at the permitted bound answers HTTP 200 with Count 0, Items [] and ScannedCount equal to the number of items scanned — the table is read and nothing matches.
Emulator: HTTP 400; $.Count, $.Items and $.ScannedCount are absent.
Why: a legal query is unavailable. A client that filters on a long (but legal) attribute name gets a hard refusal instead of an empty result, so the whole scan path breaks rather than returning no matches.
Fix: Scan's filter validation — the attribute-name bound check is one byte/char too strict (or applies a name limit that does not exist on this path).
Traces: dynamodb-scan-filter-attribute-name-length-bounds#task#9, dynamodb-scan-legacy-filter-attribute-name-length-bound#task#7.

Cause 2 of 7: ExportTableToPointInTime validates the FilterSpecification before checking that the table exists.
AWS: Smithy: ExportTableToPointInTime errors include TableNotFoundException (httpError 400); TableArn @required @length 1..1024. Recorded behavior: for an export of a table that does not exist, AWS answers HTTP 400 with __type 'com.amazonaws.dynamodb.v20120810#TableNotFoundException' and message 'Table not found: <tableArn>' — fixed text 'Table not found: ' plus the TableArn from the request — EVEN when the FilterSpecification is also malformed. Table existence outranks filter validation.
Emulator: HTTP 400 with __type 'com.amazon.coral.validate#ValidationException' and message 'Empty attribute name'.
Why: the error class is wrong, so a client branching on TableNotFoundException (to create the table, or to fail fast) instead sees a request-validation error and never learns the table is missing.
Fix: ExportTableToPointInTime's handler — resolve the target table before running FilterSpecification validation.
Traces: dynamodb-export-filter-expression-value-map-key-length#task#5, dynamodb-export-filter-value-map-key-length-bound#task#6.

Cause 3 of 7: UpdateTableReplicaAutoScaling on a nonexistent global table answers an invented authorization error.
AWS: Smithy: UpdateTableReplicaAutoScaling.TableName @required, target TableArn @length 1..1024; modeled errors ResourceNotFoundException, ResourceInUseException, LimitExceededException, InternalServerError. Recorded behavior: HTTP 400, __type 'com.amazonaws.dynamodb.v20120810#ResourceNotFoundException', message "Global table with name: '<tableName>' does not exist." — fixed text "Global table with name: '" ... "' does not exist." with the table name taken from the request.
Emulator: HTTP 400 with __type 'com.amazon.coral.validate#ValidationException' and an invented iam:PassRole denial naming an assumed-role principal and the supplied role ARN ('User: arn:aws:sts::...:assumed-role/AWSServiceRoleForDynamoDBReplication/... is not authorized to perform: iam:PassRole on resource: ...').
Why: both the error class and the whole failure story are wrong — the caller is told it lacks a permission when the resource simply does not exist, and the message is not an AWS message for this operation at all.
Fix: UpdateTableReplicaAutoScaling's handler — look the global table up first and raise the modeled ResourceNotFoundException; drop the synthesized PassRole refusal.
Traces: dynamodb-replica-auto-scaling-role-arn-length-bounds#task#1, dynamodb-update-table-replica-auto-scaling-index-role-arn-length#task#1.

Cause 4 of 7: GetItem's over-long TableName refusal echoes the value and lowercases the member name.
AWS: Smithy: GetItem.TableName @required target TableArn @length 1..1024. Recorded behavior: HTTP 400 ValidationException with exactly "1 validation error detected: Value at 'TableName' failed to satisfy constraint: Member must have length less than or equal to 1024" — the fixed text is the whole sentence; the variable parts are the member path, spelled with the API's capitalization ('TableName'), and the bound. For this member AWS deliberately does NOT echo the rejected value.
Emulator: "1 validation error detected: Value '<the full 1025+ character table name>' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024" — it inserts the echoed value and lowercases the member path.
Why: the message differs from AWS's wording for this error class in two ways a client can see (member capitalization, and an echoed value AWS suppresses), and the response body is bloated by the rejected input.
Fix: GetItem's input validation / the constraint-message formatter — suppress the value echo and use the modeled member capitalization on this path.
Traces: dynamodb-get-item-table-name-over-max-length-rejected#task#4.

Cause 5 of 7: ListExports rejects an empty TableArn with an invented message instead of the constraint refusal.
AWS: Smithy: ListExports.TableArn target TableArn @length min 1 max 1024. Recorded behavior: HTTP 400 ValidationException "1 validation error detected: Value '' at 'tableArn' failed to satisfy constraint: Member must have length greater than or equal to 1" — fixed constraint sentence, variable parts the echoed value, member path and minimum.
Emulator: 'Invalid TableArn: Invalid Table ARN'.
Why: the emulator reports a syntactic ARN failure where AWS reports a @length violation, so the caller never learns that the member was empty and the message is not AWS's wording for this error class.
Fix: ListExports' input validation — apply the modeled @length constraint before any ARN-shape parse.
Traces: dynamodb-list-exports-table-arn-with-over-long-table-name-refused#task#6.

Cause 6 of 7: SearchVectors prefixes a single-constraint refusal with the aggregate count clause.
AWS: Smithy: SearchVectors.IndexName @required @length 3..255 @pattern ^[a-zA-Z0-9_.-]+$. Recorded behavior: HTTP 400 ValidationException with message "Value '<indexName>' at 'indexName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+" — on this operation AWS emits the bare constraint sentence with NO '1 validation error detected: ' prefix.
Emulator: prepends '1 validation error detected: ' to the same sentence.
Why: the message differs from AWS's wording for this error class; a client matching the refusal prefix (or asserting the message) diverges.
Fix: SearchVectors' input validation / error serializer — this operation's refusals are not aggregated.
Traces: dynamodb-search-vectors-index-name-character-set#task#5.

Cause 7 of 7: ImportTable reports its two aggregated validation errors in the wrong order.
AWS: Smithy: ImportTable's TableCreationParameters.AttributeDefinitions[].AttributeName and GlobalSecondaryIndexes[].KeySchema[].AttributeName are each bounded at 255. Recorded behavior: when both violate, the '2 validation errors detected: ' list is ordered with the globalSecondaryIndexes.<i>.member.keySchema.<j>.member.attributeName entry FIRST and the attributeDefinitions.<i>.member.attributeName entry second, the two separated by '; '. The clause text is fixed; the member paths, echoed values and bound are the variable parts.
Emulator: emits the same two clauses with the attributeDefinitions entry first and the globalSecondaryIndexes entry second.
Why: the aggregated message is a single string; a client comparing or parsing positionally (and any consumer that reads the first reported error as the primary one) is pointed at the wrong member.
Fix: ImportTable's input validation — the aggregation order must follow AWS's member traversal.
Traces: dynamodb-import-table-gsi-key-attribute-name-length-bound#task#4, dynamodb-import-table-input-format-and-compression-enum-edges#task#3 and #task#4.

Related but NOT covering these: open issues 20261203T221437Z-dynamodb-4-net-new-causes-request-validation-refusal, 20261201T152322Z-dynamodb-validationexception-detail-text-diverges-wrong-reason-wording and 20261208T082705Z-dynamodb-5-net-new-validationexception-message-causes-dropped — none carries the replay keys above.

## Evidence
Replay of trace set simparity-wire-aws-v1 — all seven clusters have empty owned_by and empty stub_path.
Cause 1 — dynamodb-scan-filter-attribute-name-length-bounds#task#9 (Scan, cluster of 2): expected status 200 with $.Count 0, $.Items [], $.ScannedCount 3; actual status 400 and all three absent.
Cause 2 — dynamodb-export-filter-expression-value-map-key-length#task#5 (ExportTableToPointInTime, cluster of 2): expected $.__type 'com.amazonaws.dynamodb.v20120810#TableNotFoundException' and $.message 'Table not found: arn:aws:dynamodb:<region>:<account>:table/<name>'; actual $.__type 'com.amazon.coral.validate#ValidationException' and $.message 'Empty attribute name'.
Cause 3 — dynamodb-replica-auto-scaling-role-arn-length-bounds#task#1 (UpdateTableReplicaAutoScaling, cluster of 2): expected $.__type ResourceNotFoundException and $.message "Global table with name: '<name>' does not exist."; actual ValidationException with 'User: arn:aws:sts::...:assumed-role/AWSServiceRoleForDynamoDBReplication/<name> is not authorized to perform: iam:PassRole on resource: arn:aws:iam::...:role/rrrr...'.
Cause 4 — dynamodb-get-item-table-name-over-max-length-rejected#task#4: expected $.message "1 validation error detected: Value at 'TableName' failed to satisfy constraint: Member must have length less than or equal to 1024"; actual "1 validation error detected: Value 'qqqq…(1025+ chars)' at 'tableName' failed to satisfy constraint: Member must have length less than or equal to 1024".
Cause 5 — dynamodb-list-exports-table-arn-with-over-long-table-name-refused#task#6: expected "1 validation error detected: Value '' at 'tableArn' failed to satisfy constraint: Member must have length greater than or equal to 1"; actual 'Invalid TableArn: Invalid Table ARN'.
Cause 6 — dynamodb-search-vectors-index-name-character-set#task#5: expected "Value 'vec.idx_1+a' at 'indexName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+"; actual the same sentence prefixed with '1 validation error detected: '.
Cause 7 — dynamodb-import-table-gsi-key-attribute-name-length-bound#task#4 (cluster of 3): expected '2 validation errors detected: Value ... at 'tableCreationParameters.globalSecondaryIndexes.1.member.keySchema.1.member.attributeName' ...; Value ... at 'tableCreationParameters.attributeDefinitions.2.member.attributeName' ...'; actual the two clauses in the reverse order.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture dynamodb-scan-filter-attribute-name-length-bounds, step task#9 — Scan filtering on an attribute name at the permitted length bound.
3. Cause 2: replay dynamodb-export-filter-expression-value-map-key-length, step task#5 — ExportTableToPointInTime for an absent table with a malformed FilterSpecification.
4. Cause 3: replay dynamodb-replica-auto-scaling-role-arn-length-bounds, step task#1 — UpdateTableReplicaAutoScaling against a table that is not a global table.
5. Cause 4: replay dynamodb-get-item-table-name-over-max-length-rejected, step task#4 — GetItem with a TableName longer than 1024 characters.
6. Cause 5: replay dynamodb-list-exports-table-arn-with-over-long-table-name-refused, step task#6 — ListExports with TableArn ''.
7. Cause 6: replay dynamodb-search-vectors-index-name-character-set, step task#5 — SearchVectors with IndexName 'vec.idx_1+a'.
8. Cause 7: replay dynamodb-import-table-gsi-key-attribute-name-length-bound, step task#4 — ImportTable violating both attribute-name bounds.
9. Compare each response's HTTP status, __type and message against the fixture's expected response.
