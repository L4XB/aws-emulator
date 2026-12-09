Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-mapper-segments-listed-after-mapping
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-mapper-segments-listed-after-mapping mgn-network-migration-definition-listed-with-staged-execution mgn-network-migration-execution-job-listings-before-code-generation mgn-network-migration-job-listings-of-staged-execution mgn-network-migration-code-generation-on-mapped-execution mgn-network-migration-mapper-segment-review
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->2xx|$.createdAt
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->2xx|$.targetNetwork.inspectionCidr
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->2xx|$.targetNetwork.outboundCidr
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->2xx|$.updatedAt
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->2xx|$.targetDeployment
Issue-Key: mgn|ListNetworkMigrationExecutions|2xx->2xx|$.items[*].createdAt
Issue-Key: mgn|ListNetworkMigrationExecutions|2xx->2xx|$.items[*].updatedAt
Issue-Key: mgn|StartNetworkMigrationMapping|2xx->2xx|status
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].createdAt
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].endedAt
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].progress
Issue-Key: mgn|ListNetworkMigrationMappings|2xx->2xx|$.items[*].statusDetails
Issue-Key: mgn|ListNetworkMigrationExecutions|2xx->2xx|$.items[*].activity
Issue-Key: mgn|ListNetworkMigrationExecutions|2xx->2xx|$.items[*].stage
Issue-Key: mgn|ListNetworkMigrationExecutions|2xx->2xx|$.items[*].status
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# mgn network migration definition, execution and mapping responses diverge in fields, status and timestamp shape

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkMigrationDefinition

## Description
The mgn network-migration surface diverges on four fronts: requested TargetNetwork CIDRs are dropped, an optional enum is invented when the request omitted it, every `smithy.api#Timestamp` member is serialized in a shape the recording does not accept, StartNetworkMigrationMapping answers the wrong success status, mapping summaries omit their progress detail, and an execution never advances past the MAPPING stage. This is ONE bundle of 6 causes; ALL SIX must be closed before this issue is submitted.

Cause 1 of 6 — CreateNetworkMigrationDefinition drops targetNetwork.outboundCidr and targetNetwork.inspectionCidr, and emits createdAt/updatedAt in the wrong shape.
AWS: Smithy: CreateNetworkMigrationDefinition -> output shape `NetworkMigrationDefinition`, @http POST /network-migration/CreateNetworkMigrationDefinition code 201; `targetNetwork` targets `TargetNetwork` whose members are topology (@required), inboundCidr, outboundCidr and inspectionCidr (each targets `Cidr`, @length 9..18 with the dotted-quad/prefix @pattern). The response echoes the targetNetwork that was submitted, so a request carrying outboundCidr and inspectionCidr gets them back. `createdAt`/`updatedAt` target smithy.api#Timestamp.
Emulator: `$.targetNetwork.outboundCidr` and `$.targetNetwork.inspectionCidr` are absent even though the request supplied them, and `$.createdAt`/`$.updatedAt` are emitted as a bare fractional epoch-seconds number (e.g. 1796836688.6612399) which fails the recording's shape assertion. Hypothesis: AWS serializes these Timestamp members as ISO-8601 date-time strings; the recording asserts only the shape of the value, and the emulator's fractional epoch number does not match it (the model declares smithy.api#Timestamp with no @timestampFormat, so this is recorded behavior rather than a modeled rule).
Why: a client that submits an outbound/inspection CIDR plan and reads it back to confirm what the service accepted sees two of its three CIDRs vanish, and any client parsing createdAt/updatedAt as a date-time string fails on a number.
Fix: the CreateNetworkMigrationDefinition handler (persist and echo the full TargetNetwork) and the shared Timestamp serializer for the network-migration shapes.
Traces: mgn-mapper-segments-listed-after-mapping#task#3.

Cause 2 of 6 — CreateNetworkMigrationDefinition invents targetDeployment and emits createdAt/updatedAt in the wrong shape.
AWS: Smithy: `NetworkMigrationDefinition.targetDeployment` targets `TargetDeployment` (values SINGLE_ACCOUNT, MULTI_ACCOUNT) and is OPTIONAL on both input and output. Recorded behavior: when the request omits targetDeployment, the 201 response omits it too — AWS does not substitute a value.
Emulator: `$.targetDeployment` is present with 'SINGLE_ACCOUNT' although the request did not ask for it, plus the same createdAt/updatedAt shape fault as cause 1.
Why: a client cannot distinguish "no target deployment chosen" from "single-account chosen", so it renders or re-submits a deployment mode the operator never selected.
Fix: the CreateNetworkMigrationDefinition handler's definition state — leave an unsupplied optional enum unset instead of defaulting it.
Traces: mgn-network-migration-definition-listed-with-staged-execution#task#3.

Cause 3 of 6 — ListNetworkMigrationExecutions items emit createdAt/updatedAt in the wrong shape.
AWS: Smithy: ListNetworkMigrationExecutions -> output `items` of `NetworkMigrationExecutionsList` (element shape `NetworkMigrationExecution`), @http POST /network-migration/ListNetworkMigrationExecutions code 200; `createdAt`/`updatedAt` target smithy.api#Timestamp and are serialized in the recorded responses in a shape a bare fractional epoch-seconds number does not satisfy (see cause 1).
Emulator: `$.items[0].createdAt` and `$.items[0].updatedAt` are fractional epoch-seconds numbers.
Why: the same date-time parse failure, on the listing a client polls executions with.
Fix: the shared Timestamp serializer used by the network-migration listings.
Traces: mgn-mapper-segments-listed-after-mapping#task#4.

Cause 4 of 6 — StartNetworkMigrationMapping answers 202 where the recording requires 201.
AWS: Smithy declares StartNetworkMigrationMapping with @http POST /network-migration/StartNetworkMigrationMapping code 202, but the RECORDED AWS response status for this operation is 201 (recorded behavior only; where the model and the recording disagree the wire recording is the requirement).
Emulator: answers 202.
Why: a client that branches on the exact 2xx status — or a contract test asserting it — sees a different success code than AWS returns for the same call.
Fix: the StartNetworkMigrationMapping handler's success status code.
Traces: mgn-mapper-segments-listed-after-mapping#task#6.

Cause 5 of 6 — ListNetworkMigrationMappings items omit statusDetails and progress, and emit createdAt/endedAt in the wrong shape.
AWS: Smithy: ListNetworkMigrationMappings -> output `items` of `NetworkMigrationMappingsList` (@length 0..100), @http POST /network-migration/ListNetworkMigrationMappings code 200. Recorded behavior: each mapping summary carries `statusDetails` (serialized as the string '[]' when there are no details) and a `progress` structure with totalStepCount and a per-step list of {name, status, totalSegmentCount, runningSegmentCount, succeededSegmentCount, failedSegmentCount} — in the recording the five steps Preparing, Translating, Linking Segments, Validating and Saving, each SUCCEEDED, with the Translating step carrying the segment counts.
Emulator: `$.items[0].statusDetails` and `$.items[0].progress` are absent, and `$.items[0].createdAt`/`$.items[0].endedAt` are fractional epoch-seconds numbers.
Why: the mapping progress view is the only way a client learns which mapping step a job reached and how many segments translated; with `progress` absent a client cannot report or gate on mapping progress at all.
Fix: the ListNetworkMigrationMappings handler — populate statusDetails and the progress/step structure from mapping job state, and fix the Timestamp serialization.
Traces: mgn-mapper-segments-listed-after-mapping#task#7.

Cause 6 of 6 — a code-generated execution never advances: ListNetworkMigrationExecutions reports STARTED/MAPPING instead of SUCCEEDED/CODE_GENERATION.
AWS: Smithy: `NetworkMigrationExecution` carries `status` (`ExecutionStatus`), `stage` (`ExecutionStage`) and `activity` (`ExecutionStageActivity`). Recorded behavior: after code generation is started and completes on a mapped execution, the listed execution reports status SUCCEEDED with stage CODE_GENERATION and activity CODE_GENERATION.
Emulator: `$.items[0].status` = 'STARTED', `$.items[0].stage` = 'MAPPING', `$.items[0].activity` = 'MAPPING' — the execution is stuck at the mapping stage — and createdAt/updatedAt are fractional epoch-seconds numbers.
Why: a client that polls the execution to learn when code generation finished never observes a terminal state and never advances its workflow.
Fix: the network-migration execution state machine — the code-generation operation must advance the stored execution's stage/activity to CODE_GENERATION and its status to SUCCEEDED on completion.
Traces: mgn-network-migration-code-generation-on-mapped-execution#task#14.

Related open issues that do NOT cover these: the ListNetworkMigration* scaffold-stub issues (20261209T094515Z-mgn-listnetworkmigrationcodegenerations-stub.md and siblings) cover unimplemented operations, not these live response divergences.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (mgn-mapper-segments-listed-after-mapping#task#3, CreateNetworkMigrationDefinition, 201 vs 201):
  $.targetNetwork.outboundCidr: missing (expected '100.64.2.0/24', got None)
  $.targetNetwork.inspectionCidr: missing (expected '100.64.1.0/24', got None)
  $.createdAt: value_mismatch (expected the recorded timestamp shape, got 1796836688.6612399)
  $.updatedAt: value_mismatch (expected the recorded timestamp shape, got 1796836688.6612399)

Cause 2 (mgn-network-migration-definition-listed-with-staged-execution#task#3, CreateNetworkMigrationDefinition, 201 vs 201):
  $.targetDeployment: type_mismatch (expected absent, got 'SINGLE_ACCOUNT')
  $.createdAt / $.updatedAt: value_mismatch (expected the recorded timestamp shape, got 1796836509.3222573)
  (cluster also covers mgn-network-migration-execution-job-listings-before-code-generation#setup#3)

Cause 3 (mgn-mapper-segments-listed-after-mapping#task#4, ListNetworkMigrationExecutions, 200 vs 200):
  $.items[0].createdAt / $.items[0].updatedAt: value_mismatch (expected the recorded timestamp shape, got 1796836688.6612399)
  (cluster also covers mgn-network-migration-definition-listed-with-staged-execution#task#6, mgn-network-migration-execution-job-listings-before-code-generation#setup#4, mgn-network-migration-job-listings-of-staged-execution#task#4)

Cause 4 (mgn-mapper-segments-listed-after-mapping#task#6, StartNetworkMigrationMapping): status expected 201, got 202
  (cluster also covers mgn-network-migration-code-generation-on-mapped-execution#task#10, mgn-network-migration-mapper-segment-review#setup#5)

Cause 5 (mgn-mapper-segments-listed-after-mapping#task#7, ListNetworkMigrationMappings, 200 vs 200):
  $.items[0].statusDetails: missing (expected '[]', got None)
  $.items[0].progress: missing (expected {'totalStepCount': 5, 'steps': [{'name': 'Preparing', 'status': 'SUCCEEDED', ...}, {'name': 'Translating', 'status': 'SUCCEEDED', 'totalSegmentCount': 1, 'runningSegmentCount': 0, 'succeededSegmentCount': 1, 'failedSegmentCount': 0}, {'name': 'Linking Segments', 'status': 'SUCCEEDED', ...}, {'name': 'Validating', 'status': 'SUCCEEDED', ...}, {'name': 'Saving', 'status': 'SUCCEEDED', ...}]}, got None)
  $.items[0].createdAt / $.items[0].endedAt: value_mismatch (expected the recorded timestamp shape, got 1796836688.6976976 / 1796836691.6976976)
  (cluster also covers mgn-network-migration-code-generation-on-mapped-execution#task#11, mgn-network-migration-mapper-segment-review#task#6)

Cause 6 (mgn-network-migration-code-generation-on-mapped-execution#task#14, ListNetworkMigrationExecutions, 200 vs 200):
  $.items[0].status: value_mismatch (expected 'SUCCEEDED', got 'STARTED')
  $.items[0].stage: value_mismatch (expected 'CODE_GENERATION', got 'MAPPING')
  $.items[0].activity: value_mismatch (expected 'CODE_GENERATION', got 'MAPPING')
  $.items[0].createdAt / $.items[0].updatedAt: value_mismatch (expected the recorded timestamp shape, got 1796836723.4581244 / 1796836723.5225604)

The CIDR values, ids and the epoch numbers above are per-run values from one recording; the requirements are that the submitted TargetNetwork CIDRs round-trip, an unsupplied optional enum stays unset, the Timestamp members carry the recorded date-time shape, StartNetworkMigrationMapping answers 201, mapping summaries carry statusDetails and progress, and the execution reaches SUCCEEDED/CODE_GENERATION.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-mapper-segments-listed-after-mapping, step task#3 — POST /network-migration/CreateNetworkMigrationDefinition with a targetNetwork carrying outboundCidr and inspectionCidr: both are absent from the 201 body and createdAt/updatedAt come back as fractional epoch-seconds numbers.
4. Fixture mgn-network-migration-definition-listed-with-staged-execution, step task#3 — same operation WITHOUT targetDeployment: the response invents 'SINGLE_ACCOUNT'.
5. Same fixture mgn-mapper-segments-listed-after-mapping: step task#4 (POST /network-migration/ListNetworkMigrationExecutions) shows the timestamp shape fault; step task#6 (POST /network-migration/StartNetworkMigrationMapping) answers 202 instead of 201; step task#7 (POST /network-migration/ListNetworkMigrationMappings) omits statusDetails and progress.
6. Fixture mgn-network-migration-code-generation-on-mapped-execution, step task#14 — after code generation on a mapped execution, POST /network-migration/ListNetworkMigrationExecutions reports STARTED/MAPPING instead of SUCCEEDED/CODE_GENERATION.
7. Re-replay every fixture#step listed in Traces/trace_ids to confirm all six causes are closed.
