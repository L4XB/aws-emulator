Issue-Source: trace-sweep-divergence
Issue-Trace: codepipeline-catalog-list-action-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codepipeline-catalog-list-action-types manual-stage-rollback-to-earlier-run put-action-revision-starts-run-on-new-object-version stop-execution-abandons-pending-approval
Issue-Shape-Id: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Key: codepipeline|ListActionTypes|2xx->2xx|$.actionTypes[*]
Issue-Key: codepipeline|ListActionTypes|2xx->2xx|$.actionTypes[*].settings.entityUrlTemplate
Issue-Key: codepipeline|ListActionTypes|2xx->2xx|$.actionTypes[*].settings.executionUrlTemplate
Issue-Key: codepipeline|GetPipelineExecution|2xx->2xx|$.pipelineExecution.trigger.triggerDetail
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*].output.outputArtifacts[*].s3location.key
Issue-Key: codepipeline|ListActionExecutions|2xx->2xx|$.actionExecutionDetails[*]
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# codepipeline read paths omit modeled members and serve resolved placeholders instead of recorded values

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActionTypes

## Description
Several CodePipeline read paths answer 200 but their payloads are not the payloads AWS serves: the built-in action-type catalog is short entries and drops required members, and the execution read paths substitute emulator-local placeholder values. 5 causes.

Cause 1 of 5 - ListActionTypes returns an incomplete catalog whose entries omit required members and pre-resolve URL templates.
AWS: Smithy: ListActionTypes output actionTypes is @required (ActionTypeList of ActionType); ActionType requires id, inputArtifactDetails and outputArtifactDetails (both ArtifactDetails, whose minimumCount and maximumCount are @required, range 0..5), and may carry settings (ActionTypeSettings) and actionConfigurationProperties (ActionConfigurationPropertyList @length 0..10, each property with @required name/required/key/secret plus queryable and description). The settings members entityUrlTemplate/executionUrlTemplate are documented as URL *templates* returned to the console, so AWS returns them with their placeholders intact (e.g. "{Console}/lambda/home?region={Region}#/functions/{Config:FunctionName}"), not as an already-resolved console URL. The unfiltered catalog contains the full set of AWS-owned and ThirdParty-owned built-in action types, each with the property set AWS documents for that provider.
Emulator: the list is much shorter - the recorded entries at indexes 2..27 are absent (e.g. the Deploy/AWS/Lambda version 1 entry expected at index 2); the entries it does return carry no inputArtifactDetails and no outputArtifactDetails at all, have {Console} and {Region} already substituted with a console host and a region, and list a different actionConfigurationProperties set (for Deploy/AWS/Lambda it omits PublishedTargetVersion, DeployStrategy and Alarms, marks FunctionAlias differently and uses its own description text).
Why: a client that enumerates the catalog to build an action picker, or validates a pipeline declaration against the advertised action types, cannot find most providers; code reading the @required inputArtifactDetails/outputArtifactDetails to decide how many artifacts an action accepts hits a missing member; and anything that interpolates the URL template against its own console/region gets a URL pinned to the emulator's hard-coded host and region.
Fix: the ListActionTypes handler's catalog data (completeness, per-provider configuration properties and artifact-count details) and its serializer, which must emit the stored templates verbatim rather than resolving them.
Traces: codepipeline-catalog-list-action-types#task#1.

Cause 2 of 5 - the ThirdParty-owner view of the same catalog has the same defect, plus empty settings.
AWS: for the ThirdParty Deploy/AlexaSkillsKit version 1 entry, AWS returns settings.entityUrlTemplate and settings.executionUrlTemplate (the provider's developer-console URLs), inputArtifactDetails/outputArtifactDetails, and a property list in which SkillId is the required key property and ClientId/ClientSecret/RefreshToken follow, with secret=true on the two credentials.
Emulator: the expected entry is missing from its position and the entry it serves has settings: {} (both templates dropped), no artifact details, no SkillId property at all, and marks ClientId as the key property with its own description text.
Why: a client resolving a third-party action's configuration requirements is told the wrong required/key properties and gets no deep-link templates, so it cannot construct a valid action declaration for that provider.
Fix: same catalog data and serializer as cause 1, on the owner-filtered path.
Traces: codepipeline-catalog-list-action-types#task#2.

Cause 3 of 5 - GetPipelineExecution reports a fixed placeholder principal as the execution trigger detail.
AWS: Smithy: GetPipelineExecution output pipelineExecution -> PipelineExecution.trigger -> ExecutionTrigger { triggerType (enum), triggerDetail (@length 0..1024, documented as "detail related to the event that started a pipeline execution, such as the webhook ARN ... or the user ARN for a user-initiated start-pipeline-execution" } - so triggerDetail is derived from the request that actually started the execution, and it must be the identity/source of that request. Recorded behavior: the fixture asserts the shape of this member rather than one account's value.
Emulator: returns the constant 'arn:aws:iam::<account>:user/emulator' for the execution started by the rollback flow, which fails the shaped assertion. Hypothesis: the handler hard-codes a single synthetic principal instead of deriving the trigger detail from the caller of the request that started the run (and from the rollback that started this one).
Why: a client that reads trigger/triggerDetail to attribute a run - or to tell a rollback-initiated run apart from a user-initiated one - gets the same opaque literal for every execution, so attribution is impossible.
Fix: the GetPipelineExecution handler / the execution record's trigger field, populated from the starting request when the execution is created.
Traces: manual-stage-rollback-to-earlier-run#task#18.

Cause 4 of 5 - ListActionExecutions emits an output-artifact S3 key that is not in AWS's artifact-key form.
AWS: Smithy: ActionExecutionOutput.outputArtifacts -> ArtifactDetail.s3location -> S3Location { bucket @length 3..63, key @length 1..100 }. Recorded behavior only: the fixture asserts the shape of the artifact key rather than a literal, and the emulator's value fails that assertion. Hypothesis: AWS composes an output-artifact key as <pipelineName>/<artifactName>/<short random suffix> with the suffix in the form it uses in the artifact store, and the emulator's suffix does not match that form.
Emulator: serves a key whose random suffix is not of the shape the recording accepts (recorded example suffix length differs from AWS's).
Why: clients and tests that locate the produced artifact object in the artifact bucket, or validate the key form, follow a key AWS would not have written.
Fix: the artifact-key generation in the action-execution state that ListActionExecutions serializes.
Traces: put-action-revision-starts-run-on-new-object-version#task#11.

Cause 5 of 5 - ListActionExecutions' entry for a completed S3 source action does not match the recorded execution detail.
AWS: Smithy: ListActionExecutions output actionExecutionDetails -> ActionExecutionDetail { pipelineExecutionId, actionExecutionId, pipelineVersion, stageName, actionName, startTime/lastUpdateTime (timestamps), updatedBy, status, input (ActionExecutionInput), output (ActionExecutionOutput) }. Recorded behavior: for a succeeded S3 source action the entry carries input.actionTypeId, input.configuration and input.resolvedConfiguration, input.region, and output.executionResult (externalExecutionId plus an externalExecutionSummary naming the S3 version id) together with output.outputArtifacts and output.outputVariables (BucketName, ETag, ObjectKey, VersionId).
Emulator: the element at that position does not match the recorded detail - the comparison reports the whole actionExecutionDetails[1] element as divergent, with the emulator's element differing in the members it populates for the source action's input/output.
Why: a client that reads an action execution to find what the source action resolved to (the object version it picked up, the variables it exported downstream) cannot get those facts, so source-change-driven logic built on the recording's contract breaks.
Fix: the action-execution record written by the S3 source action, and the ListActionExecutions serializer that projects it.
Traces: stop-execution-abandons-pending-approval#task#11.

## Evidence
Cause 1 - codepipeline-catalog-list-action-types#task#1, ListActionTypes, status 200 vs 200. Divergent keys include $.actionTypes[2] .. $.actionTypes[27] missing and $.actionTypes[N].settings.entityUrlTemplate / .executionUrlTemplate mismatching on indexes 0,1,2,4,9,11,13,14,15,19,20,22,23,24. Example: expected actionTypes[2] = Deploy/AWS/Lambda v1 with inputArtifactDetails {minimumCount 0, maximumCount 1}, outputArtifactDetails {0,0}, settings.entityUrlTemplate '{Console}/lambda/home?region={Region}#/functions/{Config:FunctionName}' and 5 configuration properties (FunctionName, FunctionAlias, PublishedTargetVersion, DeployStrategy, Alarms); got an entry with no inputArtifactDetails/outputArtifactDetails, entityUrlTemplate already resolved to a console host and region, and only FunctionName/FunctionAlias with different descriptions.
Cause 2 - codepipeline-catalog-list-action-types#task#2: $.actionTypes[2], [3], [4] divergent. Expected Deploy/ThirdParty/AlexaSkillsKit v1 with settings.entityUrlTemplate and .executionUrlTemplate set, inputArtifactDetails {1,2}, outputArtifactDetails {0,0}, and properties SkillId (required, key), ClientId, ClientSecret (secret), RefreshToken (secret); got settings {} , no artifact details, no SkillId, and ClientId marked key.
Cause 3 - manual-stage-rollback-to-earlier-run#task#18, GetPipelineExecution, 200 vs 200: $.pipelineExecution.trigger.triggerDetail failed the shaped assertion, got 'arn:aws:iam::000000000000:user/emulator'.
Cause 4 - put-action-revision-starts-run-on-new-object-version#task#11, ListActionExecutions, 200 vs 200: $.actionExecutionDetails[0].output.outputArtifacts[0].s3location.key failed the shaped assertion, got '<pipelineName>/Bundle/5873ea9c66b'.
Cause 5 - stop-execution-abandons-pending-approval#task#11, ListActionExecutions, 200 vs 200: $.actionExecutionDetails[1] reported missing against the recorded Fetch/Bundle entry, which carries input.region, output.executionResult {externalExecutionId, externalExecutionSummary 'Amazon S3 version id: ...'}, output.outputArtifacts[0] and output.outputVariables {BucketName, ETag, ObjectKey, VersionId}.
Bucket/pipeline names, ids, suffixes and timestamps above are this recording's values, not requirements.

## Steps to Reproduce
1. Call ListActionTypes with no filter (fixture codepipeline-catalog-list-action-types, step task#1) and with the ThirdParty owner view (step task#2); check that every entry carries inputArtifactDetails and outputArtifactDetails, that settings.entityUrlTemplate/executionUrlTemplate still contain their {Console}/{Region}/{Config:...} placeholders, and that the built-in providers recorded in the fixture are all present with their documented configuration properties.
2. Replay manual-stage-rollback-to-earlier-run through task#18 and read pipelineExecution.trigger.triggerDetail on the execution the rollback started.
3. Replay put-action-revision-starts-run-on-new-object-version to task#11 and inspect actionExecutionDetails[0].output.outputArtifacts[0].s3location.key.
4. Replay stop-execution-abandons-pending-approval to task#11 and compare actionExecutionDetails[1] (the succeeded S3 source action) member by member against the recorded entry.
