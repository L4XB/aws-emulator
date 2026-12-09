Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.analyze-document-deleted-s3-version-rejected textract.detect-document-text-reads-rendered-text
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.analyze-document-deleted-s3-version-rejected|run#19|AssertionError|assert "BIRCH" in current and "WALNUT" not in current, f"current version read as {current!r}"
Issue-Key: textract.detect-document-text-reads-rendered-text|run#8|AssertionError|assert "SIM2REAL" in joined and token in joined, (
Issue-Commit: af93e56ab54424a12b08ecb0180959688a61ff90

# Textract OCR still reports characters that were never drawn on two un-owned read paths: AnalyzeDocument (S3Object) reads 'BIRCH' as 'DIRCH' and DetectDocumentText (inline Bytes) reads a drawn '9' as '8'

> _Note: this issue was identified against the code base at commit `af93e56ab54424a12b08ecb0180959688a61ff90`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
This issue carries TWO root causes, grounded in 2 failing behavioral checks. Both are in the textract service, both are HTTP 200 responses whose structure is entirely correct and whose recognised Block$Text is wrong, and they are counted and must be CLOSED SEPARATELY. Neither check is marked ALREADY FILED or OWNED in this replay.

=== Cause 1 of 2: AnalyzeDocument with a Document.S3Object source returns WORD text in which a drawn glyph is replaced by a lookalike, so the object's current version reads back as a word the page does not contain. Failing check: textract.analyze-document-deleted-s3-version-rejected. ===

AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json) — AnalyzeDocument input {Document required, FeatureTypes required, HumanLoopConfig, QueriesConfig, AdaptersConfig}; output {DocumentMetadata, Blocks: BlockList, HumanLoopActivationOutput, AnalyzeDocumentModelVersion}; modeled errors AccessDeniedException, BadDocumentException, DocumentTooLargeException, InvalidParameterException, InvalidS3ObjectException, ProvisionedThroughputExceededException, UnsupportedDocumentException (400 client), HumanLoopQuotaExceededException (402), InternalServerError and ThrottlingException (500 server). Block$Text is documented as "The word or line of text that's recognized by Amazon Textract." The requirement is general and independent of any one rendering: for a legible raster page drawing ASCII words, each WORD block's Text carries exactly the characters drawn — none substituted, inserted or dropped — and this holds for every documented document source, including an S3Object with and without an explicit Version. This is not a refusal: the call is HTTP 200 and the Blocks are structurally valid; only Block$Text diverges.

Emulator: HTTP 200 with a structurally valid Blocks list, but the recognised word differs from the drawn word by a character substitution. In this run (values are this run's example only; the defect is the substituting recogniser, not this word) a versioned bucket received two PUTs of the same key 'forms/intake.png', the first drawing 'WALNUT' and the second drawing 'BIRCH'. AnalyzeDocument(Document={'S3Object': {'Bucket': <bucket>, 'Name': 'forms/intake.png'}}, FeatureTypes=['TABLES']) on the current (second) version came back with the WORD set {'DIRCH'} — the drawn leading 'B' reported as 'D'. AssertionError: current version read as {'DIRCH'}. Note the right version WAS selected (the text is the second write's word, not 'WALNUT'), exactly one WORD was segmented, and the response shape passed; only per-mark glyph classification diverges. Because this assertion is the check's third step, the later steps of the same check were never reached and remain unverified: that AnalyzeDocument reads a Version it names rather than the current one, and that a permanently deleted version is refused HTTP 400 InvalidS3ObjectException with the message "Unable to get object metadata from S3. Check object key, region and/or access permissions." (fixed text, no variable part). Those must also hold when the check is re-replayed.

Why: a client calls AnalyzeDocument to read a document and gets a 200 whose shape passes its own validation while the text contains characters the page does not contain. Field extraction, keyword matching, redaction, indexing and any comparison against an expected value then run on text the document does not have, and nothing in the response flags it — WORD Confidence does not mark the substituted mark as doubtful, and the LINE text cannot be used to recover the drawn string because it is assembled from the same misclassified marks. Worse for this path: an application that pins an S3 object version to get a reproducible read gets a reproducible WRONG read.

Fix: the per-mark glyph classification in the shared OCR recogniser reached from the AnalyzeDocument handler (the module that rasterises the resolved document and derives PAGE/LINE/WORD blocks), not the handler's S3 source/version resolution, validation or serialization — those are correct in this run. A drawn glyph must resolve to the character drawn rather than to a visually similar one.

Traces: textract.analyze-document-deleted-s3-version-rejected.

=== Cause 2 of 2: DetectDocumentText with an inline Document.Bytes source substitutes a digit in the recognised LINE text, so a freshly generated token reads back as a different token. Failing check: textract.detect-document-text-reads-rendered-text. ===

AWS: Smithy (same model) — DetectDocumentText input {Document required}; output {DocumentMetadata, Blocks: BlockList, DetectDocumentTextModelVersion}; modeled errors AccessDeniedException, BadDocumentException, DocumentTooLargeException, InvalidParameterException, InvalidS3ObjectException, ProvisionedThroughputExceededException, UnsupportedDocumentException (400 client) plus InternalServerError and ThrottlingException (500 server). Block$Text is "The word or line of text that's recognized by Amazon Textract." The requirement: for a legible raster page supplied inline as Document.Bytes, the LINE text assembled from the page's WORD blocks carries exactly the characters drawn, so a string generated fresh per run — which no canned or recorded response can carry — round-trips character for character.

Emulator: HTTP 200, structurally correct (PAGE/LINE/WORD blocks, >=4 WORD blocks, Confidence in [0,100], bounding boxes inside the unit square with positive extent, a non-empty DetectDocumentTextModelVersion — all of those assertions passed), but one digit of the recognised line is a character the page never drew. In this run a PNG drawing the two lines 'SIM2REAL     <token>' and 'TEXTRACT     CHECK' with token 'RZ7B299C' (8 chars from an OCR-unambiguous alphabet excluding 0/O/1/I/Q) came back as LINE texts ['SIM2REAL RZ7B288C', 'TEXTRACT CHECK'] — the drawn '99' reported as '88'. AssertionError: expected run-specific token 'RZ7B299C' in OCR output, got: ['SIM2REAL RZ7B288C', 'TEXTRACT CHECK']. The fixed surrounding words 'SIM2REAL', 'TEXTRACT' and 'CHECK' decoded exactly, so segmentation, line assembly and geometry are right; only per-mark classification of the run-random glyphs diverges. The token value itself is this run's example and is NOT a requirement — the requirement is that whatever is drawn is what is read.

Why: DetectDocumentText exists to read the pixels submitted. A 200 whose digits are silently wrong is worse than a refusal: an invoice number, amount, account number, reference code or date is off by one character, every consumer treats it as the extracted text, and the response carries no signal that it was misread. The substitution landing on digits (9->8) and on letters (B->D in cause 1) means numeric fields are as affected as words.

Fix: the same per-mark glyph classification in the shared OCR recogniser, as reached from the DetectDocumentText handler's inline Document.Bytes path (decode of the submitted raster and derivation of WORD/LINE Text), not the handler's validation, block construction or serialization, which are correct here.

Traces: textract.detect-document-text-reads-rendered-text.

=== Issues that do NOT cover these two checks ===
Open 20261206T180837Z-textract-ocr-text-layer-substitutes-characters-never-drawn.md reports the same class of defect but its replay keys are textract.detect-document-text-from-s3-object-source and textract.analyze-document-queries-feature-returns-query-block; open 20261207T090000Z (FORMS crossbarred stem), open 20261208T212315Z (AnalyzeExpense), open 20261030T113700Z (DetectDocumentText after a rejected corrupt image) and open 20261208T084107Z (Geometry from a layout grid) own the other five textract failures in this replay and were skipped. Resolved issues 20261206T090218Z-textract-analyzedocument-getdocumentanalysis-still-misread-the-submitted-page.md (which previously carried textract.analyze-document-deleted-s3-version-rejected) and 20261206T205026Z-textract-detectdocumenttext-inline-document-bytes-ocr-substitutes-characters.md (which previously carried the inline-Bytes substitution) are marked fixed, and neither check is owned any more. Both failures here are HTTP 200 content divergences, not refusals, so neither cause is filed as a reopened refusal.

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator booted from this checkout: 31/39 passed (79.5%), 6 mismatched, 2 errored, 0 skipped, 0 unloadable; bootstrap_signal false (the emulator was serving). Per-service: textract 30/36 (83%), 6 failed; cloudformation__textract 0/2 (both OWNED by 20261109T200548Z and skipped); iam__s3__sns__sqs__textract 1/1. Four of the six textract failures are marked OWNED by existing open issues and were skipped; the two below are not owned.

[mismatch] textract.analyze-document-deleted-s3-version-rejected
  Calls: s3.create_bucket + put_bucket_tagging; put_bucket_versioning(Status='Enabled'); put_object(Key='forms/intake.png', Body=PNG drawing 'WALNUT') -> VersionId v1; put_object(same key, Body=PNG drawing 'BIRCH') -> VersionId v2 (both non-'null' and distinct — those assertions passed); textract.analyze_document(Document={'S3Object': {'Bucket': <bucket>, 'Name': 'forms/intake.png'}}, FeatureTypes=['TABLES']).
  Expected: the WORD texts of the current version contain 'BIRCH' and do not contain 'WALNUT'.
  Actual: HTTP 200; WORD texts {'DIRCH'} — the drawn 'B' reported as 'D'; 'BIRCH' appears nowhere in the response.
  AssertionError: current version read as {'DIRCH'}
  No error code involved: the status is 200 and no structural assertion failed. The second write's word (not 'WALNUT') was returned, so S3 source and version resolution are correct; the divergence is per-mark glyph classification.
  Not reached by this run, and still to be verified after the fix: AnalyzeDocument(Version=v1) must read 'WALNUT' and not 'BIRCH'; after delete_object(VersionId=v1), AnalyzeDocument(Version=v1) must be refused InvalidS3ObjectException with Message "Unable to get object metadata from S3. Check object key, region and/or access permissions."; AnalyzeDocument(Version=v2) must still read 'BIRCH'.

[mismatch] textract.detect-document-text-reads-rendered-text
  Calls: textract.detect_document_text(Document={'Bytes': PNG drawing two lines, 'SIM2REAL     <token>' and 'TEXTRACT     CHECK', where <token> is 8 characters chosen fresh per run from '23456789ABCDEFGHJKLMNPRSTUVWXYZ').
  Passed: >=4 WORD blocks; every WORD Confidence in [0,100]; every BoundingBox Left/Top in [0,1] and Width/Height in (0,1]; DetectDocumentTextModelVersion non-empty; 'TEXTRACT' and 'CHECK' present.
  Expected: the joined LINE text contains 'SIM2REAL' and the run's token, in this run 'RZ7B299C'.
  Actual: HTTP 200; LINE texts ['SIM2REAL RZ7B288C', 'TEXTRACT CHECK'] — the drawn '99' reported as '88'.
  AssertionError: expected run-specific token 'RZ7B299C' in OCR output, got: ['SIM2REAL RZ7B288C', 'TEXTRACT CHECK']
  No error code involved: the status is 200 and only the recognised text diverges. The token is generated per run, so this cannot be satisfied by a canned response — only by reading the submitted pixels.

In both cases the quoted strings ('BIRCH'/'WALNUT', 'RZ7B299C') are this run's rendered inputs filling the general requirement that Block$Text carry the characters drawn; they are not themselves the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 behavioral suite (textract group).
2. Cause 1: run textract.analyze-document-deleted-s3-version-rejected. It creates a versioned bucket, PUTs 'forms/intake.png' twice (first PNG draws 'WALNUT', second draws 'BIRCH'), then calls AnalyzeDocument with Document={'S3Object': {'Bucket': <bucket>, 'Name': 'forms/intake.png'}} and FeatureTypes=['TABLES']. Observe HTTP 200 whose WORD text is {'DIRCH'} instead of {'BIRCH'}.
3. Render other ASCII words through the same S3Object path (and the same words inline via Document.Bytes) to confirm the substitution comes from the shared recogniser's per-mark classification rather than from this word or this document source.
4. After fixing the recogniser, let that check run past its third step and confirm the remaining assertions: AnalyzeDocument(Version=<first VersionId>) reads 'WALNUT' and not 'BIRCH'; after deleting that version, the same call is refused 400 InvalidS3ObjectException with Message 'Unable to get object metadata from S3. Check object key, region and/or access permissions.'; AnalyzeDocument(Version=<second VersionId>) still reads 'BIRCH'.
5. Cause 2: run textract.detect-document-text-reads-rendered-text. It renders a PNG with the lines 'SIM2REAL     <run token>' and 'TEXTRACT     CHECK' and calls DetectDocumentText with Document={'Bytes': ...}. Observe that the fixed words decode exactly while the run token comes back with a substituted character (this run: 'RZ7B299C' read as 'RZ7B288C'), with all structural assertions holding.
6. Re-run step 5 several times: the token changes every run, so a passing result must come from actually classifying the drawn marks. Also render digit-heavy and letter-heavy strings to confirm both digit (9->8) and letter (B->D) substitutions are gone.
7. After the fix, re-replay BOTH checks: textract.analyze-document-deleted-s3-version-rejected and textract.detect-document-text-reads-rendered-text. Each must pass end to end before this issue is closed.
