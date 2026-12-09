Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-wave-archive-and-delete
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-wave-archive-and-delete mgn-wave-archive-unarchive-lifecycle mgn-inventory-import-of-own-application-succeeds
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateWave|2xx->2xx|$.isArchived
Issue-Key: mgn|CreateWave|2xx->2xx|$.waveAggregatedStatus.healthStatus
Issue-Key: mgn|ArchiveWave|2xx->2xx|$.waveAggregatedStatus.healthStatus
Issue-Key: mgn|ListWaves|2xx->2xx|$.items[*].waveAggregatedStatus.healthStatus
Issue-Key: mgn|StartImport|2xx->2xx|$.importTask.tags
Issue-Key: mgn|ListImports|2xx->2xx|$.items[*].tags
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# mgn wave and import responses omit aggregated status health, isArchived handling and empty tags map

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWave

## Description
The same projection defects filed for mgn applications also affect the Wave shape and the ImportTask shape: `waveAggregatedStatus.healthStatus` is never set, `isArchived` is emitted on create where AWS omits it, and an empty tag set is dropped instead of being serialized as {}. This is ONE bundle of 5 causes; ALL FIVE must be closed before this issue is submitted.

Cause 1 of 5 — CreateWave omits waveAggregatedStatus.healthStatus and emits isArchived:false.
AWS: Smithy: CreateWave -> output shape `Wave`, @http POST /CreateWave code 201; `waveAggregatedStatus` targets `WaveAggregatedStatus`, whose `healthStatus` member targets `WaveHealthStatus`. Recorded behavior: a freshly created wave with no applications reports healthStatus = HEALTHY, and the response does NOT carry `isArchived` (`Wave.isArchived` targets smithy.api#Boolean with no @default, so an unset value is omitted).
Emulator: `$.waveAggregatedStatus.healthStatus` absent; `$.isArchived` present with value false.
Why: a client reading wave health from the create response sees none, and cannot distinguish an unreported archival flag from an explicit false.
Fix: the CreateWave handler's Wave serializer — populate WaveAggregatedStatus.healthStatus and stop serializing an unset isArchived.
Traces: mgn-wave-archive-and-delete#setup#1.

Cause 2 of 5 — ArchiveWave omits waveAggregatedStatus.healthStatus.
AWS: Smithy: ArchiveWave -> output shape `Wave`, @http POST /ArchiveWave code 200; same WaveAggregatedStatus contract, healthStatus = HEALTHY in the recording.
Emulator: `$.waveAggregatedStatus.healthStatus` absent.
Why: the archive response is the client's post-condition view of the wave and it carries no health.
Fix: WaveAggregatedStatus construction in wave state / the Wave serializer.
Traces: mgn-wave-archive-and-delete#task#2.

Cause 3 of 5 — ListWaves items omit waveAggregatedStatus.healthStatus.
AWS: Smithy: ListWaves -> output `items` of `WavesList` (element shape `Wave`); each element carries the same aggregated status, healthStatus = HEALTHY in the recording.
Emulator: `$.items[0].waveAggregatedStatus.healthStatus` absent.
Why: the list view a client enumerates waves with renders blank health for every wave.
Fix: the shared Wave serializer used by ListWaves.
Traces: mgn-wave-archive-and-delete#task#3.

Cause 4 of 5 — StartImport drops the empty tags map on the returned ImportTask.
AWS: Smithy: StartImport -> output `StartImportResponse.importTask` of shape `ImportTask`, @http POST /StartImport code 202; `tags` targets `TagsMap` (@length 0..50, @sensitive). Recorded behavior: when the request carries no tags, the returned importTask still carries `tags` as {}.
Emulator: `$.importTask.tags` absent.
Why: a client that reads importTask.tags without a null guard — safe against AWS, where the map is always present — faults.
Fix: the StartImport handler's ImportTask serializer: emit TagsMap as {} when empty.
Traces: mgn-inventory-import-of-own-application-succeeds#task#4.

Cause 5 of 5 — ListImports items drop the empty tags map.
AWS: as cause 4, applied to each element of the ListImports `items` list.
Emulator: `$.items[0].tags` absent.
Why: same as cause 4 on the enumeration path.
Fix: the shared ImportTask serializer used by ListImports.
Traces: mgn-inventory-import-of-own-application-succeeds#task#5.

Related open issue that does NOT cover these: 20261207T182741Z-mgn-s3-reopens-mgn-account-initialization-gate-again-refuses-the.md (CreateWave/StartImport refused by the initialization gate — a different fault; here both operations answer 2xx and the bodies are wrong).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (mgn-wave-archive-and-delete#setup#1, CreateWave, 201 vs 201):
  $.isArchived: type_mismatch (expected absent, got False)
  $.waveAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  (cluster also covers mgn-wave-archive-unarchive-lifecycle#task#1)

Cause 2 (mgn-wave-archive-and-delete#task#2, ArchiveWave, 200 vs 200):
  $.waveAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)

Cause 3 (mgn-wave-archive-and-delete#task#3, ListWaves, 200 vs 200):
  $.items[0].waveAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  (cluster also covers mgn-wave-archive-unarchive-lifecycle#task#2)

Cause 4 (mgn-inventory-import-of-own-application-succeeds#task#4, StartImport, 202 vs 202):
  $.importTask.tags: missing (expected {}, got None)

Cause 5 (mgn-inventory-import-of-own-application-succeeds#task#5, ListImports, 200 vs 200):
  $.items[0].tags: missing (expected {}, got None)

Wave ids, names and timestamps in the recordings are per-run values and are not part of the requirement; the required parts are the presence of waveAggregatedStatus.healthStatus, the absence of an unset isArchived, and tags serialized as {} when empty.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-wave-archive-and-delete, step setup#1 (CreateWave) — POST /CreateWave with a name and tags; the 201 body omits waveAggregatedStatus.healthStatus and carries isArchived:false.
4. POST /ArchiveWave (task#2) and POST /ListWaves (task#3) for that waveID: waveAggregatedStatus.healthStatus is still absent.
5. POST /StartImport with an s3BucketSource and no tags (mgn-inventory-import-of-own-application-succeeds#task#4), then POST /ListImports (task#5): `tags` is absent instead of {}.
6. Re-replay every fixture#step listed in Traces/trace_ids to confirm all five causes are closed.
