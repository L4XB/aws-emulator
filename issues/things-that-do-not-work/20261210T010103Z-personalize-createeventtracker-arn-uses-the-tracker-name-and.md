Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group personalize.solution-create-accepted-only-after-interactions-import-completes
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group|run#25|AssertionError|assert re.fullmatch(arn_head + r"event-tracker/[0-9a-f]+", first_arn), (
Issue-Key: personalize.solution-create-accepted-only-after-interactions-import-completes|_refusal#26|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 02077853f33c0b7ddb4d43fa13c3bda80d507d64

# Personalize CreateEventTracker ARN uses the tracker name, and CreateSolution ignores the INTERACTIONS-import precondition

> _Note: this issue was identified against the code base at commit `02077853f33c0b7ddb4d43fa13c3bda80d507d64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSolution

## Description
Two independent Personalize control-plane defects surfaced by the behavioral suite. 2 causes, each with its own failing check.

Cause 1 of 2: CreateEventTracker mints eventTrackerArn from the request's name instead of a generated event-tracker id.
AWS: Smithy CreateEventTracker input requires `name` (Name, length 1-63, pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$) and `datasetGroupArn`; the output members are `eventTrackerArn` (Arn, pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$) and `trackingId`. The model does not state how the ARN's resource segment is composed, so recorded behavior only: AWS composes it as arn:<partition>:personalize:<region>:<account>:event-tracker/<generated-id>, where the final segment is a service-generated lowercase-hex identifier that is NOT the submitted name (the name is only echoed back by DescribeEventTracker.name, and the separate trackingId is the 36-character UUID form). The generated id's digits are per-resource values, never fixed text — the requirement is that the segment after `event-tracker/` is a generated hex id, independent of the requested name.
Emulator: the segment is the requested name verbatim — observed `arn:aws:personalize:us-west-2:000000000000:event-tracker/sim2real-behav-evt-a-0f373ce9da73` for a tracker created with name `sim2real-behav-evt-a-0f373ce9da73`, which does not match `event-tracker/[0-9a-f]+`.
Why: a client that parses the ARN to recover the opaque tracker id, or that stores the ARN as an identifier distinct from the user-chosen name, reads a name where AWS gives an id; re-creating a tracker with the same name after a delete would also mint the same ARN, whereas AWS mints a fresh one. It also leaks a name into an identifier whose character set AWS keeps restricted to hex.
Fix: ARN construction in the CreateEventTracker handler (and the stored EventTracker's id) — allocate a generated hex event-tracker id at create time and build the ARN from it; keep the request's name only as the resource's `name`.
Traces: personalize.second-event-tracker-rejected-until-delete-frees-dataset-group (the check fails at the very first ARN-shape assertion, so the remaining assertions of that check — the ResourceAlreadyExistsException "Another resource with Arn {arn} already exists." refusal for a second tracker on one dataset group, the ResourceNotFoundException "Resource Arn {arn} does not exist." / "The given event tracker does not exist: {arn}" messages after a delete, and the re-create — were never reached and are not claimed here).

Cause 2 of 2: CreateSolution is accepted although the dataset group has no successfully completed INTERACTIONS import job.
AWS: Smithy CreateSolution requires `name` and `datasetGroupArn` and declares InvalidInputException (httpError 400); the readiness rule itself is recorded behavior only. AWS refuses the call with HTTP 400, error code InvalidInputException and the message "Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS" — that sentence is entirely fixed text, with no variable parts. The refusal holds both when no import job exists at all and while an import job is still in CREATE PENDING / CREATE IN_PROGRESS; the same request is accepted (HTTP 200, solutionArn arn:<partition>:personalize:<region>:<account>:solution/<name> from the request's name) once the import job reaches ACTIVE.
Emulator: the create succeeds immediately with HTTP 200 and a solutionArn (observed `{'solutionArn': 'arn:aws:personalize:us-west-2:000000000000:solution/<name>'}`) for a dataset group whose Interactions dataset has never had an import job, so no readiness gate is applied on this path.
Why: a client that uses the refusal to gate its workflow proceeds to train and deploy against a dataset group that holds no interaction data; the solution it believes exists is one AWS would never have created, and the error-code branch that waits for the import never fires.
Fix: the dataset-group readiness check in the CreateSolution handler's validation (join the group's INTERACTIONS/EVENT_INTERACTIONS dataset to a dataset-import-job in a completed state before admitting the create). The already-open wire issue 20261209T092121Z-personalize-interactions-import-precondition-for-createsolution-and-createfilter.md describes the same predicate from the wire corpus (including the inverted post-import direction and CreateFilter); it does not carry this behavioral check's replay key, so this cause is filed with that check and should be closed together with it. The check stopped at the first CreateSolution refusal, so CreateFilter's identical gate was not exercised here.
Traces: personalize.solution-create-accepted-only-after-interactions-import-completes.

## Evidence
Cause 1 — check personalize.second-event-tracker-rejected-until-delete-frees-dataset-group, CreateEventTracker: expected eventTrackerArn matching `arn:<partition>:personalize:<region>:<account>:event-tracker/[0-9a-f]+`; actual `arn:aws:personalize:us-west-2:000000000000:event-tracker/sim2real-behav-evt-a-0f373ce9da73`, i.e. the resource segment is the requested tracker name. AssertionError: "event tracker ARN has an unexpected shape: 'arn:aws:personalize:us-west-2:000000000000:event-tracker/sim2real-behav-evt-a-0f373ce9da73'".
Cause 2 — check personalize.solution-create-accepted-only-after-interactions-import-completes, CreateSolution on a dataset group with an ACTIVE Interactions dataset but no import job: expected HTTP 400 ('InvalidInputException', 'Dataset group must contain an INTERACTIONS dataset with successfully completed dataset import job or EVENT_INTERACTIONS'); actual HTTP 200 with a solutionArn ({'solutionArn': 'arn:aws:personalize:us-west-2:000000000000:solution/sim2real-behav-pz-sol-...'}). AssertionError: "expected the call to be refused, but it succeeded".

## Steps to Reproduce
Cause 1: CreateDatasetGroup, wait ACTIVE; CreateSchema (Interactions); CreateDataset(datasetType=Interactions), wait ACTIVE; CreateEventTracker(name=<n>, datasetGroupArn=<group>) and inspect eventTrackerArn — its segment after `event-tracker/` equals <n> instead of a generated hex id (replay check personalize.second-event-tracker-rejected-until-delete-frees-dataset-group).
Cause 2: CreateDatasetGroup + CreateSchema + CreateDataset(datasetType=Interactions) to ACTIVE, with no CreateDatasetImportJob at all, then CreateSolution(name=<n>, datasetGroupArn=<group>, recipeArn=arn:aws:personalize:::recipe/aws-user-personalization-v2, performAutoTraining=false, performHPO=false): the call returns 200 where AWS returns 400 InvalidInputException with the fixed readiness sentence (replay check personalize.solution-create-accepted-only-after-interactions-import-completes).
