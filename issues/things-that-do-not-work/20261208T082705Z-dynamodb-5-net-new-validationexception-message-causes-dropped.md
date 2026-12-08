Issue-Source: trace-sweep-divergence
Issue-Trace: ddbdepth-scan-pagination-boundary
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ddbdepth-scan-pagination-boundary dynamodb-query-scan-index-name-length-and-pattern-rejected dynamodb-scan-query-filter-expression-document-path-and-token-syntax-errors dynamodb-trajwf-scan-limit-equals-item-count-pages-once-more scan-filter-function-operand-count-and-type-rejected dynamodb-batch-item-value-validation-matches-single-item-wording dynamodb-batch-write-delete-requests-over-limit dynamodb-batch-write-item-malformed-key-beside-bad-return-consumed-capacity dynamodb-batch-write-item-request-items-key-pattern-violation-rejected dynamodb-query-conditionaloperator-enum-outranks-select-and-table-existence dynamodb-query-expression-attribute-map-and-filter-validation dynamodb-query-filter-comparison-operator-outside-enum-rejected dynamodb-query-key-condition-value-first-function-and-value-only-rejected dynamodb-query-keyconditions-structure-validation dynamodb-query-select-joined-defects gsi-query-exclusive-start-key-outside-boundary-rejected lsi-query-exclusive-start-key-outside-boundary-rejected query-base-table-range-predicate-exclusive-start-key-foreign-partition-rejected query-gsi-composite-index-exclusive-start-key-foreign-hash-and-range-rejected query-gsi-full-key-equality-foreign-hash-exclusive-start-key-rejected query-key-condition-expression-grammar-rejected dynamodb-update-item-table-name-pattern-violation-reported dynamodb-update-item-validation-error-aggregation-forms dynamodb-update-table-multi-region-consistency-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|4xx->4xx|$.message
Issue-Key: dynamodb|BatchWriteItem|4xx->4xx|$.message
Issue-Key: dynamodb|Query|4xx->4xx|$.message
Issue-Key: dynamodb|UpdateItem|4xx->4xx|$.message
Issue-Key: dynamodb|UpdateTable|4xx->4xx|$.message
Issue-Commit: 473cf914a0be243423acdf93bf38b57b15974d6c

# DynamoDB 5 net-new ValidationException message causes: dropped detail clauses and wrong error aggregation

> _Note: this issue was identified against the code base at commit `473cf914a0be243423acdf93bf38b57b15974d6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Five request-validation refusals that take the right HTTP status (400) and the right error class (com.amazon.coral.validate#ValidationException) carry a `message` that is not the one AWS words. In each case the emulator either drops the clause that says WHAT was rejected, renders a value list in its own notation, or aggregates a different set of constraint violations than AWS does. An HTTP status, an error code and the error message are all requirements, so each of these is a defect in its own right.

THIS BUNDLE CONTAINS 5 CAUSES.

Cause 1 of 5: the invalid-ExclusiveStartKey refusal on Scan loses its reason clause.
AWS: Smithy (dynamodb-20120810): Scan.ExclusiveStartKey -> Key (map of AttributeName -> AttributeValue, no structural constraint modeled); the refusal is the service-common ValidationException, 400 (Scan's modeled errors are InternalServerError/InvalidEndpointException/ProvisionedThroughputExceededException/RequestLimitExceeded/ResourceNotFoundException/ThrottlingException), so the message itself is recorded behavior only. The recording's 400 ValidationException reads 'The provided starting key is invalid: The provided key element does not match the schema'. Fixed text: the lead-in 'The provided starting key is invalid: ' followed by the reason clause for the specific defect in the supplied key — 'The provided key element does not match the schema' when a key element's name or type does not match the key schema of the table or the index being scanned. The reason clause is a fixed phrase per defect class, not a value from the request.
Emulator: 400 ValidationException with the bare lead-in 'The provided starting key is invalid' — no colon and no reason clause at all, for every rejected starting key.
Why: the lead-in alone says the pagination token was refused but not why, so a client cannot distinguish a key that mismatches the key schema from the other reasons a starting key is refused; paginating code that keys off the reason clause (or a fixture asserting it) sees a message that matches none of AWS's refusals.
Fix: the Scan handler's ExclusiveStartKey validation — it must append the per-defect reason clause to the 'The provided starting key is invalid: ' lead-in rather than returning the lead-in alone. Query validates the same member, so fix it where the starting-key check is shared.
Traces: ddbdepth-scan-pagination-boundary#task#11 (cluster affected_count 7; also dynamodb-query-scan-index-name-length-and-pattern-rejected#task#8, dynamodb-scan-query-filter-expression-document-path-and-token-syntax-errors#task#6/#9, dynamodb-trajwf-scan-limit-equals-item-count-pages-once-more#task#5, scan-filter-function-operand-count-and-type-rejected#task#12/#13).

Cause 2 of 5: the duplicate-collection refusal renders the offending elements JSON-quoted instead of bare.
AWS: Smithy: BatchWriteItem.RequestItems -> BatchWriteItemRequestMap @required @length 1..25; the duplicate-element check and its wording are recorded behavior only (the refusal is the service-common ValidationException, 400). The recording reads 'One or more parameter values were invalid: Input collection [a, a] contains duplicates.'. Fixed text: 'One or more parameter values were invalid: Input collection [' ... '] contains duplicates.'; the variable part is the submitted collection's elements, rendered BARE (no surrounding quotes) and separated by comma-space, taken from the request — the 'a, a' in the recording is that request's values filling the template, not part of it.
Emulator: 'One or more parameter values were invalid: Input collection ["a", "a"] contains duplicates.' — each element is wrapped in double quotes, so the rendered collection never equals AWS's for any request.
Why: this message is the only place the rejected elements are reported; a client that extracts the bracketed list to show the user which values collided parses the quotes as part of the values, and any assertion on AWS's sentence fails on every duplicate-collection refusal.
Fix: the shared renderer that formats a value collection into the 'Input collection [...] contains duplicates.' message (used by the item-write validation path) — elements must be emitted bare, not JSON-quoted.
Traces: dynamodb-batch-item-value-validation-matches-single-item-wording#task#5 (cluster affected_count 6; also #task#7/#task#13, dynamodb-batch-write-delete-requests-over-limit#task#7, dynamodb-batch-write-item-malformed-key-beside-bad-return-consumed-capacity#task#3, dynamodb-batch-write-item-request-items-key-pattern-violation-rejected#task#5).

Cause 3 of 5: Query aggregates the wrong set of enum violations and drops the 'Value <v> at <member>' prefix from one of them.
AWS: Smithy: Query.ConditionalOperator -> ConditionalOperator, an enum whose only values are [AND, OR]; Query.Select -> Select, an enum with values [ALL_ATTRIBUTES, ALL_PROJECTED_ATTRIBUTES, SPECIFIC_ATTRIBUTES, COUNT]. Which violations are reported together, and in what order, is recorded behavior only. The recording's 400 ValidationException reports the conditionalOperator violation ALONE, with no 'N validation errors detected' count prefix: "Value 'XOR' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]". Fixed text: "Value '<submitted value>' at '<member name>' failed to satisfy constraint: Member must satisfy enum value set: [<the enum's values, in the model's order>]"; the variable parts are the rejected value and the member name from the request. The conditionalOperator check outranks the select check (and table existence), so the select violation is not reported at all.
Emulator: a two-clause aggregate, "2 validation errors detected: Value 'BOGUS_SELECT' at 'select' failed to satisfy constraint: Member must satisfy enum value set: [SPECIFIC_ATTRIBUTES, COUNT, ALL_ATTRIBUTES, ALL_PROJECTED_ATTRIBUTES]; Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]" — it reports a violation AWS suppresses, it emits the second clause with no "Value 'XOR' at 'conditionalOperator'" prefix (so the clause names neither the value nor the member at fault), and it lists the Select enum values in an order that is not the model's.
Why: a client is told its Select value is the problem while AWS blames conditionalOperator, and the one clause that does describe the real violation identifies no member, so neither the count nor the subject of the refusal can be relied on; a retry that fixes only Select keeps failing.
Fix: the Query input validation's precedence and aggregation of enum-constraint violations (the conditionalOperator check must short-circuit the others), plus the constraint-violation clause renderer so every clause carries its "Value '<v>' at '<member>'" prefix and the enum values in model order.
Traces: dynamodb-query-conditionaloperator-enum-outranks-select-and-table-existence#task#4 (cluster affected_count 25; also #task#5/#task#6, dynamodb-query-key-condition-value-first-function-and-value-only-rejected#task#4..#10, query-key-condition-expression-grammar-rejected#task#4/#5/#7/#8, dynamodb-query-keyconditions-structure-validation#task#11).

Cause 4 of 5: UpdateItem reports only one of the two tableName constraint violations.
AWS: Smithy: UpdateItem.TableName is @required; the table-name constraints the service validates are those of com.amazonaws.dynamodb#TableName — @length 3..255 and @pattern ^[a-zA-Z0-9_.-]+$. A name that violates BOTH (too short AND containing a disallowed character) is refused with 400 ValidationException reporting BOTH clauses, pattern first: "2 validation errors detected: Value '<name>' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+; Value '<name>' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3". Fixed text: the 'N validation errors detected: ' count prefix, the per-clause 'Value '<v>' at 'tableName' failed to satisfy constraint: ' lead-in, the pattern clause (rendered WITHOUT the ^ and $ anchors) and the length clause; the variable parts are the submitted name, the clause count and the bound (3) — the recording's 'x!' is that request's value.
Emulator: '1 validation error detected: Value 'x!' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3' — the pattern violation is not detected or not aggregated, so the count prefix and the clause list are both short by one.
Why: the client is told only that the name is too short; it lengthens the name, keeps the disallowed character and is refused again, with no indication the character set is also wrong. Any client or fixture that counts or parses the reported clauses sees a different number of violations than AWS reports.
Fix: the shared input-constraint validator for tableName (the aggregation step that collects per-member violations before composing the 'N validation errors detected' message) — the pattern and length checks must both run and both be reported, pattern clause first.
Traces: dynamodb-update-item-table-name-pattern-violation-reported#task#1 (cluster affected_count 2; also dynamodb-update-item-validation-error-aggregation-forms#task#4).

Cause 5 of 5: UpdateTable's no-update refusal lists a member AWS does not list.
AWS: Smithy: UpdateTable takes AttributeDefinitions, TableName (@required), BillingMode, ProvisionedThroughput, GlobalSecondaryIndexUpdates, StreamSpecification, SSESpecification, ReplicaUpdates, TableClass, DeletionProtectionEnabled, MultiRegionConsistency, GlobalTableWitnessUpdates, OnDemandThroughput, WarmThroughput, GlobalTableSettingsReplicationMode, DisassociationProtectionEnabled and VectorIndexUpdates; which of them satisfy the 'at least one update' requirement is recorded behavior only. An UpdateTable carrying none of them is refused with 400 ValidationException and the message 'At least one of ProvisionedThroughput, BillingMode, UpdateStreamEnabled, GlobalSecondaryIndexUpdates, SSESpecification, ReplicaUpdates, MultiAccountReplicaReady, ReplicaTransitRoleArn, DeletionProtectionEnabled, OnDemandThroughput, WarmThroughput or TableClass is required'. That sentence is fixed text in full — it has no variable part, and the member list and its order ARE the requirement; notably MultiRegionConsistency is NOT in it even though the member exists on the input.
Emulator: the same sentence with 'MultiRegionConsistency, ' inserted after 'ReplicaTransitRoleArn' — 'At least one of ProvisionedThroughput, BillingMode, UpdateStreamEnabled, GlobalSecondaryIndexUpdates, SSESpecification, ReplicaUpdates, MultiAccountReplicaReady, ReplicaTransitRoleArn, MultiRegionConsistency, DeletionProtectionEnabled, OnDemandThroughput, WarmThroughput or TableClass is required'.
Why: the message is the contract for which members count as an update; a client reading it concludes an UpdateTable carrying only MultiRegionConsistency will be accepted as an update when against AWS it would not satisfy the requirement, and any assertion on the refusal text fails.
Fix: the UpdateTable handler's 'no update specified' check — the fixed member list in its message must match AWS's exactly (drop MultiRegionConsistency).
Traces: dynamodb-update-table-multi-region-consistency-outside-enum-rejected#task#4 (cluster affected_count 1).

Related open issues: 20261201T152322Z-dynamodb-validationexception-detail-text-diverges-wrong-reason-wording.md, 20261203T221437Z-dynamodb-4-net-new-causes-request-validation-refusal.md and the neighbouring wording issues cover other ValidationException message families, but the replay report leaves owned_by EMPTY for all five clusters above, so none of them is gated by an existing issue's replay key. They are filed here with their own fixture#step keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (steps_total 8595, steps_passed 8462, divergence_count 22). All five clusters below: verdict=mismatch, stub_path empty, owned_by empty.

Cause 1 - ddbdepth-scan-pagination-boundary#task#11, Scan, status 400 -> 400, affected_count 7:
  $.message value_mismatch
    expected: 'The provided starting key is invalid: The provided key element does not match the schema'
    actual:   'The provided starting key is invalid'

Cause 2 - dynamodb-batch-item-value-validation-matches-single-item-wording#task#5, BatchWriteItem, status 400 -> 400, affected_count 6:
  $.message value_mismatch
    expected: 'One or more parameter values were invalid: Input collection [a, a] contains duplicates.'
    actual:   'One or more parameter values were invalid: Input collection ["a", "a"] contains duplicates.'

Cause 3 - dynamodb-query-conditionaloperator-enum-outranks-select-and-table-existence#task#4, Query, status 400 -> 400, affected_count 25:
  $.message value_mismatch
    expected: "Value 'XOR' at 'conditionalOperator' failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]"
    actual:   "2 validation errors detected: Value 'BOGUS_SELECT' at 'select' failed to satisfy constraint: Member must satisfy enum value set: [SPECIFIC_ATTRIBUTES, COUNT, ALL_ATTRIBUTES, ALL_PROJECTED_ATTRIBUTES]; Failed to satisfy constraint: Member must satisfy enum value set: [AND, OR]"

Cause 4 - dynamodb-update-item-table-name-pattern-violation-reported#task#1, UpdateItem, status 400 -> 400, affected_count 2:
  $.message value_mismatch
    expected: "2 validation errors detected: Value 'x!' at 'tableName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+; Value 'x!' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3"
    actual:   "1 validation error detected: Value 'x!' at 'tableName' failed to satisfy constraint: Member must have length greater than or equal to 3"

Cause 5 - dynamodb-update-table-multi-region-consistency-outside-enum-rejected#task#4, UpdateTable, status 400 -> 400, affected_count 1:
  $.message value_mismatch
    expected: 'At least one of ProvisionedThroughput, BillingMode, UpdateStreamEnabled, GlobalSecondaryIndexUpdates, SSESpecification, ReplicaUpdates, MultiAccountReplicaReady, ReplicaTransitRoleArn, DeletionProtectionEnabled, OnDemandThroughput, WarmThroughput or TableClass is required'
    actual:   'At least one of ProvisionedThroughput, BillingMode, UpdateStreamEnabled, GlobalSecondaryIndexUpdates, SSESpecification, ReplicaUpdates, MultiAccountReplicaReady, ReplicaTransitRoleArn, MultiRegionConsistency, DeletionProtectionEnabled, OnDemandThroughput, WarmThroughput or TableClass is required'

In every cluster the status (400) and the error class already match; the sole diverging key is $.message.

Model citations (dynamodb-20120810): Scan.ExclusiveStartKey -> Key (map AttributeName -> AttributeValue, unconstrained), Scan errors do not model this refusal so it is the service-common ValidationException; BatchWriteItem.RequestItems -> BatchWriteItemRequestMap @required @length 1..25; Query.ConditionalOperator -> ConditionalOperator enum values [AND, OR]; Query.Select -> Select enum values [ALL_ATTRIBUTES, ALL_PROJECTED_ATTRIBUTES, SPECIFIC_ATTRIBUTES, COUNT]; UpdateItem.TableName @required, com.amazonaws.dynamodb#TableName @length 3..255 @pattern ^[a-zA-Z0-9_.-]+$; UpdateTable input members include MultiRegionConsistency -> MultiRegionConsistency enum [EVENTUAL, STRONG] (present on the input yet absent from AWS's 'At least one of ...' sentence).

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: fixture ddbdepth-scan-pagination-boundary, step task#11 - Scan with an ExclusiveStartKey whose key element does not match the key schema; assert 400 ValidationException with 'The provided starting key is invalid: The provided key element does not match the schema' (lead-in plus reason clause).
3. Cause 2: fixture dynamodb-batch-item-value-validation-matches-single-item-wording, step task#5 - BatchWriteItem whose collection repeats a value; assert the bracketed element list is rendered bare and comma-space separated, i.e. 'Input collection [a, a] contains duplicates.' for the recorded request's values.
4. Cause 3: fixture dynamodb-query-conditionaloperator-enum-outranks-select-and-table-existence, step task#4 - Query with an out-of-enum ConditionalOperator AND an out-of-enum Select; assert ONLY the conditionalOperator clause is reported, with its "Value '<v>' at 'conditionalOperator'" prefix and the enum rendered [AND, OR], and no count prefix.
5. Cause 4: fixture dynamodb-update-item-table-name-pattern-violation-reported, step task#1 - UpdateItem with a TableName that is both shorter than 3 and contains a disallowed character; assert '2 validation errors detected: ...' with the pattern clause first (pattern rendered without ^ and $) and the length clause second.
6. Cause 5: fixture dynamodb-update-table-multi-region-consistency-outside-enum-rejected, step task#4 - UpdateTable carrying no update member; assert the 'At least one of ...' sentence exactly as AWS words it, with MultiRegionConsistency absent from the list.
7. Re-replay each cluster's remaining members (the affected lists in Evidence) - they share these message templates, so the five edits must close them too.
8. All five causes must pass before closing.
