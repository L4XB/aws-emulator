Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.semantic-strategy-extracts-stated-fact-into-searchable-memory
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|SearchMemories|NotImplemented
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# Implement opensearchmemory SearchMemories: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchMemories

## Description
`SearchMemories` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/search_memories.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `SearchMemories` call, so each one unblocks only when `SearchMemories` works: `opensearchmemory.semantic-strategy-extracts-stated-fact-into-searchable-memory`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/search_memories.rs`. Replaying the corpus, the emulator refused the `SearchMemories` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the SearchMemories operation: operation SearchMemories is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the opensearchmemory emulator
Call SearchMemories and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
