Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Count
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.ScannedCount
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].id.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].status.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].timestamp.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].workflowId.S
Issue-Commit: 05a2ea8fc09e1f68c0fc4ca4bd87eeb901526ae4

# DynamoDB Scan item order and parallel-segment assignment do not follow AWS's partition-key distribution

> _Note: this issue was identified against the code base at commit `05a2ea8fc09e1f68c0fc4ca4bd87eeb901526ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
FIVE net-new root causes, all in the DynamoDB emulator's Scan read path: the order in which an unfiltered Scan returns items, and which segment of a parallel Scan an item is assigned to, both diverge from AWS. Every one of these steps answers HTTP 200 with a well-formed ScanOutput, so the divergence is silent — the client gets the wrong items (or none) with no error. Status and shape are correct; the item set per response is not.

THIS BUNDLE CONTAINS 5 CAUSES. All five must be closed before submitting.

=== Cause 1 of 5 (Scan, unfiltered read order on a Number partition key) ===
AWS: Smithy (dynamodb-20120810): Scan.TableName -> TableArn (required), output Items -> ItemList, Count/ScannedCount Integer, LastEvaluatedKey -> Key. The model states no ordering, so this is recorded behavior only: an unfiltered Scan of a hash-key-only table returns its items in the order AWS's internal partition-key hash places them, and that order is stable across repeated Scans of the same table (the fixture asserts the same order twice). For the recorded table of Number partition keys the recorded order places 8, 3, 2, 255, 150 in positions 0-4 and 99 at position 9.
Emulator: 200 with the same item COUNT and the same item SET, but a different order — 150, 2, 3, 8, 99 in positions 0-4 and 255 at position 9. Hypothesis: the emulator orders by its own storage key (e.g. the raw/canonicalised partition-key value) rather than by a hash of the partition key.
Why: a client that pages an unfiltered Scan and relies on AWS's stable hash order — or that resumes from a LastEvaluatedKey and expects the remaining items to be exactly those after that point in that order — reads items in a different sequence, so page boundaries, cursor resumption and any order-sensitive assertion land on different items. It is returned as a successful 200, so nothing signals the difference.
Fix: the Scan handler's item enumeration order over the table's state (the partition-key distribution/hash the state store iterates in), not the serializer.
Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (cluster representative; task#5 is the repeat-stability leg and diverges identically).

=== Cause 2 of 5 (Scan, unfiltered read order on a String partition key) ===
AWS: as Cause 1 (recorded behavior only). For the recorded table of String partition keys AWS's order places pluto, earth, mars in positions 1-3, mercury at 6, jupiter at 7 and saturn at 9, and repeats that order on a second Scan.
Emulator: 200, same set and count, order earth, pluto, mercury at positions 1-3, mars at 6, saturn at 7 and jupiter at 9. Same hypothesis as Cause 1, on String keys — so the defect is not type-specific and both legs must be verified.
Why: as Cause 1, for String-keyed tables (the common case): paged scans hand items to the client in an order AWS does not produce.
Fix: the same Scan enumeration order, for String partition keys.
Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (cluster representative; task#5 is the repeat-stability leg).

=== Cause 3 of 5 (Scan with TotalSegments=4096: the item is not in the segment AWS places it in) ===
AWS: Smithy: Scan.TotalSegments -> ScanTotalSegments @range(1..1000000), Scan.Segment -> ScanSegment @range(0..999999); the model documents that Segment ids are zero-based and must be less than TotalSegments, that Segment requires TotalSegments, and that a parallel Scan's LastEvaluatedKey must be re-submitted with the SAME segment id. Recorded behavior: which segment an item falls in is a function of its partition key, and the recorded Scan of one specific segment out of 4096 returns exactly the item with partition key N '300300' (Count 1, ScannedCount 1).
Emulator: 200 with Count 0, ScannedCount 0 and no Items — the item exists (it is readable by other reads in the same fixture) but is assigned to a different segment.
Why: a worker that owns one segment of a 4096-way parallel scan never sees items AWS would hand it, and a client that re-submits that segment's LastEvaluatedKey against the same segment id cannot find them either. The response is a normal empty page, so the worker concludes its share is empty instead of retrying.
Fix: the Scan handler's segment-assignment function (partition-key hash modulo TotalSegments) in the parallel-scan path.
Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (cluster representative; task#8 and task#9 of the same fixture diverge identically).

=== Cause 4 of 5 (parallel Scan, segment that should hold two items returns none) ===
AWS: as Cause 3. Recorded behavior for the 2-segment parallel Scan of the recorded table: the first segment returns exactly the two wf-alpha items (Count 2, ScannedCount 2), i.e. each segment gets the subset its partition keys hash into.
Emulator: 200 with Count 0, ScannedCount 0 and no Items for that segment.
Why: a two-worker parallel scan has one worker read nothing at all and finish immediately, while all the work lands on the other worker — the sharding AWS guarantees per segment does not hold, and a client that fans out by segment and joins the results per worker (per-segment checkpointing, per-segment ordering, per-worker progress) is wrong.
Fix: the same segment-assignment function as Cause 3, verified on a small TotalSegments; this is a separate replay cluster and must be re-run on its own.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6 (cluster representative, 1 step).

=== Cause 5 of 5 (parallel Scan, the other segment returns the whole table) ===
AWS: as Cause 3. Recorded behavior: the second segment of that same 2-segment Scan returns exactly one item — the wf-beta item (Count 1, ScannedCount 1).
Emulator: 200 with Count 3, ScannedCount 3 — all three items of the table, i.e. the segment it serves is the full table rather than its share. Hypothesis: together with Cause 4 (the sibling segment returning nothing), the emulator does not partition by partition-key hash at all and serves one segment the whole table and the others nothing.
Why: a parallel-scan worker processes items that belong to another worker's segment, so a fan-out that assumes AWS's disjoint per-segment partitioning double-processes items on one worker and skips them on another; with Cause 4 the per-segment contract (disjoint, exhaustive, stable across the LastEvaluatedKey resume) is broken in both directions.
Fix: the same segment-assignment function, on the leg that currently returns the unpartitioned table.
Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7 (cluster representative, 1 step).

No open issue owns these five clusters (the replay reports owned_by empty and stub_path empty for each). The open DynamoDB Scan/pagination issues are about refusal TEXT (e.g. 20261206T233802Z-dynamodb-5-net-new-causes-validationexception-messages-carry.md, 20261201T152322Z-dynamodb-validationexception-detail-text-diverges-wrong-reason-wording.md) or about control-plane state, not about which items a 200 Scan returns or which segment they land in.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 816 fixtures replayed, 8595 steps, 8428 passed (98.1%), 166 mismatched, 23 divergence clusters, all on service dynamodb. Five of those clusters are unowned and unblocked and are bundled here; all five are status 200 -> 200 mismatches on the response body.

Cause 1 — [mismatch] dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4, Scan, 200 -> 200 (2 steps):
  $.Items[0].pk.N expected '8', got '150'; $.Items[1].pk.N expected '3', got '2'; $.Items[2].pk.N expected '2', got '3'; $.Items[3].pk.N expected '255', got '8'; $.Items[4].pk.N expected '150', got '99'; $.Items[9].pk.N expected '99', got '255'.
  Count/ScannedCount and the item set match; only the order differs, and task#5 (the same Scan repeated, asserting stability) diverges the same way.

Cause 2 — [mismatch] dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4, Scan, 200 -> 200 (2 steps):
  $.Items[1].pk.S expected 'pluto', got 'earth'; $.Items[2].pk.S expected 'earth', got 'pluto'; $.Items[3].pk.S expected 'mars', got 'mercury'; $.Items[6].pk.S expected 'mercury', got 'mars'; $.Items[7].pk.S expected 'jupiter', got 'saturn'; $.Items[9].pk.S expected 'saturn', got 'jupiter'.

Cause 3 — [mismatch] dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6, Scan, 200 -> 200 (3 steps: task#6, task#8, task#9):
  $.Count expected 1, got 0; $.ScannedCount expected 1, got 0; $.Items[0] expected {'pk': {'N': '300300'}}, got None.

Cause 4 — [mismatch] dynamodb-trajwf-parallel-scan-segment-contract#task#6, Scan, 200 -> 200:
  $.Count expected 2, got 0; $.ScannedCount expected 2, got 0; $.Items[0] expected {'workflowId': 'wf-alpha', 'id': 'web-003', 'status': 'completed', 'timestamp': '2024-01-15T12:45:00Z'}, got None; $.Items[1] expected the wf-alpha/web-001 item, got None.

Cause 5 — [mismatch] dynamodb-trajwf-parallel-scan-segment-contract#task#7, Scan, 200 -> 200:
  $.Count expected 1, got 3; $.ScannedCount expected 1, got 3; $.Items[0] expected the wf-beta/web-002 item, got the wf-alpha/web-001 item; $.Items[1] and $.Items[2] extra (the wf-alpha/web-003 and wf-beta/web-002 items) — the segment returns the whole table.

The item ids, partition-key values and timestamps above are the fixtures' own fixed recorded data (not per-run generated values): the requirement is the per-segment partitioning and the stable scan order they pin, not any one value.

Model citations (services/service-com-amazonaws-dynamodb-dynamodb-20120810): Scan.TotalSegments -> ScanTotalSegments @range(min 1, max 1000000); Scan.Segment -> ScanSegment @range(min 0, max 999999), documented as 'Segment IDs are zero-based ... must be greater than or equal to 0, and less than the value provided for TotalSegments', 'If you provide Segment, you must also provide TotalSegments', and 'The value of LastEvaluatedKey returned from a parallel Scan request must be used as ExclusiveStartKey with the same segment ID in a subsequent Scan operation'; ScanOutput.Items -> ItemList, Count/ScannedCount Integer (default 0). The model fixes the shape (already correct) and the segment contract; the concrete hash order and per-segment membership are recorded behavior.

## Steps to Reproduce
Boot the emulator built from this checkout and replay simparity-wire-aws-v1, or exercise each cause directly:
1. Cause 1: create a hash-key-only table with a Number partition key, put the recorded keys (incl. 2, 3, 8, 99, 150, 255), then Scan with no filter. Assert the returned Items order matches AWS's recorded hash order (8, 3, 2, 255, 150 at positions 0-4; 99 at position 9), and that a second identical Scan returns the same order. Re-replay dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 and #task#5.
2. Cause 2: the same with a String partition key (earth, jupiter, mars, mercury, pluto, saturn, ...). Assert pluto, earth, mars at positions 1-3, mercury at 6, jupiter at 7, saturn at 9, stable across two Scans. Re-replay dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4.
3. Cause 3: put an item with partition key N '300300', then Scan(TotalSegments=4096, Segment=<the segment that key hashes into>). Assert Count 1, ScannedCount 1 and Items[0] == {'pk': {'N': '300300'}} instead of an empty page. Re-replay dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6.
4. Causes 4 and 5: on the recorded three-item table (wf-alpha/web-001, wf-alpha/web-003, wf-beta/web-002), run Scan(TotalSegments=2, Segment=0) and Scan(TotalSegments=2, Segment=1). Assert the two segments return disjoint, exhaustive subsets matching AWS's recorded split (two wf-alpha items in one segment, the single wf-beta item in the other) — neither segment may return the whole table and neither may return an empty page. Re-replay dynamodb-trajwf-parallel-scan-segment-contract#task#6 and #task#7.
5. Also confirm a parallel Scan's LastEvaluatedKey, re-submitted with the SAME segment id, resumes within that segment.
6. All five causes must pass before closing.
