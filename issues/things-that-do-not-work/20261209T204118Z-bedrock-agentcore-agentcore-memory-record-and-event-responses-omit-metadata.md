Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-memory-records-batch-created-and-read-back
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-memory-records-batch-created-and-read-back memory-sessions-listed-and-records-retrieved
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetMemoryRecord|2xx->2xx|$.memoryRecord.createdAt
Issue-Key: bedrock-agentcore|GetMemoryRecord|2xx->2xx|$.memoryRecord.metadata
Issue-Key: bedrock-agentcore|ListMemoryRecords|2xx->2xx|$.memoryRecordSummaries[*]
Issue-Key: bedrock-agentcore|ListMemoryRecords|2xx->2xx|$.memoryRecordSummaries[*].createdAt
Issue-Key: bedrock-agentcore|ListMemoryRecords|2xx->2xx|$.memoryRecordSummaries[*].metadata
Issue-Key: bedrock-agentcore|RetrieveMemoryRecords|2xx->2xx|$.memoryRecordSummaries[*].createdAt
Issue-Key: bedrock-agentcore|RetrieveMemoryRecords|2xx->2xx|$.memoryRecordSummaries[*].metadata
Issue-Key: bedrock-agentcore|RetrieveMemoryRecords|2xx->2xx|$.searchType
Issue-Key: bedrock-agentcore|CreateEvent|2xx->2xx|$.event.eventId
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# AgentCore memory record and event responses omit metadata, mis-order listings and mis-shape ids (6 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMemoryRecord

## Description
6 causes in the bedrock-agentcore memory data plane. All six are response-shaping defects on reads/writes whose status already matches: the system metadata map is never emitted, the record listing is ordered the wrong way, the resolved search type is dropped, epoch-second timestamps carry more precision than AWS emits, and CreateEvent's eventId does not have AWS's shape. Each cause needs its own fix point.

Shared AWS facts: Smithy MemoryRecord / MemoryRecordSummary expose an optional `metadata` member of type MemoryRecordMetadataMap (@length 1..20); `createdAt` and `timestamp` target the prelude shape smithy.api#Timestamp with no @timestampFormat, so restJson1 serializes them as epoch-seconds numbers. The recording shows AWS always populating metadata for a BASE record with the four service keys x-amz-agentcore-memory-recordType {stringValue: 'BASE'}, x-amz-agentcore-memory-strategyType {stringValue: 'NONE'}, x-amz-agentcore-memory-createdAt {dateTimeValue}, x-amz-agentcore-memory-updatedAt {dateTimeValue} — the key names and the record/strategy-type values are fixed text, the two dateTimeValues come from the record's state. The recording also shows epoch-seconds timestamps at no more than millisecond precision (three fractional digits); the already-filed 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md states the same rule for bedrock-agentcore-control and does not cover these data-plane keys.

Cause 1 of 6: GetMemoryRecord.
AWS: MemoryRecord carries the metadata map described above; createdAt is epoch seconds at millisecond precision.
Emulator: 200 with $.memoryRecord.metadata absent entirely and $.memoryRecord.createdAt a 7-fractional-digit epoch float.
Why: a client that reads record provenance (what kind of record this is, which strategy produced it, when it was last updated) from metadata sees nothing; a client that round-trips or compares the timestamp sees a value AWS never emits.
Fix: the memory-record projection used by the GetMemoryRecord response serializer (populate the service metadata map) plus the epoch-seconds timestamp encoder it shares.
Traces: bedrock-agentcore-memory-records-batch-created-and-read-back#task#4.

Cause 2 of 6: ListMemoryRecords returns summaries in the wrong order and without metadata.
AWS: the recorded page lists the records in creation order — summary[0] is the FIRST record written (memoryRecordId ...-000000000001, content 'The preferred meeting day is Tuesday.') and summary[1] the second; each summary carries the metadata map and no memoryStrategyId (recorded behavior only: the model marks MemoryRecordSummary.memoryStrategyId required, but the recorded summaries omit it).
Emulator: 200 with the two summaries in reverse order (summary[0] is ...-000000000002), no metadata on either, and an added memoryStrategyId: 'CUSTOM'.
Why: paging order is part of a listing's contract — a client that takes summaries[0] as the oldest record, or that pages with maxResults, reads the wrong record; and the extra member plus missing metadata make the summary structurally different from AWS's.
Fix: the ListMemoryRecords handler's ordering (sort ascending by record creation/record id) and the shared summary projection.
Traces: bedrock-agentcore-memory-records-batch-created-and-read-back#task#5.

Cause 3 of 6: ListMemoryRecords summaries omit metadata and carry over-precise createdAt.
AWS: as the shared facts above.
Emulator: 200 with $.memoryRecordSummaries[0].metadata absent and .createdAt a 7-fractional-digit epoch float.
Fix: the shared memory-record summary projection reached through the ListMemoryRecords serializer, plus the timestamp encoder.
Traces: memory-sessions-listed-and-records-retrieved#task#9.

Cause 4 of 6: RetrieveMemoryRecords omits metadata, over-precise createdAt, and the resolved searchType.
AWS: the recorded response carries $.searchType: 'SEMANTIC' alongside memoryRecordSummaries. searchType is NOT in the modeled RetrieveMemoryRecordsOutput (recorded behavior only): AWS echoes the search type it resolved for the request, and the value is drawn from the request's searchCriteria.
Emulator: 200 with no $.searchType, no summary metadata and a microsecond-precision createdAt.
Why: a client cannot tell which retrieval mode the service actually used (semantic vs other), which changes how it should interpret relevance scores.
Fix: the RetrieveMemoryRecords handler must record and emit the resolved search type; the summary projection and timestamp encoder as above.
Traces: memory-sessions-listed-and-records-retrieved#task#10.

Cause 5 of 6: RetrieveMemoryRecords omits searchType on the second retrieval shape too.
AWS: as cause 4 — $.searchType: 'SEMANTIC' is present on this response as well.
Emulator: 200 with $.searchType absent (this cluster's only divergence), so the omission is unconditional, not a side effect of the metadata gap.
Fix: same handler as cause 4.
Traces: memory-sessions-listed-and-records-retrieved#task#11.

Cause 6 of 6: CreateEvent's eventId does not have AWS's shape.
AWS: Smithy: Event.eventId is @required with @pattern ^[0-9]+#[a-fA-F0-9]+$ — a decimal component, '#', then a hexadecimal component. The recorded AWS eventId's two components differ in width/character class from the emulator's, which is why the step's shape assertion fails (the assertion is on the shape, not on a per-run value).
Emulator: 201 with eventId of the form '<13-digit epoch millis>#<16-character zero-padded decimal counter>' (e.g. a value like 1796847784382#0000000000000001). Hypothesis: the emulator formats the second component as a fixed-width decimal counter where AWS uses a hex event sequence of a different width.
Why: clients and the service's own event pagination treat eventId as an opaque but well-formed token; an id whose components are shaped differently from AWS's breaks anything that parses or orders by it.
Fix: the CreateEvent handler's event-id generator (match AWS's component widths/character classes).
Traces: memory-sessions-listed-and-records-retrieved#task#4 (cluster also covers task#5 of that fixture).

## Evidence
Replay of simparity-wire-aws-v1:
- GetMemoryRecord 200->200: "$.memoryRecord.metadata: missing (expected {'x-amz-agentcore-memory-recordType': {'stringValue': 'BASE'}, 'x-amz-agentcore-memory-strategyType': {'stringValue': 'NONE'}, 'x-amz-agentcore-memory-createdAt': {'dateTimeValue': ...}, 'x-amz-agentcore-memory-updatedAt': {'dateTimeValue': ...}}, got None)"; "$.memoryRecord.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796847804.0184574)".
- ListMemoryRecords 200->200 (batch fixture): expected summaries[0].memoryRecordId '...-000000000001' with metadata and no memoryStrategyId; got '...-000000000002' with memoryStrategyId 'CUSTOM' and no metadata (and the reverse at index 1).
- ListMemoryRecords 200->200 (sessions fixture): "$.memoryRecordSummaries[0].metadata: missing"; ".createdAt: value_mismatch (... got 1796847784.4089718)".
- RetrieveMemoryRecords 200->200: same two, plus "$.searchType: missing (expected 'SEMANTIC', got None)"; a second cluster reports only "$.searchType: missing".
- CreateEvent 201->201: "$.event.eventId: value_mismatch (expected '<shaped-not-asserted>', got '1796847784382#0000000000000001')".

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-memory-records-batch-created-and-read-back step task#4 (GetMemoryRecord): no metadata map, createdAt has 7 fractional digits.
3. Replay the same fixture step task#5 (ListMemoryRecords): summaries come back newest-first, with memoryStrategyId added and metadata absent.
4. Replay memory-sessions-listed-and-records-retrieved steps task#9, task#10 and task#11: metadata absent, createdAt over-precise, and $.searchType never emitted by RetrieveMemoryRecords.
5. Replay memory-sessions-listed-and-records-retrieved step task#4 (CreateEvent) and inspect $.event.eventId's component shape.
