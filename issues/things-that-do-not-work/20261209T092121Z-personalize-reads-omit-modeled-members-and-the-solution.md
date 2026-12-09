Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-solution-algorithm-and-batch-inference-listing
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-solution-algorithm-and-batch-inference-listing personalize-solution-lifecycle personalize-solution-version-stop-and-delete personalize-dataset-export-job-of-imported-users personalize-interactions-csv-import-job personalize-list-campaigns-empty-for-untrained-solution
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|DescribeDatasetImportJob|2xx->2xx|$.datasetImportJob.creationDateTime
Issue-Key: personalize|DescribeDatasetImportJob|2xx->2xx|$.datasetImportJob.lastUpdatedDateTime
Issue-Key: personalize|DescribeDatasetImportJob|2xx->2xx|$.datasetImportJob.publishAttributionMetricsToS3
Issue-Key: personalize|CreateSolutionVersion|2xx->2xx|$.solutionVersionArn
Issue-Related: 20261209T092121Z-personalize-delete-stop-and-update-mutations-never-reach.md
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# Personalize reads omit modeled members and the solution-version ARN ignores the requested name

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSolution

## Description
Three responses are structurally wrong independently of any state transition: two omit a member AWS always serialises, and one mints an identifier that ignores the name the request supplied. 3 causes, each with its own fixture and step.

Cause 1 of 3: DescribeSolution omits solutionConfig.
AWS: Smithy Solution.solutionConfig -> SolutionConfig ("Describes the configuration properties for the solution"); the recording shows a solution created without an explicit configuration still carries solutionConfig as an empty object.
Emulator: the member is absent from $.solution entirely. Observed in 3 fixtures.
Why: a client that reads solution.solutionConfig (e.g. to clone or diff a solution) gets a null where AWS gives it a traversable object, and SDKs that model it as present-but-empty see an unexpected absence.
Fix: the DescribeSolution output serializer / the Solution record's default configuration.
Traces: personalize-solution-algorithm-and-batch-inference-listing#task#14 (also personalize-solution-lifecycle#task#14, personalize-solution-version-stop-and-delete#task#14).

Cause 2 of 3: DescribeDatasetImportJob omits publishAttributionMetricsToS3.
AWS: Smithy DatasetImportJob.publishAttributionMetricsToS3, Boolean ("Whether the job publishes metrics to Amazon S3 for a metric attribution"); the recording carries it as false for an import job that did not request publication.
Emulator: the member is absent from $.datasetImportJob. Observed in 3 fixtures.
Why: the caller cannot tell publication-off from unknown, and a strict consumer of the modeled boolean reads null.
Fix: the DescribeDatasetImportJob serializer / the stored DatasetImportJob's default for that flag.
Traces: personalize-dataset-export-job-of-imported-users#task#13 (also personalize-interactions-csv-import-job#task#12, personalize-list-campaigns-empty-for-untrained-solution#task#13).

Cause 3 of 3: CreateSolutionVersion's solutionVersionArn ignores the request's name.
AWS: Smithy CreateSolutionVersion input carries an optional `name` (Name, pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$) and returns solutionVersionArn (Arn pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$); the recording shows the ARN composed as arn:aws:personalize:<region>:<account>:solution/<solutionName>/<requestedVersionName>, i.e. the final segment is the name the request supplied (AWS generates a segment only when the caller omits name).
Emulator: mints arn:...:solution/<solutionName>/00000001 — a per-solution sequence number — discarding the supplied name. (The matching omission on the read side, DescribeSolutionVersion.name lacking the '<solutionName>/' prefix, is cause 3 of the mutation-visibility bundle.)
Why: the caller addresses its solution version by the ARN it chose the name for; every later Describe/Delete/BatchInference call built from '<solution>/<name>' misses, and two versions created in different runs are indistinguishable by name.
Fix: ARN construction in the CreateSolutionVersion handler — use the request's name when present, fall back to a generated id only when it is absent. Note: the digits in the recorded ARN are an example, not a requirement; the requirement is that the last segment equals the request's name.
Traces: personalize-solution-version-stop-and-delete#task#16.

## Evidence
Cause 1 — personalize-solution-algorithm-and-batch-inference-listing#task#14 DescribeSolution, both 200: $.solution.solutionConfig expected {}, actual absent (None).
Cause 2 — personalize-dataset-export-job-of-imported-users#task#13 DescribeDatasetImportJob, both 200: $.datasetImportJob.publishAttributionMetricsToS3 expected False, actual absent (None).
Cause 3 — personalize-solution-version-stop-and-delete#task#16 CreateSolutionVersion, both 200: $.solutionVersionArn expected 'arn:aws:personalize:<region>:<account>:solution/<solutionName>/<requestedVersionName>', actual 'arn:aws:personalize:<region>:<account>:solution/<solutionName>/00000001'.

## Steps to Reproduce
1. Create a solution without a solutionConfig and call DescribeSolution (personalize-solution-algorithm-and-batch-inference-listing#task#14): $.solution has no solutionConfig member.
2. Run CreateDatasetImportJob without requesting attribution metrics, then DescribeDatasetImportJob (personalize-dataset-export-job-of-imported-users#task#13): $.datasetImportJob has no publishAttributionMetricsToS3 member.
3. Call CreateSolutionVersion with an explicit name (personalize-solution-version-stop-and-delete#task#16) and compare the final segment of $.solutionVersionArn with that name.
