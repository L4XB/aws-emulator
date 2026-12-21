Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected
Issue-Key: lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected|run#20|AssertionError|assert filled is None, f"Flavor took {filled!r}; 'pickle' is no ShakeFlavor value"
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0 com.amazonaws.polly#Parrot_v1 com.amazonaws.transcribestreaming#Transcribe
Issue-Commit: aea3dcd6093d6f510c871155d0ef3dcafca34665

# lexv2-runtime: a spoken turn fills a TopResolution custom slot with a slot-type value the caller never said — RecognizeUtterance resolves "pickle shake" to Flavor=chocolate instead of leaving the slot null and re-eliciting

> _Note: this issue was identified against the code base at commit `aea3dcd6093d6f510c871155d0ef3dcafca34665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeUtterance

## Description
1 net-new cause on the Lex V2 speech (RecognizeUtterance) slot-resolution path of this heading.

Cause 1 of 1: on a speech turn whose utterance contains a word that is NOT a value (or synonym) of the intent slot's custom slot type, the emulator still fills that slot, and fills it with one of the slot type's configured values rather than anything the caller said.
AWS:      Smithy (com.amazonaws.lexmodelsv2): SlotValueSelectionSetting.resolutionStrategy (enum SlotValueResolutionStrategy: OriginalValue | TopResolution | Concatenation) is documented as "TOP_RESOLUTION - If there is a resolution list for the slot, return the first value in the resolution list as the slot type value. If there is no resolution list, null is returned." So under TopResolution a spoken word that matches no sample value or synonym of the custom slot type produces NO resolution list and therefore NO slot value: the slot is absent from sessionState.intent.slots (or carries a null value), the matched intent stays in its elicitation, and Lex answers the turn with dialogAction {type: ElicitSlot, slotToElicit: <slot>} and that slot's configured elicitation prompt. Recorded behavior confirms this: the turn is answered 200 with the prompt message and the slot unfilled, and GetSession for the same session still reads the slot unfilled with the slot elicited. Lex never substitutes a slot-type value that does not appear in the transcription.
Emulator: the same spoken turn comes back with the slot FILLED from the slot type's value list: sessionState.intent.slots['Flavor'] = {'value': {'originalValue': 'chocolate', 'interpretedValue': 'chocolate', 'resolvedValues': ['chocolate']}, 'shape': 'Scalar'} — and 'chocolate' is not in the utterance at all (the decoded inputTranscript of the same response contains the spoken words, which the check verified before this point: it asserts 'shake' is present). Note originalValue is also 'chocolate', i.e. the emulator did not even echo what was transcribed; it appears to pick a slot-type value (here the first configured sample value) instead of matching the transcription against the slot type under TopResolution. Because the slot is considered filled, the dialog does not stay in ElicitSlot for it. The bot name, slot name 'Flavor', the slot-type values (chocolate/vanilla/strawberry), the spoken word 'pickle' and the prompt text are this check's configuration filling the template; the requirement is that a transcription matching no value of a TopResolution slot type leaves the slot unresolved and the slot elicited.
Why:      a client driving a voice dialog receives a confirmed order for something the caller never asked for. The whole rejection path of a voice bot (unrecognised value -> re-prompt -> maxRetries) is dead: the caller's unmatched answer is silently replaced by an arbitrary catalog value, the intent proceeds to confirmation/fulfillment with fabricated data, and no re-prompt is ever spoken. A validation code hook keyed on an empty slot also never fires.
Fix:      the slot-resolution step of the lexv2-runtime dialog engine on the RecognizeUtterance speech path — resolve each slot by matching the transcription against the slot type's sample values and synonyms per the locale's resolutionStrategy, and when nothing matches under TopResolution leave the slot unset so the dialog re-elicits it with its promptSpecification; do not default to a slot-type value.
Traces:   lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected.
Related, does not cover this: the open 20261213T063102Z-lambda-lexv2-models-lexv2-runtime-2-net-new.md covers the empty per-transcription resolvedSlots on the speech path and the extra shape='Scalar' member on a scalar slot (the extra 'shape' key visible in the value above is that issue's cause 2, NOT part of this one); neither describes a slot being filled with an unspoken slot-type value. The open 20261220T053029Z-...-elicitationcodehook-label-is.md is about which code-hook label runs on a re-elicited prompt. File-and-name is deliberate.

Not filed from this check (not emulator defects / already covered): the earlier legs of the same check passed — RecognizeUtterance with responseContentType 'audio/flac' is correctly refused ValidationException "Unsupported accept header audio/flac" and GetSession after it correctly answers ResourceNotFoundException.

## Evidence
Check lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected, line 407:
  filled = (state["intent"].get("slots") or {}).get("Flavor")
  assert filled is None, f"Flavor took {filled!r}; 'pickle' is no ShakeFlavor value"
->  AssertionError: Flavor took {'value': {'originalValue': 'chocolate', 'interpretedValue': 'chocolate', 'resolvedValues': ['chocolate']}, 'shape': 'Scalar'}; 'pickle' is no ShakeFlavor value

Expected (AWS): sessionState.intent.name == 'OrderShake' with slots carrying NO value for 'Flavor', dialogAction == {'type': 'ElicitSlot', 'slotToElicit': 'Flavor'}, messages == [the slot's prompt], contentType 'audio/pcm', and GetSession for the same session still holding Flavor unfilled and elicited.
Actual (emulator): intent 'OrderShake' matched, inputTranscript decoded and containing the spoken words, but Flavor resolved to the slot type's 'chocolate' with originalValue 'chocolate' — a value absent from the transcription — so the slot counts as filled and the turn does not stay in ElicitSlot for it.

Slot type under test: ShakeFlavor, sampleValues chocolate/vanilla/strawberry, valueSelectionSetting.resolutionStrategy = TopResolution; slot 'Flavor' Required with promptSpecification maxRetries 1. Those names/values are this replay's configuration; the requirement is the resolution rule.

## Steps to Reproduce
1. Create an IAM role assumable by lexv2.amazonaws.com and a Lex V2 bot from it, with an en_US locale (nluIntentConfidenceThreshold 0.40, voiceSettings Joanna/standard).
2. CreateSlotType 'ShakeFlavor' with sampleValues ('chocolate','vanilla','strawberry') and valueSelectionSetting {resolutionStrategy: 'TopResolution'} (no synonyms).
3. CreateIntent 'OrderShake' with sample utterances 'I want a {Flavor} shake', 'can I get a {Flavor} milkshake', 'I would like a shake' and an intentClosingSetting; CreateSlot 'Flavor' of that slot type, slotConstraint Required, promptSpecification message 'Which flavor would you like', maxRetries 1; UpdateIntent with slotPriorities naming the slot; BuildBotLocale and wait for Built; use the bot's single test alias on DRAFT.
4. Synthesize 8 kHz PCM caller audio saying a phrase that matches the utterance pattern but whose slot word is NOT a slot-type value — e.g. Polly SynthesizeSpeech of 'I want a' and 'pickle shake' spliced with silence.
5. Call RecognizeUtterance with that inputStream, requestContentType 'audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; is-big-endian=false' and responseContentType 'audio/pcm'.
6. Base64-decode + gunzip the response's sessionState header: AWS leaves intent.slots without a value for 'Flavor' and sets dialogAction to ElicitSlot/Flavor with the prompt in messages; the emulator returns Flavor resolved to 'chocolate'. GetSession for the same session shows the same fabricated fill.
Then re-replay the check id in trace_ids.
