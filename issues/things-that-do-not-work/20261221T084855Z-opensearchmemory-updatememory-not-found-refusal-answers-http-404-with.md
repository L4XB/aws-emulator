Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-space-and-record-input-bounds
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-space-and-record-input-bounds
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|UpdateMemory|4xx->4xx|$.message
Issue-Key: opensearchmemory|UpdateMemory|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: eec6ab44b047a72d79dbe590549bf33d67891221

# UpdateMemory not-found refusal answers HTTP 404 with an emulator-authored message instead of the recorded 400

> _Note: this issue was identified against the code base at commit `eec6ab44b047a72d79dbe590549bf33d67891221`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMemory

## Description
ONE net-new cause in the opensearchmemory emulator (service token `opensearchmemory`). It is not covered by any open issue: 20261220T051957Z-opensearchmemory-validation-messages-render-per-member-instead-of-the.md raises the identical fault for DeleteMemory only (its Cause 4, replay key opensearchmemory-space-and-record-input-bounds#task#9) and carries no replay key for UpdateMemory; 20261220T051957Z-osm-memory-plane-not-found-refusals-answer-http-404.md covers the `osm`-token memory plane's GetMemory/DeleteMemory steps; and 20261217T171113Z-opensearchmemory-not-found-and-conflict-refusals-answer-the-modeled.md covers the SPACE plane (GetSpace/DeleteSpace/CreateSpace). None of them exercises UpdateMemory, so a fixer closing those three would leave this refusal unchanged.

Cause 1 of 1 — UpdateMemory's memory-not-found refusal answers the modeled httpError status with a generic, id-free sentence where the recorded awsJson1_0 refusal is HTTP 400 carrying both ids (UpdateMemory, and any memory-plane update for a memoryId that does not exist in the named space).

AWS: Smithy: UpdateMemoryInput.spaceId is @required (SpaceId, @length 1..64, @pattern ^sp-[a-f0-9]{12}$) and UpdateMemoryInput.memoryId is @required (MemoryId, @length 1..128); UpdateMemory models ResourceNotFoundException (errorKind client, httpError 404) and ValidationException (errorKind client, httpError 400). Recorded behavior: for a memoryId that is absent from the space, the service answers HTTP status 400 with message "No memory record <memoryId> in <spaceId>". Fixed text: "No memory record " and " in "; the only variable parts are the request's memoryId and its spaceId, interpolated verbatim. Hypothesis: as with the other awsJson1_0 refusals in this corpus, the service renders this not-found class at 400 rather than at the shape's modeled httpError.

Emulator: HTTP 404 with message "No memory record with the requested id exists in the space." — the status is the modeled ResourceNotFoundException httpError instead of the recorded 400, and neither the memoryId nor the spaceId is interpolated into the message at all.

Why: a client that branches on the HTTP status class sees 404 where the recorded service answers 400, so classification and retry logic keyed on the status takes the wrong branch (and an SDK mapping 404 to ResourceNotFoundException surfaces a different modeled error than the one the service returns). Because the message names no ids, a caller updating many records in a loop cannot tell from the refusal WHICH memoryId or space was unknown, so it cannot repair the request from the error text.

Fix: the UpdateMemory handler's not-found path and the shared memory-not-found refusal builder in the service's memory state module — it must carry the request's memoryId and spaceId into the message and answer with the status the corpus records for this refusal class. This is the same builder DeleteMemory's not-found path uses, so a fix routed only through DeleteMemory's handler will not change UpdateMemory.

Traces: opensearchmemory-space-and-record-input-bounds#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health answered 200 and the data listener accepts; 138 steps, 83 passed, 54 mismatched, score 60.1%).

Cause 1 — fixture opensearchmemory-space-and-record-input-bounds, step task#7, operation UpdateMemory, verdict mismatch, status 400 -> 404, affected_count 1:
  status: expected 400, got 404
  $.message: value_mismatch
    expected: 'No memory record <memoryId> in <spaceId>'  (this run: 'No memory record mem-absent in sp-000000000001')
    actual:   'No memory record with the requested id exists in the space.'

Fixed text of the required message: "No memory record " + <memoryId> + " in " + <spaceId>. 'mem-absent' and 'sp-000000000001' are this run's request values filling that template and are not part of the requirement.

The divergence cluster carried stub_path="" and owned_by=[] — i.e. no unimplemented operation blocks it and no open issue carries its replay key. The adjacent DeleteMemory cluster at step task#9 of the SAME fixture reports the identical status/message fault and IS owned (by 20261220T051957Z-opensearchmemory-validation-messages-render-per-member-instead-of-the.md), which confirms the refusal builder is shared and that UpdateMemory's path was never keyed.

## Steps to Reproduce
1. CreateSpace with a memory strategy and poll GetSpace until the space is ACTIVE (space id of the form sp-<12 hex>).
2. Call UpdateMemory(spaceId=<that space>, memoryId='mem-absent', content=<any valid content>) — a memoryId that was never created in that space.
3. Observe the refusal: the emulator answers HTTP 404 with message 'No memory record with the requested id exists in the space.'
4. Expected per the recording: HTTP 400 with message 'No memory record mem-absent in sp-000000000001' — i.e. 'No memory record <memoryId> in <spaceId>' with the request's ids interpolated.
