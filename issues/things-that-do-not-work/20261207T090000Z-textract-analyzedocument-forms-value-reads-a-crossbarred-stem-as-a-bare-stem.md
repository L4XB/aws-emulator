Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.analyze-document-forms-extracts-key-value-pairs
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.analyze-document-forms-extracts-key-value-pairs|run#18|AssertionError|assert "JOHN" in linked_value_text and "SMITH" in linked_value_text, (
Issue-Commit: 2a397807a21b6dee84dcb218c2ed3e107d2f71b6

# Textract AnalyzeDocument with FeatureTypes=[FORMS]: a stem carrying a SHORT CROSSBAR is read as the bare stem, so the value of the NAME field reads 'JOHN SMILH' for a page drawing 'John Smith'

> _Note: this is the one cause of
> `20261206T090218Z-textract-analyzedocument-getdocumentanalysis-still-misread-the-submitted-page.md`
> that its fix did not resolve. The other two checks of that report pass; this one is carried
> here so the record does not claim it passes. The measurements below are from the recogniser
> as it stands after that fix._

## Operation
AnalyzeDocument

## Description
This issue carries ONE root cause, grounded in 1 failing check.

Cause 1 of 1: a mark whose ink is a stem carrying a crossbar a pixel or so of the page's own
raster either side of it is read as the bare stem its ink is nearly all of, so the character
the page drew is lost and a character it did not draw is reported. Failing check:
textract.analyze-document-forms-extracts-key-value-pairs.

AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json).
AnalyzeDocument input {Document required, FeatureTypes required, HumanLoopConfig, QueriesConfig,
AdaptersConfig}; output {DocumentMetadata, Blocks: BlockList, HumanLoopActivationOutput,
AnalyzeDocumentModelVersion}. `Block$Text` is documented as "The word or line of text that's
recognized by Amazon Textract." The requirement is general and independent of any one
rendering: for a legible raster page drawing ASCII words, each WORD block's Text carries
exactly the characters drawn, and a character a face draws as a stem AND ONE STROKE MORE — the
crossbar of a `t`, the arm of an `L`, the flag of a `1`, the hook of a `J` — is that character
and not the bare stem, however short the page's own rendering left that one stroke.

Emulator: HTTP 200 with structurally valid Blocks, correct DocumentMetadata and correct
KEY/VALUE structure (the KEY's child words read 'NAME' and its VALUE relationship resolves),
but the VALUE block's child words read 'JOHN SMILH' for a page drawing "Name: John Smith": the
`t` of the drawn `Smith` is reported as `l`. The value is this run's example; the defect is the
reading of a stem that carries a short cross-stroke and reproduces for any such character.

Why: a client reading the `Name` field of a form gets a name the document does not state, and
nothing in the response signals it — the WORD Confidence does not mark the mark as doubtful and
the LINE text is assembled from the same reading.

Fix: the per-mark reading in the shared recogniser
(`services/service-com-amazonaws-textract-textract/src/state/ocr/glyphs.rs`), not the handler,
whose validation, block derivation and FORMS linkage are correct here. What the recogniser
measures of that mark, as it stands:

* the mark's own ink is 0.34 of a capital height wide, 0.98 tall, one stroke, no counter;
* on the blurred grids: `|` 0.894, `l` 0.892, `T` 0.854, `I` 0.852, `t` 0.841;
* on the ink as each character is really drawn: `|` 0.843, `l` 0.836, `I` 0.803, `T` 0.782,
  `t` 0.776;
* the cuts of the bank: `|` 0.17 wide, `l` 0.25, `i` 0.25, `t` 0.48 (and 0.91 tall), `I` 0.50,
  `T` 0.71.

So every measure the recogniser has puts the mark nearer the bare stems than its `t`: the bank
holds no face whose `t` is a cap-tall stem with a crossbar that short, and the one stroke that
tells the two apart covers a fraction of the frame the blur spreads over the cells beside it.
Two ways of settling it on that stroke were tried and did not work: telling a bare stem apart
from the character a face draws as that stem and one stroke more by the ink the two are drawn
apart by (`told_apart`), where the mark carries too little of the template's crossbar to decide,
and reading a stem whose ink is wider than its own cut as the narrowest character the face cuts
at least that wide, which read `SIM2REAL` as `SfM2REAL` and `RECEIPT` as `RECEfPT` in
`src/state/ocr/upscaled.rs`, `.../receipts.rs`, `.../diag.rs` and `.../sweep.rs`. A fix
therefore has to give the comparison something it does not have today — a template family whose
`t`, `f` and `1` are cut as a cap-tall stem with a one-pixel stroke beside it, or a measure of
the mark's own row profile that separates a stem from a stem with a short cross-stroke without
leaning on the width.

Traces: textract.analyze-document-forms-extracts-key-value-pairs.

## Evidence
[mismatch] textract.analyze-document-forms-extracts-key-value-pairs
  Call: textract.analyze_document(Document={'Bytes': <PNG drawing the lines "Name: John Smith"
  and "Date: 01/02/2024">}, FeatureTypes=['FORMS']).
  Passed: KEY_VALUE_SET blocks present, a block tagged KEY, a block tagged VALUE, and a KEY
  whose child words contain 'NAME'.
  Expected: the NAME key's VALUE relationship resolves to child WORD text containing 'JOHN' and
  'SMITH'.
  Actual: 'JOHN SMILH' — the drawn `t` of `Smith` reported as `l`.
  AssertionError: the NAME key's VALUE relationship did not resolve to the rendered value, got
  'JOHN SMILH'
  HTTP 200; no error code involved. The fixed text of the assertion is the harness's; the
  diverging value is the recognised WORD text.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1
   behavioral suite (textract group).
2. Run textract.analyze-document-forms-extracts-key-value-pairs: it renders the two lines to a
   PNG and calls AnalyzeDocument with Document.Bytes and FeatureTypes=['FORMS'], then follows
   the NAME KEY_VALUE_SET block's VALUE relationship to the value block's child WORDs.
3. Observe the value reads 'JOHN SMILH' instead of 'JOHN SMITH' (HTTP 200).
4. Render other words whose letters carry a short cross-stroke — a `t`, an `f`, a figure `1`
   with a flag — at a dozen pixels to the line, through both document sources, to confirm the
   reading is of the stroke and not of this word.
5. After the fix, re-replay the check, and re-run the crate's own suites
   (`cargo test -p service-com-amazonaws-textract-textract`): the pages those suites read are
   where a reading that leans on the mark's width instead of its ink breaks.
