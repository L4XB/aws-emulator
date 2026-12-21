Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models__lexv2-runtime.built-in-number-slot-resolves-number-words-to-digits-in-each-locale
Issue-Key: lex-models-v2|ListBuiltInSlotTypes|NotImplemented
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: c9be3d780b9df37e3d8a472c0456aca8079a49f4

# Implement lex-models-v2 ListBuiltInSlotTypes: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `c9be3d780b9df37e3d8a472c0456aca8079a49f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBuiltInSlotTypes

## Description
`ListBuiltInSlotTypes` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_built_in_slot_types.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListBuiltInSlotTypes` call, so each one unblocks only when `ListBuiltInSlotTypes` works: `lexv2-models__lexv2-runtime.built-in-number-slot-resolves-number-words-to-digits-in-each-locale`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_built_in_slot_types.rs`. Replaying the corpus, the emulator refused the `ListBuiltInSlotTypes` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListBuiltInSlotTypes operation: operation ListBuiltInSlotTypes is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the lex-models-v2 emulator
Call ListBuiltInSlotTypes and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
