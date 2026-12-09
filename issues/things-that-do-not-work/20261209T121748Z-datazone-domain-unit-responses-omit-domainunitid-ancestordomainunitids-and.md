Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-domain-unit-child-create-read-list-delete
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-domain-unit-child-create-read-list-delete datazone-domain-unit-hierarchy datazone-domain-unit-owner-add-list-remove datazone-update-domain-unit-renames-and-redescribes datazone-root-domain-unit-owner-handover
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.ancestorDomainUnitIds
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.domainUnitId
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.lastUpdatedAt
Issue-Key: datazone|CreateDomainUnit|2xx->2xx|$.domainUnitId
Issue-Key: datazone|ListDomainUnitsForParent|2xx->2xx|$.items[*].domainUnitId
Issue-Key: datazone|CreateDomainUnit|2xx->2xx|$.ancestorDomainUnitIds[*]
Issue-Key: datazone|CreateDomainUnit|4xx->4xx|$.message
Issue-Key: datazone|CreateDomainUnit|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: datazone|CreateDomainUnit|4xx->4xx|status
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.description
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.owners[*].user.userId
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.name
Issue-Key: datazone|ListDomainUnitsForParent|2xx->2xx|$.items[*]
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone domain unit responses omit domainUnitId, ancestorDomainUnitIds and lastUpdatedAt and ignore updates

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainUnit

## Description
The domain-unit surface drops identity/audit members from every response shape, orders the ancestor chain the wrong way, never applies UpdateDomainUnit, and classifies an unknown parent as a validation error. 8 net-new causes are bundled here.

Cause 1 of 8 — GetDomainUnit omits domainUnitId, ancestorDomainUnitIds and lastUpdatedAt.
AWS: Smithy GetDomainUnit -> GET /v2/domains/{domainIdentifier}/domain-units/{identifier}, 200, declares lastUpdatedAt (UpdatedAt timestamp). The recorded body additionally carries domainUnitId (same value as id) and ancestorDomainUnitIds, the chain of parent domain-unit ids — both recorded behavior only, not in the on-disk model. ancestorDomainUnitIds holds ids from the caller's own hierarchy; the recording's ids are one run's values.
Emulator: all three keys absent.
Why: a client walking the domain-unit tree from GetDomainUnit has no parent chain and no way to detect a change (lastUpdatedAt null).
Fix: the GetDomainUnit output serializer plus the domain-unit state record (ancestor chain, lastUpdatedAt).
Traces: datazone-domain-unit-child-create-read-list-delete#task#5 (also datazone-domain-unit-hierarchy#task#6).

Cause 2 of 8 — CreateDomainUnit omits domainUnitId.
AWS: Smithy CreateDomainUnit -> POST .../domain-units, code 201, output requires id and ancestorDomainUnitIds. The recorded 201 also carries domainUnitId duplicating id (recorded behavior only).
Emulator: domainUnitId absent.
Why: callers that key off domainUnitId (the member the rest of the DataZone API uses for this entity) read null straight out of create.
Fix: CreateDomainUnit output serializer.
Traces: datazone-domain-unit-child-create-read-list-delete#task#4 (also datazone-domain-unit-hierarchy#task#5, datazone-domain-unit-owner-add-list-remove#setup#5, datazone-update-domain-unit-renames-and-redescribes#setup#4).

Cause 3 of 8 — ListDomainUnitsForParent items omit domainUnitId.
AWS: the recorded page entries carry domainUnitId alongside id and name (recorded behavior only).
Emulator: each item has only name and id.
Why: paging the tree then fetching children by domainUnitId is impossible.
Fix: the ListDomainUnitsForParent summary serializer.
Traces: datazone-domain-unit-child-create-read-list-delete#task#6 (also datazone-domain-unit-hierarchy#task#8).

Cause 4 of 8 — CreateDomainUnit returns ancestorDomainUnitIds in the wrong order (and omits domainUnitId).
AWS: the recorded ancestorDomainUnitIds for a grandchild unit lists the chain root-first — the root domain unit before the intermediate parent — i.e. [root, parent].
Emulator: emits the reverse ([parent, root]) and omits domainUnitId.
Why: a client that reads element 0 as the root (or renders a breadcrumb from the list) shows the hierarchy upside down.
Fix: the CreateDomainUnit handler's ancestor-chain construction.
Traces: datazone-domain-unit-hierarchy#task#7.

Cause 5 of 8 — CreateDomainUnit under a non-existent parent returns 400 ValidationException instead of 403.
AWS: Smithy CreateDomainUnit declares AccessDeniedException (httpError 403). The recording returns 403 with message "User is not permitted to perform operation: CreateDomainUnit, or the requested resource does not exist" — fixed text apart from the operation name, which is the operation being called (CreateDomainUnit here).
Emulator: 400, x-amzn-errortype ValidationException, message "parentDomainUnitIdentifier does not name a domain unit in this domain".
Why: AWS deliberately conflates "not permitted" and "does not exist" at 403; a client that treats 400 as a bad-request bug (not a permissions/existence problem) reports the wrong failure to its user.
Fix: the CreateDomainUnit handler's parent lookup — raise AccessDeniedException with the recorded message instead of a ValidationException.
Traces: datazone-domain-unit-hierarchy#task#10.

Cause 6 of 8 — GetDomainUnit on the ROOT domain unit omits description, domainUnitId, ancestorDomainUnitIds and lastUpdatedAt.
AWS: the recorded root unit carries description "Root Domain Unit" (the fixed description AWS gives the auto-created root), ancestorDomainUnitIds [] (empty for the root), domainUnitId and lastUpdatedAt.
Emulator: all four absent. (The stale owners value in this cluster is the separate owner-handover cause, filed in the entity-owner issue.)
Why: clients identify the root unit by its empty ancestor list and its description; neither is available.
Fix: root domain-unit seeding in domain state + GetDomainUnit serializer.
Traces: datazone-root-domain-unit-owner-handover#task#9.

Cause 7 of 8 — UpdateDomainUnit does not persist name/description.
AWS: after a successful UpdateDomainUnit, the recorded GetDomainUnit returns the updated name and description (the recording's "updated description" and renamed unit are its values; the requirement is read-after-write).
Emulator: GetDomainUnit still returns the original name and description (plus the missing members of cause 1).
Why: a rename silently does nothing; read-after-write consistency is broken.
Fix: the UpdateDomainUnit handler's write into domain-unit state.
Traces: datazone-update-domain-unit-renames-and-redescribes#task#6 (also #task#9).

Cause 8 of 8 — ListDomainUnitsForParent returns the stale pre-update name (and omits domainUnitId).
AWS: the recorded page entry shows the renamed unit's new name together with domainUnitId and id.
Emulator: the item still shows the old name and has no domainUnitId.
Why: the list view and the entity never converge after an update.
Fix: same state write as cause 7, plus the summary serializer of cause 3.
Traces: datazone-update-domain-unit-renames-and-redescribes#task#7.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-domain-unit-child-create-read-list-delete#task#5 (GetDomainUnit 200/200): "$.ancestorDomainUnitIds: missing (expected ['0mxg2v9i400002'], got None)", "$.domainUnitId: missing", "$.lastUpdatedAt: missing".
- #task#4 (CreateDomainUnit 201/201, 4 affected): "$.domainUnitId: missing (expected '<shaped-not-asserted>', got None)".
- #task#6 (ListDomainUnitsForParent): "$.items[0].domainUnitId: missing".
- datazone-domain-unit-hierarchy#task#7 (CreateDomainUnit): "$.ancestorDomainUnitIds[0]: value_mismatch (expected '0mxg2anku00002', got '0mxg2argi00003')" and the mirrored [1], plus domainUnitId missing.
- datazone-domain-unit-hierarchy#task#10 (CreateDomainUnit): "status: expected 403, got 400"; expected message 'User is not permitted to perform operation: CreateDomainUnit, or the requested resource does not exist', actual 'parentDomainUnitIdentifier does not name a domain unit in this domain', actual errortype ValidationException.
- datazone-root-domain-unit-owner-handover#task#9 (GetDomainUnit): ancestorDomainUnitIds [] , description 'Root Domain Unit', domainUnitId, lastUpdatedAt all missing.
- datazone-update-domain-unit-renames-and-redescribes#task#6 (GetDomainUnit): description 'updated description' vs 'original description', name renamed vs original, ancestorDomainUnitIds/domainUnitId/lastUpdatedAt missing.
- #task#7 (ListDomainUnitsForParent): item still 'sim2real-unit-96efc3ef' with no domainUnitId.
Model: GetDomainUnit declares lastUpdatedAt; CreateDomainUnit declares AccessDeniedException httpError 403 and requires ancestorDomainUnitIds.

## Steps to Reproduce
1. POST .../domain-units under the root unit: the 201 has no domainUnitId.
2. GET that unit: no domainUnitId, no ancestorDomainUnitIds, no lastUpdatedAt.
3. Create a grandchild unit and compare ancestorDomainUnitIds order with the recorded root-first order.
4. POST .../domain-units with a parentDomainUnitIdentifier that does not exist: 400 ValidationException instead of 403 AccessDeniedException.
5. PUT the unit with a new name/description, then GET and LIST it: the old values persist.
6. Replay datazone-domain-unit-child-create-read-list-delete step task#5 and the steps in trace_ids.
