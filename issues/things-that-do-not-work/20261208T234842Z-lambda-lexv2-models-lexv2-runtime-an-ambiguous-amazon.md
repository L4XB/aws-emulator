Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.dialog-hook-event-carries-an-unambiguous-time-as-its-interpreted-value lambda__lexv2-models__lexv2-runtime.dialog-hook-receives-ambiguous-time-as-resolved-values
Issue-Key: lambda__lexv2-models__lexv2-runtime.dialog-hook-event-carries-an-unambiguous-time-as-its-interpreted-value|run#15|AssertionError|assert unsure["interpretedValue"] is None, (
Issue-Key: lambda__lexv2-models__lexv2-runtime.dialog-hook-receives-ambiguous-time-as-resolved-values|run#25|AssertionError|assert value.get("interpretedValue") is None, (
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# lambda__lexv2-models__lexv2-runtime: an ambiguous AMAZON.Time utterance reaches the code hook with interpretedValue filled in from the first resolvedValue instead of left unset

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
Cause 1 of 1: Lex V2's slot resolution for a built-in time slot copies the first resolved value into interpretedValue even when the utterance resolves to more than one time, so a dialog code hook cannot tell an ambiguous time from a determined one. Two checks are grounded in this one cause.

AWS: Smithy (lexruntimev2) shape Value — member `interpretedValue` is documented as "The value that Amazon Lex V2 determines for the slot, given the user input", and `resolvedValues` as "A list of values that Amazon Lex V2 determines are possible resolutions for the user input. The first value matches the interpretedValue." For an ambiguous 12-hour time utterance such as "10 o'clock", AMAZON.Time determines no single value: the slot handed to the dialog code hook (and returned in sessionState.intent.slots) lists both readings in resolvedValues and carries NO interpretedValue, which is exactly how a hook knows it must disambiguate or re-elicit. An unambiguous utterance ("10 am", "22:00") does carry interpretedValue. The fixed structure is the requirement; the particular strings are values derived from the utterance.

Emulator: the hook receives the slot with interpretedValue set to the first resolved value. The recorded slot value was {'originalValue': "10 o'clock", 'interpretedValue': '10:00', 'resolvedValues': ['10:00', '22:00']} — resolvedValues is correct (both readings present), but interpretedValue is populated where AWS leaves it absent. Both checks assert the same thing and fail the same way:
  AssertionError: for '10 o'clock' the hook received interpretedValue '10:00', expected none for an ambiguous time
  AssertionError: an ambiguous time reached the hook with interpretedValue '10:00', expected null
(the '10 o'clock'/'10:00'/'22:00' literals are this scenario's values, not part of the requirement.)

Why: a code hook that branches on `slot['value'].get('interpretedValue') is None` — the documented way to detect an unresolved/ambiguous slot — never takes the disambiguation branch. It silently accepts the morning reading when the user may have meant the evening one, and the whole ElicitSlot-to-disambiguate dialog path becomes unreachable.

Fix: the lexv2-runtime dialog engine's slot-value construction for built-in AMAZON.Time — when resolution yields more than one candidate, populate resolvedValues and leave interpretedValue unset instead of defaulting it to resolvedValues[0]. This also governs the slot values echoed back in the RecognizeText/RecognizeUtterance sessionState.

Traces: lambda__lexv2-models__lexv2-runtime.dialog-hook-event-carries-an-unambiguous-time-as-its-interpreted-value and lambda__lexv2-models__lexv2-runtime.dialog-hook-receives-ambiguous-time-as-resolved-values. Neither is covered by the open lexv2 code-hook bundles 20261202T030634Z-lambda-lexv2-models-lexv2-runtime-8-net-new-5958f4.md or 20261204T011732Z-lambda-lexv2-models-lexv2-runtime-6-net-new-9124b5.md (transcriptions, resolvedContext, invocationLabel, capture order) — neither carries these replay keys.

## Evidence
Expected (AWS, per the lexruntimev2 Value shape): for the ambiguous utterance "10 o'clock" on an AMAZON.Time slot the dialog code hook's event carries
  {"originalValue": "10 o'clock", "resolvedValues": ["10:00", "22:00"]}
with interpretedValue absent/null; an unambiguous utterance carries interpretedValue.

Actual (emulator): the hook received
  {'originalValue': "10 o'clock", 'interpretedValue': '10:00', 'resolvedValues': ['10:00', '22:00']}
failing both checks:
  AssertionError: for '10 o'clock' the hook received interpretedValue '10:00', expected none for an ambiguous time; the whole value was {'originalValue': "10 o'clock", 'interpretedValue': '10:00', 'resolvedValues': ['10:00', '22:00']}
  AssertionError: an ambiguous time reached the hook with interpretedValue '10:00', expected null

## Steps to Reproduce
1. Create a Lex V2 bot with an en_US locale and an intent carrying a slot of built-in type AMAZON.Time, with a dialog code hook enabled on a Lambda function that copies sessionState.intent.slots into a session attribute.
2. Build the locale, create a bot version and a bot alias wired to that Lambda for the locale.
3. RecognizeText an utterance that fills the time slot ambiguously, e.g. "10 o'clock".
4. Read the slot value the hook saw from the returned session attribute.
5. Observe interpretedValue == '10:00' where AWS leaves it unset, with resolvedValues ['10:00','22:00'].
6. Re-replay both check ids in trace_ids.
