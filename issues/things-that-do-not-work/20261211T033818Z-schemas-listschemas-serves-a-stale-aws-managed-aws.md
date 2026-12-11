Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-catalog-list-schemas
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-catalog-list-schemas
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|ListSchemas|2xx->2xx|$.Schemas[*]
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: ec3b50ccb79fff9b8ecf55085e4fa2bd8781c60e

# schemas ListSchemas serves a stale AWS-managed aws.events catalogue (2 causes)

> _Note: this issue was identified against the code base at commit `ec3b50ccb79fff9b8ecf55085e4fa2bd8781c60e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
Paginating ListSchemas over the service-owned `aws.events` registry returns a catalogue that does not match the one AWS publishes. Both faults below live in the seeded AWS-managed catalogue the store is primed with, and together they account for ALL 55 un-owned ListSchemas divergence clusters of fixture schemas-catalog-list-schemas (210 mismatched steps in this replay); the clusters differ only in which page of the registry they land on. Status is 200 on both sides in every cluster - the divergence is entirely in the `Schemas` list.

Cause 1 of 2: every AWS-managed schema summary carries a synthetic placeholder `LastModified` drawn from one fixed base plus a per-entry counter. Fixture schemas-catalog-list-schemas, step task#1 (and the same fault in task#2, task#3, task#4, task#5, task#6, task#10, task#14, task#21).
  AWS: Smithy: ListSchemas -> ListSchemasResponse.Schemas : list of SchemaSummary; SchemaSummary.LastModified targets __timestampIso8601 with @timestampFormat date-time, documented as "The date and time that schema was modified." The recording shows each managed entry with its own modification instant, and an entry with more versions stamped independently of its neighbours (e.g. aws.a4b@RoomStateChange, VersionCount 3, carries a different instant from the single-version aws.a4b@AWSConsoleSignInviaCloudTrail beside it). Hypothesis: AWS stamps each schema from when its newest version was published. Note the absolute instants in the recording are capture-time properties of the live registry, so the requirement is that each seeded entry carry its own published modification time, not that it equal a recorded literal.
  Emulator: every seeded entry is stamped from a single fixed base of 2019-12-01T01:00:00Z, stepped about one second per entry in catalogue order - 2019-12-01T01:00:02Z, :00:03Z, :00:05Z for consecutive aws.a4b entries, running up to 2019-12-01T01:27:22Z at the far end of the catalogue - so the whole AWS-managed registry is one monotone artificial sequence and `LastModified` encodes nothing but the entry's index in the seed table.
  Why: a client that sorts or filters the managed catalogue by LastModified, caches on it, or decides whether a cached code binding is stale gets an ordering derived from the emulator's seed order rather than from publication, and every managed schema looks seven years old.
  Fix: the managed-catalogue renderer that builds each SchemaSummary when the store is seeded (the `aws_managed_schemas` seed in services/service-com-amazonaws-schemas-schemas/src/state.rs, over the inventory in src/state/aws_managed_catalog.rs) must carry a per-entry modification time with the inventory row instead of synthesising base + index.
  Traces: schemas-catalog-list-schemas#task#1 (representative), #task#2, #task#3, #task#4, #task#5, #task#6, #task#10, #task#14.

Cause 2 of 2: the seeded inventory omits schemas the aws.events registry publishes, so pages come back short and every later entry shifts. Fixture schemas-catalog-list-schemas, step task#9 (aws.agent-registry), same fault at task#16 (aws.aoss) and task#6 (aws.acm).
  AWS: recorded behavior only (the inventory of the discoverable `aws.events` registry is published data, not modelled). ListSchemas over RegistryName `aws.events` returns, per event source, the CloudTrail-delivered family plus that source's own event types, ordered by SchemaName. The recording lists sources the emulator has no rows for at all - aws.agent-registry (AWSAPICallviaCloudTrail, AWSConsoleActionviaCloudTrail, AWSConsoleSignInviaCloudTrail, AWSInsightviaCloudTrail, AWSNetworkActivityEventviaCloudTrail, AWSServiceEventviaCloudTrail, RegistryCreateFailed, RegistryCreating, RegistryDeleteFailed, RegistryDeleting, RegistryReady and further Registry* entries) and aws.aoss (the six CloudTrail-delivered entries plus OCUUtilizationApproachingMaxLimit and OCUUtilizationReachedMaxLimit) - and individual event types missing from sources it does carry, e.g. aws.acm@ACMCertificateRotated.
  Emulator: at the index where each of those entries is expected the response has no element at all (replay reports `got None`), and where only some event types of a present source are missing the remaining entries shift up one slot, so the page compares as a run of missing/extra pairs (aws.acm: expected aws.acm@ACMCertificateRotated at index 7, got aws.acm@AWSAPICallviaCloudTrail).
  Why: a client enumerating the managed registry never sees those schemas, so DescribeSchema / ExportSchema / GetCodeBinding* for them cannot be reached at all, and paginated offsets into the registry do not line up with AWS's.
  Fix: extend the seeded inventory tables (AWS_EVENT_SOURCES and AWS_SERVICE_EVENT_TYPES in services/service-com-amazonaws-schemas-schemas/src/state/aws_managed_catalog.rs) to cover the sources and per-source event types the registry publishes; no handler change is implied - ListSchemas reports whatever the seed holds.
  Traces: schemas-catalog-list-schemas#task#9 (aws.agent-registry, whole source absent), #task#16 (aws.aoss, whole source absent), #task#6 (aws.acm, single event type absent and indices shifted).

Related but NOT covering these: open issue 20261122T071708Z-schemas-aws-managed-cloudtrail-document-still-diverges-on.md owns the CONTENT of the AWS-managed CloudTrail document on DescribeSchema/ExportSchema, and 20261118T060835Z-schemas-response-payload-framing-still-diverges-from-aws.md owns GetCodeBindingSource framing. Neither touches the catalogue's membership or its LastModified stamps, which is what this issue is about.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator: 13 fixtures, 289 steps, 79 passed, 210 mismatched, score 27.3%. 58 divergence clusters, 55 of them ListSchemas on fixture schemas-catalog-list-schemas with expected_status 200 and actual_status 200 (the other 3 are already owned by open issues).

Cause 1 - schemas-catalog-list-schemas#task#1, ListSchemas, 200 -> 200:
  $.Schemas[2]: expected {'SchemaName': 'aws.a4b@AWSConsoleSignInviaCloudTrail', 'LastModified': '2026-07-08T18:16:03Z', 'VersionCount': 1, 'tags': {}}, got {'SchemaName': 'aws.a4b@AWSConsoleSignInviaCloudTrail', 'LastModified': '2019-12-01T01:00:02Z', 'VersionCount': 1, 'tags': {}}
  $.Schemas[3]: expected LastModified '2026-07-08T18:15:40Z', got '2019-12-01T01:00:03Z'
  $.Schemas[5]: expected LastModified '2026-07-08T18:16:03Z', got '2019-12-01T01:00:05Z'
  $.Schemas[7] (aws.a4b@RoomStateChange, VersionCount 3): expected LastModified '2025-07-19T02:19:20Z', got '2019-12-01T01:26:58Z'
The same shape repeats on every other page: e.g. #task#2 aws.abuse@* expected 2026-07-08T18:01:16Z..18:12:15Z, got 2019-12-01T01:00:06Z..01:00:11Z in strict one-second steps; #task#21 aws.appflow@* got 2019-12-01T01:01:36Z..01:01:41Z. SchemaName, VersionCount and tags agree throughout - only LastModified differs, and the emulator's values are consecutive.

Cause 2 - schemas-catalog-list-schemas#task#9, ListSchemas, 200 -> 200:
  $.Schemas[0..11+]: expected {'SchemaName': 'aws.agent-registry@AWSAPICallviaCloudTrail', ...} ... {'SchemaName': 'aws.agent-registry@RegistryReady', ...}, got None for every one of them (18 keys reported in the cluster key list).
schemas-catalog-list-schemas#task#16, ListSchemas, 200 -> 200:
  $.Schemas[0..7]: expected aws.aoss@AWSAPICallviaCloudTrail, @AWSConsoleActionviaCloudTrail, @AWSConsoleSignInviaCloudTrail, @AWSInsightviaCloudTrail, @AWSNetworkActivityEventviaCloudTrail, @AWSServiceEventviaCloudTrail, @OCUUtilizationApproachingMaxLimit, @OCUUtilizationReachedMaxLimit - got None for all eight.
schemas-catalog-list-schemas#task#6, ListSchemas, 200 -> 200:
  $.Schemas[7]: expected {'SchemaName': 'aws.acm@ACMCertificateRotated', 'VersionCount': 1}, got {'SchemaName': 'aws.acm@AWSAPICallviaCloudTrail', 'LastModified': '2019-12-01T01:00:24Z'} - one missing event type shifts the rest of the page, reported as 17 missing/extra keys.

No divergence cluster reports a NextToken mismatch, so pagination itself is sound; the page CONTENTS are wrong.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1); fixture schemas-catalog-list-schemas walks ListSchemas over the service-owned registry page by page.
3. Cause 1: step task#1 - GET /v1/registries/name/aws.events/schemas (the page holding aws.a4b@*). Compare each SchemaSummary.LastModified with the recorded response: the emulator returns 2019-12-01T01:00:02Z, :00:03Z, :00:05Z, :26:58Z in catalogue order where the recording has distinct per-schema instants. The same comparison fails on every page of the fixture (task#2 .. task#207).
4. Cause 2: step task#9 - the page that should hold aws.agent-registry@*; the emulator's response has no entry for any of those schema names. Step task#16 likewise for aws.aoss@*, and step task#6 drops aws.acm@ACMCertificateRotated and shifts the remainder of the aws.acm page.
5. Re-replay the fixture steps listed in this issue's Traces to confirm both the stamps and the membership of the AWS-managed catalogue.
