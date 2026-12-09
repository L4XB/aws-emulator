Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.id-mapping-table-create-get-list-delete cleanrooms.id-mapping-table-unassociated-target-namespace-rejected cleanrooms.id-namespace-association-rename-seen-through-collaboration
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|CreateIdNamespaceAssociation|NotImplemented
Issue-Commit: 24a4d662d4924748a117391123b6fdcac5eeb66f

# Implement cleanrooms CreateIdNamespaceAssociation: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `24a4d662d4924748a117391123b6fdcac5eeb66f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIdNamespaceAssociation

## Description
`CreateIdNamespaceAssociation` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/create_id_namespace_association.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `CreateIdNamespaceAssociation` call, so each one unblocks only when `CreateIdNamespaceAssociation` works: `cleanrooms.id-mapping-table-create-get-list-delete`, `cleanrooms.id-mapping-table-unassociated-target-namespace-rejected`, `cleanrooms.id-namespace-association-rename-seen-through-collaboration`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/create_id_namespace_association.rs`. Replaying the corpus, the emulator refused the `CreateIdNamespaceAssociation` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateIdNamespaceAssociation operation: operation CreateIdNamespaceAssociation is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the cleanrooms emulator
Call CreateIdNamespaceAssociation and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
