Issue-Source: trace-sweep-divergence
Issue-Trace: textract-blueprint-create-read-list-delete
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-blueprint-create-read-list-delete textract-blueprint-schema-and-version-refusals textract-blueprint-version-and-update textract-document-insights-job-start-and-status textract-project-update-lifecycle
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|CreateBlueprint|4xx->4xx|$.Message
Issue-Key: textract|GetBlueprint|4xx->4xx|$.Message
Issue-Key: textract|ListBlueprints|4xx->4xx|$.Message
Issue-Key: textract|DeleteBlueprint|4xx->4xx|$.Message
Issue-Key: textract|GetDocumentInsights|4xx->4xx|$.Message
Issue-Key: textract|UpdateProject|4xx->4xx|$.Message
Issue-Key: textract|GetProject|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: cef82a04a261a93e2c890591c06e11b8c20862ea

# Textract control-plane refusals carry emulator-authored message text instead of AWS's wording

> _Note: this issue was identified against the code base at commit `cef82a04a261a93e2c890591c06e11b8c20862ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlueprint

## Description
Seven distinct Textract control-plane refusals answer with the right HTTP status (400) and the right error code, but with a message the emulator authored rather than the sentence AWS returns. The emulator's messages are compiled-in constants in services/service-com-amazonaws-textract-textract/src/state/intelligence.rs (PROJECT_NOT_FOUND_MESSAGE, BLUEPRINT_NOT_FOUND_MESSAGE, BLUEPRINT_VERSION_NOT_FOUND_MESSAGE, BLUEPRINT_NAME_IN_USE_MESSAGE) and in the GetDocumentInsights handler. Every recorded message below is ENTIRELY FIXED TEXT for its error class: it names no resource, ARN, name or id, because the identifier the caller sent is already in its own request. There are no variable parts to fill from the request or from state, so the requirement is the literal sentence.

Cause 1 of 7: CreateBlueprint, duplicate blueprint name.
AWS: Smithy: CreateBlueprint errors include ConflictException ("Updating or deleting a resource can cause an inconsistent state", httpError 400, members Message/Code); CreateBlueprintRequest$BlueprintName is documented "A unique name for the blueprint." The model does not state the message text, so recorded behavior only: HTTP 400 with Message "A blueprint with the same name already exists." (fixed text, no variable parts).
Emulator: HTTP 400 with Message "A blueprint with that name already exists." (BLUEPRINT_NAME_IN_USE_MESSAGE, intelligence.rs).
Why: a client that matches on the refusal sentence (log assertions, user-facing surfacing, test fixtures) sees text AWS never emits, so name-collision handling that keys on the message does not fire.
Fix: the message constant behind CreateBlueprint's ConflictException in the service's shared refusal text (state/intelligence.rs).
Traces: textract-blueprint-create-read-list-delete#task#4 (also textract-blueprint-schema-and-version-refusals#task#2).

Cause 2 of 7: GetBlueprint, BlueprintArn that names no blueprint.
AWS: Smithy: GetBlueprint errors include ResourceNotFoundException ("Returned when an operation tried to access a nonexistent resource", httpError 400). Message text is recorded behavior only: HTTP 400, Message "The requested blueprint was not found." (fixed text).
Emulator: HTTP 400, Message "Blueprint not found." (BLUEPRINT_NOT_FOUND_MESSAGE via intelligence::blueprint_not_found()).
Why: same as cause 1 — the refusal reads differently from AWS for every blueprint read of a deleted or unknown ARN.
Fix: the same shared not-found message constant.
Traces: textract-blueprint-create-read-list-delete#task#6 (also textract-blueprint-schema-and-version-refusals#task#5, textract-blueprint-version-and-update#task#11, textract-blueprint-version-and-update#task#13).

Cause 3 of 7: ListBlueprints, BlueprintArn filter naming no blueprint.
AWS: Smithy: ListBlueprints errors include ResourceNotFoundException (httpError 400). Recorded behavior only: HTTP 400, Message "The requested blueprint was not found."
Emulator: HTTP 400, Message "Blueprint not found." (list_blueprints.rs returns intelligence::blueprint_not_found() when the filter resolves to nothing).
Why: as above, for the filtered-listing path.
Fix: the same shared not-found message constant.
Traces: textract-blueprint-create-read-list-delete#task#7.

Cause 4 of 7: DeleteBlueprint, BlueprintVersion the blueprint never had.
AWS: Smithy: DeleteBlueprintRequest$BlueprintVersion is "The version of the blueprint to delete"; the operation models ResourceNotFoundException (httpError 400). Recorded behavior only: HTTP 400, Message "The requested blueprint version was not found." (fixed text).
Emulator: HTTP 400, Message "Blueprint version not found." (BLUEPRINT_VERSION_NOT_FOUND_MESSAGE).
Why: a caller cannot distinguish AWS's version-not-found wording from the emulator's.
Fix: the same shared refusal text module.
Traces: textract-blueprint-schema-and-version-refusals#task#6.

Cause 5 of 7: GetDocumentInsights, JobArn that names no job.
AWS: Smithy: GetDocumentInsights errors include InvalidJobIdException and ValidationException (both httpError 400). Recorded behavior only: HTTP 400, Message "The requested job was not found." (fixed text).
Emulator: HTTP 400, Message "Request has invalid Job Id" — the async-analysis wording of the older Get* operations, not the insights wording.
Why: a client polling a job it no longer holds sees a message AWS does not emit for this operation.
Fix: the message the GetDocumentInsights handler builds for an unknown JobArn.
Traces: textract-document-insights-job-start-and-status#task#7.

Cause 6 of 7: UpdateProject, ProjectArn that names no project.
AWS: Smithy: UpdateProject errors include ResourceNotFoundException (httpError 400). Recorded behavior only: HTTP 400, Message "The requested project was not found." (fixed text).
Emulator: HTTP 400, Message "Project not found." (PROJECT_NOT_FOUND_MESSAGE via intelligence::project_not_found()).
Why: as above, for every project-addressed write.
Fix: the shared project not-found message constant.
Traces: textract-project-update-lifecycle#task#9.

Cause 7 of 7: GetProject, ProjectArn that names no project.
AWS: as cause 6 — Smithy GetProject models ResourceNotFoundException (httpError 400); recorded Message "The requested project was not found."
Emulator: HTTP 400, Message "Project not found."
Why: as above, for every project read.
Fix: the shared project not-found message constant.
Traces: textract-project-update-lifecycle#task#11.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, mismatch clusters (status and __type matched in every one; only $.Message diverged):
- CreateBlueprint 400: expected $.Message 'A blueprint with the same name already exists.', got 'A blueprint with that name already exists.' (textract-blueprint-create-read-list-delete#task#4, 2 steps affected)
- GetBlueprint 400: expected 'The requested blueprint was not found.', got 'Blueprint not found.' (textract-blueprint-create-read-list-delete#task#6, 4 steps affected)
- ListBlueprints 400: expected 'The requested blueprint was not found.', got 'Blueprint not found.' (textract-blueprint-create-read-list-delete#task#7)
- DeleteBlueprint 400: expected 'The requested blueprint version was not found.', got 'Blueprint version not found.' (textract-blueprint-schema-and-version-refusals#task#6)
- GetDocumentInsights 400: expected 'The requested job was not found.', got 'Request has invalid Job Id' (textract-document-insights-job-start-and-status#task#7)
- UpdateProject 400: expected 'The requested project was not found.', got 'Project not found.' (textract-project-update-lifecycle#task#9)
- GetProject 400: expected 'The requested project was not found.', got 'Project not found.' (textract-project-update-lifecycle#task#11)
Source of the emulator strings: services/service-com-amazonaws-textract-textract/src/state/intelligence.rs lines 142, 146, 150, 162.

## Steps to Reproduce
1. Replay fixture textract-blueprint-create-read-list-delete and compare step task#4 (CreateBlueprint with a name already taken) and task#6/task#7 (GetBlueprint/ListBlueprints on a deleted blueprint ARN).
2. Replay textract-blueprint-schema-and-version-refusals step task#6 (DeleteBlueprint naming a version that was never cut).
3. Replay textract-document-insights-job-start-and-status step task#7 (GetDocumentInsights on an unknown JobArn).
4. Replay textract-project-update-lifecycle steps task#9 and task#11 (UpdateProject/GetProject on a deleted ProjectArn).
Each returns HTTP 400 with the correct __type but with the emulator's own message string in $.Message.
