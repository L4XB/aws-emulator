Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-fle-profile-eleventh-field-pattern-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-fle-profile-eleventh-field-pattern-refused cloudfront-fle-profile-second-encryption-entity-refused fle-profile-update-field-pattern-count-bound cloudfront-fle-profile-update-inconsistent-quantities
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateFieldLevelEncryptionProfile|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|CreateFieldLevelEncryptionProfile|4xx->2xx|status
Issue-Key: cloudfront|CreateFieldLevelEncryptionProfile|2xx->4xx|$.FieldLevelEncryptionProfile
Issue-Key: cloudfront|CreateFieldLevelEncryptionProfile|2xx->4xx|$headers.etag
Issue-Key: cloudfront|CreateFieldLevelEncryptionProfile|2xx->4xx|$headers.location
Issue-Key: cloudfront|CreateFieldLevelEncryptionProfile|2xx->4xx|status
Issue-Key: cloudfront|UpdateFieldLevelEncryptionProfile|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|UpdateFieldLevelEncryptionProfile|4xx->2xx|status
Issue-Key: cloudfront|GetFieldLevelEncryptionProfileConfig|2xx->2xx|$.FieldLevelEncryptionProfileConfig.Comment
Issue-Key: cloudfront|GetFieldLevelEncryptionProfileConfig|2xx->2xx|$.FieldLevelEncryptionProfileConfig.EncryptionEntities.Items.EncryptionEntity.FieldPatterns.Items.FieldPattern
Issue-Key: cloudfront|GetFieldLevelEncryptionProfileConfig|2xx->2xx|$.FieldLevelEncryptionProfileConfig.EncryptionEntities.Items.EncryptionEntity.FieldPatterns.Quantity
Issue-Key: cloudfront|UpdateFieldLevelEncryptionProfile|2xx->4xx|$.FieldLevelEncryptionProfile
Issue-Key: cloudfront|UpdateFieldLevelEncryptionProfile|2xx->4xx|$headers.etag
Issue-Key: cloudfront|UpdateFieldLevelEncryptionProfile|2xx->4xx|status
Issue-Key: cloudfront|GetFieldLevelEncryptionProfileConfig|2xx->2xx|$.FieldLevelEncryptionProfileConfig.EncryptionEntities.Items.EncryptionEntity.FieldPatterns.Items.FieldPattern[*]
Issue-Key: cloudfront|UpdateFieldLevelEncryptionProfile|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront field-level encryption profiles ignore the field-pattern and encryption-entity limits

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFieldLevelEncryptionProfile

## Description
The emulator does not enforce the field-level-encryption profile quotas. A create or update that exceeds the per-encryption-entity field-pattern limit (or adds a second encryption entity) succeeds instead of being refused, and because the over-quota object is then persisted every later step in the same fixture diverges too: the retry that should succeed collides, the readback shows the rejected content, and the conditional update fails its precondition. One unenforced limit plus its state knock-ons, and one message-wording defect. 7 net-new causes.

Cause 1 of 7: CreateFieldLevelEncryptionProfile with more field patterns than allowed in one encryption entity (and the variant with a second encryption entity).
AWS: 400 with `Error.Type` = `Sender`, `Error.Code` = `TooManyFieldLevelEncryptionFieldPatterns`, message `Processing your request will cause you to exceed the maximum number of field patterns allowed in a field level encryption encryption entity.` — entirely fixed text. Smithy: `CreateFieldLevelEncryptionProfile` models `TooManyFieldLevelEncryptionFieldPatterns` @httpError 400 (doc "The maximum number of field patterns for field-level encryption have been created.") and `TooManyFieldLevelEncryptionEncryptionEntities` @httpError 400.
Emulator: 201 — the profile is created with the over-quota entity.
Why: a client proving its config is within quota gets a false success, and the account's state now holds a profile AWS would never have accepted.
Fix: CreateFieldLevelEncryptionProfile's validation — count field patterns per encryption entity, and encryption entities per profile, before writing state.
Traces: cloudfront-fle-profile-eleventh-field-pattern-refused#task#2 (also cloudfront-fle-profile-second-encryption-entity-refused#task#3).

Cause 2 of 7: the follow-up create that AWS accepts is refused as a conflict.
AWS: 201 with the `FieldLevelEncryptionProfile` payload, an `ETag` and a `Location` header — the within-quota profile is created, because the over-quota attempt in Cause 1 left no state behind.
Emulator: 409 with no payload, no ETag, no Location: the name/caller-reference is already taken by the profile it wrongly created.
Why: a client's "trim the config and retry" path can never succeed.
Fix: follows from Cause 1 (reject before mutating state); no separate change expected.
Traces: cloudfront-fle-profile-eleventh-field-pattern-refused#task#3 (also cloudfront-fle-profile-second-encryption-entity-refused#task#4).

Cause 3 of 7: UpdateFieldLevelEncryptionProfile pushing the field-pattern count past the limit.
AWS: 400 `TooManyFieldLevelEncryptionFieldPatterns` with the same fixed sentence. Smithy: `UpdateFieldLevelEncryptionProfile` models that error @httpError 400.
Emulator: 200 — the update is applied.
Fix: UpdateFieldLevelEncryptionProfile's validation (shared counter with Cause 1).
Traces: fle-profile-update-field-pattern-count-bound#task#3.

Cause 4 of 7: the readback after the refused update shows the rejected content.
AWS: 200 and `FieldLevelEncryptionProfileConfig` still at its pre-update content — the Comment and `EncryptionEntities.Items.EncryptionEntity.FieldPatterns.Quantity` / `Items` of the last ACCEPTED config.
Emulator: 200 with the over-quota config (Quantity one past the limit and the extra FieldPattern present), because Cause 3 committed it.
Why: a client reading back to confirm a rejected change sees it applied.
Fix: follows from Cause 3.
Traces: fle-profile-update-field-pattern-count-bound#task#4.

Cause 5 of 7: the next conditional update fails its precondition.
AWS: 200 with the updated `FieldLevelEncryptionProfile` and a new `ETag`.
Emulator: 412 with no payload and no ETag — the ETag the client holds no longer matches, because the emulator committed the update of Cause 3 and moved the version on.
Why: the client's valid read-modify-write cycle is rejected.
Fix: follows from Cause 3.
Traces: fle-profile-update-field-pattern-count-bound#task#5.

Cause 6 of 7: the final readback still shows the extra field pattern.
AWS: 200 with Comment and FieldPatterns.Quantity at the accepted values.
Emulator: 200 with one extra FieldPattern and the Quantity one too high.
Fix: follows from Cause 3.
Traces: fle-profile-update-field-pattern-count-bound#task#6.

Cause 7 of 7: UpdateFieldLevelEncryptionProfile's InconsistentQuantities message names the wrong element.
AWS: 400 with message `The specified quantity of EncryptionEntity (<declared>) does not match the actual quantity supplied (<actual>).` — fixed text around the SINGULAR element name `EncryptionEntity`, with the declared and supplied counts taken from the request.
Emulator: the same sentence with the plural wrapper name, `EncryptionEntities`.
Why: the message names an element the client did not get wrong, so the operator hunting the mismatch looks at the wrong level of the XML. Smithy: `EncryptionEntities` is the wrapper (Quantity + Items), `EncryptionEntity` the member that is being counted.
Fix: UpdateFieldLevelEncryptionProfile's quantity-consistency check — use the counted member's name in the message.
Traces: cloudfront-fle-profile-update-inconsistent-quantities#task#3 (also #task#4).

Related but distinct: open issue 20261208T143102Z-cloudfront-reopens-field-level-encryption-forwarding-flag-profile.md covers the FLE forwarding flag, profile delete and malformed-id refusal, not these quota checks.

## Evidence
Replay of simparity-wire-aws-v1 (expected -> actual):
- cloudfront-fle-profile-eleventh-field-pattern-refused#task#2: status 400 -> 201; ErrorResponse {Error:{Type:'Sender',Code:'TooManyFieldLevelEncryptionFieldPatterns',Message:'Processing your request will cause you to exceed the maximum number of field patterns allowed in a field level encryption encryption entity.'}} -> absent (2 affected steps).
- cloudfront-fle-profile-eleventh-field-pattern-refused#task#3: status 201 -> 409; $.FieldLevelEncryptionProfile, $headers.etag, $headers.location all missing (2 affected steps).
- fle-profile-update-field-pattern-count-bound#task#3: status 400 -> 200; the TooManyFieldLevelEncryptionFieldPatterns body absent.
- fle-profile-update-field-pattern-count-bound#task#4: Comment 'patterns 1' -> 'patterns 11'; FieldPatterns.Quantity '1' -> '11'; FieldPattern scalar -> an 11-element list.
- fle-profile-update-field-pattern-count-bound#task#5: status 200 -> 412; FieldLevelEncryptionProfile and ETag missing.
- fle-profile-update-field-pattern-count-bound#task#6: Quantity '10' -> '11', extra FieldPattern at index 10.
- cloudfront-fle-profile-update-inconsistent-quantities#task#3: 'The specified quantity of EncryptionEntity (2) does not match the actual quantity supplied (1).' -> '... of EncryptionEntities (2) ...' (2 affected steps).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /2020-05-31/field-level-encryption-profile with one EncryptionEntity carrying one more FieldPattern than the quota allows: emulator answers 201; AWS answers 400 TooManyFieldLevelEncryptionFieldPatterns.
3. Re-POST the same profile trimmed to the allowed count: emulator answers 409 because the over-quota profile was persisted.
4. PUT /2020-05-31/field-level-encryption-profile/{Id}/config growing the pattern count past the quota, then GET the config: emulator shows the rejected content and the next conditional PUT fails 412.
5. PUT a config whose EncryptionEntities.Quantity disagrees with the supplied items and compare the message's element name.
6. Re-replay the fixture steps under Traces.
