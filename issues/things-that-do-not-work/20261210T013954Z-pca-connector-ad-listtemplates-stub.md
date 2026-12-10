Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pca-connector-ad.list-templates-unknown-connector-rejected
Issue-Shape-Id: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Key: pca-connector-ad.list-templates-unknown-connector-rejected|run#9|AssertionError|assert got == want, f"ListTemplates on an unknown connector answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Trace-Services: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Commit: 686945d1352bb5d6f6cac4207203a6f061aee630

# Implement pca-connector-ad ListTemplates: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `686945d1352bb5d6f6cac4207203a6f061aee630`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTemplates

## Description
`ListTemplates` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/list_templates.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListTemplates` call, so each one unblocks only when `ListTemplates` works: `pca-connector-ad.list-templates-unknown-connector-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/list_templates.rs`. Replaying the corpus, the emulator refused the `ListTemplates` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_pca_connector_ad_list_templates_unknown_connector_rejected.py", line 46, in run
    assert got == want, f"ListTemplates on an unknown connector answered {got!r}, expected {want!r}"
           ^^^^^^^^^^^
AssertionError: ListTemplates on an unknown connector answered ('NotImplemented', 'operation ListTemplates is scaffolded but not implemented in this emulator', None, None), expected ('ResourceNotFoundException', 'Connector was not found: arn:aws:pca-connector-ad:us-west-2:000000000000:connector/68f50b5e-4459-44d9-be06-8a18c6386842.', 'arn:aws:pca-connector-ad:us-west-2:000000000000:connector/68f50b5e-4459-44d9-be06-8a18c6386842', 'Connector')

## Steps to Reproduce
Boot the pca-connector-ad emulator
Call ListTemplates and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
