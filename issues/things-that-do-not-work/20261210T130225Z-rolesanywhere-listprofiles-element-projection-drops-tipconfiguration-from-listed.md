Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-profile-created-updated-utc-date-time
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-profile-created-updated-utc-date-time
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|ListProfiles|2xx->2xx|$.profiles[name="sim2real-probe-rolesanywhere-ts-c5eaf2ee"].tipConfiguration
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: 9e47c0554abb2cc41292b174d910eb4dfd26121b

# rolesanywhere ListProfiles element projection drops tipConfiguration from listed profiles

> _Note: this issue was identified against the code base at commit `9e47c0554abb2cc41292b174d910eb4dfd26121b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfiles

## Description
There is ONE cause in this issue.

Cause 1 of 1: ListProfiles omits tipConfiguration from each element of the profiles list (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#5).

AWS: Smithy — ListProfiles GET /profiles, success code 200 (codeDefaulted), readonly, paginated with items=profiles; output shape ListProfilesResponse with member `profiles` targeting the list ProfileDetails, whose element is ProfileDetail (the same shape CreateProfile/GetProfile/DeleteProfile return under `profile`). ProfileDetail declares member `tipConfiguration` targeting TipConfiguration, documented as "The trusted identity propagation (TIP) settings of the profile." TipConfiguration.status is @required (enum TipStatus: ENABLED | DISABLED); TipConfiguration.subjectSource targets TipSubjectSource (enum values x509SAN/URI, x509Subject/CN) and its documentation marks `x509Subject/CN` as "(default)"; TipConfiguration.subjectType is optional and, per its documentation, is simply absent when not set. Because ListProfiles returns the full ProfileDetail shape, every listed profile carries the same TIP block the scalar read paths carry. Recorded behavior for a profile created without an explicit tipConfiguration: the listed element carries {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with subjectType unset — i.e. the structure is materialized unconditionally, it is not contingent on the create request supplying it. The enum tokens DISABLED and x509Subject/CN are fixed model values; the profile name, profileId, ARNs and timestamps in the recording are per-run values and are not requirements.

Emulator: returns 200 and the created profile IS present in `$.profiles`, with every other member matching, but that element has no `tipConfiguration` key at all. Replay detail: `$.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)`. No status or error-code divergence — expected 200, actual 200.

Why: a client that enumerates profiles to discover which ones have trusted identity propagation enabled — e.g. to audit which profiles will stamp `aws:OriginIdentity` condition keys onto vended sessions, or to pick a TIP-enabled profile for CreateSession — receives no TIP data whatsoever and cannot distinguish "TIP disabled" from "field not returned". SDKs that model TipConfiguration.status as required inside a present structure see an absent structure instead, and an infrastructure tool that lists profiles and round-trips them into UpdateProfile silently drops the TIP settings of every profile. The documented fallback — one GetProfile per listed profile — does not help, since the same member is missing there too.

Fix: the ListProfiles handler's per-element profile projection, which must serialize elements through the same complete ProfileDetail serializer the scalar profile paths use rather than a reduced summary form; that serializer needs a `tipConfiguration` member, and the stored profile state must carry a TipConfiguration (from the request when supplied, otherwise defaulted to status=DISABLED, subjectSource=x509Subject/CN, subjectType unset).

Related open issue, which does NOT cover this step: `20261209T112514Z-rolesanywhere-profiledetail-omits-tipconfiguration-on-every-profile-response.md` describes the same underlying ProfileDetail gap and carries replay keys for CreateProfile, GetProfile and DeleteProfile, but its ListProfiles replay key is pinned to a per-run generated probe name (`sim2real-probe-rolesanywhere-ts-e3897b82`) that does not match this run's name, so this run's ListProfiles cluster came back unowned and its replay is not gated by that issue. This issue exists to carry the ListProfiles replay key; a fixer closing either one should re-replay step task#5 of the fixture named here.

Traces: rolesanywhere-profile-created-updated-utc-date-time#task#5 (ListProfiles, expected 200 / actual 200, mismatch on $.profiles[...].tipConfiguration).

## Evidence
Replay of fixture `rolesanywhere-profile-created-updated-utc-date-time` (trace set simparity-wire-aws-v1), cluster divergence_key `service=rolesanywhere|ListProfiles|status=200->200|keys=$.profiles[name="..."].tipConfiguration`, verdict=mismatch, owned_by empty (no open issue carries this replay key).

Step task#5, ListProfiles, expected status 200 / actual status 200.
Detail: $.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)

Expected (AWS): HTTP 200 whose body is {"profiles": [ ... ]} where each element is a complete ProfileDetail and therefore contains a `tipConfiguration` object. For a profile created with no explicit TIP settings that object is {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with `subjectType` absent. `status` is @required within the structure.

Actual (emulator): HTTP 200, the profile is listed, but the element has no `tipConfiguration` key. All other listed members match the recording.

Model citations (services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json): ListProfiles http {method: GET, uri: /profiles, code: 200 defaulted}, output_shape ListProfilesResponse, output member profiles -> ProfileDetails (list of ProfileDetail), paginated items=profiles; ProfileDetail.tipConfiguration -> TipConfiguration, doc "The trusted identity propagation (TIP) settings of the profile."; TipConfiguration.status @required -> TipStatus values [ENABLED, DISABLED]; TipConfiguration.subjectSource -> TipSubjectSource values [x509SAN/URI, x509Subject/CN], doc marks "x509Subject/CN (default)"; TipConfiguration.subjectType -> TipSubjectType, optional, "If you omit this field, sessions don't include that key."

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay wire fixture `rolesanywhere-profile-created-updated-utc-date-time` from trace set simparity-wire-aws-v1 and watch step task#5 (ListProfiles).
3. Equivalently, by hand against the emulator's rolesanywhere endpoint:
   a. POST /profiles with a body carrying `name` (1-255 chars, ^[ a-zA-Z0-9-_]*$) and a non-empty `roleArns` list, and NO `tipConfiguration`. Note the returned profileId.
   b. GET /profiles. Observe HTTP 200 and locate the element whose `name` matches (a): it has no `tipConfiguration` key. AWS returns that element with "tipConfiguration": {"status": "DISABLED", "subjectSource": "x509Subject/CN"}.
4. Repeat (a) passing an explicit `tipConfiguration` of {"status": "ENABLED", "subjectSource": "x509SAN/URI"} and GET /profiles again: confirm the listed element still omits the block, so even caller-supplied TIP settings are not projected into the list.
5. Fix verification: re-replay step task#5 of the fixture above and confirm the $.profiles[...].tipConfiguration mismatch cluster is gone.
