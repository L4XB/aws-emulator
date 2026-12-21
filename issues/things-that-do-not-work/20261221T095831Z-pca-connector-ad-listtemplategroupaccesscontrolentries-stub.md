Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pca-connector-ad.delete-template-group-access-control-entry-unknown-template-is-no-op
Issue-Shape-Id: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Key: pca-connector-ad.delete-template-group-access-control-entry-unknown-template-is-no-op|run#14|AssertionError|assert listing == want, f"listing entries after the deletes answered {listing!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Trace-Services: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Commit: 2a13e98e10826783e3f81847a9393b23c2817279

# Implement pca-connector-ad ListTemplateGroupAccessControlEntries: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `2a13e98e10826783e3f81847a9393b23c2817279`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTemplateGroupAccessControlEntries

## Description
`ListTemplateGroupAccessControlEntries` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/list_template_group_access_control_entries.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListTemplateGroupAccessControlEntries` call, so each one unblocks only when `ListTemplateGroupAccessControlEntries` works: `pca-connector-ad.delete-template-group-access-control-entry-unknown-template-is-no-op`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/list_template_group_access_control_entries.rs`. Replaying the corpus, the emulator refused the `ListTemplateGroupAccessControlEntries` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_pca_connector_ad_delete_template_group_access_control_entry_unknown_template_is_no_op.py", line 64, in run
    assert listing == want, f"listing entries after the deletes answered {listing!r}, expected {want!r}"
           ^^^^^^^^^^^^^^^
AssertionError: listing entries after the deletes answered ('NotImplemented', 'operation ListTemplateGroupAccessControlEntries is scaffolded but not implemented in this emulator', None, None), expected ('ResourceNotFoundException', 'Template was not found: arn:aws:pca-connector-ad:us-west-2:000000000000:connector/db23c649-c8ee-4456-864b-2234aee62917/template/b9b560df-a9c9-44b4-babb-dd16e15e0052.', 'arn:aws:pca-connector-ad:us-west-2:000000000000:connector/db23c649-c8ee-4456-864b-2234aee62917/template/b9b560df-a9c9-44b4-babb-dd16e15e0052', 'Template')

## Steps to Reproduce
Boot the pca-connector-ad emulator
Call ListTemplateGroupAccessControlEntries and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
