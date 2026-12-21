Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-mapper-segments-listed-after-mapping
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-mapper-segments-listed-after-mapping mgn-network-migration-mapper-segment-review mgn-network-migration-code-generation-on-mapped-execution mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*]
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].progress.steps[*]
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].progress.totalStepCount
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-4165c7aa1aba903f0"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: a9eb35c57d6d02eacd3f1a1ecba90a3b5c2bdf62

# mgn list responses carry fabricated item content instead of the caller's created state

> _Note: this issue was identified against the code base at commit `a9eb35c57d6d02eacd3f1a1ecba90a3b5c2bdf62`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationMapperSegments

## Description
Three independent fidelity defects where an mgn list operation answers the right HTTP status but serves item bodies that do not reflect what the caller created: the mapper-segment items are generated from canned content and a default artifact bucket, the mapping-job progress is a canned pipeline, and a listed remote source action loses its configured timeout. 3 causes.

Cause 1 of 3: ListNetworkMigrationMapperSegments returns segments whose name, description and artifact bucket are invented rather than derived from the mapping input and the execution's output S3 configuration (fixture mgn-mapper-segments-listed-after-mapping, step task#8).
AWS: Smithy: ListNetworkMigrationMapperSegments (POST /network-migration/ListNetworkMigrationMapperSegments, 200) returns items -> NetworkMigrationMapperSegmentsList -> NetworkMigrationMapperSegment, whose members include name (SegmentName, @length 1-256, @pattern ^[^\s\x00]( *[^\s\x00])*$, 'The name of the segment'), description (SegmentDescription, @length 0-600), logicalID (LogicalID, @pattern ^[a-zA-Z][a-zA-Z0-9-]*$), and outputS3Configuration (S3Configuration with s3Bucket/s3BucketOwner/s3Key, 'The S3 location where segment artifacts are stored'). The model does not state how those values are produced, so recorded behavior only: the recording shows each segment named '<sourceNetworkConstructName>-<segmentCidr>' with description 'Generated using: <sourceNetworkConstructName>' - the fixed text being 'Generated using: ' - where the construct name comes from the network-migration mapping input the execution was started with, and shows outputS3Configuration.s3Bucket equal to the output bucket configured for that execution (one recorded run's values are '/dvs-edge-10.52.0.0/18', 'Generated using: /dvs-edge' and the probe's own bucket; those literals are the slots filled, not the requirement).
Emulator: serves a segment unrelated to the request's mapping input - name 'vsphere-export-10.96.0.0/24', description 'Generated using: vsphere-export', a different segmentID and logicalID - and places outputS3Configuration.s3Bucket at a synthesized default of the form 'mgn-network-migration-segments-<accountId>-<region>' instead of the caller's configured output bucket, with s3Key derived under that default bucket. Hypothesis: the mapper-segment state is seeded from a fixed sample segment and the output location is recomputed from account/region rather than read from the execution's output S3 configuration.
Why: the mapper segments are the product of the mapping step; a client reads them to review what will be migrated and then fetches each segment's JSON artifact from outputS3Configuration. With fabricated names/descriptions the review shows network constructs the caller never mapped, and with a defaulted bucket every artifact fetch targets a bucket the caller does not own or did not configure, so the artifact read fails or reads the wrong data.
Fix: the ListNetworkMigrationMapperSegments handler and the network-migration mapper state - segments must be materialized from the mapping input recorded for the execution (name/description/logicalID derived from the mapped source construct), and outputS3Configuration must be taken from the execution's configured output S3 location rather than synthesized.
Traces: mgn-mapper-segments-listed-after-mapping#task#8, mgn-network-migration-mapper-segment-review#task#7, mgn-network-migration-mapper-segment-review#task#12.

Cause 2 of 3: ListNetworkMigrationMappings reports a canned five-step progress pipeline instead of the steps the mapping job actually ran (fixture mgn-network-migration-code-generation-on-mapped-execution, step task#11).
AWS: Smithy: ListNetworkMigrationMappings (POST /network-migration/ListNetworkMigrationMappings, 200) returns items -> NetworkMigrationMappingsList -> NetworkMigrationMappingJobDetails; the on-disk model declares no 'progress' member for that shape, so recorded behavior only: the recorded service returns progress.totalStepCount equal to the number of steps it reports and a progress.steps list of exactly those steps, each with name and status and with the per-segment counters (totalSegmentCount, runningSegmentCount, succeededSegmentCount, failedSegmentCount) absent when the step tracks no segments. For the recorded mapping job that is 2 steps, the last of which is named 'Saving' with status 'SUCCEEDED'.
Emulator: reports progress.totalStepCount 5 and a steps list containing extra entries 'Translating', 'Linking Segments' and 'Validating' (all 'SUCCEEDED'), emits zero-valued totalSegmentCount/runningSegmentCount/succeededSegmentCount/failedSegmentCount on steps where the recording omits them, and never emits the 'Saving' step the recording ends on.
Why: a client polls this list to follow a mapping job and to decide when the mapping artifacts are durable; it reads step names and totalStepCount to render progress and to detect the terminal step. Against the emulator it sees phases that never ran, a step count that does not match the job, and no 'Saving' step, so progress UIs and completion predicates keyed on the real step names never fire.
Fix: the ListNetworkMigrationMappings handler / mapping-job state - emit the job's actual step sequence and keep totalStepCount consistent with it, and leave the per-segment counters unset for steps that do not count segments instead of defaulting them to 0.
Traces: mgn-network-migration-code-generation-on-mapped-execution#task#11.

Cause 3 of 3: ListRemoteSourceActions omits timeoutSeconds for an action created with an explicit timeout (fixture mgn-remote-source-action-paging, step task#5).
AWS: Smithy: ListRemoteSourceActions (POST /ListRemoteSourceActions, 200) returns items -> RemoteSourceActionsList -> RemoteSourceAction, whose timeoutSeconds member is RemoteSourceActionTimeoutSeconds (integer, @range min 60 max 5400) documented 'The maximum time, in seconds, that the script can run on each source server'; CreateRemoteSourceAction accepts the same member with the same range. The recorded service returns, for each listed action, the timeoutSeconds supplied at creation (the recording's 1800 is that request's value, not a constant).
Emulator: serves the listed action with timeoutSeconds absent, so the configured timeout is unobservable after creation.
Why: a client that creates an action with a non-default timeout and then lists actions to confirm or re-apply configuration reads no timeout at all, and round-tripping a listed action back through an update silently drops the setting.
Fix: the remote-source-action state must persist timeoutSeconds from CreateRemoteSourceAction and the ListRemoteSourceActions serializer must emit it when set. Open issue 20261220T120818Z-mgn-remote-source-action-responses-lose-timeoutseconds-and.md describes this same loss (and 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md a related one), but the replay report lists owned_by as empty for this cluster - its replay key (the item identified by this run's action arn) is carried by no open issue - so it is filed here to keep the binding.
Traces: mgn-remote-source-action-paging#task#5.

## Evidence
Cause 1 (ListNetworkMigrationMapperSegments, HTTP 200 both sides, fixture mgn-mapper-segments-listed-after-mapping step task#8; same cluster also mgn-network-migration-mapper-segment-review#task#7 and #task#12):
  $.items[0].name: expected '/dvs-edge-10.52.0.0/18', got 'vsphere-export-10.96.0.0/24'
  $.items[0].description: expected 'Generated using: /dvs-edge', got 'Generated using: vsphere-export'
  $.items[0].outputS3Configuration.s3Bucket: expected the execution's configured output bucket ('sim2real-probe-mgn-seg-66df96c5' in this run), got the synthesized default 'mgn-network-migration-segments-000000000000-us-west-2'
  $.items[0].outputS3Configuration.s3Key / segmentID / logicalID / checksum.hash: shaped-not-asserted in the recording, but the key is rooted in the defaulted bucket
  jobID, networkMigrationExecutionID, networkMigrationDefinitionID, segmentType and checksum.encryptionAlgorithm match.

Cause 2 (ListNetworkMigrationMappings, HTTP 200 both sides, fixture mgn-network-migration-code-generation-on-mapped-execution step task#11):
  $.items[0].progress.totalStepCount: expected 2, got 5
  $.items[0].progress.steps[1]: expected {'name': 'Saving', 'status': 'SUCCEEDED'} with the segment counters absent, got {'name': 'Translating', 'status': 'SUCCEEDED', 'totalSegmentCount': 0, 'runningSegmentCount': 0, 'succeededSegmentCount': 0, 'failedSegmentCount': 0}
  $.items[0].progress.steps[2]: expected nothing, got {'name': 'Linking Segments', 'status': 'SUCCEEDED'}
  $.items[0].progress.steps[3]: expected nothing, got {'name': 'Validating', 'status': 'SUCCEEDED'}

Cause 3 (ListRemoteSourceActions, HTTP 200 both sides, fixture mgn-remote-source-action-paging step task#5):
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-4165c7aa1aba903f0"].timeoutSeconds: expected 1800 (the value passed to CreateRemoteSourceAction earlier in the same fixture), got nothing.

All three clusters are reported with empty stub_path and empty owned_by.

## Steps to Reproduce
Cause 1:
1. Replay fixture mgn-mapper-segments-listed-after-mapping through step task#8 (create a network migration definition and execution with an explicit output S3 bucket, import the network inventory, run the mapper).
2. Call ListNetworkMigrationMapperSegments with that execution's networkMigrationExecutionID and networkMigrationDefinitionID.
3. The returned segment's name/description name a source construct that was never mapped, and outputS3Configuration.s3Bucket is 'mgn-network-migration-segments-<account>-<region>' rather than the configured output bucket. Same with fixture mgn-network-migration-mapper-segment-review at steps task#7 and task#12.

Cause 2:
1. Replay fixture mgn-network-migration-code-generation-on-mapped-execution through step task#11.
2. Call ListNetworkMigrationMappings for the mapped execution.
3. items[0].progress reports totalStepCount 5 with steps 'Translating', 'Linking Segments' and 'Validating' and no 'Saving' step; the recorded job reports 2 steps ending in 'Saving'.

Cause 3:
1. Replay fixture mgn-remote-source-action-paging: at step task#3 CreateRemoteSourceAction with an explicit timeoutSeconds inside the modeled range 60-5400 (the fixture uses 1800).
2. At step task#5 call ListRemoteSourceActions and locate the item whose arn is the created action's arn.
3. timeoutSeconds is absent from that item.
