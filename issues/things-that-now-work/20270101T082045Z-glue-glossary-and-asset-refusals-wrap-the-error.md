Issue-Source: trace-sweep-divergence
Issue-Trace: glue-glossary-term-partial-update-and-rename
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-glossary-term-partial-update-and-rename glue-glossary-terms-disassociated-from-reference-link-asset glue-glossary-update-rename-and-clear-description
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|UpdateGlossaryTerm|4xx->4xx|$.Message
Issue-Key: glue|DisassociateGlossaryTerms|4xx->4xx|$.Message
Issue-Key: glue|UpdateGlossary|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd

# Glue glossary and asset refusals wrap the error Message in a JSON envelope

> _Note: this issue was identified against the code base at commit `8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateGlossaryTerm

## Description
This bundle carries 3 causes, one per operation, all the same serializer defect: the business-metadata refusals serve the whole JSON error envelope as the VALUE of the error's Message member, so the body reads {"Message":"{\"Message\":\"<sentence>\"}"} instead of {"Message":"<sentence>"}. The HTTP status (400) and the error code are correct on all three steps; only the message value is double-encoded.

Cause 1 of 3 - fixture glue-glossary-term-partial-update-and-rename step task#8, UpdateGlossaryTerm on an Identifier that names no glossary term. AWS: Smithy binds EntityNotFoundException (errorKind client, httpError 400) to UpdateGlossaryTerm, and the recorded refusal is HTTP 400 with $.Message = 'Business glossary term <Identifier> not found.' - fixed text 'Business glossary term ' + ' not found.' around the Identifier taken verbatim from the request (the recording's 'zz24df8a70ca911927900a' is one run's value filling that slot, not part of the template). Emulator: HTTP 400 with the right error code, but $.Message = '{"Message":"Business glossary term <Identifier> not found."}' - the serialized envelope is nested inside the member. Why: every AWS SDK surfaces err.Message/e.getMessage() to the caller, so a client that logs or matches on the refusal text gets a JSON document; any code comparing the message to AWS's sentence, or presenting it to a user, breaks. Fix: the glossary error serializer - the not-found path is rendering the error body and then assigning that rendered body to the Message member instead of assigning only the sentence.

Cause 2 of 3 - fixture glue-glossary-terms-disassociated-from-reference-link-asset step task#10, DisassociateGlossaryTerms for an AssetIdentifier that names no asset. AWS: Smithy binds EntityNotFoundException (client, 400) to DisassociateGlossaryTerms; the recorded refusal is 400 with $.Message = 'Asset not found: <AssetIdentifier>' - fixed text 'Asset not found: ' followed by the asset identifier from the request. Emulator: 400 with $.Message = '{"Message":"Asset not found: <AssetIdentifier>"}'. Why and Fix: as Cause 1, same serializer on the asset-not-found path.

Cause 3 of 3 - fixture glue-glossary-update-rename-and-clear-description step task#6, UpdateGlossary on an Identifier that names no glossary. AWS: Smithy binds EntityNotFoundException (client, 400) to UpdateGlossary; the recorded refusal is 400 with $.Message = 'Business glossary <Identifier> not found.' - fixed text 'Business glossary ' + ' not found.' around the request's Identifier. Emulator: 400 with $.Message = '{"Message":"Business glossary <Identifier> not found."}'. Why and Fix: as Cause 1.

The open issue 20261231T011256Z-glue-business-metadata-and-catalog-refusals-10-net.md describes glossary/term/form-type refusals around the JSON Message envelope, but it does not carry these three replay keys, so these steps are not exercised by its fix.

## Evidence
Replay verdict 'mismatch' on 3 clusters, service=glue, expected_status 400 / actual_status 400, stub_path empty, owned_by empty. Only $.Message diverges on each.
- glue-glossary-term-partial-update-and-rename#task#8 (UpdateGlossaryTerm): $.Message expected 'Business glossary term zz24df8a70ca911927900a not found.', got '{"Message":"Business glossary term zz24df8a70ca911927900a not found."}'.
- glue-glossary-terms-disassociated-from-reference-link-asset#task#10 (DisassociateGlossaryTerms): $.Message expected 'Asset not found: sim2real-probe-glue-noasset-424eef9b', got '{"Message":"Asset not found: sim2real-probe-glue-noasset-424eef9b"}'.
- glue-glossary-update-rename-and-clear-description#task#6 (UpdateGlossary): $.Message expected 'Business glossary zz30e756c4aabfc4162459 not found.', got '{"Message":"Business glossary zz30e756c4aabfc4162459 not found."}'.
(The identifiers above are the values one run supplied; the requirement is the fixed sentence with the request's identifier substituted.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay glue-glossary-term-partial-update-and-rename step task#8 - UpdateGlossaryTerm with an Identifier no term has; replay glue-glossary-update-rename-and-clear-description step task#6 - UpdateGlossary with an Identifier no glossary has; replay glue-glossary-terms-disassociated-from-reference-link-asset step task#10 - DisassociateGlossaryTerms with an AssetIdentifier no asset has.
3. Each returns HTTP 400 with the correct error code, but the $.Message member holds the serialized {"Message":...} envelope rather than the bare sentence.
