Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models__lexv2-runtime.built-in-number-slot-rejects-a-reply-without-a-number-and-elicits-again
Issue-Key: lexv2-models__lexv2-runtime.built-in-number-slot-rejects-a-reply-without-a-number-and-elicits-again|run#21|AssertionError|assert value.get("interpretedValue") == digits, (
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: c9be3d780b9df37e3d8a472c0456aca8079a49f4

# lexv2-runtime: the AMAZON.Number built-in slot type resolves number words only in en_US — in es_US and de_DE a spelled-out number leaves the slot value empty and the intent never reaches ReadyForFulfillment

> _Note: this issue was identified against the code base at commit `c9be3d780b9df37e3d8a472c0456aca8079a49f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
One net-new root cause in the lexv2-runtime recognition engine's built-in slot resolver.

Cause 1 of 1: a reply that spells a number out in a non-English locale is not resolved to its digits, so an AMAZON.Number slot stays unfilled.

AWS: RecognizeText advances the session and returns sessionState.intent.slots.<slotName>.value, whose interpretedValue member carries the value Lex resolved from the utterance (Smithy: lexv2-runtime RecognizeText -> RecognizeTextResponse.sessionState : SessionState; the slot Value shape carries interpretedValue/originalValue/resolvedValues; POST /bots/{botId}/botAliases/{botAliasId}/botLocales/{localeId}/sessions/{sessionId}/text). The Smithy model does not enumerate the AMAZON.Number lexicon per locale, so for the resolution itself: recorded behavior only — the recording shows that in every locale the bot locale was built for, a reply that spells a number out is resolved to its digit string in interpretedValue, and the intent whose only required slot that is then reports intent.state == "ReadyForFulfillment". The recording covers en_US ("nine" -> "9", "thirty" -> "30"), es_US ("nueve" -> "9", "treinta" -> "30") and de_DE ("neun" -> "9", "dreissig" -> "30"), each in a session where the immediately preceding reply held no number and was correctly refused and re-elicited.

Emulator: the en_US turns resolve, but the first non-English turn does not. After the number-free reply was correctly refused and the slot re-elicited, the es_US reply spelling the number out leaves the slot value an empty object — the check reports "es_US: after the refused reply, 'nueve' resolved to {}, expected interpretedValue '9'". The slot is therefore still unfilled and the intent does not advance to ReadyForFulfillment. The locale itself built to "Built" and the alias had the locale enabled, so this is not a build or alias gap: the number lexicon the resolver consults is English-only, and a non-English number word falls through to no resolution.

Why: a client building a Spanish- or German-locale bot with an AMAZON.Number slot can never complete the dialog. Every numeric elicitation loops forever: the caller's valid spoken or typed number is treated exactly like a reply holding no number, so the slot is re-elicited indefinitely, the intent never becomes ReadyForFulfillment and no fulfillment hook ever runs. Multi-locale bots silently work in en_US and dead-end everywhere else, which is the worst failure shape because it passes a single-locale smoke test.

Fix: the built-in slot-type resolution component the lexv2-runtime recognition engine uses for AMAZON.Number — the number-word lexicon must be keyed by the turn's localeId rather than being a single English table, and RecognizeText/RecognizeUtterance must then populate the slot's value.interpretedValue with the resolved digit string and advance intent.state. Numeral digits must keep resolving in every locale as they do today.

Traces: check lexv2-models__lexv2-runtime.built-in-number-slot-rejects-a-reply-without-a-number-and-elicits-again (the es_US pair; the de_DE pair is unreached because the check stops at the first locale that fails).

## Evidence
Failing check: lexv2-models__lexv2-runtime.built-in-number-slot-rejects-a-reply-without-a-number-and-elicits-again [mismatch]

AssertionError at check line 300:
  assert value.get("interpretedValue") == digits
  AssertionError: es_US: after the refused reply, 'nueve' resolved to {}, expected interpretedValue '9'

Expected (AWS): RecognizeText(localeId="es_US", text="enviar nueve paquetes") returns
  sessionState.intent.slots.parcels.value.interpretedValue == "9"
  sessionState.intent.state == "ReadyForFulfillment"

Actual (emulator): sessionState.intent.slots.parcels.value == {} — no interpretedValue at all;
the slot stays unfilled and the intent does not reach ReadyForFulfillment.

The same shape of turn in en_US ("send nine parcels" -> "9") passes in the same run and against
the same bot, which isolates the divergence to locale-specific number-word resolution rather than
to slot writing, session storage or the AMAZON.Number slot type generally.

## Steps to Reproduce
1. lexv2-models: CreateBot, then CreateBotLocale for en_US, es_US and de_DE (nluIntentConfidenceThreshold 0.40).
2. In each locale create an intent OrderParcels with one Required slot 'parcels' of built-in type AMAZON.Number, sample utterances carrying {parcels} (e.g. es_US "enviar {} paquetes"), and an elicitation prompt.
3. BuildBotLocale each locale and wait for botLocaleStatus == "Built"; take the DRAFT test alias from ListBotAliases.
4. For localeId=es_US, in one fresh sessionId: RecognizeText the opener naming no amount ("enviar unos paquetes") — the slot is elicited (correct today).
5. RecognizeText a reply holding no number ("azul") — the slot stays empty and is elicited again (correct today).
6. RecognizeText the number spelled out: "enviar nueve paquetes".
7. Observe sessionState.intent.slots.parcels.value is {} and intent.state is not "ReadyForFulfillment"; AWS resolves interpretedValue "9" and reports ReadyForFulfillment. Repeat with "treinta" -> "30", and with de_DE "neun"/"dreissig".
