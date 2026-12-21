Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-index-and-table-scan-consumed-capacity
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-index-and-table-scan-consumed-capacity dynamodb-index-query-and-scan-answers-and-capacity-over-large-items dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-all.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.LocalSecondaryIndexes.by-n-inc.CapacityUnits
Issue-Key: dynamodb|Scan|2xx->2xx|$.ConsumedCapacity.GlobalSecondaryIndexes.by-g-keys.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.CapacityUnits
Issue-Key: dynamodb|ExecuteStatement|2xx->2xx|$.ConsumedCapacity.Table.CapacityUnits
Issue-Related: 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: bc25bb2b274ed37e5f120bd79c842e3ce6fcffde

# dynamodb: ConsumedCapacity on Scan and PartiQL ExecuteStatement reads is billed over too few bytes (6 causes)

> _Note: this issue was identified against the code base at commit `bc25bb2b274ed37e5f120bd79c842e3ce6fcffde`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
Six net-new wire causes with one shared fault: when a read page is asked to report ConsumedCapacity, the number the emulator bills it at is a FRACTION of the number AWS billed the same page at. The aggregate ConsumedCapacity.CapacityUnits and the per-arm figure (Table / LocalSecondaryIndexes.<name> / GlobalSecondaryIndexes.<name>) are wrong by the SAME amount in every case, and every case is an UNDER-count, never an over-count. Five causes are Scan (base table, local index and global index arms, over both normal and large items); the sixth is the PartiQL ExecuteStatement path, which shows the identical under-count, so the fault is in the shared read-capacity accounting rather than in Scan alone. There are 6 causes to close.

Shared AWS reference for all six. Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json) models Scan.ReturnConsumedCapacity and ExecuteStatement.ReturnConsumedCapacity : ReturnConsumedCapacity, enum values [INDEXES, TOTAL, NONE]; shape ConsumedCapacity carries CapacityUnits / ReadCapacityUnits / WriteCapacityUnits (double, target ConsumedCapacityUnits), Table : Capacity, and LocalSecondaryIndexes / GlobalSecondaryIndexes : SecondaryIndexesCapacityMap, each entry a Capacity with CapacityUnits (double). The model documents CapacityUnits as "The total number of capacity units consumed by the operation" and the per-arm one as "The total number of capacity units consumed on a table or an index", but it does NOT state how the number is computed. AWS's documented rule (Developer Guide, read capacity / provisioned capacity mode) is that a read is billed over the TOTAL metered size of everything the page EVALUATED - not of what it returned, and not of the projected subset - rounded UP once to a 4 KB read unit and halved for an eventually consistent read, and billed on the ARM that served the read (the base table, or the index actually scanned). The specific unit figures quoted per cause below are recorded behavior only.

Shared emulator statement for all six: the reported CapacityUnits is lower than the recorded one, in the index cases collapsing to the 0.5 / 1.0 per-page minimum, so the page is being billed over far fewer bytes than AWS metered for the same rows. Count, ScannedCount and Items match the recording in every cause, so the page evaluated the right rows and only the billed size differs. HTTP status is 200 vs 200 throughout; nothing but the capacity members diverges.

Shared why: ConsumedCapacity is the only throughput-cost signal a client has. A caller that sizes provisioned throughput from it, paces a sweep against a table's RCU budget, or asserts on the billed units, derives from the emulator a budget several times smaller than the same workload costs on AWS - so the workload runs un-throttled here and throttles in production, and a capacity-regression assertion written against the emulator can never fail.

Shared fix: the read-capacity accounting shared by the Scan handler and the PartiQL ExecuteStatement handler - specifically the metered size attributed to each stored row / index entry a page evaluates, and the per-arm aggregation that fills ConsumedCapacity.Table / .LocalSecondaryIndexes / .GlobalSecondaryIndexes and their sum. NOT the 4 KB rounding rule, which the repo already pins with its own read_capacity_aggregation test, and not the response serializer - the members are present and correctly shaped, only their values are small.

Related, but NOT covering these: the open issue 20261219T221849Z-dynamodb-scan-under-reports-consumedcapacity-for-table-and.md ("dynamodb: Scan under-reports ConsumedCapacity for table and index reads (8 causes)") describes the same fault for the Scan arms, and 20261219T030000Z-dynamodb-read-capacity-page-bytes-differ-from-the-recorded-totals.md describes a page-byte divergence in the opposite direction. This replay reports every cluster below as UNOWNED - no open issue carries their replay keys - so they are filed here with their own bindings; the PartiQL cause (cause 6) is outside both of those issues entirely.

Cause 1 of 6: Scan of a KEYS_ONLY local secondary index bills a quarter of the recorded units.
  AWS: aggregate ConsumedCapacity.CapacityUnits 4.0 and LocalSecondaryIndexes.<lsi>.CapacityUnits 4.0 for the page (recorded behavior only; Smithy: Scan.ReturnConsumedCapacity enum [INDEXES, TOTAL, NONE], ConsumedCapacity.LocalSecondaryIndexes : SecondaryIndexesCapacityMap of Capacity.CapacityUnits double).
  Emulator: 1.0 on both.
  Why: a KEYS_ONLY index scan is reported at the 1.0 floor, so index throughput looks free.
  Fix: the metered size of a KEYS_ONLY index entry in the read-capacity accounting, plus the LSI arm of the per-arm aggregation.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#10 (cluster also covers #task#11).

Cause 2 of 6: Scan of an ALL-projected global secondary index bills 2.5 where AWS bills 4.0.
  AWS: aggregate CapacityUnits 4.0 and GlobalSecondaryIndexes.<gsi>.CapacityUnits 4.0 (recorded behavior only).
  Emulator: 2.5 on both.
  Why: an ALL-projected GSI holds every attribute, so its page costs the same as the table's; billing it at 2.5 understates GSI provisioning by over a third.
  Fix: the metered size of an ALL-projected GSI entry and the GSI arm of the aggregation.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#12.

Cause 3 of 6: Scan of the base table bills 5.0 where AWS bills 8.0.
  AWS: aggregate CapacityUnits 8.0 and Table.CapacityUnits 8.0 (recorded behavior only).
  Emulator: 5.0 on both.
  Why: even the base-table arm, where the metered size is just the stored item size, is short by three whole read units.
  Fix: the metered row size used by the table arm of the Scan handler's capacity accounting.
  Traces: dynamodb-index-and-table-scan-consumed-capacity#task#13.

Cause 4 of 6: Scan of an INCLUDE-projected local index over large items bills 1.0 where AWS bills 4.0.
  AWS: aggregate CapacityUnits 4.0 and LocalSecondaryIndexes.<lsi>.CapacityUnits 4.0 (recorded behavior only).
  Emulator: 1.0 on both.
  Why: with large items the under-count grows to a factor of four, so the larger the rows the worse the cost estimate a client derives.
  Fix: the metered size of an INCLUDE-projected index entry (key attributes plus the projected non-key attributes) in the read-capacity accounting.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#13.

Cause 5 of 6: Scan of a KEYS_ONLY global index over large items bills the 0.5 minimum where AWS bills 2.0.
  AWS: aggregate CapacityUnits 2.0 and GlobalSecondaryIndexes.<gsi>.CapacityUnits 2.0 (recorded behavior only).
  Emulator: 0.5 on both.
  Why: the figure collapses to the eventually-consistent per-page floor, so a GSI sweep of any size reports the same cost.
  Fix: the metered size of a KEYS_ONLY GSI entry; the halving for an eventually consistent read is applied to a byte total that is already far too small.
  Traces: dynamodb-index-query-and-scan-answers-and-capacity-over-large-items#task#14.

Cause 6 of 6: a PartiQL ExecuteStatement read bills 1.0 where AWS bills 2.5, so the under-count is not confined to the Scan API.
  AWS: aggregate CapacityUnits 2.5 and Table.CapacityUnits 2.5 (recorded behavior only; Smithy: ExecuteStatement.ReturnConsumedCapacity : ReturnConsumedCapacity, output ConsumedCapacity : ConsumedCapacity with Table : Capacity).
  Emulator: 1.0 on both.
  Why: a client that budgets PartiQL throughput from ConsumedCapacity gets the same understated figure through the statement API, so moving a workload from Scan to PartiQL does not expose the error either.
  Fix: the ExecuteStatement handler's consumed-capacity accounting - it must meter the rows the statement evaluated through the same corrected sizing as the Scan path.
  Traces: dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 (1057 fixtures, 11606 steps, score 97.1%) against the emulator built from this checkout. All six clusters answer HTTP 200 where AWS answered 200 and diverge only on ConsumedCapacity members - no status, __type or message divergence is involved.

Cause 1 - fixture dynamodb-index-and-table-scan-consumed-capacity, step task#10, operation Scan, cluster size 2 (also dynamodb-index-and-table-scan-consumed-capacity#task#11):
  $.ConsumedCapacity.CapacityUnits: value_mismatch (expected 4.0, got 1.0)
  $.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits: value_mismatch (expected 4.0, got 1.0)
  divergence_key: service=dynamodb|Scan|status=200->200|keys=$.ConsumedCapacity.CapacityUnits,$.ConsumedCapacity.LocalSecondaryIndexes.by-n-keys.CapacityUnits

Cause 2 - fixture dynamodb-index-and-table-scan-consumed-capacity, step task#12, operation Scan:
  $.ConsumedCapacity.CapacityUnits: value_mismatch (expected 4.0, got 2.5)
  $.ConsumedCapacity.GlobalSecondaryIndexes.by-g-all.CapacityUnits: value_mismatch (expected 4.0, got 2.5)

Cause 3 - fixture dynamodb-index-and-table-scan-consumed-capacity, step task#13, operation Scan:
  $.ConsumedCapacity.CapacityUnits: value_mismatch (expected 8.0, got 5.0)
  $.ConsumedCapacity.Table.CapacityUnits: value_mismatch (expected 8.0, got 5.0)

Cause 4 - fixture dynamodb-index-query-and-scan-answers-and-capacity-over-large-items, step task#13, operation Scan:
  $.ConsumedCapacity.CapacityUnits: value_mismatch (expected 4.0, got 1.0)
  $.ConsumedCapacity.LocalSecondaryIndexes.by-n-inc.CapacityUnits: value_mismatch (expected 4.0, got 1.0)

Cause 5 - fixture dynamodb-index-query-and-scan-answers-and-capacity-over-large-items, step task#14, operation Scan:
  $.ConsumedCapacity.CapacityUnits: value_mismatch (expected 2.0, got 0.5)
  $.ConsumedCapacity.GlobalSecondaryIndexes.by-g-keys.CapacityUnits: value_mismatch (expected 2.0, got 0.5)

Cause 6 - fixture dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions, step task#12, operation ExecuteStatement:
  $.ConsumedCapacity.CapacityUnits: value_mismatch (expected 2.5, got 1.0)
  $.ConsumedCapacity.Table.CapacityUnits: value_mismatch (expected 2.5, got 1.0)
  divergence_key: service=dynamodb|ExecuteStatement|status=200->200|keys=$.ConsumedCapacity.CapacityUnits,$.ConsumedCapacity.Table.CapacityUnits

Direction is uniform: in all six the emulator's figure is LOWER than the recorded one, and the aggregate and the per-arm figure are always equal to each other and wrong by the same amount - consistent with one byte total feeding both, not with two independent accounting paths.

Model evidence (smithy_query, model_path services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json):
  shape ConsumedCapacity -> members TableName : TableArn, CapacityUnits / ReadCapacityUnits / WriteCapacityUnits : ConsumedCapacityUnits (double), Table : Capacity, LocalSecondaryIndexes / GlobalSecondaryIndexes : SecondaryIndexesCapacityMap, VectorIndexes : VectorIndexesCapacityMap; doc: "The capacity units consumed by an operation ... ConsumedCapacity is only returned if the request asked for it."
  shape Capacity -> members ReadCapacityUnits / WriteCapacityUnits / CapacityUnits : ConsumedCapacityUnits (double); doc: "Represents the amount of provisioned throughput capacity consumed on a table or an index."
The model fixes the SHAPE of the answer (which the emulator gets right) but not the arithmetic, so the unit figures above are taken from the recorded AWS responses.

## Steps to Reproduce
1. git_clone() this branch and boot the emulator built from that checkout.
2. replay_wire_corpus() and read the clusters whose divergence_key is service=dynamodb|Scan|status=200->200 or service=dynamodb|ExecuteStatement|status=200->200 and whose detail names $.ConsumedCapacity.CapacityUnits. All six report stub_path "" and owned_by [].
3. Representative (cause 1): fixture dynamodb-index-and-table-scan-consumed-capacity, step task#10 - create the table with its local and global secondary indexes, load the fixture's items, then Scan the KEYS_ONLY local index with ReturnConsumedCapacity=INDEXES and compare ConsumedCapacity.CapacityUnits and ConsumedCapacity.LocalSecondaryIndexes.<name>.CapacityUnits against the recording (4.0 / 4.0; emulator answers 1.0 / 1.0).
4. Cause 2: same fixture, step task#12 - Scan the ALL-projected GSI (expect 4.0, emulator 2.5). Cause 3: same fixture, step task#13 - Scan the base table (expect 8.0, emulator 5.0).
5. Cause 4: fixture dynamodb-index-query-and-scan-answers-and-capacity-over-large-items, step task#13 - Scan the INCLUDE-projected LSI over the large items (expect 4.0, emulator 1.0). Cause 5: same fixture, step task#14 - Scan the KEYS_ONLY GSI (expect 2.0, emulator 0.5).
6. Cause 6: fixture dynamodb-partiql-consumed-capacity-on-statements-batches-and-transactions, step task#12 - run the PartiQL statement with ReturnConsumedCapacity set and compare ConsumedCapacity.CapacityUnits and ConsumedCapacity.Table.CapacityUnits against the recording (2.5 / 2.5; emulator answers 1.0 / 1.0).
7. Inspect the bytes each page is billed over (the metered size attributed to every row / index entry the page EVALUATED, including attributes not returned) rather than the 4 KB rounding, which the repo's existing read_capacity_aggregation test already pins. Confirm Count / ScannedCount / Items still match the recording so only the billed size is at fault.
8. Re-replay all six fixture#step bindings listed above before closing - the Scan arms and the PartiQL arm must each be re-run, since cause 6 exercises a different handler.
