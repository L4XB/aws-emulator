Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-form-type-create-read-delete
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|DeleteFormType|4xx->2xx|$
Issue-Key: datazone|DeleteFormType|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|DeleteFormType|4xx->2xx|status
Issue-Key: datazone|GetFormType|2xx->2xx|$.imports
Issue-Key: datazone|CreateFormType|2xx->2xx|$.revision
Issue-Key: datazone|GetFormType|2xx->2xx|$.revision
Issue-Key: datazone|GetFormType|2xx->2xx|$.status
Issue-Key: datazone|DeleteGlossaryTerm|4xx->2xx|$
Issue-Key: datazone|DeleteGlossaryTerm|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|DeleteGlossaryTerm|4xx->2xx|status
Issue-Key: datazone|GetGlossaryTerm|2xx->2xx|$.updatedAt
Issue-Key: datazone|GetGlossaryTerm|2xx->2xx|$.updatedBy
Issue-Key: datazone|CreateGlossaryTerm|4xx->4xx|$.message
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|$.domainId
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|$.glossaryId
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|$.id
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|$.longDescription
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|$.name
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|$.shortDescription
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|$.status
Issue-Key: datazone|UpdateGlossaryTerm|2xx->4xx|status
Issue-Key: datazone|DeleteGlossaryTerm|2xx->4xx|$
Issue-Key: datazone|DeleteGlossaryTerm|2xx->4xx|status
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone form types and glossary terms lack revisioning and delete guards so enabled entities are destroyed

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteFormType

## Description
Both typed-metadata registries (form types and glossary terms) delete entities AWS refuses to delete while they are ENABLED, do not revision a re-create, and drop audit/collection members. 10 net-new causes are bundled here.

Cause 1 of 10 — DeleteFormType deletes an ENABLED form type instead of refusing.
AWS: Smithy DeleteFormType -> DELETE .../form-types/{formTypeIdentifier}, @http code 204, declares ValidationException (400). The recording refuses the delete of an enabled form type with 400 and body {"message": "FormType <formTypeName> should be disabled to Delete"} — fixed text "FormType " ... " should be disabled to Delete" with the requested form-type name interpolated from the request.
Emulator: 204 with an empty body; the form type is gone.
Why: destructive — an enabled form type referenced by live asset types is removed, and the client never learns it had to disable it first.
Fix: the DeleteFormType handler's status guard (validation) before the state delete.
Traces: datazone-form-type-create-read-delete#task#9.

Cause 2 of 10 — GetFormType omits imports.
AWS: the recorded GetFormType 200 carries imports as an empty list when the form type imports nothing.
Emulator: the key is absent.
Why: a client iterating imports gets null and must special-case it; absent is not the same as empty.
Fix: GetFormType output serializer (always project imports).
Traces: datazone-form-type-create-read-delete#task#6 (also #task#7).

Cause 3 of 10 — re-creating a form type does not bump revision.
AWS: the recorded CreateFormType for an existing name returns revision "2" (next revision of that form type).
Emulator: returns revision "1" again.
Why: schema evolution of a form type is invisible; clients cannot pin or compare revisions.
Fix: the CreateFormType handler's revision allocation in form-type state.
Traces: datazone-form-type-create-read-delete#task#10.

Cause 4 of 10 — GetFormType returns the stale revision after a re-create (and omits imports).
AWS: the recorded GetFormType after the second create returns revision "2" and imports [].
Emulator: revision "1", imports absent.
Why: as cause 3, on the read path.
Fix: form-type revision state + GetFormType serializer.
Traces: datazone-form-type-create-read-delete#task#11.

Cause 5 of 10 — GetFormType reports DISABLED for a form type AWS reports ENABLED (and omits imports).
AWS: the recorded GetFormType returns status ENABLED for the newly (re-)created form type; FormTypeStatus flips to DISABLED only when the caller disables it.
Emulator: status DISABLED, imports absent.
Why: a client gates deletes and asset-type edits on the ENABLED status; the wrong status inverts that decision.
Fix: the CreateFormType handler's initial status in state (and the GetFormType projection).
Traces: datazone-form-type-create-read-delete#task#12.

Cause 6 of 10 — DeleteGlossaryTerm deletes an ENABLED glossary term instead of refusing.
AWS: the recorded DeleteGlossaryTerm for an ENABLED term is 400 with body {"message": "Can't delete an Enabled glossary term"} — fixed text, no variable parts.
Emulator: 204 and the term is deleted.
Why: destructive and state-corrupting — the fixture's later UpdateGlossaryTerm/DeleteGlossaryTerm then fail (causes 9 and 10).
Fix: the DeleteGlossaryTerm handler's status guard (validation).
Traces: datazone-glossary-term-create-and-glossary-delete#task#11.

Cause 7 of 10 — GetGlossaryTerm omits updatedAt and updatedBy.
AWS: the recorded GetGlossaryTerm 200 carries updatedAt and updatedBy for a term that has been written.
Emulator: both keys absent.
Why: audit/change-detection clients see no modification metadata.
Fix: glossary-term state (update stamps) + GetGlossaryTerm serializer.
Traces: datazone-glossary-term-create-and-glossary-delete#task#7.

Cause 8 of 10 — CreateGlossaryTerm's 409 message does not match AWS.
AWS: the recorded conflict body is {"message": "Conflict with glossaryTerm <existing term id>"} — fixed text "Conflict with glossaryTerm " plus the id of the conflicting term, taken from emulator state.
Emulator: 409 with "Glossary term <id> already uses this name in glossary <glossaryId>".
Why: clients that parse the conflicting entity out of AWS's message (or match its wording) fail.
Fix: the ConflictException message in the CreateGlossaryTerm handler.
Traces: datazone-glossary-term-create-and-glossary-delete#task#8.

Cause 9 of 10 — UpdateGlossaryTerm 404s because the term was wrongly deleted.
AWS: the recorded UpdateGlossaryTerm returns 200 with the term's domainId, glossaryId, id, name, shortDescription, longDescription and status DISABLED.
Emulator: 404 with no body members — the term no longer exists (consequence of cause 6, but it is a separate failing step a fixer must re-run).
Why: the whole disable-then-update flow is unavailable.
Fix: fixing cause 6 restores the state; verify UpdateGlossaryTerm's own read path and output projection.
Traces: datazone-glossary-term-create-and-glossary-delete#task#12.

Cause 10 of 10 — the intended DeleteGlossaryTerm then returns 404 with a body where AWS returns 204 empty.
AWS: the recorded delete of the DISABLED term is 204 with an empty body.
Emulator: 404 with {"message": "The given GlossaryTerm doesn't exist. Try creating GlossaryTerm before accessing it."}.
Why: the delete that should succeed fails; teardown leaves the glossary unremovable.
Fix: as cause 6 (state), plus confirm DeleteGlossaryTerm returns 204 with no body on success.
Traces: datazone-glossary-term-create-and-glossary-delete#task#13.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-form-type-create-read-delete#task#9 (DeleteFormType): "status: expected 400, got 204"; expected {'message': 'FormType sim2realprobeformc95e934a03 should be disabled to Delete'}, actual {}.
- #task#6 (GetFormType, 2 affected): "$.imports: missing (expected [], got None)".
- #task#10 (CreateFormType): "$.revision: value_mismatch (expected '2', got '1')".
- #task#11 (GetFormType): imports missing + revision '2' vs '1'.
- #task#12 (GetFormType): "$.status: value_mismatch (expected 'ENABLED', got 'DISABLED')" + imports missing.
- datazone-glossary-term-create-and-glossary-delete#task#11 (DeleteGlossaryTerm): "status: expected 400, got 204"; expected {'message': "Can't delete an Enabled glossary term"}, actual {}.
- #task#7 (GetGlossaryTerm): updatedAt/updatedBy missing.
- #task#8 (CreateGlossaryTerm 409/409): expected 'Conflict with glossaryTerm 0mxg2fmws00005', actual 'Glossary term 0mxg2fmws00005 already uses this name in glossary 0mxg2fmwl00004'.
- #task#12 (UpdateGlossaryTerm): "status: expected 200, got 404" with all body members missing.
- #task#13 (DeleteGlossaryTerm): "status: expected 204, got 404" with body message "The given GlossaryTerm doesn't exist...".
Model: DeleteFormType DELETE .../form-types/{formTypeIdentifier} code 204 with ValidationException 400 and ConflictException 409.

## Steps to Reproduce
1. Create a form type, GET it (imports absent, status DISABLED instead of ENABLED), re-create it (revision stays '1').
2. DELETE the ENABLED form type — 204 instead of 400 'FormType <name> should be disabled to Delete'.
3. Create a glossary and an ENABLED glossary term; GET it (updatedAt/updatedBy absent); create a second term with the same name (409 message wording differs).
4. DELETE the ENABLED term — 204 instead of 400 "Can't delete an Enabled glossary term"; then PUT and DELETE the term — both 404.
5. Replay datazone-form-type-create-read-delete step task#9 and the steps in trace_ids.
