Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackage-origin-endpoint-enum-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackage-origin-endpoint-enum-validation mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints
Issue-Shape-Id: com.amazonaws.mediapackage#MediaPackage
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.adsOnDeliveryRestrictions
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.utcTiming
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.hlsPackage.playlistType
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Video
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Audio
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.encryption.keyRotationIntervalSeconds
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.dashPackage.encryption.spekeKeyProvider.roleArn
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->4xx|$.errors.cmafPackage.hlsManifests
Issue-Finder-Service: com.amazonaws.mediapackage#MediaPackage
Issue-Trace-Services: com.amazonaws.mediapackage#MediaPackage
Issue-Commit: 7651affc493a0ff7977e58c4afc723d8076b6af4

# MediaPackage 422 errors entry for a refused request member is a bare string, not an array of reasons

> _Note: this issue was identified against the code base at commit `7651affc493a0ff7977e58c4afc723d8076b6af4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOriginEndpoint

## Description
Eight net-new causes, all of CreateOriginEndpoint, all one shared fault: when MediaPackage refuses a request because a REQUEST MEMBER's value is unacceptable, the emulator renders that member's entry in the error body's `errors` object as a BARE JSON STRING, where the service renders every `errors` entry as a JSON ARRAY of reason strings. Each cause below is a different member and a different rule, each verified by its own fixture step, and each must be re-replayed before this issue is submitted — a fix applied to only the enum path leaves the three service-rule steps unexercised, and vice versa.

Shared shape of the divergence (true of all eight): the HTTP status is correct (422) and the wire error code is correct (`UnprocessableEntityException`, the modeled error of CreateOriginEndpoint with `httpError` 422 — Smithy: com.amazonaws.mediapackage#UnprocessableEntityException, declaring `Message` alone), and `$.message` MATCHES, so the reason TEXT the emulator states is already right. The only diverging JSON path in every one of the eight steps is `$.errors.<memberPath>`, reported by the replay as `type_mismatch`: expected an array holding the reason, got the reason as a scalar string. The recorded form is corroborated inside this repository by the open issue 20261217T003852Z-mediapackage-dashpackage-key-rotation-beside-a-speke-2-0, which quotes the recorded body of one of these very steps as `errors` = {"dashPackage.encryption.keyRotationIntervalSeconds": ["must be 0 to support speke v2 encryption contracts"]} — an array. That issue is about the create ACCEPTING the request (422 -> 200); it does not cover this, because the emulator now answers 422 with the correct message and only the container type of the `errors` value is wrong. No other open issue covers it either.

Shared root: the service error envelope models two entry forms — `Reasons::Requirement(String)`, used by every member-level refusal, serialized as a string, and `Reasons::Decided(Vec<String>)`, used by every state-decided refusal, serialized as an array. Every keyed 422 in this corpus that PASSES is a `Decided` (array) entry; every keyed 422 that diverges is a `Requirement` (string) entry. The service reports both classes as arrays.

Cause 1 of 8: `dashPackage.adsOnDeliveryRestrictions` set to a value the enum does not admit.
  AWS: Smithy: com.amazonaws.mediapackage#AdsOnDeliveryRestrictions is an enum admitting NONE | RESTRICTED | UNRESTRICTED | BOTH; a value outside it is refused with 422 `UnprocessableEntityException`. Recorded behavior for the body: `message` is the member path followed by the requirement, and `errors` maps the member path to an ARRAY holding that one requirement — e.g. {"dashPackage.adsOnDeliveryRestrictions": ["must be in: ['NONE', 'RESTRICTED', 'UNRESTRICTED', 'BOTH']"]}. Fixed text: `must be in: [` + the single-quoted, comma-separated accepted values in the order the model declares them + `]`. Variable: the member path (it is the packaging block and member the bad value was sent under) and the accepted-value list (read from the member's own enum), never the value the request sent.
  Emulator: same status, same code, same `message`, but `errors` carries the reason as a bare string: {"dashPackage.adsOnDeliveryRestrictions": "must be in: [...]"}. Replay reports `$.errors.dashPackage.adsOnDeliveryRestrictions: type_mismatch`.
  Why: a client that reads `errors[member]` as a list of reasons — the shape every other MediaPackage refusal in this corpus hands it — gets a type error or, in a typed SDK/strict decoder, fails to decode the error at all, so a request refused for a reason the service stated clearly surfaces as an unparseable error instead of "fix this member". Iterating a string also yields characters, so naive clients report per-character garbage.
  Fix: the mediapackage crate's error-envelope serializer — the `Reasons::Requirement` arm of `SerializableStruct for ServiceError`, which must write a one-element list exactly as the `Reasons::Decided` arm does (or the `Requirement` form must be dropped so every entry is a list). One edit closes all eight causes, but each must still be replayed.
  Traces: mediapackage-origin-endpoint-enum-validation#task#3.

Cause 2 of 8: `dashPackage.utcTiming` set to a value the enum does not admit.
  AWS: Smithy: com.amazonaws.mediapackage#UtcTiming admits NONE | HTTP-HEAD | HTTP-ISO | HTTP-XSDATE; 422 `UnprocessableEntityException` with `errors` = {"dashPackage.utcTiming": ["must be in: ['NONE', 'HTTP-HEAD', 'HTTP-ISO', 'HTTP-XSDATE']"]} (recorded behavior for the envelope; fixed and variable parts as in Cause 1).
  Emulator: status, code and `message` correct; `errors.dashPackage.utcTiming` is the reason as a scalar string instead of a one-element array.
  Why: as Cause 1 — the error is decodable only by a client that special-cases this member.
  Fix: the same `Reasons::Requirement` serializer arm of the crate's error envelope.
  Traces: mediapackage-origin-endpoint-enum-validation#task#4.

Cause 3 of 8: `hlsPackage.playlistType` set to a value the enum does not admit.
  AWS: Smithy: com.amazonaws.mediapackage#PlaylistType admits NONE | EVENT | VOD; 422 `UnprocessableEntityException` with `errors` = {"hlsPackage.playlistType": ["must be in: ['NONE', 'EVENT', 'VOD']"]}.
  Emulator: status, code and `message` correct; `errors.hlsPackage.playlistType` is a scalar string, not an array.
  Why: as Cause 1.
  Fix: the same `Reasons::Requirement` serializer arm.
  Traces: mediapackage-origin-endpoint-enum-validation#task#5.

Cause 4 of 8: `dashPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Video` set to a value the enum does not admit.
  AWS: Smithy: com.amazonaws.mediapackage#PresetSpeke20Video admits PRESET-VIDEO-1..PRESET-VIDEO-8 | SHARED | UNENCRYPTED; 422 `UnprocessableEntityException` with the member path mapped to an ARRAY holding the `must be in: [...]` requirement.
  Emulator: status, code and `message` correct; the entry is a scalar string.
  Why: as Cause 1, and this is a nested member path, so a client walking the `errors` map to annotate its request tree hits the type error deepest in exactly the configuration block that is hardest to debug by hand.
  Fix: the same `Reasons::Requirement` serializer arm.
  Traces: mediapackage-origin-endpoint-enum-validation#task#6.

Cause 5 of 8: `cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Audio` set to a value the enum does not admit.
  AWS: Smithy: com.amazonaws.mediapackage#PresetSpeke20Audio admits PRESET-AUDIO-1 | PRESET-AUDIO-2 | PRESET-AUDIO-3 | SHARED | UNENCRYPTED; 422 `UnprocessableEntityException`, member path mapped to an ARRAY holding the `must be in: [...]` requirement.
  Emulator: status, code and `message` correct; the entry is a scalar string.
  Why: as Cause 4.
  Fix: the same `Reasons::Requirement` serializer arm.
  Traces: mediapackage-origin-endpoint-enum-validation#task#7.

Cause 6 of 8: `dashPackage.encryption.keyRotationIntervalSeconds` left enabled beside a SPEKE 2.0 encryption contract.
  AWS: Smithy: com.amazonaws.mediapackage#EncryptionContractConfiguration documents that key rotation must be disabled for such an endpoint by setting keyRotationIntervalSeconds to 0; the combination is refused with 422 `UnprocessableEntityException`. Recorded body: `message` = "dashPackage.encryption.keyRotationIntervalSeconds must be 0 to support speke v2 encryption contracts" and `errors` = {"dashPackage.encryption.keyRotationIntervalSeconds": ["must be 0 to support speke v2 encryption contracts"]}. Fixed text: "must be 0 to support speke v2 encryption contracts" (the `0` is the value the rule requires, not a request value). Variable: the member path, which names the packaging block the contract was asked for under.
  Emulator: the refusal now fires with the right status, code and `message`, but `errors.dashPackage.encryption.keyRotationIntervalSeconds` is the reason as a scalar string instead of the recorded one-element array. This is the residue of open issue 20261217T003852Z-mediapackage-dashpackage-key-rotation-beside-a-speke-2-0, whose replay key was status 4xx->2xx; that issue does not own this key (422->422) and does not cover it.
  Why: as Cause 1 — the one structured signal telling a client which member to set to 0 is the `errors` entry, and it cannot be decoded as the service shapes it.
  Fix: the same `Reasons::Requirement` serializer arm of the crate's error envelope; the rule itself and its wording are already correct.
  Traces: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#4.

Cause 7 of 8: `dashPackage.encryption.spekeKeyProvider.roleArn` naming a role MediaPackage cannot use.
  AWS: Smithy: SpekeKeyProvider$RoleArn is documented as "an ARN of an IAM role that AWS Elemental MediaPackage will assume when accessing the key provider service", so a value that is not such a role is refused with 422 `UnprocessableEntityException` keyed by that member path. Recorded behavior for the envelope: the member path maps to an ARRAY holding the one requirement the value failed; the requirement sentence is fixed text for its class with the member path and the service principal supplied around it, and the `message` is the member path followed by that sentence. The emulator's `message` matches the recording, so the sentence it states is the service's.
  Emulator: status, code and `message` correct; `errors.dashPackage.encryption.spekeKeyProvider.roleArn` is a scalar string, not an array.
  Why: as Cause 1.
  Fix: the same `Reasons::Requirement` serializer arm.
  Traces: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#5.

Cause 8 of 8: `cmafPackage.hlsManifests` not supplied (absent or empty) on a CMAF package.
  AWS: a CmafPackage publishes its playback through child HLS manifests, so a CMAF package that names none is refused with 422 `UnprocessableEntityException` keyed by `cmafPackage.hlsManifests`. Recorded behavior for the envelope: the member maps to an ARRAY holding the requirement "must be specified" (fixed text; the member path is the variable part), with `message` = "cmafPackage.hlsManifests must be specified". The model declares no `@length` on the list, so the rule is the service's own, and the emulator's matching `message` confirms the wording.
  Emulator: status, code and `message` correct; `errors.cmafPackage.hlsManifests` is a scalar string, not an array.
  Why: as Cause 1.
  Fix: the same `Reasons::Requirement` serializer arm.
  Traces: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator up, 93 steps, 85 passed, 8 mismatched). All eight mismatches are CreateOriginEndpoint, service `mediapackage`, expected status 422 and actual status 422, with exactly one diverging JSON path each — the `errors` entry for the refused member — reported as `type_mismatch`:

1. mediapackage-origin-endpoint-enum-validation#task#3 — $.errors.dashPackage.adsOnDeliveryRestrictions: type_mismatch. Expected an array holding the reason; got the reason as a scalar string.
2. mediapackage-origin-endpoint-enum-validation#task#4 — $.errors.dashPackage.utcTiming: type_mismatch.
3. mediapackage-origin-endpoint-enum-validation#task#5 — $.errors.hlsPackage.playlistType: type_mismatch.
4. mediapackage-origin-endpoint-enum-validation#task#6 — $.errors.dashPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Video: type_mismatch.
5. mediapackage-origin-endpoint-enum-validation#task#7 — $.errors.cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Audio: type_mismatch.
6. mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#4 — $.errors.dashPackage.encryption.keyRotationIntervalSeconds: type_mismatch.
7. mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#5 — $.errors.dashPackage.encryption.spekeKeyProvider.roleArn: type_mismatch.
8. mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#6 — $.errors.cmafPackage.hlsManifests: type_mismatch.

In none of the eight does `status`, the error code or `$.message` diverge: the refusal, its HTTP status (422), its wire error type (`UnprocessableEntityException`) and its sentence are all already correct. Only the JSON type of `$.errors.<memberPath>` differs.

That the expected form is an array is corroborated by two independent facts: (a) the open issue 20261217T003852Z-mediapackage-dashpackage-key-rotation-beside-a-speke-2-0 quotes the recorded body of step mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#4 as `errors` = {"dashPackage.encryption.keyRotationIntervalSeconds": ["must be 0 to support speke v2 encryption contracts"]}; (b) every keyed 422 in this corpus that PASSES is one the emulator renders through its list-valued entry form (services/service-com-amazonaws-mediapackage-mediapackage/src/scaffolded.rs, the `Reasons::Decided` arm of `SerializableStruct for ServiceError`, lines 476-488), while all eight failures are the ones it renders through the scalar `Reasons::Requirement` arm (same impl, lines 477-479), reached from `ServiceError::unprocessable_member` (lines 390-397) via `crate::state::member_invalid` (services/service-com-amazonaws-mediapackage-mediapackage/src/state.rs lines 348-350) — which is the single funnel for all eight: the framework constraint walk for the five enum members (`member_violation`/`constraint_requirement`, state.rs lines 398-428), the encryption-contract rule, the ARN/role rule and `member_not_specified` (state.rs lines 373-375) for the CMAF manifest list.

## Steps to Reproduce
1. Start the emulator and CreateChannel Id=<channel> (and, for the role cause, have the referenced IAM role in the engine's IAM store).
2. Call CreateOriginEndpoint (POST /origin_endpoints) with Id=<endpoint>, ChannelId=<channel> and ONE of the following refused configurations:
   a. dashPackage.adsOnDeliveryRestrictions set to a value outside NONE|RESTRICTED|UNRESTRICTED|BOTH;
   b. dashPackage.utcTiming set to a value outside NONE|HTTP-HEAD|HTTP-ISO|HTTP-XSDATE;
   c. hlsPackage.playlistType set to a value outside NONE|EVENT|VOD;
   d. dashPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Video set to a value outside PRESET-VIDEO-1..8|SHARED|UNENCRYPTED;
   e. cmafPackage.encryption.spekeKeyProvider.encryptionContractConfiguration.presetSpeke20Audio set to a value outside PRESET-AUDIO-1..3|SHARED|UNENCRYPTED;
   f. dashPackage.encryption with a non-zero (or omitted) keyRotationIntervalSeconds beside a spekeKeyProvider.encryptionContractConfiguration;
   g. dashPackage.encryption.spekeKeyProvider.roleArn naming a role MediaPackage may not assume;
   h. cmafPackage with hlsManifests omitted or sent as [].
3. Observe HTTP 422 with x-amzn-errortype UnprocessableEntityException and the correct `message`, but a body whose `errors` object maps the refused member path to a bare JSON string:
   {"message": "<memberPath> <reason>", "errors": {"<memberPath>": "<reason>"}}
   where the service answers the reason inside an array:
   {"message": "<memberPath> <reason>", "errors": {"<memberPath>": ["<reason>"]}}
4. Compare with a refusal the emulator reports against STATE on the same operation — e.g. CreateOriginEndpoint with a ChannelId naming no channel, which answers {"errors": {"channelId": ["not found"]}} — to see the two entry forms the emulator emits for one error class, only one of which matches the recordings.
5. Decode either response with a client that reads errors[<member>] as a list of reason strings: the state-decided refusal decodes, the member refusals of step 2 do not.
