Issue-Source: trace-sweep-divergence
Issue-Trace: securityhub-list-standards-control-associations-request-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityhub-list-standards-control-associations-request-validation
Issue-Shape-Id: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Key: securityhub|stub:ListStandardsControlAssociations
Issue-Finder-Service: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Trace-Services: com.amazonaws.securityhub#SecurityHubAPIService
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# Implement securityhub ListStandardsControlAssociations: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStandardsControlAssociations

## Description
`ListStandardsControlAssociations` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-securityhub-securityhubapiservice/src/ops/list_standards_control_associations.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListStandardsControlAssociations` call, so each one unblocks only when `ListStandardsControlAssociations` works: `securityhub-list-standards-control-associations-request-validation#task#1`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-securityhub-securityhubapiservice/src/ops/list_standards_control_associations.rs`. Replaying the corpus, the emulator refused the `ListStandardsControlAssociations` call: status: expected 400, got 501
$.Code: missing (expected 'InvalidInputException', got None)
$.Type: missing (expected 'InvalidInputException', got None)
$.RequestId: missing (expected '<shaped-not-asserted>', got None)
$.Message: value_mismatch (expected "Missing required parameter: 'SecurityControlId'.", got 'operation GET /associations is not implemented in this emulator')
$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'NotImplemented')

## Steps to Reproduce
Boot the securityhub emulator
Call ListStandardsControlAssociations and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
