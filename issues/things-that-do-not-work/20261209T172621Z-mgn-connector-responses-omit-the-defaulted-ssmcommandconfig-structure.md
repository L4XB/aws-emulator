Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-connector-lifecycle
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-connector-lifecycle mgn-connector-list-by-id-filter mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateConnector|2xx->2xx|$.ssmCommandConfig
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-534178c34c78aade0"].ssmCommandConfig
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-ad3f290778c613540"].ssmCommandConfig
Issue-Related: 20261209T172621Z-mgn-update-and-delete-mutations-are-not-persisted.md
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# mgn connector responses omit the defaulted ssmCommandConfig structure

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnector

## Description
Every mgn response whose shape is `Connector` omits `ssmCommandConfig`. AWS always returns the structure — defaulted to both output flags false when the request did not supply one — so the member is never absent on the wire. This is ONE bundle of 3 causes; ALL THREE must be closed before this issue is submitted.

Cause 1 of 3 — CreateConnector omits ssmCommandConfig.
AWS: Smithy: CreateConnector -> output shape `Connector`, @http POST /CreateConnector code 201; `ssmCommandConfig` targets `ConnectorSsmCommandConfig`, a structure whose `s3OutputEnabled` and `cloudWatchOutputEnabled` members are BOTH @required (optional members outputS3BucketName / cloudWatchLogGroupName). Recorded behavior: a CreateConnector request that carries no ssmCommandConfig still gets a response carrying ssmCommandConfig with s3OutputEnabled false and cloudWatchOutputEnabled false — i.e. AWS materializes the defaulted structure rather than omitting the member.
Emulator: `$.ssmCommandConfig` is absent from the 201 body.
Why: both inner members are @required, so an SDK that deserializes Connector into a non-optional nested type (or a client that reads connector.ssmCommandConfig.s3OutputEnabled without a null guard, which is safe against AWS) fails on the emulator; and a client cannot observe the effective SSM output configuration of a connector it just created.
Fix: the CreateConnector handler's Connector serializer / connector state — persist and serialize a ConnectorSsmCommandConfig defaulted to false/false when the request omits it.
Traces: mgn-connector-lifecycle#task#1.

Cause 2 of 3 — ListConnectors items omit ssmCommandConfig.
AWS: Smithy: ListConnectors -> output `items` of `ConnectorsList` (element shape `Connector`), code 200; each element carries the same ssmCommandConfig structure (false/false when defaulted).
Emulator: `$.items[0].ssmCommandConfig` is absent.
Why: same as cause 1, on the path a client enumerates connectors with — the SSM output configuration is invisible for the whole inventory.
Fix: the shared Connector serializer used by ListConnectors.
Traces: mgn-connector-lifecycle#task#2.

Cause 3 of 3 — ListConnectors omits ssmCommandConfig for EVERY item of a multi-item page, not just the first.
AWS: as cause 2, applied to each element of `items`.
Emulator: both listed connectors (matched by their `arn`) are missing `ssmCommandConfig`.
Why: confirms the omission is in the per-item serializer rather than a first-element special case, so the multi-connector/filter path is affected uniformly.
Fix: the shared Connector serializer used by ListConnectors.
Traces: mgn-connector-name-and-settings-refusals#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (mgn-connector-lifecycle#task#1, CreateConnector, 201 vs 201):
  $.ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  (cluster also covers mgn-connector-list-by-id-filter#setup#1, mgn-connector-name-and-settings-refusals#task#1, #task#3, #task#9)

Cause 2 (mgn-connector-lifecycle#task#2, ListConnectors, 200 vs 200):
  $.items[0].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  (cluster also covers mgn-connector-list-by-id-filter#task#2, #task#3, mgn-connector-name-and-settings-refusals#task#10)

Cause 3 (mgn-connector-name-and-settings-refusals#task#5, ListConnectors, 200 vs 200):
  $.items[arn=".../connector/connector-ad3f290778c613540"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  $.items[arn=".../connector/connector-534178c34c78aade0"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)

The connector ids and ARNs are per-run values; the requirement is that ssmCommandConfig is always present, with both @required flags serialized and defaulted to false when the request supplied no config.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-connector-lifecycle, step task#1 — POST /CreateConnector with {"name": ..., "ssmInstanceID": "mi-..."} and NO ssmCommandConfig; the 201 body has no ssmCommandConfig member at all.
4. Same fixture, step task#2 — POST /ListConnectors: items[0] also has no ssmCommandConfig.
5. Fixture mgn-connector-name-and-settings-refusals, step task#5 — POST /ListConnectors with two connectors present: neither item carries ssmCommandConfig.
6. Re-replay every fixture#step listed in Traces/trace_ids to confirm all three causes are closed.
