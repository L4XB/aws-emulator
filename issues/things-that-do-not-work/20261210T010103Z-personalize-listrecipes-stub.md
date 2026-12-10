Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.describe-unsupported-recipe-rejected personalize.list-recipes-domain-filter-partitions-catalog personalize.recipe-description-agrees-with-listing
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListRecipes|NotImplemented
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 02077853f33c0b7ddb4d43fa13c3bda80d507d64

# Implement personalize ListRecipes: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `02077853f33c0b7ddb4d43fa13c3bda80d507d64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecipes

## Description
`ListRecipes` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_recipes.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `ListRecipes` call, so each one unblocks only when `ListRecipes` works: `personalize.describe-unsupported-recipe-rejected`, `personalize.list-recipes-domain-filter-partitions-catalog`, `personalize.recipe-description-agrees-with-listing`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_recipes.rs`. Replaying the corpus, the emulator refused the `ListRecipes` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListRecipes operation: operation ListRecipes is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the personalize emulator
Call ListRecipes and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
