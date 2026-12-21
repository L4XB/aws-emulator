Issue-Source: trace-sweep-divergence
Issue-Trace: textract-sync-text-detection-and-document-analysis
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-sync-text-detection-and-document-analysis
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Text
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06

# Textract AnalyzeDocument misrecognizes printed glyphs and drops punctuation, so Block.Text spells something the page does not draw

> _Note: this issue was identified against the code base at commit `ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AnalyzeDocument

## Description
One cause, with two facets of the same recognition fault, on the synchronous AnalyzeDocument path.

AWS: Smithy: AnalyzeDocument(Document required, FeatureTypes required) returns Blocks: BlockList; Block$Text is documented as 'The word or line of text that's recognized by Amazon Textract', a WORD being 'one or more ISO basic Latin script characters that aren't separated by spaces' and a LINE 'a string of space-delimited, contiguous words'. The model fixes no text, so recorded behavior only for the values: the recognized Text of a LINE block is the characters drawn on that line of the page, character for character, including printed punctuation, and the child WORD blocks carry the same characters split on whitespace. For a page drawing the line 'Account Number: 48213' the LINE block's Text is exactly that string and its child WORDs are 'Account', 'Number:', '48213' — the colon belongs to the word it is printed against. The page content is a value from the request (the rendered document); the requirement is that Text reproduces it exactly.

Emulator: the Blocks are produced with the right types, count and parentage, but the recognized characters are wrong. Replaying the recorded page, the LINE block reads 'Accounl Number 48213' instead of 'Account Number: 48213' (HTTP 200, no error): a glyph is substituted — the final 't' of 'Account' is recognized as 'l' — and printed punctuation is dropped — the colon after 'Number' disappears. The same two faults show up in the child WORD blocks: $.Blocks[2].Text is 'Accounl' instead of 'Account' and $.Blocks[3].Text is 'Number' instead of 'Number:'. Neighbouring words on the same render ('48213') come back correctly, so this is per-glyph recognition, not a wholesale failure.

Why: a client of AnalyzeDocument consumes Block.Text as the document's content. A substituted letter and a stripped colon are silent data corruption on a 200 response: FORMS/key-value consumers key on the printed label ('Number:' vs 'Number') and no longer match, regex/field extraction over LINE text fails, and anything persisting the OCR layer stores text that is not on the page — with no error, confidence drop or other signal that it diverged.

Fix: the glyph/word recognition the AnalyzeDocument handler runs over the rendered page before it assembles LINE/WORD blocks (the shared OCR text layer, including its punctuation handling), not the block assembler, whose structure is already right. Related open issues do NOT cover this step: 20261215T024552Z-textract-detectdocumenttext-inline-document-bytes-merges-two-adjacent.md and 20261030T113700Z-textract-detectdocumenttext-positive-control-after-a-rejected-corrupt-image.md are DetectDocumentText; 20261220T050546Z-textract-document-insights-and-analyzedocument-diverge-deleted-blueprint.md cause 3 covers only the TABLES CELL child-WORD path; 20261217T001429Z-textract-document-plane-multi-page-tiffs-are-read.md owns the TIFF/LAYOUT checks. None owns this fixture step (the replay reports no owner for it).

Traces: textract-sync-text-detection-and-document-analysis#task#2 (AnalyzeDocument, 200 vs 200, $.Blocks[1].Text, $.Blocks[2].Text, $.Blocks[3].Text).

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator (118/129 steps passed, 3 divergence clusters).

Cluster service=textract|AnalyzeDocument|status=200->200|keys=$.Blocks[1].Text,$.Blocks[2].Text,$.Blocks[3].Text — fixture textract-sync-text-detection-and-document-analysis, step task#2, verdict mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty.

detail:
  $.Blocks[1].Text: value_mismatch (expected 'Account Number: 48213', got 'Accounl Number 48213')  — the LINE block
  $.Blocks[2].Text: value_mismatch (expected 'Account', got 'Accounl')                            — child WORD, glyph 't' read as 'l'
  $.Blocks[3].Text: value_mismatch (expected 'Number:', got 'Number')                             — child WORD, printed colon dropped

The digits '48213' and the label words are the page's own content (a value of the request's rendered document); the requirement is that Block.Text reproduces whatever is drawn, character for character, which these three blocks do not.

Smithy consulted: textract AnalyzeDocument (Document + FeatureTypes required; output DocumentMetadata/Blocks/AnalyzeDocumentModelVersion; errors BadDocumentException, UnsupportedDocumentException, InvalidParameterException ... all client/400) and shape Block (Text: 'The word or line of text that's recognized by Amazon Textract'; BlockType WORD/LINE definitions).

## Steps to Reproduce
1. Render a page that prints a labelled field line, e.g. 'Account Number: 48213'.
2. Call AnalyzeDocument with that page as Document.Bytes and FeatureTypes=['FORMS'] (as the fixture's task#2 does).
3. Read the returned Blocks: the LINE block's Text comes back with a substituted glyph and without the printed colon ('Accounl Number 48213' instead of 'Account Number: 48213'), and its child WORD blocks read 'Accounl' and 'Number' instead of 'Account' and 'Number:'.
4. Replay fixture textract-sync-text-detection-and-document-analysis, step task#2, to confirm.
