Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-wave-archive-unarchive-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-wave-archive-unarchive-lifecycle mgn-connector-lifecycle mgn-connector-list-by-id-filter mgn-application-wave-associate-disassociate
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListWaves|2xx->2xx|$.items[*].description
Issue-Key: mgn|ListWaves|2xx->2xx|$.items[*].name
Issue-Key: mgn|ArchiveWave|2xx->2xx|$.description
Issue-Key: mgn|ArchiveWave|2xx->2xx|$.name
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[*].name
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[*].ssmCommandConfig
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[*]
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[*].waveID
Issue-Related: 20261209T172621Z-mgn-application-responses-omit-aggregated-status-health-empty.md
Issue-Related: 20261209T172621Z-mgn-wave-and-import-responses-omit-aggregated-status.md
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# mgn update and delete mutations are not persisted to subsequently listed state

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWaves

## Description
Mutating mgn operations answer 2xx but do not write through to the state the following reads serve: a renamed wave and a renamed connector keep their old name and description, a deleted connector is still listed, and a disassociated application keeps its waveID. This is ONE bundle of 5 causes; ALL FIVE must be closed before this issue is submitted.

Cause 1 of 5 — after UpdateWave, ListWaves still serves the old name and description.
AWS: Smithy: UpdateWave -> output shape `Wave`; ListWaves -> output `items` of `WavesList` (element shape `Wave`). Recorded behavior: once UpdateWave has changed `name` and `description`, every subsequent ListWaves element for that waveID carries the NEW name and description.
Emulator: `$.items[0].name` and `$.items[0].description` are still the pre-update values; the harness polled 20 times and the name never changed. (`$.items[0].waveAggregatedStatus.healthStatus` is also absent here — that omission is filed separately in the wave-projection bundle.)
Why: a client that renames a wave and re-lists to confirm sees the rename silently lost, and any read-your-write workflow built on ListWaves is incorrect.
Fix: the UpdateWave handler must persist name/description into wave state rather than only reflecting them in its own response.
Traces: mgn-wave-archive-unarchive-lifecycle#task#4.

Cause 2 of 5 — after UpdateWave, ArchiveWave's own response also serves the old name and description.
AWS: Smithy: ArchiveWave -> output shape `Wave`, code 200; recorded behavior: the archive response reflects the wave's current (updated) name and description.
Emulator: `$.name` and `$.description` are the pre-update values.
Why: confirms the lost write is in state, not in the ListWaves projection — so a fix applied only to ListWaves still leaves the single-resource read wrong.
Fix: the UpdateWave handler's wave state write (the same root cause as cause 1, verified through a different read).
Traces: mgn-wave-archive-unarchive-lifecycle#task#5.

Cause 3 of 5 — after UpdateConnector, ListConnectors still serves the old connector name.
AWS: Smithy: ListConnectors -> output `items` of `ConnectorsList` (element shape `Connector`), code 200; `Connector.name` targets `ConnectorName` (@pattern ^[A-Za-z0-9_-]+$). Recorded behavior: after UpdateConnector changes the name, the listed connector carries the NEW name.
Emulator: `$.items[0].name` is still the pre-update name. (`$.items[0].ssmCommandConfig` is also absent — filed separately in the connector-projection bundle.)
Why: a client that renames a connector and re-lists sees the rename lost.
Fix: the UpdateConnector handler must persist the new name into connector state.
Traces: mgn-connector-lifecycle#task#5.

Cause 4 of 5 — after DeleteConnector, ListConnectors still returns the deleted connector.
AWS: Smithy: ListConnectors -> output `items` of `ConnectorsList`. Recorded behavior: after the connector is deleted it is absent from ListConnectors and the page is empty.
Emulator: `$.items[0]` is an extra item carrying the deleted connector's connectorID, name, ssmInstanceID, arn and tags.
Why: a client that deletes a connector and re-lists to confirm teardown sees it still present, and connector-name uniqueness checks keep tripping over a resource that should be gone.
Fix: the DeleteConnector handler must remove the record from connector state (and ListConnectors must not serve removed records).
Traces: mgn-connector-lifecycle#task#9.

Cause 5 of 5 — after DisassociateApplications, ListApplications still reports the application's waveID.
AWS: Smithy: DisassociateApplications -> @http POST /DisassociateApplications code 200; `Application.waveID` targets `WaveID` (@pattern ^wave-[0-9a-zA-Z]{17}$). Recorded behavior: once an application is disassociated from its wave, its listed `waveID` is null.
Emulator: `$.items[0].waveID` still carries the wave id; the harness polled 30 times and it never cleared. (healthStatus and empty `tags` are also absent on this item — filed separately in the application-projection bundle.)
Why: the application looks permanently bound to a wave it has left, so wave membership reported to a client is wrong and a re-association against a different wave is rejected or mis-scoped.
Fix: the DisassociateApplications handler must clear the stored application's waveID.
Traces: mgn-application-wave-associate-disassociate#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (mgn-wave-archive-unarchive-lifecycle#task#4, ListWaves, 200 vs 200):
  $.items[0].name: value_mismatch (expected 'sim2real-probe-mgn-wave-renamed-9338d3a2', got 'sim2real-probe-mgn-wave-d379be7e')
  $.items[0].description: value_mismatch (expected 'second planning wave', got 'first planning wave')
  $.items[0].waveAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[0].name: poll: not updated after 20 attempt(s)
  (cluster also covers mgn-wave-archive-unarchive-lifecycle#task#6)

Cause 2 (mgn-wave-archive-unarchive-lifecycle#task#5, ArchiveWave, 200 vs 200):
  $.name: value_mismatch (expected the renamed value, got the pre-update value)
  $.description: value_mismatch (expected 'second planning wave', got 'first planning wave')
  $.waveAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)

Cause 3 (mgn-connector-lifecycle#task#5, ListConnectors, 200 vs 200):
  $.items[0].name: value_mismatch (expected 'sim2real-probe-mgn-conn-renamed-7eb2008d', got 'sim2real-probe-mgn-conn-b5e0d033')
  $.items[0].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': True}, got None)

Cause 4 (mgn-connector-lifecycle#task#9, ListConnectors, 200 vs 200):
  $.items[0]: extra — expected None, got the deleted connector {connectorID, name, ssmInstanceID, arn, tags}
  (cluster also covers mgn-connector-list-by-id-filter#task#6)

Cause 5 (mgn-application-wave-associate-disassociate#task#9, ListApplications, 200 vs 200):
  $.items[0].waveID: type_mismatch (expected None, got 'wave-24fb44ec0d1fccca0')
  $.items[0].waveID: poll: still present after 30 attempt(s)
  $.items[0].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[0].tags: missing (expected {}, got None)

The concrete names and ids above are per-run values from one recording; the requirement is that a persisted update is visible to subsequent reads, a deleted resource is not listed, and a disassociated application reports a null waveID.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-wave-archive-unarchive-lifecycle, step task#4 — POST /CreateWave, POST /UpdateWave with a new name and description, then POST /ListWaves: the listed wave still carries the old name and description.
4. Same fixture, step task#5 — POST /ArchiveWave for that waveID: the response also carries the old name and description.
5. Fixture mgn-connector-lifecycle, step task#5 — POST /CreateConnector, POST /UpdateConnector with a new name, POST /ListConnectors: the old name is still served. Step task#9 — POST /DeleteConnector then POST /ListConnectors: the deleted connector is still listed.
6. Fixture mgn-application-wave-associate-disassociate, step task#9 — associate an application with a wave, POST /DisassociateApplications, then POST /ListApplications: waveID is still set instead of null.
7. Re-replay every fixture#step listed in Traces/trace_ids to confirm all five causes are closed.
