Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pca-connector-ad.update-template-unknown-template-rejected
Issue-Shape-Id: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Key: pca-connector-ad.update-template-unknown-template-rejected|run#12|AssertionError|assert got == want, f"UpdateTemplate on an unknown template answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Trace-Services: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Commit: 686945d1352bb5d6f6cac4207203a6f061aee630

# Implement pca-connector-ad UpdateTemplate: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `686945d1352bb5d6f6cac4207203a6f061aee630`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTemplate

## Description
`UpdateTemplate` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/update_template.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `UpdateTemplate` call, so each one unblocks only when `UpdateTemplate` works: `pca-connector-ad.update-template-unknown-template-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/update_template.rs`. Replaying the corpus, the emulator refused the `UpdateTemplate` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_pca_connector_ad_update_template_unknown_template_rejected.py", line 70, in run
    assert got == want, f"UpdateTemplate on an unknown template answered {got!r}, expected {want!r}"
           ^^^^^^^^^^^
AssertionError: UpdateTemplate on an unknown template answered ('NotImplemented', 'operation UpdateTemplate is scaffolded but not implemented in this emulator', None, None), expected ('ResourceNotFoundException', 'Template was not found: arn:aws:pca-connector-ad:us-west-2:000000000000:connector/cbd3b38f-6a7c-4e0c-9d77-2ed7b5c425e1/template/2636adae-5a74-4f96-8672-2c228c2f9c4e.', 'arn:aws:pca-connector-ad:us-west-2:000000000000:connector/cbd3b38f-6a7c-4e0c-9d77-2ed7b5c425e1/template/2636adae-5a74-4f96-8672-2c228c2f9c4e', 'Template')

## Steps to Reproduce
Boot the pca-connector-ad emulator
Call UpdateTemplate and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
