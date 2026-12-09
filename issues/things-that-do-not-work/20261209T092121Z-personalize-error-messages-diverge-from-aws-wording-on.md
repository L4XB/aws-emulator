Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-dataset-export-job-of-imported-users
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-dataset-export-job-of-imported-users personalize-dataset-job-listings-scoped-to-new-dataset personalize-interactions-csv-import-job personalize-schema-listing-membership personalize-solution-version-stop-and-delete
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|CreateDatasetExportJob|4xx->4xx|$.message
Issue-Key: personalize|ListDataDeletionJobs|4xx->4xx|$.message
Issue-Key: personalize|DescribeDatasetImportJob|4xx->4xx|$.message
Issue-Key: personalize|ListSchemas|4xx->4xx|$.message
Issue-Key: personalize|CreateSolutionVersion|4xx->4xx|$.message
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# Personalize error messages diverge from AWS wording on five refusals

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDatasetExportJob

## Description
Five Personalize refusals answer the right HTTP status and the right error code but a message that is not AWS's wording for that error class. A client that matches on the message (or shows it to an operator) reads a sentence AWS never emits. 5 causes, each with its own fixture and step.

Cause 1 of 5: CreateDatasetExportJob on a dataset group whose data was not bulk-imported.
AWS: recorded behavior only (Smithy: CreateDatasetExportJob declares InvalidInputException, httpError 400; its `message` is a free-form ErrorMessage, so the model does not state the text). The recording answers HTTP 400, __type InvalidInputException, message "No data found in datasets for ingestionMode: BULK. If you have recently imported the data, please wait up to 15 minutes before trying to Export". The fixed text is both sentences; the only variable part is the ingestionMode value taken from the request (BULK/PUT/ALL).
Emulator: HTTP 400 InvalidInputException with only the first clause, "No data found in datasets for ingestionMode: BULK" — the "If you have recently imported the data, please wait up to 15 minutes before trying to Export" sentence is absent.
Why: the dropped sentence is the only part that tells the caller the condition is transient and that retrying after the import settles will succeed; a caller treats a retryable state as a permanent refusal.
Fix: the message built by the CreateDatasetExportJob handler's ingestion-mode/data-presence validation.
Traces: personalize-dataset-export-job-of-imported-users#task#11.

Cause 2 of 5: ListDataDeletionJobs with maxResults below the modeled minimum.
AWS: Smithy ListDataDeletionJobs.maxResults @range min 1 max 100. The recording answers HTTP 400 with message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". Fixed text is "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must have value greater than or equal to <min>"; the variable parts are the error count, the member path and the bound from the model — the rejected value itself is NOT quoted for this member.
Emulator: splices the offending value in, answering "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Why: a client or test asserting the constraint sentence AWS emits for a range violation does not match.
Fix: the constraint-violation message formatter used by the Personalize input validation layer (the range-violation arm).
Traces: personalize-dataset-job-listings-scoped-to-new-dataset#task#9.

Cause 3 of 5: DescribeDatasetImportJob for an ARN that does not exist.
AWS: recorded behavior only (Smithy: DescribeDatasetImportJob declares ResourceNotFoundException; the recorded wire status for it is 400). Message: "The given dataset import job does not exist: <datasetImportJobArn>" — fixed text "The given dataset import job does not exist: " with the ARN copied from the request.
Emulator: same status and code, but the generic sentence "Resource Arn <arn> does not exist.", i.e. the per-resource wording is replaced by one shared template.
Why: callers distinguishing "this import job is gone" from other absent-resource refusals by message text get an unrecognised sentence.
Fix: the not-found error constructed by the DescribeDatasetImportJob handler's lookup.
Traces: personalize-interactions-csv-import-job#task#14.

Cause 4 of 5: ListSchemas with an unparseable nextToken.
AWS: Smithy ListSchemas declares InvalidNextTokenException (httpError 400, doc "The token is not valid."); the recording answers HTTP 400 InvalidNextTokenException with message "Provide a valid token." — entirely fixed text, no variable part.
Emulator: answers "The token supplied was invalid." for the same refusal.
Fix: the pagination-token decoder's error message in the ListSchemas handler (and the shared token helper if the sentence is minted there).
Traces: personalize-schema-listing-membership#task#3.

Cause 5 of 5: CreateSolutionVersion with trainingMode UPDATE on a solution whose recipe does not support incremental training.
AWS: Smithy CreateSolutionVersion.trainingMode enum FULL|UPDATE|AUTOTRAIN, SolutionVersion.trainingMode doc: "Only solution versions created with the User-Personalization recipe can use UPDATE"; the recording answers HTTP 400 InvalidInputException with message "Currently UPDATE is only supported for the User-Personalization recipe and HRNN-Coldstart (legacy) recipe." — entirely fixed text, with no request-derived part.
Emulator: substitutes a bespoke sentence that names the solution and recipe ARNs: "Training mode UPDATE is only available for a solution created with a recipe that supports incremental training; solution <solutionArn> was created with <recipeArn>."
Fix: the trainingMode compatibility check in the CreateSolutionVersion handler.
Traces: personalize-solution-version-stop-and-delete#task#20.

## Evidence
Cause 1 — personalize-dataset-export-job-of-imported-users#task#11 CreateDatasetExportJob, both 400: expected $.message 'No data found in datasets for ingestionMode: BULK. If you have recently imported the data, please wait up to 15 minutes before trying to Export', actual 'No data found in datasets for ingestionMode: BULK'.
Cause 2 — personalize-dataset-job-listings-scoped-to-new-dataset#task#9 ListDataDeletionJobs, both 400: expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", actual "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Cause 3 — personalize-interactions-csv-import-job#task#14 DescribeDatasetImportJob, both 400: expected 'The given dataset import job does not exist: <arn>', actual 'Resource Arn <arn> does not exist.'
Cause 4 — personalize-schema-listing-membership#task#3 ListSchemas, both 400: expected 'Provide a valid token.', actual 'The token supplied was invalid.'
Cause 5 — personalize-solution-version-stop-and-delete#task#20 CreateSolutionVersion, both 400: expected 'Currently UPDATE is only supported for the User-Personalization recipe and HRNN-Coldstart (legacy) recipe.', actual 'Training mode UPDATE is only available for a solution created with a recipe that supports incremental training; solution <solutionArn> was created with <recipeArn>.'

## Steps to Reproduce
1. Replay personalize-dataset-export-job-of-imported-users and stop at task#11: CreateDatasetExportJob with ingestionMode BULK against a dataset group with no bulk-imported data; read $.message.
2. Replay personalize-dataset-job-listings-scoped-to-new-dataset#task#9: ListDataDeletionJobs with maxResults=0; read $.message.
3. Replay personalize-interactions-csv-import-job#task#14: DescribeDatasetImportJob with a well-formed but unknown dataset-import-job ARN; read $.message.
4. Replay personalize-schema-listing-membership#task#3: ListSchemas with a corrupt nextToken; read $.message.
5. Replay personalize-solution-version-stop-and-delete#task#20: CreateSolutionVersion with trainingMode=UPDATE on a solution built from arn:aws:personalize:::recipe/aws-popularity-count; read $.message.
