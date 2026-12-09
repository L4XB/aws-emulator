Issue-Source: trace-sweep-divergence
Issue-Trace: glue-glossary-terms-disassociated-from-reference-link-asset
Issue-Step: setup#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-glossary-terms-disassociated-from-reference-link-asset
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|PutAsset|2xx->4xx|$.AssetTypeId
Issue-Key: glue|PutAsset|2xx->4xx|$.CreatedAt
Issue-Key: glue|PutAsset|2xx->4xx|$.Forms
Issue-Key: glue|PutAsset|2xx->4xx|$.Id
Issue-Key: glue|PutAsset|2xx->4xx|$.Name
Issue-Key: glue|PutAsset|2xx->4xx|status
Issue-Key: glue|AssociateGlossaryTerms|2xx->4xx|status
Issue-Key: glue|DisassociateGlossaryTerms|2xx->4xx|$.AssetId
Issue-Key: glue|DisassociateGlossaryTerms|2xx->4xx|$.AssetIdentifier
Issue-Key: glue|DisassociateGlossaryTerms|2xx->4xx|$.GlossaryTerms
Issue-Key: glue|DisassociateGlossaryTerms|2xx->4xx|$.Identifier
Issue-Key: glue|DisassociateGlossaryTerms|2xx->4xx|status
Issue-Key: glue|GetAsset|2xx->4xx|$.AssetForms
Issue-Key: glue|GetAsset|2xx->4xx|$.AssetTypeId
Issue-Key: glue|GetAsset|2xx->4xx|$.Attachments
Issue-Key: glue|GetAsset|2xx->4xx|$.CreatedAt
Issue-Key: glue|GetAsset|2xx->4xx|$.Forms
Issue-Key: glue|GetAsset|2xx->4xx|$.GlossaryTerms
Issue-Key: glue|GetAsset|2xx->4xx|$.Id
Issue-Key: glue|GetAsset|2xx->4xx|$.IterableForms
Issue-Key: glue|GetAsset|2xx->4xx|$.MetadataForms
Issue-Key: glue|GetAsset|2xx->4xx|$.Name
Issue-Key: glue|GetAsset|2xx->4xx|$.Namespace
Issue-Key: glue|GetAsset|2xx->4xx|$.Type
Issue-Key: glue|GetAsset|2xx->4xx|status
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue catalog asset operations refuse an amazon::ReferenceLink asset, breaking glossary-term association

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAsset

## Description
Four causes with one root: the emulator refuses to create an asset of the built-in asset type amazon::ReferenceLink, and every operation downstream of that asset then fails too. All four steps are requests AWS answers 200.

AWS: PutAsset accepts an asset whose AssetTypeId is the built-in "amazon::ReferenceLink" with a ReferenceLink form whose Content is the JSON {"uri": ...}, and answers 200 echoing AssetTypeId, CreatedAt, Forms, Id and Name. AssociateGlossaryTerms then answers 200, GetAsset answers 200 with the asset's AssetForms, AssetTypeId, Attachments, CreatedAt, Forms (the ReferenceLink form plus the catalog::Resource form Glue adds), GlossaryTerms, Id, IterableForms, MetadataForms, Name, Namespace "amazon" and Type "amazon::ReferenceLink", and DisassociateGlossaryTerms answers 200 echoing AssetId/AssetIdentifier/GlossaryTerms/Identifier. Recorded behavior for the asset-type registry: the Glue Smithy model does not enumerate the built-in asset types, so the recording is the statement of what AWS accepts.

Emulator: PutAsset answers 400, so no asset exists; the three dependent calls answer 400 as well and return none of their modelled members.

Why: the whole glossary-term-to-asset association feature is unreachable — a client cannot create a reference-link asset, cannot attach or detach glossary terms, and cannot read an asset back. Nothing about this flow can be exercised against the emulator.

Fix: the PutAsset handler's asset-type validation must recognise the built-in amazon::ReferenceLink type (and its ReferenceLink form) and store the asset; GetAsset/AssociateGlossaryTerms/DisassociateGlossaryTerms then need the corresponding state and serializers, including the catalog::Resource form Glue synthesizes and the Namespace/Type members.

Cause 1 of 4: PutAsset with AssetTypeId amazon::ReferenceLink → 400 instead of 200. Trace: glue-glossary-terms-disassociated-from-reference-link-asset#setup#4.
Cause 2 of 4: AssociateGlossaryTerms on that asset → 400 instead of 200. Trace: glue-glossary-terms-disassociated-from-reference-link-asset#setup#5.
Cause 3 of 4: DisassociateGlossaryTerms on that asset → 400 instead of 200 with AssetId/AssetIdentifier/GlossaryTerms/Identifier. Trace: glue-glossary-terms-disassociated-from-reference-link-asset#task#6.
Cause 4 of 4: GetAsset on that asset → 400 instead of 200 with the full asset document (including the synthesized catalog::Resource form, Namespace 'amazon' and Type 'amazon::ReferenceLink'). Trace: glue-glossary-terms-disassociated-from-reference-link-asset#task#7.

## Evidence
Cause 1: status expected 200, got 400; $.AssetTypeId, $.CreatedAt, $.Forms, $.Id and $.Name all missing.
Cause 2: status expected 200, got 400.
Cause 3: status expected 200, got 400; $.AssetId, $.AssetIdentifier, $.GlossaryTerms and $.Identifier all missing.
Cause 4: status expected 200, got 400; $.AssetForms, $.AssetTypeId, $.Attachments, $.CreatedAt, $.Forms, $.GlossaryTerms, $.Id, $.IterableForms, $.MetadataForms, $.Name, $.Namespace and $.Type all missing.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-glossary-terms-disassociated-from-reference-link-asset#setup#4, #setup#5, #task#6 and #task#7 — the fixture creates a ReferenceLink asset, associates a glossary term with it, reads it back and disassociates the term.
