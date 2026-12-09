Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-profile-created-updated-utc-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-profile-created-updated-utc-date-time
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|CreateProfile|2xx->2xx|$.profile.tipConfiguration
Issue-Key: rolesanywhere|GetProfile|2xx->2xx|$.profile.tipConfiguration
Issue-Key: rolesanywhere|ListProfiles|2xx->2xx|$.profiles[name="sim2real-probe-rolesanywhere-ts-e3897b82"].tipConfiguration
Issue-Key: rolesanywhere|DeleteProfile|2xx->2xx|$.profile.tipConfiguration
Issue-Commit: 021658adf3b9949eb490b2615dbf64ac9bc54bb9

# rolesanywhere ProfileDetail omits tipConfiguration on every profile response

> _Note: this issue was identified against the code base at commit `021658adf3b9949eb490b2615dbf64ac9bc54bb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfile

## Description
The emulator's `ProfileDetail` projection never emits the `tipConfiguration` member. Every rolesanywhere operation that returns a profile — CreateProfile, GetProfile, ListProfiles and DeleteProfile — therefore returns a profile body that is missing the trusted-identity-propagation (TIP) block that AWS always populates, even when the create request did not supply one. The HTTP status and every other member of the profile match; only this one structure is absent. There are FOUR causes in this bundle, one per operation that serializes a profile, because each has its own response path and its own replay step.

Cause 1 of 4: CreateProfile (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#3).
AWS: Smithy — CreateProfile POST /profiles, success code 201, output shape ProfileDetailResponse with member `profile` targeting ProfileDetail. ProfileDetail declares member `tipConfiguration` targeting the TipConfiguration structure, documented as "The trusted identity propagation (TIP) settings of the profile." TipConfiguration has a `@required` member `status` (enum TipStatus: ENABLED | DISABLED), plus optional `subjectType` (TipSubjectType) and `subjectSource` (TipSubjectSource, whose documentation states `x509Subject/CN` is the "(default)" value). CreateProfile's input also accepts an optional `tipConfiguration`; when the caller omits it, the recorded AWS response still materializes the structure with TIP off and the documented default subject source — recorded behavior shows status DISABLED, subjectSource x509Subject/CN and subjectType absent/null. So the member is not conditional on the request carrying it: a profile always has TIP settings.
Emulator: returns 201 with the profile body, but `$.profile.tipConfiguration` is absent entirely (replay detail: "$.profile.tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)").
Why: a client that reads `profile.tipConfiguration.status` to decide whether sessions from this profile will carry `aws:OriginIdentity` condition keys gets a null/absent structure and either throws on dereference or silently concludes TIP is unconfigured. SDKs modelling `status` as required inside a present structure cannot distinguish "TIP disabled" from "field not returned", and infrastructure tools that round-trip a created profile back into an update will drop the TIP settings.
Fix: the CreateProfile handler's profile-state construction plus the shared ProfileDetail serializer — the created profile's state must carry a TipConfiguration (taken from the request when present, otherwise defaulted to status=DISABLED with subjectSource=x509Subject/CN and subjectType unset) and the serializer must emit it.

Cause 2 of 4: GetProfile (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#4).
AWS: Smithy — GetProfile GET /profile/{profileId}, success 200, same ProfileDetailResponse/ProfileDetail output, so the read of a profile returns the same `tipConfiguration` block the create returned. Recorded behavior: status DISABLED, subjectSource x509Subject/CN.
Emulator: returns 200 with `$.profile.tipConfiguration` missing.
Why: the authoritative read-back of a profile hides its TIP configuration, so a client cannot verify or audit whether trusted identity propagation is on for a profile it did not create itself.
Fix: the GetProfile handler / the shared ProfileDetail serializer — once the stored profile carries TIP settings, the read path must project them.

Cause 3 of 4: ListProfiles (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#5).
AWS: Smithy — ListProfiles GET /profiles, success 200, output `profiles` targeting ProfileDetails, a list of the same ProfileDetail shape, so every listed element carries `tipConfiguration`. Recorded behavior: the listed profile carries status DISABLED, subjectSource x509Subject/CN.
Emulator: returns 200 and the profile is present in `$.profiles`, but that element's `tipConfiguration` is missing (replay detail keys on `$.profiles[name="<profile-name>"].tipConfiguration`; the name in the recording is a per-run generated probe name and is not part of the requirement).
Why: a client that enumerates profiles to find which ones have TIP enabled gets no TIP data at all and must issue a GetProfile per profile — which is also broken here — so the whole enumeration-driven workflow fails.
Fix: the ListProfiles handler's element projection, which must use the same complete ProfileDetail serializer as the scalar paths rather than a reduced summary form.

Cause 4 of 4: DeleteProfile (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#6).
AWS: Smithy — DeleteProfile DELETE /profile/{profileId}, success 200 (defaulted), output ProfileDetailResponse carrying the deleted profile's full ProfileDetail, including `tipConfiguration`. Recorded behavior: status DISABLED, subjectSource x509Subject/CN.
Emulator: returns 200 with `$.profile.tipConfiguration` missing.
Why: DeleteProfile's response is the last chance to capture the deleted resource's configuration for audit or rollback; omitting the TIP block makes the recorded tombstone incomplete and makes a delete-then-recreate round trip lose the setting.
Fix: the DeleteProfile handler's response projection / the shared ProfileDetail serializer.

All four are one defect in the ProfileDetail representation (state does not model TIP settings, and the serializer has no member for them), surfacing on four distinct operations; each must be closed and re-replayed. Note the only other open rolesanywhere-adjacent issue is `cloudformation__rolesanywhere: no AWS::RolesAnywhere::* resource type is registered`, which concerns CloudFormation resource registration and does not cover this response-shape gap.

## Evidence
Replay of fixture `rolesanywhere-profile-created-updated-utc-date-time` (trace set simparity-wire-aws-v1), 4 mismatch clusters, all verdict=mismatch with expected status == actual status:

1. step task#3, CreateProfile, expected 201 / actual 201 —
   detail: $.profile.tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)
2. step task#4, GetProfile, expected 200 / actual 200 —
   detail: $.profile.tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)
3. step task#5, ListProfiles, expected 200 / actual 200 —
   detail: $.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)
4. step task#6, DeleteProfile, expected 200 / actual 200 —
   detail: $.profile.tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)

Expected (AWS, every profile-returning response): the `profile` object (or each element of `profiles`) contains a `tipConfiguration` object. Its `status` member is required and is `DISABLED` for a profile created without TIP; `subjectSource` is the documented default `x509Subject/CN`; `subjectType` is unset. The enum tokens `DISABLED` and `x509Subject/CN` are fixed model values, not per-run data; the profile name, profileId, ARNs and timestamps in the recording are per-run values and are not requirements.

Actual (emulator): the `tipConfiguration` key is absent from the serialized profile in all four responses. No status or error-code divergence — statuses matched on every step.

Model citations: Smithy ProfileDetail.tipConfiguration -> TipConfiguration; TipConfiguration.status @required -> TipStatus {ENABLED, DISABLED}; TipConfiguration.subjectSource -> TipSubjectSource, docs: "x509Subject/CN (default)"; TipConfiguration.subjectType -> TipSubjectType; CreateProfile http POST /profiles code 201; GetProfile http GET /profile/{profileId} code 200; ListProfiles http GET /profiles code 200, paginated items=profiles; DeleteProfile http DELETE /profile/{profileId} code 200.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay wire fixture `rolesanywhere-profile-created-updated-utc-date-time` from trace set simparity-wire-aws-v1 and watch steps task#3 (CreateProfile), task#4 (GetProfile), task#5 (ListProfiles) and task#6 (DeleteProfile).
3. Equivalently, by hand against the emulator's rolesanywhere endpoint:
   a. POST /profiles with a body carrying `name` (1-255 chars, ^[ a-zA-Z0-9-_]*$) and a non-empty `roleArns` list, and NO `tipConfiguration`. Observe 201 and inspect `$.profile` — `tipConfiguration` is absent; AWS returns it as {"status":"DISABLED","subjectSource":"x509Subject/CN"}.
   b. GET /profile/{profileId} using the profileId from (a). Observe 200 and `$.profile.tipConfiguration` absent.
   c. GET /profiles. Observe 200 and the matching element of `$.profiles` missing `tipConfiguration`.
   d. DELETE /profile/{profileId}. Observe 200 and `$.profile.tipConfiguration` absent.
4. Repeat (a) passing an explicit `tipConfiguration` of {"status":"ENABLED","subjectSource":"x509SAN/URI"} and confirm it is likewise not echoed on any of the four responses.
