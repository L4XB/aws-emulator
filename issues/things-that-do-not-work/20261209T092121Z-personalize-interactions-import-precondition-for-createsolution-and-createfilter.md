Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-list-campaigns-empty-for-untrained-solution
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-list-campaigns-empty-for-untrained-solution personalize-solution-and-filter-refused-before-interactions-import personalize-solution-create-refused-before-interactions-import personalize-filter-lifecycle-on-imported-items
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|CreateSolution|4xx->2xx|$.__type
Issue-Key: personalize|CreateSolution|4xx->2xx|$.message
Issue-Key: personalize|CreateSolution|4xx->2xx|status
Issue-Key: personalize|CreateFilter|4xx->2xx|$.__type
Issue-Key: personalize|CreateFilter|4xx->2xx|$.message
Issue-Key: personalize|CreateFilter|4xx->2xx|status
Issue-Key: personalize|CreateFilter|2xx->4xx|$.filterArn
Issue-Key: personalize|CreateFilter|2xx->4xx|status
Issue-Key: personalize|CreateSolution|2xx->4xx|$.solutionArn
Issue-Key: personalize|CreateSolution|2xx->4xx|status
Issue-Key: personalize|CreateFilter|4xx->4xx|$.__type
Issue-Key: personalize|CreateFilter|4xx->4xx|$.message
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# Personalize INTERACTIONS-import precondition for CreateSolution and CreateFilter is evaluated backwards

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSolution

## Description
CreateSolution and CreateFilter must be refused while their dataset group has no INTERACTIONS (or EVENT_INTERACTIONS) dataset with a successfully completed import job, and must succeed once such an import job completes. The emulator gets both directions wrong: it admits the calls before the import and refuses them after it, and the same misplaced check also preempts CreateFilter's duplicate-name refusal. 5 causes, each with its own fixture and step.

Cause 1 of 5: CreateSolution before any completed INTERACTIONS import.
AWS: recorded behavior only for the text (Smithy: CreateSolution declares InvalidInputException, httpError 400, and requires datasetGroupArn; nothing in the model states the readiness rule). Recorded response: HTTP 400, __type InvalidInputException, message "Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS" — entirely fixed text.
Emulator: HTTP 200 with a solutionArn; no check is applied. Observed in 3 fixtures.
Why: the client believes a solution exists that AWS would never have created, then trains/deploys against a dataset group that has no interaction data.
Fix: the dataset-group readiness check in the CreateSolution handler's validation.
Traces: personalize-list-campaigns-empty-for-untrained-solution#task#11 (also personalize-solution-and-filter-refused-before-interactions-import#task#11, personalize-solution-create-refused-before-interactions-import#task#6).

Cause 2 of 5: CreateFilter before any completed INTERACTIONS import.
AWS: same rule and the same fixed sentence, as HTTP 400 InvalidInputException (Smithy: CreateFilter declares InvalidInputException httpError 400 and requires name, datasetGroupArn, filterExpression).
Emulator: HTTP 200, filter created.
Fix: the same readiness check, in the CreateFilter handler.
Traces: personalize-solution-and-filter-refused-before-interactions-import#task#12.

Cause 3 of 5: CreateFilter AFTER the INTERACTIONS import job completed.
AWS: HTTP 200 with filterArn = arn:aws:personalize:<region>:<account>:filter/<name>, the name taken from the request (Smithy: CreateFilterResponse.filterArn, Arn pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$).
Emulator: HTTP 400 and no filterArn — it applies the precondition even though the group's INTERACTIONS import has completed, so the readiness predicate is reading something other than "this dataset group has an INTERACTIONS/EVENT_INTERACTIONS dataset with a completed import job". Hypothesis: the check looks at the wrong dataset type or does not join the completed import job to the dataset group.
Why: filters can never be created in the emulator once the normal workflow is followed, blocking every downstream recommendation/filter scenario.
Fix: the readiness predicate shared by CreateFilter/CreateSolution and the state it reads (dataset + dataset-import-job status).
Traces: personalize-filter-lifecycle-on-imported-items#task#13.

Cause 4 of 5: CreateSolution AFTER the INTERACTIONS import job completed.
AWS: HTTP 200 with solutionArn = arn:aws:personalize:<region>:<account>:solution/<name> from the request's name.
Emulator: HTTP 400, no solutionArn — the same inverted predicate.
Fix: as cause 3, on the CreateSolution path.
Traces: personalize-list-campaigns-empty-for-untrained-solution#task#14.

Cause 5 of 5: CreateFilter reusing an existing filter name.
AWS: refused as ResourceAlreadyExistsException with message "Another filter with name <name> already exists." — fixed text "Another filter with name " + the name from the request + " already exists." (Smithy: CreateFilter declares ResourceAlreadyExistsException, doc "The specified resource already exists"; the model's httpError is 403 but the recorded wire status for this refusal is 400, and the recording governs).
Emulator: answers InvalidInputException with the readiness sentence "Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS", i.e. the misfiring precondition runs before — and instead of — the duplicate-name lookup, so the already-exists code is unreachable.
Why: a caller cannot distinguish "name taken" from "group not ready" and cannot implement create-or-reuse on the error code.
Fix: ordering in the CreateFilter handler — resolve the name collision and emit ResourceAlreadyExistsException independently of the readiness check.
Traces: personalize-filter-lifecycle-on-imported-items#task#16.

## Evidence
Cause 1 — personalize-list-campaigns-empty-for-untrained-solution#task#11 CreateSolution: expected 400 with __type 'InvalidInputException' and message 'Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS'; actual 200 with no __type/message (cluster also covers personalize-solution-and-filter-refused-before-interactions-import#task#11 and personalize-solution-create-refused-before-interactions-import#task#6).
Cause 2 — personalize-solution-and-filter-refused-before-interactions-import#task#12 CreateFilter: expected 400 InvalidInputException with that same sentence; actual 200.
Cause 3 — personalize-filter-lifecycle-on-imported-items#task#13 CreateFilter: expected 200 with $.filterArn 'arn:aws:personalize:<region>:<account>:filter/<name>'; actual 400 with no filterArn.
Cause 4 — personalize-list-campaigns-empty-for-untrained-solution#task#14 CreateSolution: expected 200 with $.solutionArn 'arn:aws:personalize:<region>:<account>:solution/<name>'; actual 400 with no solutionArn.
Cause 5 — personalize-filter-lifecycle-on-imported-items#task#16 CreateFilter, both 400: expected $.__type 'ResourceAlreadyExistsException' / $.message 'Another filter with name <name> already exists.'; actual $.__type 'InvalidInputException' / $.message 'Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS'.

## Steps to Reproduce
1. Create a dataset group plus a USERS dataset and schema but no completed INTERACTIONS import job, then call CreateSolution (personalize-list-campaigns-empty-for-untrained-solution#task#11) and CreateFilter (personalize-solution-and-filter-refused-before-interactions-import#task#12): both answer 200 where AWS answers 400 InvalidInputException.
2. Run an INTERACTIONS CreateDatasetImportJob to completion, then call CreateFilter (personalize-filter-lifecycle-on-imported-items#task#13) and CreateSolution (personalize-list-campaigns-empty-for-untrained-solution#task#14): both answer 400 where AWS answers 200.
3. With the filter from step 2 recorded as created, call CreateFilter again with the same name (personalize-filter-lifecycle-on-imported-items#task#16) and read $.__type.
