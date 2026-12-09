Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-limit-listing-and-paging
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-limit-listing-and-paging
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListLimits|2xx->2xx|$.limits[*]
Issue-Key: deadline|ListLimits|2xx->2xx|$.nextToken
Issue-Key: deadline|ListLimits|2xx->2xx|$.limits[*].amountRequirementName
Issue-Key: deadline|ListLimits|2xx->2xx|$.limits[*].displayName
Issue-Key: deadline|ListLimits|2xx->2xx|$.limits[*].limitId
Issue-Key: deadline|ListLimits|2xx->2xx|$.limits[*].maxCount
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# deadline limit listing orders, pages and names limits wrongly

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLimits

## Description
Three failing clusters on ListLimits. All three must be closed.

Cause 1 of 3: the first page of ListLimits returns the wrong members and a nextToken where AWS returns none.
AWS: Smithy ListLimits is @paginated (inputToken/outputToken nextToken, pageSize maxResults, items limits) with maxResults @range 1..100 @default 100. AWS orders the farm's limits deterministically and returns `nextToken` ONLY when a further page exists; when the requested page size covers the remaining limits, nextToken is absent (null). Each LimitSummary carries farmId, limitId, displayName, amountRequirementName, maxCount, currentCount, createdAt, createdBy and updatedBy (null when the limit has never been updated).
Emulator: for the same request it returns the limits in a different order (so limits[0]/limits[1] are not the limits AWS puts there), omits `updatedBy` from each summary, and sets nextToken to a limitId even though the page is the last one.
Why: a client that pages with the returned token makes an extra request and either re-reads rows it already has or is handed a page AWS would never produce, so a full enumeration double-counts or loops; and ordering differences mean index-based reads address the wrong limit.
Fix: ListLimits' ordering and pagination in the limit state/handler - one deterministic order, and emit nextToken only when limits remain; include updatedBy (null when unset) in the summary.
Traces: deadline-limit-listing-and-paging#task#6.

Cause 2 of 3: the second page returns the first page's row.
AWS: continuing with the nextToken from a truncated page returns the NEXT limits - the ones not on the previous page - and no more.
Emulator: the continued page returns the limit that was already on page 1 as limits[0], and then an extra limits[1] that AWS does not return at all.
Why: paging is not a partition of the result set, so a client that concatenates pages gets duplicates and the wrong total.
Fix: the same pagination cursor - the token must resolve to a position in the one deterministic order and the page must start after it.
Traces: deadline-limit-listing-and-paging#task#9.

Cause 3 of 3: ListLimits echoes an amountRequirementName that does not satisfy the amount-requirement naming rule.
AWS: amountRequirementName must match Deadline's rule (length 1..71 and the pattern '^amount\\.[a-zA-Z_][a-zA-Z0-9_]*$' - no second dot), so no limit AWS ever stores reports a name like 'amount.render.seat'.
Emulator: returns limits[0].amountRequirementName 'amount.render.seat', because CreateLimit accepted it.
Why: downstream code that parses the amount requirement (splitting on the single '.' after 'amount') mis-parses the name, and a limit that cannot exist in AWS is enumerable here.
Fix: this is the read-side symptom of the missing CreateLimit validation - see the separately filed request-validation issue (cause 3 of 'deadline request validation gaps'); ListLimits itself needs no change beyond the create-time rejection.
Traces: deadline-limit-listing-and-paging#task#5.

## Evidence
Cause 1 - deadline-limit-listing-and-paging#task#6 (ListLimits, 200 vs 200):
  $.limits[1] expected {'farmId': ..., 'limitId': ..., 'displayName': ...nodes..., 'amountRequirementName': 'amount.render_node', 'maxCount': -1, 'currentCount': 0, 'createdAt': <any>, 'createdBy': <any>, 'updatedBy': None}; got a different limit (the seats one) with no 'updatedBy' member
  $.limits[0] reported extra for the same reason (order differs)
  $.nextToken unexpected_present - expected None, got a limitId
Cause 2 - ...#task#9 (ListLimits, continued page): $.limits[0].limitId / displayName / amountRequirementName / maxCount all mismatch (the page repeats the first page's seats limit instead of returning the nodes limit), and $.limits[1] is extra (expected None).
Cause 3 - ...#task#5 (ListLimits): $.limits[0].amountRequirementName got 'amount.render.seat', a value that fails Deadline's amountRequirementName rule.
All three matched on status (200).

## Steps to Reproduce
Boot the emulator and replay deadline-limit-listing-and-paging: CreateFarm; CreateLimit twice (one with maxCount=3, one with maxCount=-1); ListLimits with no maxResults (cause 1 - wrong order, missing updatedBy, nextToken present on a complete page); ListLimits with maxResults=1 then ListLimits with the returned nextToken (cause 2 - the second page repeats the first row and adds one AWS does not return); and CreateLimit with amountRequirementName='amount.render.seat' then ListLimits (cause 3 - the invalid name is stored and echoed).
