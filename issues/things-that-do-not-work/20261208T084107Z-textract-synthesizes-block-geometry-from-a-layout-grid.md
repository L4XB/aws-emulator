Issue-Source: trace-sweep-divergence
Issue-Trace: textract-sync-text-detection-and-document-analysis
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-sync-text-detection-and-document-analysis
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Confidence
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Height
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Left
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Top
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Width
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].X
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].Y
Issue-Key: textract|DetectDocumentText|2xx->2xx|$.Blocks[*].Geometry.RotationAngle
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].BlockType
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Confidence
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].EntityTypes[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Height
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Left
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Top
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.BoundingBox.Width
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].X
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.Polygon[*].Y
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Geometry.RotationAngle
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Relationships[*]
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Relationships[*].Type
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].Text
Issue-Key: textract|AnalyzeDocument|2xx->2xx|$.Blocks[*].TextType
Issue-Commit: d1e70374478d540c76bed7667f4085c249d946c5

# Textract synthesizes Block Geometry from a layout grid instead of the recognized content

> _Note: this issue was identified against the code base at commit `d1e70374478d540c76bed7667f4085c249d946c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
Both synchronous Textract read operations answer HTTP 200 with a well-formed BlockList, but every Block's `Geometry` and `Confidence` are manufactured from a fixed character-cell layout grid rather than derived from the recognized content of the submitted page. The block graph AnalyzeDocument returns for FORMS analysis is additionally shaped differently from AWS's. 2 causes, one per operation.

Cause 1 of 2 — DetectDocumentText: Block.Geometry and Block.Confidence are layout-grid placeholders (fixture textract-sync-text-detection-and-document-analysis, step task#1).

  AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json): DetectDocumentText -> DetectDocumentTextResponse.Blocks (BlockList of Block); Block.Geometry -> Geometry{BoundingBox, Polygon, RotationAngle}; Block.Confidence -> Percent @range(min:0,max:100). BoundingBox's own documentation states Left/Top/Width/Height are ratios of the overall page dimensions describing "the bounding box around the detected page, text, ... on a document page" — i.e. the extent of the DETECTED item, with the image's upper-left corner as origin (0,0). Geometry.Polygon is documented as "within the bounding box, a fine-grained polygon around the recognized item", so it is explicitly NOT merely a restatement of the bounding-box corners. Geometry.RotationAngle is "a numerical value corresponding to the rotation of the WORD block. Possible values are 0, 90, 180, and 270". Block.Confidence is "the confidence score that Amazon Textract has in the accuracy of the recognized text and the accuracy of the geometry points around the recognized text". Status 200, no error code. Recorded behavior confirms all of this: the PAGE block's box is the content extent, not the whole sheet; its polygon's four corners each differ from the box corners (the page is skewed/rotated) and the point sequence starts at the content's top-left in reading order after rotation; WORD blocks carry a populated RotationAngle; and WORD/LINE confidences sit in the high-90s for cleanly rendered text.

  Emulator: the PAGE block (Blocks[0]) is always given the degenerate whole-sheet unit box — BoundingBox.Left=0.0, Top=0.0, Width=1.0, Height=1.0 — where the recording has a content extent strictly inside the sheet (e.g. Left 0.0118 / Top 0.1004 / Width 0.8972 / Height 0.8755 for this page; those four numbers are this page's values, not a constant). Its Polygon is emitted as exactly the four corners of that unit box in fixed TL,TR,BR,BL order — (0.0,0.0), (1.0,0.0), (1.0,1.0), (0.0,1.0) — so Polygon is a restatement of BoundingBox and carries no fine-grained or rotation information at all; the recording's polygon corners differ from its box corners and begin at a different corner for a rotated page. Subsequent LINE/WORD boxes land on round multiples of a fixed character-cell grid (Left 0.035555556, Top 0.23333333, Width 0.27333331, Height 0.17333333 — all exact 1/45 and 1/90 steps), so they are a synthetic text layout rather than measurements of the drawn glyphs. Geometry.RotationAngle diverges on the WORD blocks (Blocks[2], Blocks[3]). Confidence is systematically lower and unrelated to recognition quality (89.879 where the recording has 99.926).

  Why: Geometry is the whole point of Textract's response for any client that crops, highlights, redacts or spatially joins recognized text. A client that trusts the PAGE box learns the content fills the entire sheet, so deskew, margin detection and "is there content outside the expected region" checks all come out wrong. A client that reads Polygon as a fine-grained quadrilateral gets an axis-aligned rectangle and cannot detect page rotation or skew, so overlay rendering and rotation correction silently no-op. A client that thresholds on Confidence to route low-confidence pages to human review mis-routes, because the emulator's confidence tracks its grid, not the text it reports.

  Fix: the shared block-derivation in the Textract service state — `crate::state::blocks` and the Geometry/Confidence construction it drives — not the operation handler, which merely forwards the result. Geometry must be computed from the located content (PAGE box = detected content extent; Polygon = the item's actual quadrilateral, independent of the axis-aligned box; RotationAngle populated for WORD blocks), and Confidence must come from the same recognition that produced Block.Text.

  Traces: textract-sync-text-detection-and-document-analysis#task#1 (DetectDocumentText, expected 200 / actual 200, value_mismatch on $.Blocks[0].Geometry.BoundingBox.{Left,Top,Width,Height}, $.Blocks[0].Geometry.Polygon[0..3].{X,Y}, $.Blocks[1..3].Confidence, $.Blocks[1..3].Geometry.*, $.Blocks[2..3].Geometry.RotationAngle). Handler forwarding the derivation: services/service-com-amazonaws-textract-textract/src/ops/detect_document_text.rs:265; derivation itself in services/service-com-amazonaws-textract-textract/src/state.rs.

Cause 2 of 2 — AnalyzeDocument: the same placeholder Geometry/Confidence, plus a FORMS block graph whose BlockType sequence, EntityTypes and Relationships disagree with AWS (fixture textract-sync-text-detection-and-document-analysis, step task#2).

  AWS: Smithy: AnalyzeDocument(Document required, FeatureTypes required) -> AnalyzeDocumentResponse.Blocks. Block.BlockType (enum BlockType) documents that text-analysis operations additionally return KEY_VALUE_SET blocks, "stor[ing] the KEY and VALUE Block objects for linked text", and that "the EntityType field determine[s] if a KEY_VALUE_SET object is a KEY Block object or a VALUE Block object". Block.EntityTypes documents KEY and VALUE as the entity types FORMS analysis returns (and is explicitly not returned by DetectDocumentText). Block.Relationships is "a list of relationship objects that describe how blocks are related to each other" — for FORMS a KEY block carries both its CHILD relationship to its WORD blocks and its VALUE relationship to the paired VALUE block. Block.TextType (enum TextType) reports printed vs handwritten. Geometry/Confidence are as cited in cause 1. Status 200, no error code.

  Emulator: the same grid-derived placeholders appear on every block — PAGE Blocks[0] again gets BoundingBox 0.0/0.0/1.0/1.0 and the matching corner-for-corner Polygon where the recording has a skewed content extent (Left 0.0091 / Top 0.0118 / Width 0.9776 / Height 0.9819 with four non-rectangular polygon corners), and Confidence is again depressed (82.721 where the recording has 94.702). On top of that the returned block graph is not AWS's: $.Blocks[4].BlockType and $.Blocks[4].TextType diverge, so the emulator emits a different kind of block at that position; $.Blocks[5].EntityTypes[0] diverges, so the KEY_VALUE_SET block is labelled with the wrong entity type (KEY vs VALUE); $.Blocks[5].Relationships[0].Type diverges and $.Blocks[5].Relationships[1] is absent entirely, so the KEY block's second relationship (the VALUE pairing alongside its CHILD list) is never emitted; and $.Blocks[6] onward diverge, so the tail of the block list is shifted. Block.Text also diverges on Blocks[1], Blocks[2], Blocks[3] and Blocks[4] — that text-substitution fault is already filed as the open issues "Textract AnalyzeDocument/GetDocumentAnalysis still misread the submitted page..." (20261206T090218Z) and "Textract OCR text layer substitutes characters never drawn..." (20261206T180837Z); this issue is about the Geometry, Confidence and block-graph structure those issues do not cover.

  Why: FORMS consumers do not read Blocks positionally — they walk the graph: find KEY_VALUE_SET blocks, split them by EntityTypes into KEY and VALUE, then follow the KEY's VALUE relationship to its partner and its CHILD relationship to the WORD blocks that spell it. With the entity type wrong and the VALUE relationship missing, that walk yields no key/value pairs at all, so a client extracting form fields gets an empty result against the emulator and a populated one against AWS — and the placeholder Geometry means even the fields it does find cannot be located on the page.

  Fix: the FORMS/TABLES block-graph construction in the Textract service state (the feature-set-aware branch of `crate::state::blocks`) must emit the KEY_VALUE_SET blocks with correct EntityTypes and the full Relationships set (CHILD and VALUE) in AWS's block ordering, and must share the corrected Geometry/Confidence derivation from cause 1. Not the operation handler.

  Traces: textract-sync-text-detection-and-document-analysis#task#2 (AnalyzeDocument, expected 200 / actual 200, value_mismatch on $.Blocks[0].Geometry.*, $.Blocks[1..3].Confidence/Geometry/Text, $.Blocks[4].BlockType, $.Blocks[4].TextType, $.Blocks[4].Geometry.RotationAngle, $.Blocks[5].EntityTypes[0], $.Blocks[5].Relationships[0].Type, $.Blocks[5].Relationships[1], $.Blocks[6]).

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 73 steps, 61 passed, score 83.6%). Both clusters are verdict=mismatch with expected_status 200 and actual_status 200 — the status and the response shape are right, the values are not.

Cause 1 — fixture textract-sync-text-detection-and-document-analysis, step task#1, service textract, operation DetectDocumentText, divergence_key service=textract|DetectDocumentText|status=200->200:
  $.Blocks[0].Geometry.BoundingBox.Left   expected 0.011839513666927814  actual 0.0
  $.Blocks[0].Geometry.BoundingBox.Top    expected 0.10043054074048996   actual 0.0
  $.Blocks[0].Geometry.BoundingBox.Width  expected 0.8971883058547974    actual 1.0
  $.Blocks[0].Geometry.BoundingBox.Height expected 0.875543475151062     actual 1.0
  $.Blocks[0].Geometry.Polygon[0].X/Y     expected 0.9090278148651124 / 0.975973904132843   actual 0.0 / 0.0
  $.Blocks[0].Geometry.Polygon[1].X/Y     expected 0.011839591898024082 / 0.9759740233421326 actual 1.0 / 0.0
  $.Blocks[0].Geometry.Polygon[2].X/Y     expected 0.011839513666927814 / 0.10043059289455414 actual 1.0 / 1.0
  $.Blocks[0].Geometry.Polygon[3].X/Y     expected 0.9090277552604676 / 0.10043054074048996  actual 0.0 / 1.0
      -> emulator's polygon is exactly the corners of its own unit bounding box, in fixed TL,TR,BR,BL order
  $.Blocks[1].Confidence                  expected 99.9255599975586      actual 89.87938690185547
  $.Blocks[1].Geometry.BoundingBox.Left   expected 0.03252305090427399   actual 0.035555556416511536  (= 1.6/45)
  $.Blocks[1].Geometry.BoundingBox.Top    expected 0.21599966287612915   actual 0.23333333432674408  (= 21/90)
  $.Blocks[1].Geometry.BoundingBox.Width  expected 0.27597329020500183   actual 0.2733333110809326   (= 12.3/45)
  $.Blocks[1].Geometry.BoundingBox.Height expected 0.1828515976667404    actual 0.1733333319425583
  plus the same pattern on $.Blocks[2] and $.Blocks[3], including $.Blocks[2].Geometry.RotationAngle and $.Blocks[3].Geometry.RotationAngle.

Cause 2 — fixture textract-sync-text-detection-and-document-analysis, step task#2, service textract, operation AnalyzeDocument, divergence_key service=textract|AnalyzeDocument|status=200->200:
  $.Blocks[0].Geometry.BoundingBox.Left   expected 0.009066186845302582  actual 0.0
  $.Blocks[0].Geometry.BoundingBox.Top    expected 0.011760788038372992  actual 0.0
  $.Blocks[0].Geometry.BoundingBox.Width  expected 0.9776000380516052    actual 1.0
  $.Blocks[0].Geometry.BoundingBox.Height expected 0.9818877577781676    actual 1.0
  $.Blocks[0].Geometry.Polygon[0..3]      expected (0.010326294,0.011760788), (0.986666203,0.013446843), (0.985945880,0.993648529), (0.009066187,0.993420601) -- a non-rectangular quadrilateral
                                          actual   (0.0,0.0), (1.0,0.0), (1.0,1.0), (0.0,1.0)
  $.Blocks[1].Confidence                  expected 94.70218658447266     actual 82.72101593017578
  $.Blocks[1].Geometry.BoundingBox.Left   expected 0.032841674983501434  actual 0.03333333507180214  (= 1.5/45)
  $.Blocks[1].Geometry.BoundingBox.Width  expected 0.3802343904972077    actual 0.3777777850627899   (= 17/45)
  structural divergences beyond geometry: $.Blocks[1..4].Text, $.Blocks[4].BlockType, $.Blocks[4].TextType, $.Blocks[4].Geometry.RotationAngle, $.Blocks[5].EntityTypes[0], $.Blocks[5].Relationships[0].Type, $.Blocks[5].Relationships[1] (expected present, absent in the emulator's response), $.Blocks[6].

Neither cluster carried a stub_path or an owned_by, so neither is already filed. Both clusters report affected_count 1.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture `textract-sync-text-detection-and-document-analysis` step `task#1` — a DetectDocumentText call on the fixture's single-page document. Compare the response's `Blocks[*].Geometry` and `Blocks[*].Confidence` against the recording. Blocks[0] (the PAGE block) comes back with BoundingBox {Left:0.0, Top:0.0, Width:1.0, Height:1.0} and a Polygon equal to those four corners in TL,TR,BR,BL order, where AWS returns the detected content extent and a distinct fine-grained quadrilateral; the LINE/WORD boxes land on exact 1/45 and 1/90 grid steps and their Confidence and Geometry.RotationAngle diverge.
3. Cause 2: replay the same fixture's step `task#2` — an AnalyzeDocument call with FORMS feature types on the same document. The PAGE block again carries the 0/0/1/1 unit box and corner-for-corner polygon, Confidence is again depressed, and in addition walk the returned block graph: Blocks[4] has the wrong BlockType/TextType, Blocks[5] (the KEY_VALUE_SET block) has the wrong EntityTypes[0] and the wrong Relationships[0].Type, its second Relationships entry is missing entirely, and Blocks[6] onward are shifted relative to the recording.
4. Both steps return HTTP 200, so the divergence is visible only by diffing the response body against the fixture's recorded Blocks.
