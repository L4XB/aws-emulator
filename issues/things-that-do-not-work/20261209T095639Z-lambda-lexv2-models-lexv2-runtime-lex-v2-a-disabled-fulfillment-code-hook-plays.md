Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-is-skipped-and-its-success-response-still-plays lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-plays-its-success-response-without-calling-the-function lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-sends-success-response-without-invoking-the-function
Issue-Key: lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-is-skipped-and-its-success-response-still-plays|run#14|AssertionError|assert off[3] == [_DONE], (
Issue-Key: lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-plays-its-success-response-without-calling-the-function|run#21|AssertionError|assert off_said == ["TellJoke done"], (
Issue-Key: lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-sends-success-response-without-invoking-the-function|run#24|AssertionError|assert _PLAIN_DONE in said, (
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# Lex V2: a disabled fulfillment code hook plays no success response - the turn returns no messages

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
Cause 1 of 1: when an intent's fulfillment code hook is disabled, Lex does not treat fulfillment as successful.

AWS: fulfillmentCodeHook.enabled = false means the Lambda hook is skipped and the turn proceeds exactly as if the hook had returned success: Lex plays the intent's configured success response (fulfillmentCodeHook.postFulfillmentStatusSpecification.successResponse / the intent's closing response), the dialogAction is Close and the intent state is Fulfilled. The message text is the one configured on the intent; nothing in it comes from the request.
Emulator: the turn returns an empty messages list - no success response is played - and the intent is left in state 'ReadyForFulfillment' with dialogAction Close.
Why: a bot whose fulfillment is handled outside Lex (the standard use of a disabled hook) says nothing to the user, and a client reading intent.state sees an unfulfilled intent, so retry/confirmation logic re-prompts forever.
Fix: the lexv2-runtime dialog engine's fulfillment step - when the code hook is disabled, take the success path (emit the configured success/closing response and set the intent state to Fulfilled) instead of skipping the response.
Traces: the three failing checks below; all three are the same disabled-hook path exercised from different intents.

## Evidence
- lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-is-skipped-and-its-success-response-still-plays: AssertionError: the disabled intent returned messages [], expected only its success response 'your membership is updated', as if the hook had returned successfully.
- lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-plays-its-success-response-without-calling-the-function: AssertionError: a disabled hook's turn said [], expected only the success response.
- lambda__lexv2-models__lexv2-runtime.disabled-fulfillment-hook-sends-success-response-without-invoking-the-function: AssertionError: the unhooked turn said []; a disabled hook counts as a successful one, so the success response 'Opening hours request handled.' is due; the turn was {'dialogAction': {'type': 'Close'}, 'intent': {'name': 'StoreHours', 'slots': {}, 'state': 'ReadyForFulfillment', 'confirmationState': 'None'}, ...}

The quoted response texts are the ones configured on each intent (variable); the requirement is that the configured success response is played and the intent state is Fulfilled.

## Steps to Reproduce
1. Build a Lex V2 bot with an intent whose fulfillmentCodeHook has enabled=false and a postFulfillmentStatusSpecification.successResponse message (and a Lambda alias attached to the locale).
2. Build the bot locale and create a version/alias.
3. Call RecognizeText with an utterance that fills the intent's slots so it is ready for fulfillment.
4. Observe messages: [] and intent.state 'ReadyForFulfillment'; AWS plays the success response and reports state 'Fulfilled', without invoking the function.
