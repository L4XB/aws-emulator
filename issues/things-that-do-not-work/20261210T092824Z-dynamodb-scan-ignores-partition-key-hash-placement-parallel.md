Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-total-segments-4096-pins-number-partition-keys
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Count
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.ScannedCount
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].id.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].status.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].timestamp.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].workflowId.S
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: d0bec17f6098f209d262c3259eb95acde7ec134d

# dynamodb Scan ignores partition-key hash placement: parallel segments lose and duplicate items, and unfiltered scan order diverges

> _Note: this issue was identified against the code base at commit `d0bec17f6098f209d262c3259eb95acde7ec134d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Scan

## Description
This bundle carries 5 CAUSES, all rooted in the same fault: the emulator's Scan does not place items by a hash of the partition key. It enumerates a table in its own storage order and does not partition that enumeration across Segment/TotalSegments, so both the order of an unfiltered Scan and the membership of a parallel-Scan segment are wrong. All five causes are HTTP 200 responses whose body content diverges; no error code or message is involved. Every cause must be closed before this issue is submitted.

Cause 1 of 5: a parallel Scan segment returns none of the items that belong to it.
  AWS: Smithy: Scan.Segment (target ScanSegment, @range min 0 max 999999) — "For a parallel Scan request, Segment identifies an individual segment to be scanned by an application worker... Segment IDs are zero-based... The value for Segment must be greater than or equal to 0, and less than the value provided for TotalSegments"; Scan.TotalSegments (ScanTotalSegments, @range min 1 max 1000000). AWS partitions the table's key space into TotalSegments disjoint ranges by the partition key's hash and returns, for a given Segment, exactly the items whose partition key falls in that segment's range. Recorded behavior confirms: with a large TotalSegments the nominated segment returns Count=1, ScannedCount=1 and the single item whose partition key hashes into it.
  Emulator: the same request answers 200 with Count=0, ScannedCount=0 and an empty Items list — the item that belongs to that segment is served by no segment at all, or by a different one.
  Why: a client that fans a parallel Scan out over TotalSegments workers and concatenates the results silently loses rows. There is no error to retry on, so the client treats a partial table as the whole table.
  Fix: the Scan handler's segment selection — items must be assigned to a segment by hashing the item's partition key into TotalSegments buckets, not by position in the emulator's item store.
  Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (also task#8, task#9).

Cause 2 of 5: an unfiltered Scan of a numeric partition key returns items in the wrong order.
  AWS: recorded behavior only — the Smithy model states no ordering for Scan.Items (ScanOutput.Items target ItemList). The recording shows a repeatable, non-numeric order for a table whose partition keys are numbers: the response's leading items are in hash order of the partition key, not ascending numeric order, and the same order is replayed on a second identical Scan.
  Emulator: the response is 200 but the items come back in ascending numeric order of the partition key: positions 0-4 and 9 all carry a different item from the recording (e.g. position 0 holds the numerically smallest key where the recording holds a different one, and the numerically largest key is pushed to the tail).
  Why: a client that pages an unfiltered Scan and reasons about which page a key lands on — or that asserts on a scan's stable order across runs, which AWS does provide — reads items in an order AWS never produces. Combined with Limit/LastEvaluatedKey paging, an item can be observed on the wrong page.
  Fix: the Scan handler's iteration order over table state — enumerate by partition-key hash (the same function the segment assignment in Cause 1 needs), not by the stored key's natural numeric ordering.
  Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (also task#5).

Cause 3 of 5: an unfiltered Scan of a string partition key returns items in the wrong order.
  AWS: recorded behavior only, as in Cause 2 — the model binds no ordering trait to ScanOutput.Items. The recording shows the items of a string-keyed table in hash order of the partition key, repeatable across two identical Scans.
  Emulator: 200, but several positions are permuted relative to the recording — pairs of items are swapped between positions (e.g. the item the recording serves at index 1 is served at index 2 and vice versa, likewise for two further pairs), consistent with enumerating keys in the store's collation order rather than hash order.
  Why: same client impact as Cause 2 for string-keyed tables; a page boundary computed from a Scan with Limit falls between different items than it does on AWS.
  Fix: the same Scan iteration order over table state; the ordering must not depend on the key's attribute type.
  Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (also task#5).

Cause 4 of 5: with a small TotalSegments, one segment returns nothing instead of its share of the table.
  AWS: Smithy: Scan.Segment / Scan.TotalSegments as cited in Cause 1 — the segments of one TotalSegments value are disjoint and their union is the whole table. The recording shows the nominated segment returning Count=2, ScannedCount=2 and its two items.
  Emulator: 200 with Count=0, ScannedCount=0 and no Items for that segment.
  Why: a parallel-Scan worker for that segment sees an empty table and reports no work, so the client's aggregate is short by those rows.
  Fix: the Scan handler's segment selection, as in Cause 1 — the handler appears to ignore Segment/TotalSegments when deciding which items to enumerate.
  Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 5 of 5: the sibling segment returns the entire table instead of its own share, so the segments overlap.
  AWS: Smithy: Scan.Segment / Scan.TotalSegments as cited in Cause 1 — a segment returns only the items in its own range. The recording shows that segment returning Count=1, ScannedCount=1 and exactly one item.
  Emulator: 200 with Count=3, ScannedCount=3 — every item in the table, including the two items that belong to the other segment of the same TotalSegments (reported there as extra at Items[1] and Items[2]), and with the item at Items[0] being a different item than the recording serves.
  Why: taken with Cause 4 the parallel Scan is incoherent: the union of the segments duplicates every row that one segment over-serves while the other serves none, so a client that concatenates segment results gets double-counted items and, for non-idempotent downstream work, processes the same item twice.
  Fix: the Scan handler's segment selection — a Segment must restrict the enumeration, not be ignored (the current behavior is equivalent to scanning the full table for whichever segment wins).
  Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

None of these is covered by an existing open issue: the open dynamodb issues on this corpus (20261209T164212Z-dynamodb-bulk-operation-request-validation-uses-the-wrong.md, 20261201T152322Z-dynamodb-validationexception-detail-text-diverges-wrong-reason-wording.md, 20261208T082705Z-dynamodb-5-net-new-validationexception-message-causes-dropped.md, 20261208T185859Z-dynamodb-nesting-depth-validationexception-drops-its-detail-clause.md) are all about ValidationException wording on 400 refusals, not Scan's 200 payload.

## Evidence
Replay of trace set simparity-wire-aws-v1 (9143 steps, 97.7% pass) reports these five Scan clusters with empty stub_path and empty owned_by; all other 47 clusters are owned or stubbed.

Cause 1 — dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6, Scan, expected 200 / actual 200:
  $.Count: expected 1, got 0
  $.Items[0]: missing (expected the single item whose partition key hashes into the requested segment, got None)
  $.ScannedCount: expected 1, got 0
  affected_count 3 (task#6, task#8, task#9)

Cause 2 — dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4, Scan, 200/200:
  $.Items[0].pk.N expected '8', got '150'
  $.Items[1].pk.N expected '3', got '2'
  $.Items[2].pk.N expected '2', got '3'
  $.Items[3].pk.N expected '255', got '8'
  $.Items[4].pk.N expected '150', got '99'
  $.Items[9].pk.N expected '99', got '255'
  affected_count 2 (task#4, task#5) — the second step is the repeat Scan that must return the same order.
  (The specific key values are this recording's data; the requirement is the ordering rule, not these numbers.)

Cause 3 — dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4, Scan, 200/200:
  $.Items[1].pk.S expected 'pluto', got 'earth'
  $.Items[2].pk.S expected 'earth', got 'pluto'
  $.Items[3].pk.S expected 'mars', got 'mercury'
  $.Items[6].pk.S expected 'mercury', got 'mars'
  $.Items[7].pk.S expected 'jupiter', got 'saturn'
  $.Items[9].pk.S expected 'saturn', got 'jupiter'
  affected_count 2 (task#4, task#5).

Cause 4 — dynamodb-trajwf-parallel-scan-segment-contract#task#6, Scan, 200/200:
  $.Count: expected 2, got 0
  $.Items[0], $.Items[1]: missing (expected the two items of that segment, got None)
  $.ScannedCount: expected 2, got 0

Cause 5 — dynamodb-trajwf-parallel-scan-segment-contract#task#7, Scan, 200/200:
  $.Count: expected 1, got 3
  $.Items[0].* : every member mismatched — the emulator serves a different item at index 0 than the segment owns
  $.Items[1]: extra (expected None, got an item belonging to the other segment)
  $.Items[2]: extra (expected None, got an item belonging to the other segment)
  $.ScannedCount: expected 1, got 3

Causes 4 and 5 are two steps of one fixture and are jointly decisive: across the two segments of one TotalSegments the emulator serves 0 + 3 items where AWS serves 2 + 1, i.e. the segments are neither disjoint nor exhaustive.

## Steps to Reproduce
1. git_clone, then boot the emulator from that checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys, step task#6 (then task#8, task#9) — a Scan with a large TotalSegments naming the segment that owns one number-keyed item. Observe 200 with Count=0/ScannedCount=0/empty Items instead of Count=1/ScannedCount=1 and that item.
3. Cause 2: replay dynamodb-scan-unfiltered-number-hash-key-returns-stable-order, steps task#4 and task#5 — two identical unfiltered Scans of a number-keyed table. Compare Items[].pk.N order against the recording; the emulator returns ascending numeric order.
4. Cause 3: replay dynamodb-scan-unfiltered-string-hash-key-returns-stable-order, steps task#4 and task#5 — same for a string-keyed table; several index pairs are swapped versus the recording.
5. Causes 4 and 5: replay dynamodb-trajwf-parallel-scan-segment-contract, step task#6 (segment returns 0 items instead of 2) and step task#7 (sibling segment returns all 3 table items instead of its 1). Concatenate the two segment responses and compare with the table contents to see the loss/duplication.
6. After a fix, re-replay all five fixture/step bindings above — the four in trace_ids plus the representative — and confirm every step passes.
