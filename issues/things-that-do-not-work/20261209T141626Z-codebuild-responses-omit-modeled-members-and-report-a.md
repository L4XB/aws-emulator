Issue-Source: trace-sweep-divergence
Issue-Trace: build-batch-allowed-compute-type-member-length
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: build-batch-allowed-compute-type-member-length codebuild-batch-compute-types-allowed-unknown-type codebuild-report-group-s3-export-bucket-length report-group-export-encryption-key-length codebuild-start-build-artifacts-namespace-type-enum update-project-build-timeout-bounds
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|StartBuildBatch|2xx->2xx|$.buildBatch.currentPhase
Issue-Key: codebuild|StartBuildBatch|2xx->2xx|$.buildBatch.logConfig.s3Logs.encryptionDisabled
Issue-Key: codebuild|BatchGetBuildBatches|2xx->2xx|$.buildBatches[*].logConfig.s3Logs.encryptionDisabled
Issue-Key: codebuild|CreateProject|2xx->2xx|$.project.buildBatchConfig.timeoutInMins
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*].buildBatchConfig.timeoutInMins
Issue-Key: codebuild|CreateReportGroup|2xx->2xx|$.reportGroup.exportConfig.s3Destination.bucketOwner
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[*].exportConfig.s3Destination.bucketOwner
Issue-Key: codebuild|StartBuild|2xx->2xx|$.build.artifacts.encryptionDisabled
Issue-Key: codebuild|StartBuild|2xx->2xx|$.build.artifacts.location
Issue-Key: codebuild|StartBuild|2xx->2xx|$.build.artifacts.name
Issue-Key: codebuild|StartBuild|2xx->2xx|$.build.artifacts.namespaceType
Issue-Key: codebuild|StartBuild|2xx->2xx|$.build.artifacts.packaging
Issue-Key: codebuild|StartBuild|2xx->2xx|$.build.artifacts.path
Issue-Key: codebuild|StartBuild|2xx->2xx|$.build.logs.s3Logs.encryptionDisabled
Issue-Key: codebuild|BatchGetBuilds|2xx->2xx|$.builds[*].artifacts.encryptionDisabled
Issue-Key: codebuild|BatchGetBuilds|2xx->2xx|$.builds[*].artifacts.name
Issue-Key: codebuild|BatchGetBuilds|2xx->2xx|$.builds[*].artifacts.namespaceType
Issue-Key: codebuild|BatchGetBuilds|2xx->2xx|$.builds[*].artifacts.packaging
Issue-Key: codebuild|BatchGetBuilds|2xx->2xx|$.builds[*].artifacts.path
Issue-Key: codebuild|BatchGetBuilds|2xx->2xx|$.builds[*].logs.s3Logs.encryptionDisabled
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*].logsConfig.s3Logs.encryptionDisabled
Issue-Key: codebuild|UpdateProject|2xx->2xx|$.project.logsConfig.s3Logs.encryptionDisabled
Issue-Key: codebuild|UpdateProject|2xx->2xx|$.webhookDeletedStatus
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeBuild responses omit modeled members and report a build batch in the wrong phase

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuildBatch

## Description
Ten successful (200) CodeBuild responses are structurally short of AWS's: members AWS always materializes — the S3 logs/artifacts `encryptionDisabled` flag, the batch config's defaulted `timeoutInMins`, the report export's `bucketOwner`, the echoed artifact overrides, UpdateProject's `webhookDeletedStatus` — are absent, and StartBuildBatch reports the wrong initial phase. Status and error code are correct; the payload shape is not. Values quoted below are the recorded examples; the requirement is that the member be present and derived from the request/state, not the particular literal.

Cause 1 of 10 — StartBuildBatch returns the wrong initial currentPhase and omits logConfig.s3Logs.encryptionDisabled.
AWS: Smithy: StartBuildBatch output BuildBatch.currentPhase is a String and BuildBatch.logConfig -> LogsConfig.s3Logs -> S3LogsConfig.encryptionDisabled targets WrapperBoolean ("Set to true if you do not want your S3 build log output encrypted. By default S3 build logs are encrypted."). Recorded behavior: a freshly started batch is in phase SUBMITTED, and encryptionDisabled is serialized with its effective value (false when encryption is on).
Emulator: currentPhase is DOWNLOAD_BATCHSPEC immediately on StartBuildBatch, and logConfig.s3Logs.encryptionDisabled is absent.
Why: a client that waits for the batch to leave SUBMITTED, or that reads encryptionDisabled to decide whether logs are encrypted, sees a phase it never should have observed first and a null boolean it must guess at.
Fix: StartBuildBatch's handler (initial phase in the batch state machine) and the S3LogsConfig serializer.
Traces: build-batch-allowed-compute-type-member-length#task#6.

Cause 2 of 10 — BatchGetBuildBatches omits logConfig.s3Logs.encryptionDisabled.
AWS: same model member as cause 1; recorded behavior serializes the flag on every returned batch.
Emulator: $.buildBatches[0].logConfig.s3Logs.encryptionDisabled absent.
Why: as cause 1, on the read path.
Fix: the S3LogsConfig serializer shared by BatchGetBuildBatches.
Traces: build-batch-allowed-compute-type-member-length#task#7.

Cause 3 of 10 — CreateProject omits the defaulted buildBatchConfig.timeoutInMins.
AWS: Smithy: ProjectBuildBatchConfig.timeoutInMins targets WrapperInt ("the maximum amount of time, in minutes, that the batch build must be completed in"); the model states no default, so the default is recorded behavior only — when the request supplies no timeoutInMins AWS stores and returns the service default (recorded as 2160 minutes).
Emulator: $.project.buildBatchConfig.timeoutInMins absent.
Why: a client reading back the batch timeout gets null and cannot tell the effective limit, which it would otherwise use for its own wait/deadline logic.
Fix: CreateProject's state — apply the batch-timeout default when buildBatchConfig is supplied without timeoutInMins.
Traces: codebuild-batch-compute-types-allowed-unknown-type#task#5.

Cause 4 of 10 — BatchGetProjects omits the same defaulted timeoutInMins.
AWS: as cause 3; the stored default is returned on read.
Emulator: $.projects[0].buildBatchConfig.timeoutInMins absent.
Why: as cause 3, on the read path.
Fix: the project state/serializer (the default must be persisted at create, not synthesized per response).
Traces: codebuild-batch-compute-types-allowed-unknown-type#task#6.

Cause 5 of 10 — CreateReportGroup omits exportConfig.s3Destination.bucketOwner.
AWS: Smithy: ReportExportConfig.s3Destination -> S3ReportExportConfig.bucketOwner is a String ("The Amazon Web Services account identifier of the owner of the Amazon S3 bucket"). Recorded behavior: when the request does not name a bucket owner AWS fills it with the calling account id and returns it.
Emulator: $.reportGroup.exportConfig.s3Destination.bucketOwner absent.
Why: a client that reads bucketOwner to build a cross-account bucket policy gets null and cannot construct it.
Fix: CreateReportGroup's state — default bucketOwner to the request's account and serialize it.
Traces: codebuild-report-group-s3-export-bucket-length#task#3 (cluster also covers report-group-export-encryption-key-length#task#5).

Cause 6 of 10 — BatchGetReportGroups omits the same bucketOwner.
AWS: as cause 5, on read.
Emulator: $.reportGroups[0].exportConfig.s3Destination.bucketOwner absent.
Why: as cause 5.
Fix: the S3ReportExportConfig serializer / report-group state.
Traces: codebuild-report-group-s3-export-bucket-length#task#4 (cluster also covers report-group-export-encryption-key-length#task#6).

Cause 7 of 10 — StartBuild does not echo the artifact overrides into build.artifacts and publishes a bare bucket name as the artifact location.
AWS: Smithy: StartBuild output Build.artifacts targets BuildArtifacts, whose members include location, name, namespaceType, packaging, path and encryptionDisabled; the output's artifact descriptor reflects the merged project artifacts plus artifactsOverride. Recorded behavior: name, path, packaging and namespaceType are returned as the resolved override values (the recording shows namespaceType and packaging echoed in CodeBuild's lower-case output form, e.g. namespaceType 'buildId', packaging 'zip'), encryptionDisabled is serialized, and location is the full S3 object ARN of the artifact — arn:aws:s3:::<bucket>/<path>/<namespace>/<name> — not the bucket alone.
Emulator: location is the bare bucket name, and artifacts.name, artifacts.namespaceType, artifacts.packaging, artifacts.path, artifacts.encryptionDisabled and logs.s3Logs.encryptionDisabled are all absent.
Why: a client that derives the artifact object key from build.artifacts.location (to download or verify the bundle) builds the wrong S3 reference, and one that confirms its overrides took effect sees nulls.
Fix: StartBuild's handler/serializer — merge artifactsOverride into the Build.artifacts projection and render location as the artifact's S3 ARN.
Traces: codebuild-start-build-artifacts-namespace-type-enum#task#7 (cluster also covers #task#9).

Cause 8 of 10 — BatchGetBuilds omits the same artifact members.
AWS: as cause 7, on the read path: builds[].artifacts carries name, namespaceType, packaging, path and encryptionDisabled, and logs.s3Logs.encryptionDisabled is serialized.
Emulator: all six members absent.
Why: as cause 7.
Fix: the build state/serializer shared with BatchGetBuilds (the override must be persisted on the build record).
Traces: codebuild-start-build-artifacts-namespace-type-enum#task#8 (cluster also covers #task#10).

Cause 9 of 10 — BatchGetProjects omits logsConfig.s3Logs.encryptionDisabled.
AWS: Smithy: Project.logsConfig -> LogsConfig.s3Logs -> S3LogsConfig.encryptionDisabled (WrapperBoolean); recorded behavior serializes its effective value.
Emulator: $.projects[0].logsConfig.s3Logs.encryptionDisabled absent.
Why: a client reading whether project build logs are encrypted gets null.
Fix: the S3LogsConfig serializer on the project read path.
Traces: update-project-build-timeout-bounds#task#5 (cluster also covers #task#8).

Cause 10 of 10 — UpdateProject omits logsConfig.s3Logs.encryptionDisabled and webhookDeletedStatus.
AWS: as cause 9 for the logs flag; recorded behavior also returns a webhook-deletion status member on the update response reporting that the project had no webhook to delete (recorded value 'no_webhook').
Emulator: both absent from the UpdateProject response.
Why: a client that updates a project and inspects the response to learn whether its webhook survived the update gets nothing, and the logs-encryption flag is null as in cause 9.
Fix: UpdateProject's handler/serializer.
Traces: update-project-build-timeout-bounds#task#6 (cluster also covers #task#7).

## Evidence
All ten clusters are expected_status 200 / actual_status 200 with missing or mismatched response members. Representative (cause 1): $.buildBatch.currentPhase expected 'SUBMITTED', got 'DOWNLOAD_BATCHSPEC'; $.buildBatch.logConfig.s3Logs.encryptionDisabled expected False, got None. Others: buildBatches[0].logConfig.s3Logs.encryptionDisabled missing; project/projects[0].buildBatchConfig.timeoutInMins expected 2160, got None; reportGroup(s).exportConfig.s3Destination.bucketOwner missing; build.artifacts.location expected the full 'arn:aws:s3:::<bucket>/<path>/<namespace>/bundle.zip' form, got the bare bucket name, with artifacts.name/namespaceType/packaging/path/encryptionDisabled and logs.s3Logs.encryptionDisabled missing on both StartBuild and BatchGetBuilds; projects[0].logsConfig.s3Logs.encryptionDisabled missing; UpdateProject $.project.logsConfig.s3Logs.encryptionDisabled and $.webhookDeletedStatus (expected 'no_webhook') missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. StartBuildBatch on a project with S3 logs configured (build-batch-allowed-compute-type-member-length#task#6) and read $.buildBatch.currentPhase and $.buildBatch.logConfig.s3Logs.encryptionDisabled; then BatchGetBuildBatches (#task#7).
3. CreateProject with buildBatchConfig and no timeoutInMins, then BatchGetProjects (codebuild-batch-compute-types-allowed-unknown-type#task#5, #task#6).
4. CreateReportGroup with an S3 exportConfig and no bucketOwner, then BatchGetReportGroups (codebuild-report-group-s3-export-bucket-length#task#3, #task#4).
5. StartBuild with artifactsOverride (name/path/packaging/namespaceType), then BatchGetBuilds (codebuild-start-build-artifacts-namespace-type-enum#task#7, #task#8).
6. UpdateProject on a project with S3 logs and no webhook, then BatchGetProjects (update-project-build-timeout-bounds#task#6, #task#5).
