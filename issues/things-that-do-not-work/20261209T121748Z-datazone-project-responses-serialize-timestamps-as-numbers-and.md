Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-project-rename-and-member-round-trip
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-project-rename-and-member-round-trip datazone-asset-filter-update-and-list datazone-custom-asset-type-revisions-read-back datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-glue-asset-column-filter-lifecycle datazone-glue-asset-revision-history datazone-project-data-source-listing datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetProject|2xx->2xx|$.createdAt
Issue-Key: datazone|GetProject|2xx->2xx|$.domainUnitId
Issue-Key: datazone|GetProject|2xx->2xx|$.lastUpdatedAt
Issue-Key: datazone|GetProject|2xx->2xx|$.projectType
Issue-Key: datazone|CreateProject|2xx->2xx|$.createdAt
Issue-Key: datazone|CreateProject|2xx->2xx|$.domainUnitId
Issue-Key: datazone|CreateProject|2xx->2xx|$.lastUpdatedAt
Issue-Key: datazone|UpdateProject|2xx->2xx|$.createdAt
Issue-Key: datazone|UpdateProject|2xx->2xx|$.domainUnitId
Issue-Key: datazone|UpdateProject|2xx->2xx|$.lastUpdatedAt
Issue-Key: datazone|UpdateProject|4xx->2xx|$.message
Issue-Key: datazone|UpdateProject|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|UpdateProject|4xx->2xx|status
Issue-Key: datazone|ListProjectMemberships|2xx->2xx|$.members[*]
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone project responses serialize timestamps as numbers and drop domainUnitId and projectType

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProject

## Description
Project create/read/update responses use the wrong timestamp encoding and omit identity members, a name collision is not detected, and membership listing reports the wrong owner. 5 net-new causes are bundled here.

Cause 1 of 5 — GetProject emits createdAt/lastUpdatedAt as JSON numbers and omits domainUnitId and projectType.
AWS: Smithy GetProject output declares createdAt and lastUpdatedAt as Timestamp with @timestampFormat("date-time"), i.e. a quoted string on the wire — the recording's values are strings, not numbers. The recorded body also carries domainUnitId (the project's owning domain unit) and projectType (the recording shows "V1", following the domain version).
Emulator: emits bare epoch-second numbers for both timestamps and no domainUnitId / projectType keys.
Why: an SDK that parses a date-time string fails or silently yields no timestamp; a client cannot tell which domain unit owns the project.
Fix: the project output serializer (date-time timestamp formatting) and the project state/projection for domainUnitId and projectType.
Traces: datazone-project-rename-and-member-round-trip#task#7 (also #task#9).

Cause 2 of 5 — CreateProject emits numeric createdAt/lastUpdatedAt and omits domainUnitId.
AWS: Smithy CreateProject (POST .../projects, code 201) declares the same @timestampFormat("date-time") members and the recorded 201 carries domainUnitId (the unit the project was created in — the request's domainUnitId, or the root unit when the request omits it).
Emulator: numeric timestamps, no domainUnitId.
Why: as cause 1, straight out of create — a client that stores the created project's domain unit has nothing to store.
Fix: CreateProject handler + output serializer.
Traces: datazone-asset-filter-update-and-list#setup#4 (also datazone-custom-asset-type-revisions-read-back#setup#4, datazone-form-type-create-read-delete#setup#4, datazone-glossary-term-create-and-glossary-delete#setup#4, datazone-glue-asset-column-filter-lifecycle#setup#7, datazone-glue-asset-revision-history#setup#7, datazone-project-data-source-listing#setup#5, datazone-project-rename-and-member-round-trip#task#5, #task#6, datazone-subscription-approved-then-revoked#setup#4, #setup#5).

Cause 3 of 5 — UpdateProject emits numeric timestamps and omits domainUnitId.
AWS: the recorded UpdateProject 200 carries the date-time string timestamps and domainUnitId.
Emulator: numeric createdAt/lastUpdatedAt, no domainUnitId.
Why/Fix: as cause 1, on the update path (UpdateProject output serializer).
Traces: datazone-project-rename-and-member-round-trip#task#8.

Cause 4 of 5 — UpdateProject renaming a project onto an existing project's name returns 200 instead of 409.
AWS: Smithy UpdateProject declares ConflictException (httpError 409). The recorded response is 409 with body {"message": "Conflict with project <conflicting project id>"} — fixed text "Conflict with project " plus the id of the project that already uses the name, taken from state — and an x-amzn-errortype header.
Emulator: 200, applying the duplicate name.
Why: two projects end up with the same name in one domain; a client never learns the rename collided.
Fix: the UpdateProject handler's name-uniqueness check (validation) raising ConflictException.
Traces: datazone-project-rename-and-member-round-trip#task#10.

Cause 5 of 5 — ListProjectMemberships reports the wrong member and designation.
AWS: the recorded first membership is the project creator with designation PROJECT_OWNER and memberDetails.user.userId equal to the creating user profile's id; added contributors follow.
Emulator: returns a single membership with designation PROJECT_CONTRIBUTOR for a different, emulator-generated user id — the creator's owner membership is missing.
Why: authorisation views built on project membership show no owner, and a client removing/validating the owner membership cannot find it.
Fix: the CreateProject handler's implicit PROJECT_OWNER membership in state and the ListProjectMemberships projection (resolve member user-profile ids).
Traces: datazone-project-rename-and-member-round-trip#task#13 (also #task#15).

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-project-rename-and-member-round-trip#task#7 (GetProject 200/200, 2 affected): "$.createdAt: type_mismatch (expected '1796816474', got 1796816474)", "$.lastUpdatedAt: type_mismatch", "$.domainUnitId: missing", "$.projectType: missing (expected 'V1', got None)".
- datazone-asset-filter-update-and-list#setup#4 (CreateProject 201/201, 11 affected): "$.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796816447)", "$.lastUpdatedAt: ... got 1796816447", "$.domainUnitId: missing".
- #task#8 (UpdateProject): numeric createdAt/lastUpdatedAt, domainUnitId missing.
- #task#10 (UpdateProject): "status: expected 409, got 200"; expected message 'Conflict with project 0mxg24wwl00003' and an x-amzn-errortype header, both missing.
- #task#13 (ListProjectMemberships, 2 affected): "$.members[0]: missing (expected {'designation': 'PROJECT_OWNER', 'memberDetails': {'user': {'userId': 'e398d0a2-...'}}}, got {'memberDetails': {'user': {'userId': '000001a2-5a9b-91ca-0000-000000000005'}}, 'designation': 'PROJECT_CONTRIBUTOR'})".
Model: CreateProject/GetProject createdAt & lastUpdatedAt -> Timestamp with timestampFormat "date-time"; UpdateProject declares ConflictException 409.

## Steps to Reproduce
1. POST .../projects — createdAt/lastUpdatedAt are JSON numbers (AWS sends date-time strings) and domainUnitId is absent.
2. GET the project — same, plus projectType absent.
3. Create a second project, then PUT the first with the second's name — 200 instead of 409 'Conflict with project <id>'.
4. GET .../projects/{id}/memberships — the creator's PROJECT_OWNER membership is missing.
5. Replay datazone-project-rename-and-member-round-trip step task#7 and the steps in trace_ids.
