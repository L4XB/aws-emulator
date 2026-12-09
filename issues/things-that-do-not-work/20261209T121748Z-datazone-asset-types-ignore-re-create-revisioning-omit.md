Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-custom-asset-type-revisions-read-back
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-custom-asset-type-revisions-read-back datazone-asset-attribute-metadata-put-then-batch-get datazone-asset-governed-terms-associate-disassociate datazone-asset-filter-update-and-list
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateAssetType|2xx->4xx|$.description
Issue-Key: datazone|CreateAssetType|2xx->4xx|$.domainId
Issue-Key: datazone|CreateAssetType|2xx->4xx|$.formsOutput
Issue-Key: datazone|CreateAssetType|2xx->4xx|$.name
Issue-Key: datazone|CreateAssetType|2xx->4xx|$.revision
Issue-Key: datazone|CreateAssetType|2xx->4xx|status
Issue-Key: datazone|CreateAssetType|2xx->2xx|$.formsOutput.AssetCommonDetailsForm
Issue-Key: datazone|GetAssetType|2xx->2xx|$.formsOutput.AssetCommonDetailsForm
Issue-Key: datazone|GetAssetType|2xx->2xx|$.description
Issue-Key: datazone|GetAssetType|2xx->2xx|$.revision
Issue-Key: datazone|GetAssetType|4xx->4xx|$.message
Issue-Key: datazone|DeleteAssetType|2xx->4xx|status
Issue-Key: datazone|CreateAsset|2xx->2xx|$.typeRevision
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone asset types ignore re-create revisioning, omit the implicit common-details form and mis-handle deletes

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssetType

## Description
The asset-type registry does not implement AWS's revisioning model, omits the form AWS injects into every asset type, returns the wrong not-found text, and cannot delete a type it created. 7 net-new causes are bundled here.

Cause 1 of 7 — re-creating an existing asset type returns 409 instead of creating revision 2.
AWS: Smithy CreateAssetType -> POST /v2/domains/{domainIdentifier}/asset-types, code 201. Re-posting the same type name is the documented way to publish a new revision: the recording answers 201 with revision "2" and the new description, formsOutput and name. ConflictException (409) is modeled but is NOT what AWS returns for a plain re-create.
Emulator: 409 with no body members at all.
Why: every schema evolution flow (publish v2 of a type) fails; clients see an unresolvable conflict for the supported operation.
Fix: the CreateAssetType handler — bump and return the next revision for an existing name instead of raising ConflictException.
Traces: datazone-custom-asset-type-revisions-read-back#task#7.

Cause 2 of 7 — CreateAssetType omits the implicit AssetCommonDetailsForm from formsOutput.
AWS: the recorded CreateAssetType 201 formsOutput always contains an AssetCommonDetailsForm entry {required: false, typeName: "amazon.datazone.AssetCommonDetailsFormType", typeRevision: <that managed form type's current revision>} in addition to the caller's forms. The revision value comes from the managed form type, not from the request.
Emulator: formsOutput contains only the caller's forms; AssetCommonDetailsForm is absent.
Why: clients that enumerate an asset type's forms to build an editor or validate an asset payload miss the common-details form AWS requires on every asset.
Fix: CreateAssetType handler's formsOutput assembly (inject the managed form) — not a literal copy of the recording's revision number.
Traces: datazone-custom-asset-type-revisions-read-back#task#5.

Cause 3 of 7 — GetAssetType omits the implicit AssetCommonDetailsForm.
AWS: the recorded GetAssetType 200 formsOutput carries the same AssetCommonDetailsForm entry.
Emulator: absent.
Why/Fix: as cause 2, on the read path (GetAssetType serializer / stored type record).
Traces: datazone-custom-asset-type-revisions-read-back#task#6 (also #task#9).

Cause 4 of 7 — GetAssetType returns the stale first revision after a re-create.
AWS: after the revision-2 create, the recorded GetAssetType returns revision "2" and the updated description.
Emulator: still revision "1" with the original description (a consequence of cause 1, but it is the read path that must expose the latest revision when no revision is requested).
Why: a client reading a type back after publishing a new revision silently operates on the old schema.
Fix: the asset-type state (revision history) and GetAssetType's latest-revision selection.
Traces: datazone-custom-asset-type-revisions-read-back#task#8.

Cause 5 of 7 — GetAssetType's 404 message does not match AWS.
AWS: the recorded 404 body is {"message": "The given AssetType doesn't exist. Try creating AssetType before accessing it."} — entirely fixed text for this error class; no request or state values appear in it.
Emulator: "Asset type not found".
Why: clients and test suites that match on AWS's wording do not recognise the error.
Fix: the ResourceNotFoundException message for the asset-type lookup (GetAssetType handler).
Traces: datazone-custom-asset-type-revisions-read-back#task#10 (also #task#11, #task#13).

Cause 6 of 7 — DeleteAssetType returns 404 for a type that exists.
AWS: Smithy DeleteAssetType -> DELETE .../asset-types/{identifier}, @http code 204, identifier pattern ^(?!\\.)[\\w\\.]*\\w$ (a dotted type NAME, not an id). The recording deletes the custom type created earlier in the fixture and gets 204 with an empty body.
Emulator: 404 — the handler does not resolve the type by the identifier form the create returned.
Why: teardown of a custom type is impossible, so the domain cannot be emptied and re-created types collide.
Fix: the DeleteAssetType handler's identifier resolution against asset-type state.
Traces: datazone-asset-attribute-metadata-put-then-batch-get#teardown#16 (also datazone-asset-governed-terms-associate-disassociate#teardown#28).

Cause 7 of 7 — CreateAsset returns a hardcoded typeRevision instead of the referenced type's revision.
AWS: the recorded CreateAsset 201 echoes typeRevision as the current revision of the asset type the asset was created against (the recording's asset used a managed type that stood at revision 24 at record time — that number is the recording's value, not a constant to hardcode).
Emulator: always returns typeRevision "1".
Why: a client that pins an asset to a type revision, or that compares an asset's typeRevision against the type it read, draws the wrong conclusion about schema compatibility.
Fix: the CreateAsset handler — resolve the referenced asset type and copy its current revision (Hypothesis: AWS resolves the latest revision when the request omits typeRevision; the recording shows the type's own revision, not 1).
Traces: datazone-asset-filter-update-and-list#setup#7.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-custom-asset-type-revisions-read-back#task#7 (CreateAssetType): "status: expected 201, got 409"; expected body members description 'invoice records with currency', revision '2', formsOutput{AssetCommonDetailsForm...}, name, domainId — all missing.
- #task#5 (CreateAssetType 201/201): "$.formsOutput.AssetCommonDetailsForm: missing (expected {'required': False, 'typeName': 'amazon.datazone.AssetCommonDetailsFormType', 'typeRevision': '<shaped-not-asserted>'}, got None)".
- #task#6 (GetAssetType, 2 affected): same missing form.
- #task#8 (GetAssetType): "$.revision: value_mismatch (expected '2', got '1')", description stale.
- #task#10 (GetAssetType 404/404, 3 affected): "$.message: value_mismatch (expected \"The given AssetType doesn't exist. Try creating AssetType before accessing it.\", got 'Asset type not found')".
- datazone-asset-attribute-metadata-put-then-batch-get#teardown#16 (DeleteAssetType, 2 affected): "status: expected 204, got 404".
- datazone-asset-filter-update-and-list#setup#7 (CreateAsset): "$.typeRevision: value_mismatch (expected '24', got '1')".
Model: CreateAssetType POST .../asset-types code 201; DeleteAssetType DELETE code 204 with ResourceNotFoundException 404 and ConflictException 409.

## Steps to Reproduce
1. POST .../asset-types with a name and forms; inspect formsOutput — no AssetCommonDetailsForm.
2. POST .../asset-types again with the same name and a changed description — 409 instead of 201 with revision '2'.
3. GET .../asset-types/{name} — revision '1' and the old description.
4. GET .../asset-types/{unknown} — message 'Asset type not found' instead of the AWS wording.
5. DELETE .../asset-types/{name} for a type just created — 404 instead of 204.
6. POST .../assets against a type at revision > 1 — typeRevision comes back '1'.
7. Replay datazone-custom-asset-type-revisions-read-back step task#7 and the steps in trace_ids.
