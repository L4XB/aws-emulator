Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-update-memory-content-length-limit
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-update-memory-content-length-limit
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|GetMemory|2xx->2xx|$.memory.systemMetadata.createdAt
Issue-Key: opensearchmemory|GetMemory|2xx->2xx|$.memory.systemMetadata.updatedAt
Issue-Key: opensearchmemory|GetMemory|2xx->2xx|$
Issue-Key: opensearchmemory|GetMemory|2xx->2xx|$.memory.content
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 712a63f19718ce40c6bdfb2aedfa44fa6c14a40b

# opensearchmemory memory reads: GetMemory systemMetadata timestamps are epoch-seconds numbers and an updated memory never serves the new content

> _Note: this issue was identified against the code base at commit `712a63f19718ce40c6bdfb2aedfa44fa6c14a40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMemory, UpdateMemory

## Description
Two net-new causes on the opensearchmemory emulator's memory read path, both seen replaying the update-memory content-length fixture. A fixer must close BOTH before submitting. Neither is owned by an open issue: 20261217T171113Z-opensearchmemory-eventtimestamp-is-serialized-as-an-epoch-seconds-number.md covers the EVENT plane's eventTimestamp member only, and 20261218T190332Z-opensearchmemory-2-net-new-causes-the-memory-plane.md covers the GetMemory not-found message and DeleteMemory, carrying no key for either step below.

Cause 1 of 2 — GetMemory serializes $.memory.systemMetadata.createdAt and .updatedAt as epoch-seconds JSON numbers instead of the modeled date-time strings (GetMemory, and every projection returning the SystemMetadata block).
AWS: Smithy: GetMemory output member `memory` targets Memory; Memory.systemMetadata is @required and targets SystemMetadata, whose createdAt and updatedAt members target Timestamp and each carry @timestampFormat("date-time"). The protocol is awsJson1_0, whose default timestamp encoding is epoch-seconds, so that explicit trait is exactly the instruction to emit a quoted RFC-3339 date-time string. SystemMetadata's doc states "ListMemories and GetMemory always return createdAt and updatedAt", so both members are always on this response and both must be strings. The instant is a per-run clock value and is not the requirement; the JSON type is.
Emulator: both members are emitted as bare JSON numbers with a fractional part (the replay saw 1797625196.405 for both).
Why: a client decoding the response against the published model expects the modeled date-time string for these members; an SDK that parses them per the model fails or silently stores a wrong instant, and nothing can round-trip the value into a system_metadata.created_at/updated_at filter or sort.
Fix: the service's awsJson1_0 response serializer for timestamp members — honour @timestampFormat("date-time") on SystemMetadata.createdAt/updatedAt instead of the protocol's epoch-seconds default. The handler and state projection already build DateTime values and are not at fault.
Traces: opensearchmemory-update-memory-content-length-limit#task#4 (the cluster also covers #task#7). Projection source: services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/state/memories.rs:100-107 (StoredMemory::system_metadata), used by memory_view at :184-195.

Cause 2 of 2 — a memory's content never changes after an update: GetMemory keeps serving the pre-update text indefinitely, because the memory plane has no update path (GetMemory read-after-update, driven by UpdateMemory).
AWS: Smithy: UpdateMemory takes spaceId/memoryId (required) plus content (MemoryUpdateContent, @length 1..16000), metadata, metadataMode and the actorId/strategyName scope, and returns the updated `memory` "in the same shape that GetMemory returns". The operation doc states "Updates a memory in place. Supply only the fields to change. Omitted fields keep their stored values... Shortly after an update, searches stop returning the previous content", and Memory.systemMetadata's doc states updatedAt equals createdAt only "for a memory that has never been updated". Recorded behavior: after an UpdateMemory that replaces `content` (here with a value at the modeled 16,000-character bound), a GetMemory of the same memoryId answers 200 with $.memory.content equal to the NEW text and an updatedAt later than createdAt, within the fixture's settling window.
Emulator: the read-after-update never converges — the fixture's GetMemory poll runs for its full 180 s cap and the diverging response keys are $.memory.content together with $.memory.systemMetadata.createdAt/updatedAt, i.e. the memory keeps serving its pre-update content and its unchanged timestamps for as long as the client waits. The update is never applied because services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/update_memory.rs:207 is still the generated scaffold returning crate::scaffolded::Scaffolded::not_implemented("UpdateMemory") (the file still carries the SCAFFOLDED marker at line 4), so no write ever reaches the space's memory store — only UpdateMemory's modeled input constraints, refused before the handler, behave.
Why: a client that edits a memory and reads it back is served stale text forever, with no error anywhere to indicate the edit did not land; every consolidate/correct/redact flow that depends on replacing a memory's content silently does nothing, and a read-after-write poll never terminates.
Fix: implement the UpdateMemory handler against the space's memory store — apply `content` and the metadata REPLACE/MERGE rule to the stored record, bump updated_at, return the updated Memory projection, and drop the SCAFFOLDED marker — so the GetMemory read path (which is otherwise correct) serves the new content.
Traces: opensearchmemory-update-memory-content-length-limit#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health answered 200).

Cause 1 — fixture opensearchmemory-update-memory-content-length-limit, step task#4, operation GetMemory, verdict mismatch, status 200 -> 200 (cluster affected_count=2: #task#4 and #task#7):
  $.memory.systemMetadata.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797625196.405)
  $.memory.systemMetadata.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797625196.405)
  Required wire type: quoted RFC-3339 date-time string. Actual: JSON number (epoch seconds, fractional). The literal 1797625196.405 is this run's clock and is not part of the requirement.

Cause 2 — fixture opensearchmemory-update-memory-content-length-limit, step task#9, operation GetMemory, verdict mismatch, status 200 -> 200:
  $: poll capped at 180s — the expected body is the memory whose $.memory.content is the text UpdateMemory supplied (the long replacement string repeated to the modeled 16,000-character bound); the emulator never served it.
  Diverging keys for the cluster: $, $.memory.content, $.memory.systemMetadata.createdAt, $.memory.systemMetadata.updatedAt — i.e. the content is still the pre-update text and the timestamps are unchanged.
  Code: services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/update_memory.rs:4 still carries the '//! SCAFFOLDED, NOT IMPLEMENTED' marker and :190-208 returns Scaffolded::not_implemented("UpdateMemory"), so no update is ever written. The specific sentence used as the replacement content is this fixture's value, not a requirement.

## Steps to Reproduce
1. CreateSpace with a declared memory strategy and poll GetSpace until status is ACTIVE.
2. CreateMemory(spaceId, name=<the declared strategy>, actorId=<actor>, sessionId=<session>, content=<initial text>).
3. GetMemory(spaceId, memoryId) — Cause 1: $.memory.systemMetadata.createdAt and .updatedAt are JSON numbers such as 1797625196.405 instead of quoted RFC-3339 date-time strings.
4. UpdateMemory(spaceId, memoryId, content=<a replacement text, up to the modeled 16,000-character bound>) — the call is answered by the scaffold instead of applying the edit.
5. Poll GetMemory(spaceId, memoryId) — Cause 2: $.memory.content stays the step-2 text and the systemMetadata timestamps never move, for the full 180 s the fixture waits, instead of returning the replacement content with updatedAt > createdAt.
