Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-profile-created-updated-utc-date-time
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-profile-created-updated-utc-date-time
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|ListProfiles|2xx->2xx|$.profiles[name="sim2real-probe-rolesanywhere-ts-f21045cb"].tipConfiguration
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: 8f8710677a076293b75df2e173e9325b9c8a9715

# rolesanywhere ListProfiles element projection omits tipConfiguration for each listed profile

> _Note: this issue was identified against the code base at commit `8f8710677a076293b75df2e173e9325b9c8a9715`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfiles

## Description
There is ONE cause in this bundle.

Cause 1 of 1: ListProfiles returns profile elements with no `tipConfiguration` member (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#5).

AWS: Smithy — ListProfiles is `GET /profiles`, success code 200 (codeDefaulted), output shape ListProfilesResponse with member `profiles` targeting the list ProfileDetails, whose element is the SAME `ProfileDetail` structure the scalar profile operations return (plus `nextToken`); paginated with items=profiles. `ProfileDetail` declares member `tipConfiguration` targeting `TipConfiguration`, documented "The trusted identity propagation (TIP) settings of the profile." `TipConfiguration` has `@required status` (TipStatus: ENABLED | DISABLED — "ENABLED – Sessions from the profile include the aws:OriginIdentity condition keys; DISABLED – Sessions from the profile don't include these keys"), optional `subjectType` (TipSubjectType: workload | user) and optional `subjectSource` (TipSubjectSource, docs: "x509Subject/CN (default)" | "x509SAN/URI"). Because the element shape is ProfileDetail and not a reduced summary, a listed profile carries exactly the same TIP block as a read of that profile. Recorded behavior confirms it for a profile created WITHOUT a tipConfiguration in the request: the listed element carries `tipConfiguration` = {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with `subjectType` unset — i.e. the structure is materialized with TIP off and the documented default subject source, it is not conditional on the create request having supplied one.

Emulator: ListProfiles answers 200 and the profile is present in `$.profiles`, but that element has no `tipConfiguration` key at all. Replay detail: `$.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)`. No status or error-code divergence — expected 200, actual 200, and every other member of the listed element matched. The enum tokens `DISABLED` and `x509Subject/CN` are fixed model values and are the requirement; the profile name, profileId, ARNs and timestamps in the recording are per-run generated values and are NOT requirements.

Why: a client that enumerates profiles to discover which ones have trusted identity propagation enabled gets no TIP data for any profile, so it cannot tell "TIP disabled" from "field not returned". SDKs that model `status` as required inside a present structure break on dereference of `profiles[i].tipConfiguration.status`; tools that list-then-update round-trip profiles silently drop the TIP settings; and the only fallback — a GetProfile per listed profile — omits the same block, so the whole enumeration-driven workflow fails.

Fix: the ListProfiles handler's per-element projection, which must serialize listed profiles through the same complete ProfileDetail serializer used by the scalar profile paths instead of a reduced summary form, and the profile state it reads from must model TipConfiguration (taken from the create/update request when supplied, otherwise defaulted to status=DISABLED, subjectSource=x509Subject/CN, subjectType unset).

Related open issue, which does NOT cover this step: `20261209T112514Z-rolesanywhere-profiledetail-omits-tipconfiguration-on-every-profile-response.md` describes the same underlying ProfileDetail gap and carries replay keys for CreateProfile (task#3), GetProfile (task#4) and DeleteProfile (task#6); its ListProfiles key is pinned to a different per-run generated profile name, so this replay step is not owned by it and is filed here so the ListProfiles path is re-replayed when the fix lands.

Traces: fixture `rolesanywhere-profile-created-updated-utc-date-time`, step `task#5` (ListProfiles).

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture `rolesanywhere-profile-created-updated-utc-date-time`, step `task#5`, operation ListProfiles, verdict=mismatch:

  expected status 200 / actual status 200
  detail: $.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)
  divergence_key: service=rolesanywhere|ListProfiles|status=200->200|keys=$.profiles[...].tipConfiguration

Expected (AWS): each element of `$.profiles` contains a `tipConfiguration` object; `status` is present and required, and is `DISABLED` for a profile created without TIP; `subjectSource` is the documented default `x509Subject/CN`; `subjectType` is unset.

Actual (emulator): the `tipConfiguration` key is absent from the listed profile element. Status matched; no error code or message is involved.

Model citations: ListProfiles http GET /profiles code 200 (defaulted), output ListProfilesResponse {nextToken, profiles -> ProfileDetails (list of ProfileDetail)}, paginated items=profiles; ProfileDetail.tipConfiguration -> TipConfiguration ("The trusted identity propagation (TIP) settings of the profile."); TipConfiguration.status @required -> TipStatus {ENABLED, DISABLED}; TipConfiguration.subjectSource -> TipSubjectSource, docs "x509Subject/CN (default)" / "x509SAN/URI"; TipConfiguration.subjectType -> TipSubjectType {workload, user}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay wire fixture `rolesanywhere-profile-created-updated-utc-date-time` from trace set simparity-wire-aws-v1 and watch step `task#5` (ListProfiles).
3. Equivalently, by hand against the emulator's rolesanywhere endpoint:
   a. POST /profiles with a body carrying `name` (1-255 chars, ^[ a-zA-Z0-9-_]*$) and a non-empty `roleArns` list, and NO `tipConfiguration`.
   b. GET /profiles. Observe 200 and that the element of `$.profiles` matching the created profile has no `tipConfiguration` key; AWS returns {"status":"DISABLED","subjectSource":"x509Subject/CN"} on that element.
4. Repeat (a) with an explicit `tipConfiguration` of {"status":"ENABLED","subjectSource":"x509SAN/URI"} and confirm GET /profiles still omits the block for that profile.
