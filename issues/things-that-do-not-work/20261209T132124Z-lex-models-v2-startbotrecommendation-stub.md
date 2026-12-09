Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.bot-recommendation-completes-and-serves-its-results lexv2-models.bot-recommendation-lists-intents-discovered-in-own-transcripts lexv2-models.list-recommended-intents-rejects-unissued-recommendation-id lexv2-models.start-bot-recommendation-rejects-locale-with-custom-intent
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lex-models-v2|StartBotRecommendation|NotImplemented
Issue-Key: lexv2-models.start-bot-recommendation-rejects-locale-with-custom-intent|run#28|AssertionError|assert got == ("ValidationException", "Bot recommendation requests aren't supported when the "
Issue-Commit: 70e89c15aee54d561b138ed139f223897f50e03e

# Implement lex-models-v2 StartBotRecommendation: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `70e89c15aee54d561b138ed139f223897f50e03e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBotRecommendation

## Description
`StartBotRecommendation` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_bot_recommendation.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `StartBotRecommendation` call, so each one unblocks only when `StartBotRecommendation` works: `lexv2-models.bot-recommendation-completes-and-serves-its-results`, `lexv2-models.bot-recommendation-lists-intents-discovered-in-own-transcripts`, `lexv2-models.list-recommended-intents-rejects-unissued-recommendation-id`, `lexv2-models.start-bot-recommendation-rejects-locale-with-custom-intent`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_bot_recommendation.rs`. Replaying the corpus, the emulator refused the `StartBotRecommendation` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the StartBotRecommendation operation: operation StartBotRecommendation is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the lex-models-v2 emulator
Call StartBotRecommendation and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
