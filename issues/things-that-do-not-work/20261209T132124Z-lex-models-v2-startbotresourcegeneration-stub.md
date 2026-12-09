Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.start-bot-resource-generation-rejected-until-locale-enables-builder
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.start-bot-resource-generation-rejected-until-locale-enables-builder|run#15|AssertionError|assert got == expected, f"the refusal was {got!r}, expected {expected!r}"
Issue-Commit: 70e89c15aee54d561b138ed139f223897f50e03e

# Implement lex-models-v2 StartBotResourceGeneration: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `70e89c15aee54d561b138ed139f223897f50e03e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBotResourceGeneration

## Description
`StartBotResourceGeneration` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_bot_resource_generation.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `StartBotResourceGeneration` call, so each one unblocks only when `StartBotResourceGeneration` works: `lexv2-models.start-bot-resource-generation-rejected-until-locale-enables-builder`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_bot_resource_generation.rs`. Replaying the corpus, the emulator refused the `StartBotResourceGeneration` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_lexv2_models_start_bot_resource_generation_rejected_until_locale_enables_builder.py", line 162, in run
    assert got == expected, f"the refusal was {got!r}, expected {expected!r}"
           ^^^^^^^^^^^^^^^
AssertionError: the refusal was ('NotImplemented', 'operation StartBotResourceGeneration is scaffolded but not implemented in this emulator'), expected ('ValidationException', 'descriptive-bot-builder is not enabled within the bot locale en_GB. Please enable it and try again.')

## Steps to Reproduce
Boot the lex-models-v2 emulator
Call StartBotResourceGeneration and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
