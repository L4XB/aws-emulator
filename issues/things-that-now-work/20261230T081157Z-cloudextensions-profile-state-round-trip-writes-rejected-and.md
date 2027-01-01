Issue-Source: trace-sweep-divergence
Issue-Trace: cloudextensions-profile-authentication-reset
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudextensions-profile-authentication-reset cloudextensions-create-profile-description-length-bound cloudextensions-entry-profile-identifier-length-bound
Issue-Shape-Id: com.amazonaws.cloudextensions#ControlPlane
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|$.arn
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|$.createdAt
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|$.entryCount
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|$.extensionDefaults
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|$.id
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|$.name
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|$.updatedAt
Issue-Key: cloudextensions|UpdateProfile|2xx->4xx|status
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.arn
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.createdAt
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.description
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.entryCount
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.extensionDefaults
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.id
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.name
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|$.updatedAt
Issue-Key: cloudextensions|CreateProfile|2xx->4xx|status
Issue-Key: cloudextensions|GetProfile|2xx->2xx|$.extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials
Issue-Key: cloudextensions|ListProfileEntries|2xx->2xx|$.items[*].latestVersion
Issue-Key: cloudextensions|ListProfileEntries|2xx->2xx|$.items[*].resolvedVersion
Issue-Key: cloudextensions|ListProfileEntries|2xx->2xx|$.items[*].versionPolicy
Issue-Finder-Service: com.amazonaws.cloudextensions#ControlPlane
Issue-Trace-Services: com.amazonaws.cloudextensions#ControlPlane
Issue-Commit: f2502854c61fc3ecd4d2f9ea3c0d4f3b4a005e6e

# CloudExtensions profile state round-trip: writes rejected and stored members dropped

> _Note: this issue was identified against the code base at commit `f2502854c61fc3ecd4d2f9ea3c0d4f3b4a005e6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfile

## Description
Writes that AWS accepts are refused by the emulator, and state that was written is not served back: the profile/entry round-trip diverges on both the write and the read side. Four distinct causes, all in service `cloudextensions`.

Cause 1 of 4: UpdateProfile refuses an Authentication union whose selected member is an empty structure.
AWS: Smithy Authentication is a union whose `runtimeCredentials` member targets RuntimeCredentials, a structure with NO members — so `{"runtimeCredentials": {}}` is the one and only valid encoding of that choice, and it sets exactly one union member. The recorded response is status 200 (UpdateProfile http code 200, PATCH /profiles/{identifier}) carrying the updated profile: the required `id`, `name`, `arn`, `entryCount`, `createdAt`, `updatedAt` and `extensionDefaults` echoing `interfaceDefaults.http.authentication.runtimeCredentials` as `{}`.
Emulator: status 400 — the valid single-member union is rejected. Hypothesis: the union decoder treats an empty object value as "no member set" (or counts it alongside the member it is replacing), the mirror of the multi-member miscount reported separately for this operation.
Why: the documented way to reset a profile to runtime-credential authentication is unavailable — the client cannot perform the update at all, and nothing it can send will succeed.
Fix: UpdateProfile's input deserialization/validation for the Authentication union (empty-structure member values are legal) and the profile state write that persists it.
Traces: cloudextensions-profile-authentication-reset#task#4.

Cause 2 of 4: GetProfile omits the `runtimeCredentials` member from the stored Authentication union.
AWS: GetProfile returns the profile as stored; with runtime-credential authentication selected, `extensionDefaults.interfaceDefaults.http.authentication` serializes as `{"runtimeCredentials": {}}` — the member name is present with an empty object as its value.
Emulator: status 200, but `extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials` is absent, so the union is served with no member set. Hypothesis: the serializer elides a union member whose value is an empty structure (and/or the state was never written because Cause 1 rejected the update); either way the read-back omits the member.
Why: an SDK deserializing a union with no known member set yields an unknown/empty variant, so a client cannot tell how the extension interface authenticates and may fall back to "no authentication".
Fix: the GetProfile response serializer (emit empty-structure union members) and, upstream, the profile state that must hold the selection.
Traces: cloudextensions-profile-authentication-reset#task#5.

Cause 3 of 4: CreateProfile rejects a profile creation AWS accepts, returning 400 instead of 201.
AWS: CreateProfile is POST /profiles with http code 201. For the request this fixture replays the recorded response is status 201 carrying the created profile — `id`, `name` (the name from the request), `arn`, `entryCount` = 0, `createdAt`, `updatedAt`, `description` echoed as the empty string, and `extensionDefaults` echoing `interfaceDefaults.http.authentication.runtimeCredentials` = {}. So AWS accepts a description at this boundary and echoes it back rather than rejecting it.
Emulator: status 400 with no profile body at all — every modelled output member is absent, so the resource is never created. Hypothesis: the emulator applies Description_256's @length min 1 (Smithy: CreateProfileInput.description -> Description_256 @length 1..256, pattern ^[^ \p{Cc}][^\p{Cc}]*$) to a description the recorded service accepts and returns as '', instead of treating the boundary value as a cleared description the way UpdateProfile's ClearableDescription_256 (@length max 256, pattern ^$|...) does.
Why: the profile is not created, so every later step of the caller's workflow — entries, tags, reads — has no resource to act on; a create that AWS accepts failing closed is a hard stop, not a cosmetic difference.
Fix: CreateProfile's input validation for `description` at its boundary, and its handler/state write so the 201 projection is produced.
Traces: cloudextensions-create-profile-description-length-bound#task#6.

Cause 4 of 4: ListProfileEntries projects catalog defaults instead of the stored entry.
AWS: ListProfileEntries returns each entry as stored. In the recording, an entry pinned to extension version 1.0.0 is listed with `items[0].latestVersion` = "1.0.0", `items[0].resolvedVersion` = "1.0.0" and `items[0].versionPolicy` = {updateStrategy: "AUTOMATIC", versionSelector: "1.x.x"} — the version the entry resolved to and the policy it was created with, both variable values taken from the entry's own state.
Emulator: status 200 but `items[0].latestVersion` and `items[0].resolvedVersion` = "2.1.0" (the extension catalog's newest release) and `items[0].versionPolicy` absent — the listing is synthesized from the catalog rather than read from the entry.
Why: a client reading the listing believes every entry already runs the newest extension version and sees no version policy, so pinning and update-strategy are invisible and a drift check reports no drift.
Fix: the ListProfileEntries handler's summary projection — build each item from the stored profile-entry record, including versionPolicy.
Note: open issue 20261217T125705Z-cloudextensions-profile-entry-projection-serves-catalog-defaults-instead-of.md describes the same projection fault for CreateProfileEntry/GetProfileEntry and owns those replay keys; it does NOT carry this ListProfileEntries step, so it is filed here.
Traces: cloudextensions-entry-profile-identifier-length-bound#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (21 fixtures, 211 steps, 32 mismatched). Per cause, expected (recorded AWS) vs actual (emulator):

1. cloudextensions-profile-authentication-reset#task#4 UpdateProfile: status expected 200, got 400; $.arn, $.createdAt, $.entryCount (expected 0), $.extensionDefaults (expected {interfaceDefaults:{http:{authentication:{runtimeCredentials:{}}}}}), $.id, $.name, $.updatedAt all missing.
2. cloudextensions-profile-authentication-reset#task#5 GetProfile 200->200: $.extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials missing (expected {}, got None).
3. cloudextensions-create-profile-description-length-bound#task#6 CreateProfile: status expected 201, got 400; $.arn, $.createdAt, $.description (expected ''), $.entryCount (expected 0), $.extensionDefaults (expected {interfaceDefaults:{http:{authentication:{runtimeCredentials:{}}}}}), $.id, $.name, $.updatedAt all missing.
4. cloudextensions-entry-profile-identifier-length-bound#task#5 ListProfileEntries 200->200: $.items[0].latestVersion expected '1.0.0', got '2.1.0'; $.items[0].resolvedVersion expected '1.0.0', got '2.1.0'; $.items[0].versionPolicy missing (expected {updateStrategy:'AUTOMATIC', versionSelector:'1.x.x'}).

Model consulted: services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json — Authentication is a union {none, runtimeCredentials -> RuntimeCredentials (structure with no members), extensionKey}; UpdateProfile PATCH /profiles/{identifier} code 200 with required output id/name/arn/entryCount/createdAt/updatedAt; GetProfile GET /profiles/{identifier} code 200 with the same projection; CreateProfile POST /profiles code 201, input description -> Description_256 @length 1..256 pattern ^[^ \p{Cc}][^\p{Cc}]*$ while UpdateProfile uses ClearableDescription_256 @length max 256 pattern ^$|^[^ \p{Cc}][^\p{Cc}]*$; ListProfileEntries GET /profiles/{profileIdentifier}/entries code 200 with required items. The concrete version values and the versionPolicy contents are recorded behavior only (no model statement about defaulting).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: fixture cloudextensions-profile-authentication-reset, step task#4 — PATCH /profiles/{identifier} setting extensionDefaults.interfaceDefaults.http.authentication = {"runtimeCredentials": {}}; expect 200 with the profile echoed, emulator returns 400.
3. Cause 2: same fixture, step task#5 — GET /profiles/{identifier} and check extensionDefaults.interfaceDefaults.http.authentication.runtimeCredentials is present as {}.
4. Cause 3: fixture cloudextensions-create-profile-description-length-bound, step task#6 — POST /profiles at the description boundary; expect 201 with description '' and entryCount 0, emulator returns 400.
5. Cause 4: fixture cloudextensions-entry-profile-identifier-length-bound, step task#5 — GET /profiles/{profileIdentifier}/entries after creating an entry pinned to 1.0.0; expect items[0].latestVersion/resolvedVersion = '1.0.0' and items[0].versionPolicy present, emulator serves '2.1.0' and omits versionPolicy.
