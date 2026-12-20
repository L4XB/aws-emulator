Issue-Source: trace-sweep-divergence
Issue-Trace: textract-blueprint-schema-and-version-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-blueprint-schema-and-version-refusals textract-blueprint-version-and-update textract-blueprint-create-read-list-delete
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|CreateBlueprint|4xx->2xx|$.Message
Issue-Key: textract|CreateBlueprint|4xx->2xx|$.__type
Issue-Key: textract|CreateBlueprint|4xx->2xx|status
Issue-Key: textract|UpdateBlueprint|4xx->2xx|$.Message
Issue-Key: textract|UpdateBlueprint|4xx->2xx|$.__type
Issue-Key: textract|UpdateBlueprint|4xx->2xx|status
Issue-Key: textract|DeleteBlueprint|4xx->2xx|$
Issue-Key: textract|DeleteBlueprint|4xx->2xx|status
Issue-Key: textract|DeleteBlueprint|2xx->4xx|$
Issue-Key: textract|DeleteBlueprint|2xx->4xx|status
Issue-Key: textract|GetBlueprint|2xx->2xx|$.CreationTime
Issue-Key: textract|GetBlueprint|2xx->2xx|$.LastModifiedTime
Issue-Key: textract|GetBlueprint|2xx->2xx|$.Schema
Issue-Key: textract|ListBlueprints|2xx->2xx|$.Blueprints[*]
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: cef82a04a261a93e2c890591c06e11b8c20862ea

# Textract blueprint lifecycle accepts invalid schemas, deletes versioned blueprints and serves stale blueprint state

> _Note: this issue was identified against the code base at commit `cef82a04a261a93e2c890591c06e11b8c20862ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBlueprint

## Description
Six divergences in the blueprint control plane: two missing validations, one missing delete guard (plus the cascade it causes), one lost update, and one listing that reports a blueprint AWS's listing omits. All six are in the blueprint lifecycle the records in services/service-com-amazonaws-textract-textract/src/state/intelligence.rs back.

Cause 1 of 6: CreateBlueprint accepts a schema AWS refuses.
AWS: Smithy: CreateBlueprintRequest$Schema (BlueprintSchema, @length 1..100000) "defines the fields to extract and their expected structure"; the operation models ValidationException (httpError 400, members Message/Code). AWS validates the schema against the Textract Blueprint schema, not merely that it parses: recorded response is HTTP 400 with __type "ValidationException" and Message "The provided blueprint schema is not valid. Blueprint has invalid schema\n1 JSON schema incompatible with Textract Blueprint schema". Fixed text: the lead sentence "The provided blueprint schema is not valid." and the trailing "JSON schema incompatible with Textract Blueprint schema" detail line; the leading number on the detail line is the count of schema violations found in the submitted Schema, i.e. taken from the request, not a constant.
Emulator: HTTP 200 with a minted BlueprintArn and an empty error body — the blueprint is stored. The only check is intelligence::schema_is_an_object (intelligence.rs:1153), which accepts ANY JSON object, and create_blueprint.rs:203 refuses only a non-object with its own message "Schema must be a JSON object describing the fields to extract."
Why: a client that submits a malformed blueprint schema is told the blueprint exists; it later runs document insights under a schema AWS would never have accepted, and never sees the validation failure it must handle.
Fix: CreateBlueprint's validation — the blueprint-schema validator in state/intelligence.rs must check the schema against the Textract Blueprint schema (class/properties/inferenceType structure), not just JSON objecthood, and raise ValidationException with AWS's message.
Traces: textract-blueprint-schema-and-version-refusals#task#3.

Cause 2 of 6: UpdateBlueprint accepts the same invalid schema.
AWS: Smithy: UpdateBlueprintRequest$Schema (same BlueprintSchema target, same constraints); UpdateBlueprint models ValidationException (httpError 400). Recorded: HTTP 400, __type "ValidationException", Message "The provided blueprint schema is not valid. Blueprint has invalid schema\n1 JSON schema incompatible with Textract Blueprint schema" (same fixed text and same request-derived violation count as cause 1).
Emulator: HTTP 200 and the update is applied; the response body carries no error at all.
Why: an invalid schema can be written over a valid live blueprint, corrupting a resource projects pin to.
Fix: the same schema validator, invoked from UpdateBlueprint's validation path.
Traces: textract-blueprint-version-and-update#task#5.

Cause 3 of 6: DeleteBlueprint deletes a blueprint that still has versions.
AWS: Smithy: DeleteBlueprintRequest$BlueprintVersion — "If omitted, the entire blueprint and all of its versions are deleted" — but AWS refuses the version-less delete while immutable versions remain. Recorded: HTTP 400 with body {"__type": "ValidationException", "Message": "The blueprint cannot be deleted because one or more versions still exist."} (fixed text; note the recorded code is ValidationException, not the ConflictException the model also lists).
Emulator: HTTP 200 with an empty body, and the blueprint plus every version is removed (delete_blueprint.rs:191 calls store.remove_blueprint and only reports ResourceNotFoundException when the ARN is unknown — there is no versions-still-exist guard).
Why: a caller loses every immutable version of a blueprint on a call AWS rejects, which is unrecoverable; projects pinned to those versions then resolve to nothing.
Fix: DeleteBlueprint's handler — guard the version-less delete on the record's versions map being empty and answer the modeled refusal.
Traces: textract-blueprint-version-and-update#task#9.

Cause 4 of 6: DeleteBlueprint of an existing version then 404s (cascade of cause 3).
AWS: the version-less delete having been refused, the blueprint and its versions are still present, so deleting a named version succeeds: recorded HTTP 200 with an empty body ({}).
Emulator: HTTP 400 with {"__type": "ResourceNotFoundException", "Message": "Blueprint not found."} — the record was already destroyed by the call in cause 3.
Why: the documented per-version delete path cannot be exercised at all once the blueprint has been wrongly dropped; a client's teardown sequence fails mid-way.
Fix: follows from cause 3 (the delete guard in DeleteBlueprint's handler); re-run the step after fixing cause 3 to confirm, it is a separate replay key.
Traces: textract-blueprint-version-and-update#task#10 (also textract-blueprint-version-and-update#task#12).

Cause 5 of 6: GetBlueprint serves the creation schema after an accepted UpdateBlueprint.
AWS: Smithy: GetBlueprintResponse$Schema is required and GetBlueprint "[g]ets the details of a blueprint, including its schema"; UpdateBlueprint "[u]pdates an existing blueprint, replacing its schema". So a read after an accepted update returns the UPDATED schema. Recorded Schema at this step is the updated document (its properties carry both TrackingCode and WeightKg).
Emulator: returns the schema the blueprint was created with (properties carry TrackingCode only) — the accepted update was not persisted to the live record that GetBlueprint reads.
Why: read-after-write on a blueprint is broken: a client that updates a schema and reads it back sees the old fields, and a job run afterwards extracts the old field set.
Fix: UpdateBlueprint's state write — the live BlueprintRecord.schema must be replaced (versions keep their own snapshot), and GetBlueprint must read the live record.
Traces: textract-blueprint-version-and-update#task#6 (the same step also shows the timestamp defect filed separately).

Cause 6 of 6: ListBlueprints reports a blueprint AWS's listing does not.
AWS: Smithy: ListBlueprints "[l]ists the blueprints that are available to the caller, with optional filtering by project and resource owner"; ListBlueprintsResponse$Blueprints is required and each BlueprintSummary carries BlueprintArn/BlueprintName/BlueprintVersion/ResourceOwner. Recorded behavior only: at this step AWS answers HTTP 200 with an EMPTY Blueprints list, while at textract-blueprint-version-and-update#task#8 — a blueprint that has had a version cut — AWS does list it.
Emulator: HTTP 200 with one summary present (an ACCOUNT-owned, never-versioned blueprint), i.e. the listing selects a record AWS's listing excludes. Hypothesis: AWS's listing reports only blueprints that have at least one immutable version (or applies the step's filter differently); the emulator's intelligence.rs::listed_blueprints selects every stored record that passes the ARN/project/owner filters regardless of versioning.
Why: a client enumerating blueprints sees entries AWS does not return, so reconciliation loops act on resources the real listing omits.
Fix: ListBlueprints' selection in state/intelligence.rs::listed_blueprints — align the membership rule with the recorded listings.
Traces: textract-blueprint-create-read-list-delete#task#3 (contrast with textract-blueprint-version-and-update#task#8, where a versioned blueprint IS listed).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator:
- CreateBlueprint (textract-blueprint-schema-and-version-refusals#task#3): expected status 400 with $.__type 'ValidationException' and $.Message 'The provided blueprint schema is not valid. Blueprint has invalid schema\n1 JSON schema incompatible with Textract Blueprint schema'; got status 200 and neither key present.
- UpdateBlueprint (textract-blueprint-version-and-update#task#5): identical expectation; got status 200, no error keys.
- DeleteBlueprint (textract-blueprint-version-and-update#task#9): expected status 400 with body {'__type': 'ValidationException', 'Message': 'The blueprint cannot be deleted because one or more versions still exist.'}; got status 200 with body {}.
- DeleteBlueprint (textract-blueprint-version-and-update#task#10, also #task#12): expected status 200 with body {}; got status 400 with {'__type': 'ResourceNotFoundException', 'Message': 'Blueprint not found.'}.
- GetBlueprint (textract-blueprint-version-and-update#task#6): $.Schema expected '{"class":"ShippingLabel",..."properties":{"TrackingCode":{...},"WeightKg":{"type":"number",...}}}'; got the same document without the WeightKg property.
- ListBlueprints (textract-blueprint-create-read-list-delete#task#3): $.Blueprints[0] expected None (empty list); got one ACCOUNT-owned summary for the just-created, never-versioned blueprint.
Code: create_blueprint.rs:203 and intelligence.rs:1153 (schema_is_an_object accepts any JSON object); delete_blueprint.rs:178-198 (no versions-still-exist guard); intelligence.rs:1001-1028 (listed_blueprints).

## Steps to Reproduce
1. Replay textract-blueprint-schema-and-version-refusals: step task#3 posts CreateBlueprint with a Schema that is a JSON object but not a valid Textract Blueprint schema — the emulator answers 200 instead of a 400 ValidationException.
2. Replay textract-blueprint-version-and-update: step task#5 sends the same invalid schema to UpdateBlueprint (answered 200); step task#6 reads the blueprint back and gets the creation schema instead of the updated one; step task#9 calls DeleteBlueprint with no BlueprintVersion on a blueprint that still has a version (answered 200, record destroyed); steps task#10/task#12 then delete a named version and get ResourceNotFoundException instead of 200.
3. Replay textract-blueprint-create-read-list-delete step task#3 (ListBlueprints after a create) — the emulator lists the never-versioned blueprint where the recording returns an empty Blueprints list.
