Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges glue-batch-get-crawlers-name-count-edge glue-batch-get-workflows-names-count-bounds glue-crawler-metrics-name-list-and-page-size-bounds test-connection-broker-scopes-count-bound glue-create-partition-catalog-and-database-length-edges glue-describe-entity-connection-name-and-catalog-id-length-edges glue-delete-partition-value-length-bounds glue-batch-create-partition-name-length-bounds glue-batch-update-partition-rejects-database-and-catalog-id-past-255
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|4xx->4xx|$.message
Issue-Key: glue|BatchGetCrawlers|4xx->4xx|$.message
Issue-Key: glue|BatchGetWorkflows|4xx->4xx|$.message
Issue-Key: glue|GetCrawlerMetrics|4xx->4xx|$.message
Issue-Key: glue|TestConnection|4xx->4xx|$.message
Issue-Key: glue|CreatePartition|4xx->4xx|$.message
Issue-Key: glue|DescribeEntity|4xx->4xx|$.message
Issue-Key: glue|DeletePartition|4xx->4xx|$.message
Issue-Key: glue|BatchCreatePartition|4xx->4xx|$.message
Issue-Key: glue|BatchUpdatePartition|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue validation messages omit the offending value and misname members

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
10 causes, one shared fault: the renderer that formats Glue's framework validation message. AWS's message for a constraint failure has the fixed shape `<n> validation error(s) detected: Value '<the offending value>' at '<member path>' failed to satisfy constraint: <constraint text>`, with the value taken verbatim from the request, the member path being the input member's full path, and every failing member listed. The emulator drops the value, renames or shortens the path, truncates the value, and reports only the first failure.

Cause 1 of 10: BatchDeleteConnection, value omitted. AWS: `1 validation error detected: Value '[<the 26 names, comma-space separated>]' at 'connectionNameList' failed to satisfy constraint: Member must have length less than or equal to 25`. Emulator: `1 validation error detected: Value at 'connectionNameList' failed to satisfy constraint: Member must have length less than or equal to 25` - the `Value '<...>' ` clause is gone. Why: clients and humans lose the only part of the message that says which input was rejected. Fix: the validation-message renderer must always interpolate the rejected value. Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#1.

Cause 2 of 10: BatchGetCrawlers, same omission on `crawlerNames`. Traces: glue-batch-get-crawlers-name-count-edge#task#1.

Cause 3 of 10: BatchGetWorkflows, same omission on `names` (`Member must have length less than or equal to 25`). Traces: glue-batch-get-workflows-names-count-bounds#task#3.

Cause 4 of 10: GetCrawlerMetrics, same omission on the crawler-name list. Traces: glue-crawler-metrics-name-list-and-page-size-bounds#task#1.

Cause 5 of 10: TestConnection, value omitted AND member path wrong: AWS names `connectionInput.authenticationConfiguration.credentialBrokerProperties.scopes`, the emulator names `testConnection.authenticationConfiguration.credentialBrokerProperties.scopes`. Fix: the path must be derived from the input member name, not the operation name. Traces: test-connection-broker-scopes-count-bound#task#3 (also #task#4).

Cause 6 of 10: CreatePartition, member path wrong: AWS names `partition.namespaceName`, the emulator names `databaseName`. Traces: glue-create-partition-catalog-and-database-length-edges#task#1.

Cause 7 of 10: DescribeEntity, member path wrong: AWS names `name`, the emulator names `connectionName`. Traces: glue-describe-entity-connection-name-and-catalog-id-length-edges#task#1.

Cause 8 of 10: DeletePartition, the value is truncated and annotated and the constraint text differs: AWS reports the whole list value at `partitionValues` with `Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1]` (Smithy: com.amazonaws.glue#ValueString @length min 1 max 1024); the emulator reports a single element at `partitionValues.1.member`, ellipsised with a ` ... [1025 bytes]` suffix it invents. Traces: glue-delete-partition-value-length-bounds#task#5 (also #task#7).

Cause 9 of 10: BatchCreatePartition, only the first failure is reported: AWS reports `2 validation errors detected:` covering both `partitions.1.member.namespaceName` and `databaseName`, joined by `; `; the emulator reports `1 validation error detected:` with only `databaseName`. Fix: the validator must accumulate all member failures and emit the count. Traces: glue-batch-create-partition-name-length-bounds#task#3.

Cause 10 of 10: BatchUpdatePartition, same single-failure truncation (`2 validation errors detected` covering `entries.1.member.partition.namespaceName` and `databaseName` reduced to one). Traces: glue-batch-update-partition-rejects-database-and-catalog-id-past-255#task#5.

In every cause the fixed text and the constraint clause are requirements; the names, ids and list contents inside the message come from the request, and the specific probe values in these recordings only fill that template.

## Evidence
Expected (shape): `<n> validation error(s) detected: Value '<request value>' at '<input member path>' failed to satisfy constraint: <constraint>`; multiple failures joined with `; ` and counted in the prefix.
Actual: the `Value '<...>' ` clause omitted (BatchDeleteConnection, BatchGetCrawlers, BatchGetWorkflows, GetCrawlerMetrics, TestConnection); member path replaced by a different member or prefixed with the operation name (TestConnection, CreatePartition, DescribeEntity, DeletePartition); value ellipsised with an invented `... [1025 bytes]` suffix (DeletePartition); `2 validation errors detected` collapsed to `1 validation error detected` (BatchCreatePartition, BatchUpdatePartition).
Smithy: com.amazonaws.glue#ValueString @length {min 1, max 1024}; com.amazonaws.glue#NameString @length {min 1, max 255}.

## Steps to Reproduce
Replay glue-batch-delete-connection-list-and-catalog-id-edges step task#1 and each listed fixture#step: send an input that violates a list-size, string-length or multi-member constraint and compare the `message` member byte for byte with the recording.
