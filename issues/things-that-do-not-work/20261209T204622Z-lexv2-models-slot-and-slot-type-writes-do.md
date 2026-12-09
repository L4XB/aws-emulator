Issue-Source: trace-sweep-divergence
Issue-Trace: lexv2-built-in-slot-type-as-slot-type
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lexv2-built-in-slot-type-as-slot-type lex-models-v2-slot-and-slot-type-listing slot-and-slot-type-updates-persist
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|CreateSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.allowInterrupt
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.allowInterrupt
Issue-Key: lexv2-models|CreateSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Initial.allowInterrupt
Issue-Key: lexv2-models|CreateSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Retry1.allowInterrupt
Issue-Key: lexv2-models|DescribeSlotType|2xx->2xx|$.description
Issue-Key: lexv2-models|DescribeSlotType|2xx->2xx|$.slotTypeValues[*]
Issue-Key: lexv2-models|DescribeSlotType|2xx->2xx|$.slotTypeValues[*].synonyms
Issue-Key: lexv2-models|DescribeSlotType|2xx->2xx|$.valueSelectionSetting.resolutionStrategy
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.description
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.obfuscationSetting
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.slotName
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.messageGroups[*].message.plainTextMessage.value
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Initial.allowInterrupt
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Retry1.allowInterrupt
Issue-Key: lexv2-models|DescribeSlot|2xx->2xx|$.valueElicitationSetting.slotConstraint
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# lexv2-models slot and slot-type writes do not round-trip the submitted body: allowInterrupt overridden and updates discarded

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSlot

## Description
Five divergence clusters, 4 causes. The lexmodelsv2 slot and slot-type write path does not preserve what the request sent: two prompt members are dropped or overridden at create time, and the two update operations keep the pre-update values. Every step answered the expected 200, so the divergence is entirely in stored/serialized state.

Cause 1 of 4: CreateSlot drops valueElicitationSetting.promptSpecification.allowInterrupt, and DescribeSlot never shows it.
AWS: Smithy PromptSpecification has required messageGroups and maxRetries plus optional allowInterrupt (BoxedBoolean, "indicates whether the user can interrupt a speech prompt from the bot"); CreateSlot/DescribeSlot echo the whole SlotValueElicitationSetting. When the request sets allowInterrupt true, AWS stores it and returns it on the create response and on every later DescribeSlot.
Emulator: the member is absent from both the CreateSlot response and the subsequent DescribeSlot, so the submitted value is neither echoed nor stored.
Why: allowInterrupt governs barge-in on a voice prompt. A client that sets it and reads back the slot sees no setting at all (so a read-modify-write loop silently drops it) and the runtime behaviour reverts to the service default.
Fix: carry promptSpecification.allowInterrupt through the slot write path and its serializer in the lexmodelsv2 crate.
Traces: lexv2-built-in-slot-type-as-slot-type#task#9 (CreateSlot) and #task#10 (DescribeSlot).

Cause 2 of 4: the per-attempt promptAttemptsSpecification entries are forced to allowInterrupt true, overriding a submitted false.
AWS: Smithy PromptAttemptSpecification has required allowedInputTypes and optional allowInterrupt; promptAttemptsSpecification is a map keyed by attempt (Initial, Retry1, ...). The submitted value is stored per attempt: a request sending allowInterrupt false for Initial and Retry1 is echoed with false for both.
Emulator: both attempts come back allowInterrupt true — the handler substitutes its own default instead of the request's value.
Why: barge-in is enabled on prompts the author explicitly made non-interruptible, which changes the dialog at runtime (callers can talk over prompts that must be heard) and no read-back ever reveals the override.
Fix: the promptAttemptsSpecification handling in the CreateSlot/UpdateSlot write path of the lexmodelsv2 crate — store the submitted per-attempt allowInterrupt and only default it when absent.
Traces: lex-models-v2-slot-and-slot-type-listing#task#12.

Cause 3 of 4: UpdateSlotType's new values are discarded — DescribeSlotType still returns the creation-time slot type.
AWS: Smithy UpdateSlotType (PUT, 202) takes required slotTypeName plus description, slotTypeValues (1..10000 SlotTypeValue{sampleValue, synonyms}) and valueSelectionSetting (resolutionStrategy of SlotValueResolutionStrategy = [OriginalValue, TopResolution, Concatenation]), and replaces the slot type's definition. A later DescribeSlotType returns the updated description, the full replaced slotTypeValues list (including each entry's synonyms) and the updated resolutionStrategy.
Emulator: DescribeSlotType after a successful UpdateSlotType returns the original description, only the first slot-type value (with no synonyms) and the original resolutionStrategy — the update response was accepted but nothing was written.
Why: silent data loss on the authoring path: added values and synonyms and a switch to TopResolution vanish without any error, so the built bot resolves utterances with the stale value list and a client that verifies via DescribeSlotType sees its own update rolled back.
Fix: the UpdateSlotType handler in the lexmodelsv2 crate — apply description, slotTypeValues and valueSelectionSetting to stored state.
Traces: slot-and-slot-type-updates-persist#task#10.

Cause 4 of 4: UpdateSlot's new values are discarded — DescribeSlot still returns the creation-time slot.
AWS: Smithy UpdateSlot takes required slotName and valueElicitationSetting plus description, slotTypeId, obfuscationSetting (ObfuscationSetting{obfuscationSettingType required}) and replaces the slot's definition; a later DescribeSlot returns the new slotName, description, prompt message, slotConstraint and obfuscationSetting.
Emulator: DescribeSlot after a successful UpdateSlot returns the original slotName, description, prompt text and slotConstraint, and no obfuscationSetting at all.
Why: the same silent data loss — a rename or a switch from Required to Optional never takes effect, and the obfuscationSetting that keeps slot values out of conversation logs is dropped, so values the author asked to be obscured are logged in clear.
Fix: the UpdateSlot handler in the lexmodelsv2 crate — apply the submitted slot definition (including obfuscationSetting) to stored state.
Traces: slot-and-slot-type-updates-persist#task#12 (the cluster also covers #task#15 of the same fixture, a second read of the same unapplied update).

No open issue carries these causes; the open lexv2-models issues cover refusal fidelity, scaffold stubs/authorization and two request-refusal causes.

## Evidence
Replay of simparity-wire-aws-v1; every step answered 200 -> 200, so only the body/state diverges. Names, ids and timestamps are one run's variable parts.

Cause 1 — lexv2-built-in-slot-type-as-slot-type task#9 CreateSlot and task#10 DescribeSlot: "$.valueElicitationSetting.promptSpecification.allowInterrupt: missing (expected True, got None)". The request sent allowInterrupt true.

Cause 2 — lex-models-v2-slot-and-slot-type-listing task#12 CreateSlot:
  "$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Initial.allowInterrupt: value_mismatch (expected False, got True)"
  "$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Retry1.allowInterrupt: value_mismatch (expected False, got True)"

Cause 3 — slot-and-slot-type-updates-persist task#10 DescribeSlotType, after an accepted UpdateSlotType:
  "$.description: value_mismatch (expected 'kinds of hotel room offered', got 'kinds of hotel room')"  (the two strings are the update's and the create's descriptions)
  "$.slotTypeValues[0].synonyms: missing (expected [{'value': 'one bed'}], got None)"
  "$.slotTypeValues[1]: missing (expected {'sampleValue': {'value': 'double'}, 'synonyms': None}, got None)"
  "$.slotTypeValues[2]: missing (expected {'sampleValue': {'value': 'suite'}, 'synonyms': None}, got None)"
  "$.valueSelectionSetting.resolutionStrategy: value_mismatch (expected 'TopResolution', got 'OriginalValue')"

Cause 4 — slot-and-slot-type-updates-persist task#12 (and task#15) DescribeSlot, after an accepted UpdateSlot:
  "$.slotName: value_mismatch (expected 'RoomChoice', got 'Kind')"
  "$.description: value_mismatch (expected 'which room the guest wants', got 'room kind')"
  "$.valueElicitationSetting.promptSpecification.messageGroups[0].message.plainTextMessage.value: value_mismatch (expected 'What room would you like?', got 'Which kind of room?')"
  "$.valueElicitationSetting.slotConstraint: value_mismatch (expected 'Optional', got 'Required')"
  "$.obfuscationSetting: missing (expected {'obfuscationSettingType': 'DefaultObfuscation'}, got None)"
  "$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.{Initial,Retry1}.allowInterrupt: value_mismatch (expected False, got True)" (cause 2 again, on the updated slot)
  In every pair the "got" value is what the CreateSlot request sent and the "expected" value is what the UpdateSlot request sent.

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): PromptSpecification{messageGroups required, maxRetries required, allowInterrupt BoxedBoolean, promptAttemptsSpecification map}; PromptAttemptSpecification{allowInterrupt BoxedBoolean, allowedInputTypes required, ...}; SlotValueElicitationSetting{slotConstraint required, promptSpecification, ...}; ObfuscationSetting{obfuscationSettingType required}; UpdateSlot/UpdateSlotType take the full definition (slotName/slotTypeName required) and return it; SlotValueResolutionStrategy = [OriginalValue, TopResolution, Concatenation].

## Steps to Reproduce
Cause 1: CreateSlot with valueElicitationSetting.promptSpecification{messageGroups, maxRetries, allowInterrupt: true} -> expect allowInterrupt true in the 200 body and in DescribeSlot.
Cause 2: CreateSlot with promptSpecification.promptAttemptsSpecification = {Initial:{allowInterrupt:false, allowedInputTypes:{...}}, Retry1:{allowInterrupt:false, allowedInputTypes:{...}}} -> expect both attempts to come back allowInterrupt false.
Cause 3: CreateSlotType(slotTypeName=T, description=D1, slotTypeValues=[{sampleValue:{value:'single'}}], valueSelectionSetting={resolutionStrategy:'OriginalValue'}); then UpdateSlotType(slotTypeId, slotTypeName=T, description=D2, slotTypeValues=[{sampleValue:{value:'single'},synonyms:[{value:'one bed'}]},{sampleValue:{value:'double'}},{sampleValue:{value:'suite'}}], valueSelectionSetting={resolutionStrategy:'TopResolution'}) -> DescribeSlotType must return D2, all three values with the synonyms, and TopResolution.
Cause 4: CreateSlot(slotName='Kind', description='room kind', valueElicitationSetting{slotConstraint:'Required', promptSpecification{...'Which kind of room?'}}); then UpdateSlot(slotId, slotName='RoomChoice', description='which room the guest wants', valueElicitationSetting{slotConstraint:'Optional', promptSpecification{...'What room would you like?'}}, obfuscationSetting={obfuscationSettingType:'DefaultObfuscation'}) -> DescribeSlot must return the updated name, description, prompt, Optional constraint and the obfuscationSetting.
