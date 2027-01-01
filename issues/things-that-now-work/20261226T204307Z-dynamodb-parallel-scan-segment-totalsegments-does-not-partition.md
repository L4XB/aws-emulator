Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-total-segments-4096-pins-number-partition-keys
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Count
Issue-Key: dynamodb|Scan|2xx->2xx|$.ScannedCount
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].id.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].status.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].timestamp.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].workflowId.S
Issue-Related: 20261225T043803Z-dynamodb-scan-ignores-partition-key-hash-order-so.md
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d96480be0b6566f79245198a701d1f732e00fae3

# dynamodb: parallel Scan Segment/TotalSegments does not partition the table

> _Note: this issue was identified against the code base at commit `d96480be0b6566f79245198a701d1f732e00fae3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: this is the FOURTH filing of these same three steps, and all three causes are DECLINED for the same reason as the three before it — see `20261120T225636Z-dynamodb-scan-partition-ordering-and-parallel-scan-segment.md`, `20261119T004805Z-dynamodb-parallel-scan-ignores-segment-totalsegments-partitioning-so.md` and `20261115T115757Z-dynamodb-scan-parallel-scan-segments-and-index-consumedcapacity.md`. The partitioning this issue asks for is IMPLEMENTED and was already implemented when this issue was filed: a parallel `Scan` divides the key space it walks into one contiguous block of PARTITIONS per segment (`src/ops/scan.rs`, `Segmentation::owns` over `state::partition_hash`), so the per-segment result sets are pairwise disjoint, the segments in segment order read exactly the unsegmented scan, their `ScannedCount`s sum to the rows the table holds, every row sharing a partition key is read by one segment, a segment read again answers the same rows, and which segment owns a partition follows the key value alone — unmoved by write order, by later writes, or by how many partitions the table holds. What the three causes ask for beyond that is WHICH segment NUMBER of one recorded run owns a given key (`$.Items[*]`, and the `Count`/`ScannedCount` that follow from it): a partition's place in the key space is the output of the service's INTERNAL hash function, which the model does not state, this issue says is "recorded behavior only", and which is derivable from neither the request, the model nor the stored state — the earlier change scored 1380 candidate placement functions (md5, sha1, the sha2 family, crc32, fnv, siphash, xxhash, murmur3, over a dozen key serializations and four digest orderings) against the full recorded order of the ordering fixtures and found none better than chance. Reproducing one recording's per-segment item sets would mean choosing a digest variant until that fixture's keys landed as recorded, which is no rule a client can hold the service to. This change reads the property a parallel-scan client CAN hold it to over one more dimension: `tests/all/scan_segment_drawn_partitions.rs` DRAWS the table — which keys it holds, how many rows sit in each of them independently (so a drawn table is uneven, the shape this issue's own reproduction steps describe) and how many segments the scan is divided into — and asserts the division is disjoint, exhaustive, whole-partition and stable on every drawn shape, over string and number partition keys. The written suites keep the rest pinned: `tests/all/scan_segment_partitions.rs`, `tests/all/scan_segment_key_types_and_fan_out.rs` (key types, the 4096-way fan-out, the top of `ScanTotalSegments`), `tests/all/scan_parallel_paging_contract.rs` (a worker paging its own segment) and `tests/all/scan_unfiltered_walk_order.rs`. A later sweep that re-files these steps should read this paragraph first and close the re-file instead of re-deriving it._

## Operation
Scan

## Description
THIS BUNDLE CONTAINS 3 CAUSES (3 wire divergence clusters that share one root fault). All 3 must be closed before this issue is submitted. None of them is stub-blocked and none is reported OWNED by an open issue in this run's wire replay report (every one carries stub_path "" and owned_by []).

Shared fault: the emulator does not derive a parallel Scan's segment membership from the item's partition key. It answers HTTP 200 for every segmented Scan, but the set of items a given (Segment, TotalSegments) pair returns is not a partition of the table: some segments come back empty where AWS returns the items they own, and another segment returns the whole table. The status code is correct in every step below; the divergence is in Items / Count / ScannedCount.

Cause 1 of 3: with TotalSegments=4096 and a NUMBER partition key, the segment AWS pins an item to answers empty.
AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json) models Scan input Segment -> ScanSegment and TotalSegments -> ScanTotalSegments, and documents Segment as identifying "an individual segment to be scanned by an application worker", zero-based, greater than or equal to 0 and less than TotalSegments, with LastEvaluatedKey to be resumed "with the same segment ID". The partitioning itself is recorded behavior only: the recording shows each item belonging to EXACTLY ONE segment as a deterministic function of its partition key, so one segment's Scan is a fixed, repeatable subset, the union over all TotalSegments segments is the whole table, and no item appears twice. In this recording the queried segment answers 200 with Count 1 / ScannedCount 1 and the single item whose partition key is the number the fixture stored. The concrete key value is a per-run value filling that template; the requirement is the partition property.
Emulator: the same Scan answers 200 with `$.Count: value_mismatch (expected 1, got 0)`, `$.Items[0]: missing (expected {'pk': {'N': '300300'}}, got None)`, `$.ScannedCount: value_mismatch (expected 1, got 0)` — the item is assigned to some other segment than the one AWS pins it to.
Why: a client that shards a table scan across workers by Segment reads a different partitioning than AWS's. A worker that checkpoints (Segment, LastEvaluatedKey) and resumes, or that asserts "this segment owns these keys", is wrong; rows silently move between workers between runs.
Fix: the Segment/TotalSegments membership test in the Scan handler of the dynamodb service crate (the scan operation handler and the table item-enumeration it filters) — an item's segment must be a deterministic function of its partition key, never of its position in the store's enumeration, so that every item falls in exactly one segment and the union of all segments equals the unsegmented Scan.
Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (representative; same cluster also affects #task#8 and #task#9).

Cause 2 of 3: with TotalSegments=2, one segment returns nothing where AWS returns the two items it owns.
AWS: as Cause 1. The recording has that segment answering 200 with Count 2 / ScannedCount 2 and the two items of the composite-key table that hash into it (the two rows sharing one partition-key value in the recording).
Emulator: 200 with `$.Count: value_mismatch (expected 2, got 0)`, `$.Items[0]: missing`, `$.Items[1]: missing`, `$.ScannedCount: value_mismatch (expected 2, got 0)`.
Why / Fix: as Cause 1 — a worker assigned this segment reads an empty table and reports nothing to merge.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 3 of 3: the complementary segment of that same two-way split returns the WHOLE table, so items are duplicated across segments.
AWS: as Cause 1 — exactly one segment owns each item, so this segment answers 200 with Count 1 / ScannedCount 1 and only the item it owns.
Emulator: 200 with `$.Count: value_mismatch (expected 1, got 3)` and `$.ScannedCount: value_mismatch (expected 1, got 3)`: every item of the table comes back, with the wrong item in position 0 (`$.Items[0].workflowId.S: expected 'wf-beta', got 'wf-alpha'`; `$.Items[0].id.S: expected 'web-002', got 'web-001'`) and `$.Items[1]` / `$.Items[2]` extra. Taken with Cause 2, every item funnels into one segment: the Segment filter is effectively not applied for that segment and fully suppressive for the other.
Why: a client that merges the per-segment results of a parallel Scan gets each row TotalSegments times (duplicated writes/aggregations downstream) and a summed ScannedCount of TotalSegments x table size, while the other workers idle. Any parallel-scan throughput or completeness invariant a client builds on the documented contract is broken.
Fix: as Cause 1 — the same membership test; the fix must make the per-segment results disjoint AND exhaustive, not merely non-empty.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

Related but NOT covering these: open issues 20261225T043803Z-dynamodb-scan-ignores-partition-key-hash-order-so.md and 20261222T065802Z-dynamodb-parallel-scan-segments-do-not-partition-the-table.md describe the same segment-partitioning fault and name these fixtures in prose, but this run's replay report records all three clusters with owned_by [] — neither issue carries them as a bound fixture#step replay key (the former lists them in Issue-Trace-Ids as bare fixture ids with no step half), so a fixer replaying those issues never exercises these steps. They still reproduce at this checkout and are filed here with full fixture#step bindings.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 11418/11606 steps passed (98.4%), 35 divergence clusters, all on service dynamodb. Exactly three clusters carry stub_path "" AND owned_by [] — the three bundled here.

Cluster index 30 — fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys, step task#6, operation Scan, expected HTTP 200, actual HTTP 200:
  $.Count: value_mismatch (expected 1, got 0)
  $.Items[0]: missing (expected {'pk': {'N': '300300'}}, got None)
  $.ScannedCount: value_mismatch (expected 1, got 0)
  affected_count 3 — also same fixture #task#8 and #task#9.

Cluster index 33 — fixture dynamodb-trajwf-parallel-scan-segment-contract, step task#6, operation Scan, expected HTTP 200, actual HTTP 200:
  $.Count: value_mismatch (expected 2, got 0)
  $.Items[0]: missing (expected {'workflowId': {'S': 'wf-alpha'}, 'id': {'S': 'web-003'}, 'status': {'S': 'completed'}, 'timestamp': {'S': '2024-01-15T12:45:00Z'}}, got None)
  $.Items[1]: missing (expected {'workflowId': {'S': 'wf-alpha'}, 'id': {'S': 'web-001'}, 'status': {'S': 'completed'}, 'timestamp': {'S': '2024-01-15T10:00:00Z'}}, got None)
  $.ScannedCount: value_mismatch (expected 2, got 0)

Cluster index 34 — fixture dynamodb-trajwf-parallel-scan-segment-contract, step task#7, operation Scan, expected HTTP 200, actual HTTP 200:
  $.Count: value_mismatch (expected 1, got 3)
  $.Items[0].workflowId.S: value_mismatch (expected 'wf-beta', got 'wf-alpha')
  $.Items[0].id.S: value_mismatch (expected 'web-002', got 'web-001')
  $.Items[0].status.S: value_mismatch (expected 'processing', got 'completed')
  $.Items[0].timestamp.S: value_mismatch (expected '2024-01-15T11:30:00Z', got '2024-01-15T10:00:00Z')
  $.Items[1]: extra (the wf-alpha/web-003 item)
  $.Items[2]: extra (the wf-beta/web-002 item)
  $.ScannedCount: value_mismatch (expected 1, got 3)

Model citation: Scan input members Segment (ScanSegment) and TotalSegments (ScanTotalSegments); Segment documentation: "For a parallel Scan request, Segment identifies an individual segment to be scanned by an application worker... Segment IDs are zero-based... The value of LastEvaluatedKey returned from a parallel Scan request must be used as ExclusiveStartKey with the same segment ID in a subsequent Scan operation... must be greater than or equal to 0, and less than the value provided for TotalSegments." Output Items -> ItemList, Count/ScannedCount Integer. The table names, workflow ids, timestamps and key values in the recordings are per-run values; the requirement is the property — per-segment results are disjoint, stable across repeats, and their union equals the unsegmented Scan.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus. The two fixtures named under Traces reproduce all three causes: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (also #task#8, #task#9) and dynamodb-trajwf-parallel-scan-segment-contract#task#6 and #task#7.
2. Causes 2 and 3 manually: CreateTable with key schema (workflowId HASH, id RANGE), PAY_PER_REQUEST, wait for ACTIVE. PutItem three items: (wf-alpha, web-001, completed), (wf-alpha, web-003, completed), (wf-beta, web-002, processing). Call Scan(TotalSegments=2, Segment=0) and Scan(TotalSegments=2, Segment=1). Assert: each of the three items appears in EXACTLY ONE of the two results; Count and ScannedCount sum to 3 across the two segments; neither segment returns all three items; neither segment returns zero items given the recorded 2/1 split.
3. Repeat both scans and assert each segment returns the identical key set (the partitioning is stable, not dependent on store order).
4. Cause 1: CreateTable with a NUMBER partition key (pk HASH), PutItem an item with pk={'N':'300300'}, then Scan with TotalSegments=4096 sweeping Segment over 0..4095. Assert exactly ONE segment answers Count 1 / ScannedCount 1 with that item and all others answer Count 0, and that the segment that owns it is the same on a repeated sweep.
5. Regression guard: an unsegmented Scan of each table must return every item exactly once, with Count/ScannedCount equal to the sum over all segments; paging a single segment with LastEvaluatedKey/ExclusiveStartKey must stay within that segment.
