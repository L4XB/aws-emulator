Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-mapper-segments-listed-after-mapping
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-mapper-segments-listed-after-mapping mgn-network-migration-mapper-segment-review
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].progress.steps[*]
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].progress.totalStepCount
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*]
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 4acd4656f74f3015a1f6daa67ba77d25d1e1bd76

# mgn network-migration mapper read paths return synthesized placeholder segments and a truncated job progress

> _Note: this issue was identified against the code base at commit `4acd4656f74f3015a1f6daa67ba77d25d1e1bd76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationMapperSegments

## Description
After a network-migration mapping job completes, the two read paths that expose its result (ListNetworkMigrationMappings and ListNetworkMigrationMapperSegments) serve emulator-synthesized placeholder data instead of the mapping job's real product. 2 causes, both in the network-migration mapper subsystem.

Cause 1 of 2: ListNetworkMigrationMappings reports a truncated progress breakdown for a completed mapping job (fixture mgn-mapper-segments-listed-after-mapping, step task#7).
AWS: recorded behavior only - the on-disk Smithy model's ListNetworkMigrationMappings output is NetworkMigrationMappingsList of NetworkMigrationMappingJobDetails, which models no `progress` member at all, so the model states nothing about this field and the recording is the only authority. The recording shows a completed mapping job carrying progress.totalStepCount = 5 and a progress.steps list whose entries each name a distinct phase of the mapping pipeline ('Translating', 'Linking Segments', 'Validating', ... ) with status SUCCEEDED, and where the segment-bearing steps also carry the per-step counters totalSegmentCount / runningSegmentCount / succeededSegmentCount / failedSegmentCount (the recorded 'Translating' step reports totalSegmentCount 1, runningSegmentCount 0, succeededSegmentCount 1, failedSegmentCount 0 for a one-segment job) while the non-segment steps carry those four members as null. The step count and the counter values are derived from the job being described - the counts in any one recording are that job's values, not part of the contract; the contract is that totalStepCount equals the number of entries served in steps and that every pipeline phase the job ran appears as an entry.
Emulator: serves progress.totalStepCount = 2 and only two step entries, the second of which is {"name": "Saving", "status": "SUCCEEDED"} - a phase name the recording never uses - with all four per-step segment counters absent. steps[1] through steps[3] of the recorded pipeline ('Translating', 'Linking Segments', 'Validating') are not served at all.
Why: a client polling a mapping job renders the pipeline from progress.steps and sizes its progress UI from totalStepCount. Against the emulator it sees a two-step pipeline with phase names AWS does not emit, and any client that reads succeededSegmentCount/failedSegmentCount to decide whether segments translated cleanly reads null for every step and cannot distinguish a clean run from a failed one.
Fix: the ListNetworkMigrationMappings handler and the mapping-job state it reads - the job record must retain one progress step per pipeline phase actually executed, with the segment counters populated on the segment-processing phases, and totalStepCount must be the length of that list rather than a constant.
Traces: mgn-mapper-segments-listed-after-mapping#task#7, mgn-network-migration-mapper-segment-review#task#6.

Cause 2 of 2: ListNetworkMigrationMapperSegments drops modeled segment members and invents segment names (fixture mgn-mapper-segments-listed-after-mapping, step task#8).
AWS: Smithy: ListNetworkMigrationMapperSegments.items -> NetworkMigrationMapperSegmentsList -> NetworkMigrationMapperSegment, whose members include description (SegmentDescription, @length 0-600), checksum (Checksum{encryptionAlgorithm: EncryptionAlgorithm, hash: Hash @length 32 @pattern ^[A-Za-z0-9+/=]{32}$}), outputS3Configuration (S3Configuration{s3Bucket, s3BucketOwner, s3Key}), name (SegmentName @length 1-256), logicalID, scopeTags, targetAccount (AccountID @length 12) and referencedSegments. The recording shows a mapped WORKLOAD segment carrying all of description, checksum and outputS3Configuration populated, with name and description derived from the source network construct the segment was generated from - the recorded pair is name '/dvs-edge-10.52.0.0/18' and description 'Generated using: /dvs-edge', i.e. the name is the mapped construct's name joined to its CIDR and the description is the fixed text 'Generated using: ' followed by that construct's name (the construct name and CIDR are values from the mapping input, not part of the template). outputS3Configuration names the segment-artifact bucket, its owner account and the artifact key; targetAccount is absent in the recording for a segment with no cross-account target.
Emulator: serves a segment with description, checksum and outputS3Configuration entirely absent, a synthesized name 'Workload 1' and logicalID 'Workload-1' that carry no trace of the mapped construct, and targetAccount filled in as the local account id where the recorded service sends no targetAccount at all.
Why: the segment artifact is fetched from outputS3Configuration and verified against checksum, so a client following the documented flow has no bucket/key to GET and nothing to verify against; and because name/description do not identify the source construct, the mapping result cannot be correlated back to the network it was generated from. The emulator's extra targetAccount also makes every segment look cross-account-targeted.
Fix: the StartNetworkMigrationMapping/mapper state that materializes segments plus the ListNetworkMigrationMapperSegments serializer - segments must be built from the mapped network construct (name, description), must record the artifact location and checksum written for them, and must leave targetAccount unset when no target account was requested.
Traces: mgn-mapper-segments-listed-after-mapping#task#8, mgn-network-migration-mapper-segment-review#task#7, mgn-network-migration-mapper-segment-review#task#12.

## Evidence
Cause 1 (ListNetworkMigrationMappings, HTTP 200 both sides, fixture mgn-mapper-segments-listed-after-mapping step task#7):
  $.items[0].progress.totalStepCount: expected 5, got 2
  $.items[0].progress.steps[1]: expected {'name': 'Translating', 'status': 'SUCCEEDED', 'totalSegmentCount': 1, 'runningSegmentCount': 0, 'succeededSegmentCount': 1, 'failedSegmentCount': 0}, got {'name': 'Saving', 'status': 'SUCCEEDED'}
  $.items[0].progress.steps[2]: expected {'name': 'Linking Segments', 'status': 'SUCCEEDED', counters null}, got nothing
  $.items[0].progress.steps[3]: expected {'name': 'Validating', 'status': 'SUCCEEDED', counters null}, got nothing
  Also affected: mgn-network-migration-mapper-segment-review#task#6

Cause 2 (ListNetworkMigrationMapperSegments, HTTP 200 both sides, fixture mgn-mapper-segments-listed-after-mapping step task#8):
  $.items[0] expected name '/dvs-edge-10.52.0.0/18', description 'Generated using: /dvs-edge', checksum {encryptionAlgorithm 'SHA256', hash <shaped>}, outputS3Configuration {s3Bucket <segment bucket>, s3BucketOwner <account>, s3Key <shaped>}, targetAccount absent
  $.items[0] got name 'Workload 1', logicalID 'Workload-1', no description, no checksum, no outputS3Configuration, targetAccount '000000000000'
  Also affected: mgn-network-migration-mapper-segment-review#task#7, mgn-network-migration-mapper-segment-review#task#12

No open issue carries either replay key; the replay report lists owned_by as empty for both clusters.

## Steps to Reproduce
1. Replay fixture mgn-mapper-segments-listed-after-mapping against the emulator (CreateNetworkMigrationDefinition -> start the mapping -> wait for the mapping job to reach a completed status).
2. At step task#7 call ListNetworkMigrationMappings for that networkMigrationExecutionID/networkMigrationDefinitionID and inspect items[0].progress: totalStepCount is 2 and steps contains a 'Saving' entry with no segment counters instead of the recorded five-phase pipeline.
3. At step task#8 call ListNetworkMigrationMapperSegments for the same execution/definition and inspect items[0]: description, checksum and outputS3Configuration are absent, name/logicalID are 'Workload 1'/'Workload-1', and targetAccount is populated with the local account id.
4. Cross-check with mgn-network-migration-mapper-segment-review steps task#6, task#7 and task#12, which diverge identically.
