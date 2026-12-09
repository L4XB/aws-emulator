Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-lineage-event-read-and-delete
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-lineage-event-read-and-delete datazone-lineage-graph-query-upstream-of-run-output
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetLineageEvent|2xx->2xx|$headers.content-type
Issue-Key: datazone|GetLineageEvent|4xx->2xx|$
Issue-Key: datazone|GetLineageEvent|4xx->2xx|$.message
Issue-Key: datazone|GetLineageEvent|4xx->2xx|$headers.content-type
Issue-Key: datazone|GetLineageEvent|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|GetLineageEvent|4xx->2xx|status
Issue-Key: datazone|QueryGraph|2xx->2xx|$.items[*]
Issue-Key: datazone|QueryGraph|2xx->4xx|$.items
Issue-Key: datazone|QueryGraph|2xx->4xx|status
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone lineage events and graph queries use the wrong payload type edges and deletion semantics

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLineageEvent

## Description
The lineage surface serves the event payload with the wrong media type, never removes a deleted event, and returns a graph traversal whose edges and type revisions differ from AWS — one traversal form is rejected outright. 4 net-new causes are bundled here.

Cause 1 of 4 — GetLineageEvent answers with Content-Type application/octet-stream.
AWS: Smithy GetLineageEvent binds output member event as the @httpPayload blob (LineageEvent); the recorded 200 serves it with Content-Type "application/json" because the payload is the OpenLineage JSON document.
Emulator: Content-Type "application/octet-stream".
Why: clients and proxies that branch on the media type treat the OpenLineage document as an opaque binary and do not parse it.
Fix: the GetLineageEvent handler's payload response headers (serializer).
Traces: datazone-lineage-event-read-and-delete#task#6.

Cause 2 of 4 — a deleted lineage event is still readable: GetLineageEvent returns 200 forever instead of 404.
AWS: after DeleteLineageEvent, the recorded GetLineageEvent is 404 with body {"message": "The given Lineage Event doesn't exist. Try creating Lineage Event before accessing it."} — fixed text, no variable parts — plus an x-amzn-errortype header (ResourceNotFoundException).
Emulator: keeps returning 200 with the event document (and Content-Type application/octet-stream) for 37 poll attempts / 180s.
Why: a client cannot confirm a lineage event was purged; a deletion-for-compliance flow silently leaves data readable.
Fix: the delete path must remove the event from lineage state and GetLineageEvent must then raise ResourceNotFoundException with the recorded message. The open issue "Implement datazone DeleteLineageEvent: unimplemented scaffold stub" (20261207T233119Z-datazone-deletelineageevent-stub.md) covers the missing operation itself; it does NOT carry this replay key, so this read-after-delete divergence is filed here.
Traces: datazone-lineage-event-read-and-delete#task#8.

Cause 3 of 4 — QueryGraph returns the wrong edge lists and type revision for a traversed node.
AWS: in the recorded upstream traversal, the sibling dataset node reports downstreamLineageNodeIds [] and upstreamLineageNodeIds [], and its typeRevision is the current revision of the managed node type amazon.datazone.DatasetLineageNodeType (the recording shows 5 — the managed type's revision at record time, not a constant to hardcode). Hypothesis: AWS populates only the edges it traversed in the requested direction on each returned node.
Emulator: returns the same node with downstreamLineageNodeIds populated with the job node's id, typeRevision "1", and extra updatedAt/updatedBy members.
Why: a client that reconstructs the lineage graph from the returned edge lists draws edges AWS does not report and mis-identifies the node schema version.
Fix: the QueryGraph handler's node projection (direction-scoped edge lists) and the managed-node-type revision resolution.
Traces: datazone-lineage-graph-query-upstream-of-run-output#task#6.

Cause 4 of 4 — QueryGraph rejects with 400 a traversal AWS answers with 200.
AWS: the recorded QueryGraph returns 200 with the two-node traversal (the job node with its upstream/downstream ids and the dataset node).
Emulator: 400 with no items — its input validation refuses a parameter combination the recorded service accepts.
Why: the lineage graph cannot be queried at all in this form, so lineage UIs and impact analysis fail.
Fix: the QueryGraph input validation / handler (accept the recorded traversal parameters and return the node page).
Traces: datazone-lineage-graph-query-upstream-of-run-output#task#7.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-lineage-event-read-and-delete#task#6 (GetLineageEvent 200/200): "$headers.content-type: value_mismatch (expected 'application/json', got 'application/octet-stream')".
- #task#8 (GetLineageEvent): "status: expected 404, got 200"; "$.message: missing (expected \"The given Lineage Event doesn't exist. Try creating Lineage Event before accessing it.\", got None)"; "$: poll: error code None not in ['ResourceNotFoundException'] after 37 attempt(s)"; body still the OpenLineage document; content-type octet-stream.
- datazone-lineage-graph-query-upstream-of-run-output#task#6 (QueryGraph 200/200): expected node {'downstreamLineageNodeIds': [], 'typeRevision': '5', ...} vs actual {'downstreamLineageNodeIds': ['0mxg2r9jh00005'], 'typeRevision': '1', 'updatedAt': ..., 'updatedBy': ...}.
- #task#7 (QueryGraph): "status: expected 200, got 400"; "$.items: missing (expected [ {job node...}, {dataset node...} ], got None)".
Model: GetLineageEvent output member event is @httpPayload blob; op declares ResourceNotFoundException 404.

## Steps to Reproduce
1. POST a lineage event, then GET /v2/domains/{id}/lineage/events/{eventId} — Content-Type is application/octet-stream instead of application/json.
2. DELETE the event and GET it again (poll) — 200 with the document instead of 404 ResourceNotFoundException with the recorded message.
3. Run the lineage graph query the fixture runs — one form returns nodes with reverse edges populated and typeRevision '1'; the other form is rejected 400 instead of 200.
4. Replay datazone-lineage-event-read-and-delete step task#6 and the steps in trace_ids.
