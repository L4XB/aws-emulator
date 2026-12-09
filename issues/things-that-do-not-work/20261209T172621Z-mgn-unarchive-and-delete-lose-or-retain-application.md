Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-unarchive-returns-to-active-listing
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-unarchive-returns-to-active-listing mgn-application-wave-associate-disassociate mgn-wave-archive-unarchive-lifecycle mgn-wave-archive-and-delete
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[*]
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.applicationAggregatedStatus
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.applicationID
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.arn
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.creationDateTime
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.description
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.isArchived
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.lastModifiedDateTime
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.name
Issue-Key: mgn|ArchiveApplication|2xx->4xx|$.tags
Issue-Key: mgn|ArchiveApplication|2xx->4xx|status
Issue-Key: mgn|ListWaves|2xx->2xx|$.items
Issue-Key: mgn|ListWaves|2xx->2xx|$.items[*]
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# mgn unarchive and delete lose or retain application and wave state in subsequent reads

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplications

## Description
The archive/unarchive/delete lifecycle does not leave mgn state in the shape the following reads expect: after an unarchive, the resource is neither listed as active nor addressable by its single-resource operations, and after a delete the resource is still listed. This is ONE bundle of 4 causes; ALL FOUR must be closed before this issue is submitted.

NOTE on relationship to already-filed stubs: the open issues 20261206T195435Z-mgn-unarchiveapplication-stub.md, 20261208T184514Z-mgn-unarchivewave-stub.md and 20261205T130200Z-mgn-deletewave-stub.md cover the unimplemented operations themselves. They do NOT cover these four causes, which are the post-condition READS (ListApplications / ArchiveApplication / ListWaves) that the replay reports as live mismatches rather than blocked steps. Implementing the stubs is necessary but the per-read assertions below are what must be confirmed green.

Cause 1 of 4 — after UnarchiveApplication, ListApplications returns an empty page where the now-active application must appear.
AWS: Smithy: ListApplications -> output `items` of `ApplicationsList`, @http POST /ListApplications code 200; UnarchiveApplication returns the application with isArchived false. Recorded behavior: once unarchived, the application appears in the default (non-archived) ListApplications page with isArchived false, its applicationID, arn, name, description, tags and an applicationAggregatedStatus of healthStatus HEALTHY / progressStatus NOT_STARTED / totalSourceServers 0, and waveID null.
Emulator: `$.items[0]` is missing — the page contains no such item at all.
Why: a client that unarchives an application and then re-lists to confirm it is back in the active inventory concludes the application no longer exists.
Fix: the UnarchiveApplication handler's application state transition (clear the archived flag in the stored record so the ListApplications archived filter admits it again).
Traces: mgn-application-unarchive-returns-to-active-listing#task#7.

Cause 2 of 4 — after UnarchiveApplication, ArchiveApplication for the same applicationID answers 404 instead of 200.
AWS: Smithy: ArchiveApplication -> output shape `Application`, @http POST /ArchiveApplication code 200, errors include ResourceNotFoundException @httpError 404 — which applies only to an applicationID that does not exist. Recorded behavior: re-archiving an unarchived application returns 200 with the full Application body (isArchived true, applicationAggregatedStatus healthStatus HEALTHY / progressStatus COMPLETED, creationDateTime, lastModifiedDateTime, tags).
Emulator: answers 404 with no Application body — the applicationID is no longer resolvable after the unarchive.
Why: the unarchive effectively destroys the record, so a client's archive/unarchive/re-archive cycle fails with a not-found on an id it legitimately holds.
Fix: the UnarchiveApplication handler's state transition (it must mutate, not drop, the stored application) and the ArchiveApplication lookup.
Traces: mgn-application-unarchive-returns-to-active-listing#task#10.

Cause 3 of 4 — after UnarchiveWave, ListWaves returns an empty page where the now-active wave must appear.
AWS: Smithy: ListWaves -> output `items` of `WavesList`, code 200. Recorded behavior: once unarchived, the wave appears in the non-archived ListWaves page with isArchived false, its waveID, arn, name, description, tags and a waveAggregatedStatus of healthStatus HEALTHY / progressStatus NOT_STARTED / totalApplications 0.
Emulator: `$.items` stays empty (the harness polled 20 times and still saw 0 items instead of 1).
Why: same as cause 1, for waves — the wave disappears from the active inventory it was just restored to.
Fix: the UnarchiveWave handler's wave state transition.
Traces: mgn-wave-archive-unarchive-lifecycle#task#9.

Cause 4 of 4 — after DeleteWave, ListWaves still returns the deleted wave.
AWS: Smithy: ListWaves -> output `items` of `WavesList`. Recorded behavior: after DeleteWave succeeds, the wave is gone from ListWaves and the page is empty.
Emulator: `$.items[0]` is an extra item — the deleted wave is still listed, with its waveID, arn, name, description, isArchived true and waveAggregatedStatus.
Why: a client that deletes a wave and re-lists to confirm sees it still there, and a subsequent create-by-name or quota计 check behaves as if the resource were still live.
Fix: the DeleteWave handler must remove the wave from wave state (and ListWaves must not serve removed records).
Traces: mgn-wave-archive-and-delete#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (mgn-application-unarchive-returns-to-active-listing#task#7, ListApplications, 200 vs 200):
  $.items[0]: missing — expected an Application with isArchived False, applicationAggregatedStatus {healthStatus 'HEALTHY', progressStatus 'NOT_STARTED', totalSourceServers 0}, tags {'tier': 'billing'} and waveID None; got None
  (cluster also covers mgn-application-unarchive-returns-to-active-listing#task#8, mgn-application-wave-associate-disassociate#task#7)

Cause 2 (mgn-application-unarchive-returns-to-active-listing#task#10, ArchiveApplication): status expected 200, got 404
  $.applicationID, $.arn, $.name, $.description, $.isArchived (expected True), $.applicationAggregatedStatus (expected healthStatus 'HEALTHY', progressStatus 'COMPLETED'), $.creationDateTime, $.lastModifiedDateTime, $.tags: all missing

Cause 3 (mgn-wave-archive-unarchive-lifecycle#task#9, ListWaves, 200 vs 200):
  $.items[0]: missing — expected a Wave with isArchived False and waveAggregatedStatus {healthStatus 'HEALTHY', progressStatus 'NOT_STARTED', totalApplications 0}; got None
  $.items: poll: 0 item(s), not 1 after 20 attempt(s)
  (cluster also covers mgn-wave-archive-unarchive-lifecycle#task#11)

Cause 4 (mgn-wave-archive-and-delete#task#8, ListWaves, 200 vs 200):
  $.items[0]: extra — expected None, got a Wave (waveID/arn/name/description/isArchived True/waveAggregatedStatus/creationDateTime/lastModifiedDateTime/tags) that DeleteWave had already removed

All ids, names, ARNs and timestamps in the recordings are per-run values and are not part of the requirement; the requirement is that an unarchived resource is listed and addressable and a deleted wave is not listed.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-application-unarchive-returns-to-active-listing, step task#7 — create an application, POST /ArchiveApplication, POST /UnarchiveApplication, then POST /ListApplications with the non-archived filter: the page is empty instead of containing the application with isArchived false.
4. In the same fixture, step task#10 — POST /ArchiveApplication with that same applicationID: 404 instead of 200 with the Application body.
5. Fixture mgn-wave-archive-unarchive-lifecycle, step task#9 — archive then unarchive a wave and POST /ListWaves: 0 items instead of 1.
6. Fixture mgn-wave-archive-and-delete, step task#8 — POST /DeleteWave then POST /ListWaves: the deleted wave is still listed.
7. Re-replay every fixture#step listed in Traces/trace_ids to confirm all four causes are closed.
