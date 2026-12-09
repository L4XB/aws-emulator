Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-solution-algorithm-and-batch-inference-listing
Issue-Step: task#21
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-solution-algorithm-and-batch-inference-listing personalize-solution-lifecycle personalize-solution-version-stop-and-delete personalize-users-dataset-schema-replacement
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|DescribeSolution|4xx->2xx|$
Issue-Key: personalize|DescribeSolution|4xx->2xx|$.__type
Issue-Key: personalize|DescribeSolution|4xx->2xx|$.message
Issue-Key: personalize|DescribeSolution|4xx->2xx|status
Issue-Key: personalize|DescribeSolutionVersion|4xx->2xx|$.__type
Issue-Key: personalize|DescribeSolutionVersion|4xx->2xx|$.message
Issue-Key: personalize|DescribeSolutionVersion|4xx->2xx|status
Issue-Key: personalize|DescribeSolutionVersion|2xx->2xx|$.solutionVersion.creationDateTime
Issue-Key: personalize|DescribeSolutionVersion|2xx->2xx|$.solutionVersion.lastUpdatedDateTime
Issue-Key: personalize|DescribeSolutionVersion|2xx->2xx|$.solutionVersion.name
Issue-Key: personalize|DescribeSolutionVersion|2xx->2xx|$.solutionVersion.solutionConfig
Issue-Key: personalize|DescribeSolutionVersion|2xx->2xx|$.solutionVersion.status
Issue-Key: personalize|DescribeSolution|2xx->2xx|$
Issue-Key: personalize|DescribeSolution|2xx->2xx|$.solution.creationDateTime
Issue-Key: personalize|DescribeSolution|2xx->2xx|$.solution.lastUpdatedDateTime
Issue-Key: personalize|DescribeSolution|2xx->2xx|$.solution.latestSolutionUpdate
Issue-Key: personalize|DescribeSolution|2xx->2xx|$.solution.latestSolutionUpdate.status
Issue-Key: personalize|DescribeSolution|2xx->2xx|$.solution.solutionConfig
Issue-Key: personalize|DescribeDataset|2xx->2xx|$
Issue-Key: personalize|DescribeDataset|2xx->2xx|$.dataset.creationDateTime
Issue-Key: personalize|DescribeDataset|2xx->2xx|$.dataset.lastUpdatedDateTime
Issue-Key: personalize|DescribeDataset|2xx->2xx|$.dataset.latestDatasetUpdate
Issue-Key: personalize|DescribeDataset|2xx->2xx|$.dataset.latestDatasetUpdate.status
Issue-Key: personalize|DescribeDataset|2xx->2xx|$.dataset.schemaArn
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# Personalize delete, stop and update mutations never reach the following read

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSolution

## Description
Delete, stop and update operations are accepted (2xx) but leave the emulator's stored resource untouched, so the Describe call that follows keeps serving the pre-mutation resource. Every one of these fixtures polls to its cap and never observes the state AWS reaches. 5 causes, each with its own fixture and step.

Cause 1 of 5: DescribeSolution after DeleteSolution.
AWS: once DeleteSolution has been accepted, DescribeSolution for that ARN is refused as ResourceNotFoundException (Smithy: DescribeSolution declares ResourceNotFoundException, doc "Could not find the specified resource"; the recorded wire status for it is 400) with message "The given solution does not exist: <solutionArn>" — fixed text plus the ARN from the request.
Emulator: keeps answering HTTP 200 with the full solution body and status "ACTIVE"; the fixture polls for an absent-resource error for 180 s / 37 attempts and never sees one. Observed in 3 fixtures.
Why: a client cannot confirm deletion, and a name/ARN it believes is free is still occupied.
Fix: DeleteSolution must remove (or mark terminally deleted) the solution in the Personalize state store that DescribeSolution reads.
Traces: personalize-solution-algorithm-and-batch-inference-listing#task#21 (also personalize-solution-lifecycle#task#20, personalize-solution-version-stop-and-delete#task#22).

Cause 2 of 5: DescribeSolutionVersion after DeleteSolutionVersion.
AWS: refused as ResourceNotFoundException (recorded wire status 400) with message "Resource Arn <solutionVersionArn> does not exist." — fixed text with the ARN from the request.
Emulator: HTTP 200, the deleted solution version is still served.
Fix: DeleteSolutionVersion must mutate the stored solution-version collection read by DescribeSolutionVersion.
Traces: personalize-solution-version-stop-and-delete#task#23.

Cause 3 of 5: DescribeSolutionVersion after StopSolutionVersionCreation.
AWS: the version's status becomes "CREATE STOPPED" (Smithy: SolutionVersion.status, a Status string whose documented lifecycle includes CREATE STOPPED); the same response carries solutionConfig (empty object when the solution has no config) and name "<solutionName>/<solutionVersionName>".
Emulator: status stays "ACTIVE" (the fixture's poll fails on the first attempt because ACTIVE is in its fail-on set), solutionConfig is omitted, and name is the bare "<solutionVersionName>" without the owning solution's name.
Why: a stopped training run is indistinguishable from a completed one, so a caller waiting for CREATE STOPPED waits forever and may treat an aborted version as trainable.
Fix: the StopSolutionVersionCreation handler's state transition, plus the DescribeSolutionVersion serializer for name/solutionConfig (the ARN half of the naming defect is filed separately in the response-member bundle).
Traces: personalize-solution-version-stop-and-delete#task#18.

Cause 4 of 5: DescribeSolution after UpdateSolution.
AWS: UpdateSolution with solutionUpdateConfig (Smithy: UpdateSolution input solutionArn + solutionUpdateConfig) makes DescribeSolution report latestSolutionUpdate (Smithy: Solution.latestSolutionUpdate -> SolutionUpdateSummary) carrying the submitted solutionUpdateConfig, performAutoTraining and status ACTIVE, and reports solution.solutionConfig reflecting the updated eventsConfig; lastUpdatedDateTime advances.
Emulator: returns the pre-update solution — no latestSolutionUpdate member at all and no solutionConfig — for the whole 180 s poll.
Why: the update is silently discarded; a caller cannot tell whether its configuration took effect.
Fix: the UpdateSolution handler must write solutionConfig/latestSolutionUpdate into the stored solution, and DescribeSolution must serialize them.
Traces: personalize-solution-lifecycle#task#17.

Cause 5 of 5: DescribeDataset after UpdateDataset replaces the schema.
AWS: UpdateDataset requires datasetArn + schemaArn (Smithy); afterwards DescribeDataset reports dataset.schemaArn = the NEW schema ARN and a latestDatasetUpdate (Smithy: Dataset.latestDatasetUpdate -> DatasetUpdateSummary) carrying that schemaArn with status ACTIVE.
Emulator: dataset.schemaArn still names the original schema and latestDatasetUpdate is absent, for the whole 60 s poll.
Why: a schema replacement appears to be accepted but the dataset keeps validating against the old schema.
Fix: the UpdateDataset handler's write to the stored dataset plus the DescribeDataset serializer for latestDatasetUpdate.
Traces: personalize-users-dataset-schema-replacement#task#12.

## Evidence
Cause 1 — personalize-solution-algorithm-and-batch-inference-listing#task#21 DescribeSolution: expected 400 {__type 'ResourceNotFoundException', message 'The given solution does not exist: <solutionArn>'}; actual 200 with the solution body status 'ACTIVE' after 37 poll attempts / 180 s cap (cluster also personalize-solution-lifecycle#task#20, personalize-solution-version-stop-and-delete#task#22).
Cause 2 — personalize-solution-version-stop-and-delete#task#23 DescribeSolutionVersion: expected 400 {__type 'ResourceNotFoundException', message 'Resource Arn <solutionVersionArn> does not exist.'}; actual 200.
Cause 3 — personalize-solution-version-stop-and-delete#task#18 DescribeSolutionVersion, both 200: expected $.solutionVersion.status 'CREATE STOPPED', actual 'ACTIVE' (poll fail-on hit after 1 attempt); expected $.solutionVersion.name '<solutionName>/<versionName>', actual '<versionName>'; $.solutionVersion.solutionConfig expected {}, actual absent.
Cause 4 — personalize-solution-lifecycle#task#17 DescribeSolution, both 200: expected $.solution.latestSolutionUpdate {status 'ACTIVE', performAutoTraining false, solutionUpdateConfig.eventsConfig.eventParametersList[...]} and $.solution.solutionConfig.eventsConfig; actual both absent, poll capped at 180 s.
Cause 5 — personalize-users-dataset-schema-replacement#task#12 DescribeDataset, both 200: expected $.dataset.schemaArn = the replacement schema ARN and $.dataset.latestDatasetUpdate {schemaArn <new>, status 'ACTIVE'}; actual schemaArn still the original schema and latestDatasetUpdate absent, poll capped at 60 s.

## Steps to Reproduce
1. Create a solution, call DeleteSolution, then poll DescribeSolution (personalize-solution-algorithm-and-batch-inference-listing#task#21): it keeps answering 200 ACTIVE.
2. Create a solution version, call DeleteSolutionVersion, then DescribeSolutionVersion (personalize-solution-version-stop-and-delete#task#23): 200 instead of ResourceNotFoundException.
3. Create a solution version, call StopSolutionVersionCreation, then DescribeSolutionVersion (personalize-solution-version-stop-and-delete#task#18): status stays ACTIVE, name lacks the '<solutionName>/' prefix, solutionConfig absent.
4. Call UpdateSolution with a solutionUpdateConfig.eventsConfig, then poll DescribeSolution (personalize-solution-lifecycle#task#17): no latestSolutionUpdate, no solutionConfig.
5. Call UpdateDataset with a new schemaArn, then poll DescribeDataset (personalize-users-dataset-schema-replacement#task#12): schemaArn unchanged, latestDatasetUpdate absent.
