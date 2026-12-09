Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-domain-unit-owner-add-list-remove
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-domain-unit-owner-add-list-remove datazone-root-domain-unit-owner-handover datazone-iam-role-user-profile-read-by-id-and-arn datazone-iam-role-user-profile-register-and-get datazone-project-rename-and-member-round-trip
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListEntityOwners|2xx->2xx|$.owners[*]
Issue-Key: datazone|GetUserProfile|2xx->4xx|$.details
Issue-Key: datazone|GetUserProfile|2xx->4xx|$.domainId
Issue-Key: datazone|GetUserProfile|2xx->4xx|$.id
Issue-Key: datazone|GetUserProfile|2xx->4xx|$.status
Issue-Key: datazone|GetUserProfile|2xx->4xx|$.type
Issue-Key: datazone|GetUserProfile|2xx->4xx|status
Issue-Key: datazone|AddEntityOwner|4xx->2xx|$
Issue-Key: datazone|AddEntityOwner|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|AddEntityOwner|4xx->2xx|status
Issue-Key: datazone|RemoveEntityOwner|4xx->2xx|$
Issue-Key: datazone|RemoveEntityOwner|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|RemoveEntityOwner|4xx->2xx|status
Issue-Key: datazone|ListEntityOwners|2xx->2xx|$.owners[*].user.userId
Issue-Key: datazone|CreateUserProfile|2xx->2xx|$.details.iam.principalId
Issue-Key: datazone|GetUserProfile|2xx->2xx|$.details.iam.principalId
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone entity owners and IAM user profiles are stored unresolved and owner guards are missing

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddEntityOwner

## Description
Ownership changes are stored as raw request input instead of resolved user profiles, the owner list never converges, and the two owner-list guards AWS enforces are absent. 7 net-new causes are bundled here.

Cause 1 of 7 — ListEntityOwners returns the raw IAM role ARN instead of the owner's user-profile id.
AWS: AddEntityOwner with an IAM principal implicitly materialises a user profile; the recorded ListEntityOwners returns owners as {"user": {"userId": <user-profile id>}} — a UserProfileId (the UUID-shaped id GetUserProfile returns), never the ARN that was passed in. The ids in the recording are one run's values.
Emulator: returns {"user": {"userId": "arn:aws:iam::...:role/..."}}, i.e. echoes the request's ARN, and orders it ahead of the pre-existing owner.
Why: a client that feeds a listed userId back into GetUserProfile/RemoveEntityOwner with the UserProfileId form gets a mismatch; owner identity is not stable.
Fix: the AddEntityOwner handler must resolve the principal to (or create) a user profile and store its id; ListEntityOwners serializes that id.
Traces: datazone-domain-unit-owner-add-list-remove#task#9.

Cause 2 of 7 — GetUserProfile 404s for the profile AddEntityOwner should have created.
AWS: Smithy GetUserProfile -> GET /v2/domains/{domainIdentifier}/user-profiles/{userIdentifier} (the identifier pattern accepts an IAM ARN), 200 with domainId, id, type IAM, status ACTIVATED and details.iam.{arn, principalId}.
Emulator: 404 — no profile exists for the role that was just added as an owner.
Why: a client cannot read back the identity it just granted ownership to; permission-management flows abort.
Fix: the AddEntityOwner handler's user-profile materialisation (state), which GetUserProfile then reads.
Traces: datazone-domain-unit-owner-add-list-remove#task#8.

Cause 3 of 7 — AddEntityOwner for an existing owner returns 201 instead of 400.
AWS: Smithy AddEntityOwner declares ValidationException (httpError 400) and @http code 201 for the success path. The recording for a duplicate owner is 400 with body {"message": "Owner already exists"} — fixed text, no variable parts.
Emulator: 201 with an empty body, silently adding the owner again.
Why: an idempotency-naive client never learns the grant was redundant, and the owner list can grow duplicates past the modeled max of 20.
Fix: the AddEntityOwner handler's duplicate check (validation), returning ValidationException 400 "Owner already exists".
Traces: datazone-domain-unit-owner-add-list-remove#task#10.

Cause 4 of 7 — RemoveEntityOwner for a principal that is not an owner returns 204 instead of 400.
AWS: Smithy RemoveEntityOwner -> @http code 204, declares ValidationException (400). The recording returns 400 with body {"message": "The owner is not present in the list of owners associated with the domain unit."} — fixed text, no variable parts.
Emulator: 204 with an empty body.
Why: a revoke against the wrong principal reports success, so a client believes access was removed when it was not.
Fix: the RemoveEntityOwner handler's membership check (validation).
Traces: datazone-domain-unit-owner-add-list-remove#task#13.

Cause 5 of 7 — after an owner handover, ListEntityOwners still reports the previous owner.
AWS: the recorded ListEntityOwners after AddEntityOwner+RemoveEntityOwner on the root domain unit reports only the new owner's user-profile id; the fixture polls for it.
Emulator: keeps returning the original owner id for 30 poll attempts — the handover was never applied to state.
Why: ownership of the root domain unit is the root of DataZone authorisation; a lost handover leaves the wrong principal in control.
Fix: the Add/RemoveEntityOwner handlers' writes into domain-unit owner state.
Traces: datazone-root-domain-unit-owner-handover#task#8.

Cause 6 of 7 — CreateUserProfile omits details.iam.principalId.
AWS: Smithy CreateUserProfile returns details (UserProfileDetails); the recorded IAM variant carries details.iam.principalId (the principal's unique id) next to details.iam.arn. The recorded id is one run's value.
Emulator: details.iam has no principalId key.
Why: callers that correlate DataZone profiles with CloudTrail/IAM by principalId get null.
Fix: the CreateUserProfile handler's IAM detail construction (state) + serializer.
Traces: datazone-iam-role-user-profile-read-by-id-and-arn#task#5 (also datazone-iam-role-user-profile-register-and-get#task#5, datazone-project-rename-and-member-round-trip#task#11).

Cause 7 of 7 — GetUserProfile omits details.iam.principalId.
AWS: the recorded GetUserProfile (by id and by ARN) carries details.iam.principalId.
Emulator: key absent on both lookup forms.
Why: as cause 6, on the read path.
Fix: GetUserProfile output serializer / profile state.
Traces: datazone-iam-role-user-profile-read-by-id-and-arn#task#6 (also #task#7, datazone-iam-role-user-profile-register-and-get#task#6, #task#7).

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-domain-unit-owner-add-list-remove#task#9 (ListEntityOwners 200/200): "$.owners[0]: extra (expected {'user': {'userId': 'e398d0a2-...-0b9c1d2e3f40'}}, got {'user': {'userId': 'arn:aws:iam::000000000000:role/sim2real-probe-dzowner-c72ca34a'}})".
- #task#8 (GetUserProfile): "status: expected 200, got 404"; expected details.iam.arn/principalId, id, status ACTIVATED, type IAM.
- #task#10 (AddEntityOwner): "status: expected 400, got 201"; expected body {'message': 'Owner already exists'}, actual {}.
- #task#13 (RemoveEntityOwner): "status: expected 400, got 204"; expected {'message': 'The owner is not present in the list of owners associated with the domain unit.'}, actual {}.
- datazone-root-domain-unit-owner-handover#task#8 (ListEntityOwners): "$.owners[0].user.userId: poll: not in ['000001a2-5aad-0b3a-0000-000000000003'] after 30 attempt(s)" — emulator kept the old id.
- datazone-iam-role-user-profile-read-by-id-and-arn#task#5 (CreateUserProfile 201/201, 3 affected) and #task#6 (GetUserProfile, 4 affected): "$.details.iam.principalId: missing".
Model: AddEntityOwner @http 201 + ValidationException 400; RemoveEntityOwner @http 204 + ValidationException 400; GetUserProfile 200 with details.

## Steps to Reproduce
1. POST .../entities/DOMAIN_UNIT/{id}/addOwner with an IAM role ARN owner.
2. GET .../user-profiles/{that ARN} — 404 instead of the ACTIVATED IAM profile.
3. GET .../entities/DOMAIN_UNIT/{id}/owners — the owner is the ARN, not a user-profile id.
4. Repeat the addOwner call — 201 instead of 400 'Owner already exists'.
5. POST removeOwner for a principal that is not an owner — 204 instead of 400 'The owner is not present in the list of owners associated with the domain unit.'.
6. Hand ownership of the root domain unit to another principal and list owners — the old owner persists.
7. Create/get an IAM user profile and inspect details.iam — principalId is absent.
8. Replay datazone-domain-unit-owner-add-list-remove step task#9 and the steps in trace_ids.
