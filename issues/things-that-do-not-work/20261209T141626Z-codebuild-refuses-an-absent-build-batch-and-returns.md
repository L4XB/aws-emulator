Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-delete-build-batch-id-min-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-delete-build-batch-id-min-length codebuild-create-project-service-role-min-length
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|DeleteBuildBatch|2xx->4xx|$.buildsDeleted
Issue-Key: codebuild|DeleteBuildBatch|2xx->4xx|$.buildsNotDeleted
Issue-Key: codebuild|DeleteBuildBatch|2xx->4xx|status
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projectsNotFound[*]
Issue-Key: codebuild|BatchGetProjects|2xx->2xx|$.projects[*]
Issue-Commit: 5580c611ba45c8f94725b728563a29fb29c380e6

# CodeBuild refuses an absent build batch and returns a project that should be reported not found

> _Note: this issue was identified against the code base at commit `5580c611ba45c8f94725b728563a29fb29c380e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBuildBatch

## Description
Two divergences where the emulator's state handling, not its validation, is wrong: a delete of an unknown build batch is refused instead of succeeding idempotently, and a project that should be absent is returned as existing.

Cause 1 of 2 — DeleteBuildBatch on a build-batch id that does not exist is refused with 400 instead of answering 200.
AWS: Smithy: DeleteBuildBatch.id is required and targets NonEmptyString (@length min 1); output DeleteBuildBatchOutput carries statusCode, buildsDeleted (BuildIds) and buildsNotDeleted (BuildsNotDeleted), and the only modeled error is InvalidInputException — there is no not-found error on this operation. Recorded behavior: for a well-formed id naming no existing batch AWS answers 200 with both buildsDeleted and buildsNotDeleted present and empty, i.e. the delete is idempotent.
Emulator: 400, with $.buildsDeleted and $.buildsNotDeleted both absent.
Why: a client cleaning up (or retrying a delete that already succeeded) gets a hard failure where AWS reports success with nothing deleted, so idempotent teardown paths abort. The operation has no modeled not-found error, so the 400 cannot even be classified by a client reading the model.
Fix: DeleteBuildBatch's handler/state — an id that resolves to no batch must return the empty-lists success rather than an error.
Traces: codebuild-delete-build-batch-id-min-length#task#2.

Cause 2 of 2 — BatchGetProjects returns a project that AWS reports in projectsNotFound.
AWS: Smithy: BatchGetProjects.names targets ProjectNames (required) and the output carries projects (Projects) and projectsNotFound (ProjectNames). Recorded behavior: for the queried name AWS returns no entry in `projects` and lists that name in `projectsNotFound` — the project is not present in the account's state at this point in the fixture.
Emulator: returns a full project object in $.projects[0] for that name and omits the name from $.projectsNotFound, so the lists disagree with AWS in both directions. (The returned object's generated values — arn, created/lastModified timestamps, the probe name — are environment-specific and are not the requirement; the requirement is which of the two output lists the name lands in.)
Why: a client that uses projectsNotFound to decide whether to create a project skips the create, and one that reads projects[0] operates on a project AWS says does not exist. The divergence is a state divergence — the emulator retained or admitted a project AWS did not — so every subsequent step in such a flow is built on the wrong inventory.
Fix: BatchGetProjects' handler and the project state it reads — a name with no live project must be partitioned into projectsNotFound.
Traces: codebuild-create-project-service-role-min-length#task#7.

## Evidence
Cluster 17: expected_status 200 / actual_status 400 on DeleteBuildBatch, with $.buildsDeleted (expected []) and $.buildsNotDeleted (expected []) both missing from the emulator's response. Cluster 16: expected_status 200 / actual_status 200 on BatchGetProjects, with $.projects[0] 'extra' (the emulator returned a complete project object where the recording has none) and $.projectsNotFound[1] missing (the recording lists the queried project name there).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture codebuild-delete-build-batch-id-min-length step task#2: DeleteBuildBatch with a well-formed id that names no existing batch — expect 200 with buildsDeleted: [] and buildsNotDeleted: [], observe 400.
3. Replay fixture codebuild-create-project-service-role-min-length step task#7: BatchGetProjects for the fixture's project names — expect the probe name under projectsNotFound and no entry under projects, observe the project returned in projects[0].
