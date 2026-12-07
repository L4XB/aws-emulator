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
Issue-Commit: b03be0c8acebc54b0dbb0db25597150e4346a746

# Textract sync Blocks diverge from the submitted page: PAGE geometry, polygons, Confidence and the FORMS/TABLES block set are not the page's measurements

> _Note: this issue was identified against the code base at commit `b03be0c8acebc54b0dbb0db25597150e4346a746`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
Both synchronous read paths answer HTTP 200 with a Block list whose per-block MEASUREMENTS (Geometry.BoundingBox, Geometry.Polygon, Geometry.RotationAngle, Confidence) — and, for AnalyzeDocument, the analysis block set itself (BlockType, EntityTypes, Relationships, Text) — do not describe the page that was submitted. 2 causes, one per read path.

Cause 1 of 2: DetectDocumentText — the PAGE block reports the whole page rather than the page's measured extent, and every polygon is an axis-aligned copy of its bounding box. Fixture textract-sync-text-detection-and-document-analysis, step task#1.
AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json) — Block$Geometry -> Geometry{BoundingBox, Polygon: list<Point>, RotationAngle: Angle}. BoundingBox members Width/Height/Left/Top are Float, documented as 'ratios of the overall document page size' with the upper-left corner of the image as origin; Geometry$Polygon is documented as 'Within the bounding box, a fine-grained polygon around the recognized item' and Geometry$RotationAngle as 'a numerical value corresponding to the rotation of the WORD block. Possible values are 0, 90, 180, and 270'. Block$Confidence targets Percent with @range min 0 max 100 and is 'The confidence score that Amazon Textract has in the accuracy of the recognized text and the accuracy of the geometry points around the recognized text'. The model does not state how the numbers are computed, so for the values themselves this is recorded behavior only: the recording shows that for a PAGE block AWS returns the extent of the detected page inside the submitted raster, not the raster itself (a Left/Top strictly greater than 0 and a Width/Height strictly less than 1 for a page that does not fill the frame), and that a Polygon is a quadrilateral of four distinct measured corners whose vertex ORDER encodes the page's orientation (the recorded PAGE polygon starts at the corner matching the page's rotation and walks the sheet, so consecutive vertices differ in X and in Y independently of the bounding box). Line and word boxes in the recording track the ink: each LINE/WORD carries its own box and its own Confidence, and sibling words of one line do not share a box.
Emulator: for the same submitted document the PAGE block (Blocks[0]) answers the degenerate full-frame box Left=0.0, Top=0.0, Width=1.0, Height=1.0 where the recording measures Left=0.0118, Top=0.1004, Width=0.8972, Height=0.8755, and its Polygon is just the four corners of that box in axis-aligned order ((0,0),(1,0),(1,1),(0,1)) where the recording carries four measured sheet corners in rotated order ((0.9090,0.9760),(0.0118,0.9760),(0.0118,0.1004),(0.9090,0.1004)). Downstream blocks diverge the same way: Blocks[1].Confidence is 89.879 against a recorded 99.926, and Blocks[1..].Geometry.BoundingBox/Polygon differ from the measured rectangles (e.g. Height 0.1733 vs 0.1829, Left 0.0356 vs 0.0325, Top 0.2333 vs 0.2160, Width 0.2733 vs 0.2760), while Geometry.RotationAngle diverges on the blocks where the recording states one. Status matches (200 expected, 200 actual); only the values diverge.
Why: a client uses Geometry to locate what was read — cropping a region out of the page, drawing an overlay, mapping a WORD back to pixels, or ordering blocks by position — and uses Confidence to gate acceptance. A PAGE box of the whole unit square makes every page-relative coordinate wrong whenever the page does not fill the submitted image, and a polygon that is only the bounding box's own corners destroys the skew and rotation information the polygon exists to carry, so de-skew and orientation logic silently sees an upright, perfectly rectangular page. A Confidence 10 points below the real one flips threshold decisions.
Fix: the block geometry/confidence derivation in this service's state, not the operation handler — the PAGE block's Geometry must be the measured sheet extent rather than the frame (services/service-com-amazonaws-textract-textract/src/state.rs, the PAGE block construction around line 2853 and the sheet measurement it cites), and Region::geometry (same file, around line 2416) must report the measured four corners and the measured rotation instead of cloning the axis-aligned bounding box with rotation_angle: None. The LINE/WORD box and confidence measurement feeding crate::state::blocks (same file, around line 2791) is the second half of it.
Traces: textract-sync-text-detection-and-document-analysis#task#1.

Cause 2 of 2: AnalyzeDocument — the same geometry/confidence defect, plus the analysis block set (BlockType, EntityTypes, Relationships, Text) does not describe the submitted page. Fixture textract-sync-text-detection-and-document-analysis, step task#2.
AWS: Smithy — AnalyzeDocument returns BlockList; Block$BlockType is an enum whose docs list PAGE/LINE/WORD plus the analysis types (KEY_VALUE_SET, TABLE, CELL, SELECTION_ELEMENT, …), Block$EntityTypes is documented as KEY/VALUE for FORMS analysis and COLUMN_HEADER/TABLE_TITLE/… for TABLES analysis, Block$Relationships is 'a list of relationship objects that describe how blocks are related to each other', and Block$Text is 'The word or line of text that's recognized'. Recorded behavior for the values: the PAGE polygon is a skewed quadrilateral of four measured corners ((0.0103,0.0118),(0.9867,0.0134),(0.9859,0.9936),(0.0091,0.9934)) inside a measured box (Left=0.0091, Top=0.0118, Width=0.9776, Height=0.9819), each WORD/LINE/KEY_VALUE_SET block carries its own measured box, polygon and Confidence, and the KEY_VALUE_SET blocks carry the EntityTypes and the CHILD/VALUE Relationships for the key/value pairs actually present on the page.
Emulator: the PAGE block again answers Left=0.0, Top=0.0, Width=1.0, Height=1.0 with the axis-aligned corner list, Blocks[1].Confidence is 82.301 against a recorded 94.702, and the per-block boxes/polygons diverge throughout (e.g. Blocks[1] Height 0.1733 vs 0.1840, Width 0.3778 vs 0.3802). Beyond geometry the block set itself differs: Blocks[*].Text diverges on several WORD/LINE blocks, Blocks[4].BlockType and Blocks[4].TextType diverge, and Blocks[5].EntityTypes[0] plus Blocks[5].Relationships[0].Type / Blocks[5].Relationships[1] diverge — so the FORMS/TABLES structure returned is not the structure of the submitted page. Status matches (200 expected, 200 actual).
Why: AnalyzeDocument's whole output is the key/value and table structure plus where each piece sits. A client that extracts a form field follows Relationships from a KEY_VALUE_SET to its VALUE children and then crops by Geometry; a wrong BlockType/EntityTypes/Relationships graph makes the field unextractable, and wrong geometry crops the wrong pixels. Divergent Text means the extracted value is wrong even when the graph happens to line up.
Fix: the same geometry/confidence derivation as Cause 1, and additionally the FORMS/TABLES block derivation in services/service-com-amazonaws-textract-textract/src/state.rs (form_blocks / table_blocks, called from crate::state::blocks around line 2837) together with the text layer those blocks are built from. The Text divergences are the same text layer the open issues '20261206T090218Z-textract-analyzedocument-getdocumentanalysis-still-misread-the-submitted-page.md' and '20261206T180837Z-textract-ocr-text-layer-substitutes-characters-never-drawn.md' describe; neither of those issues carries this fixture step's replay key, and neither covers the Geometry/Confidence/EntityTypes/Relationships divergence, so this step is filed here.
Traces: textract-sync-text-detection-and-document-analysis#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 73 steps, 61 passed, score 83.6%).

Cause 1 — fixture textract-sync-text-detection-and-document-analysis, step task#1, DetectDocumentText, verdict mismatch, expected status 200 / actual status 200, value mismatches:
  $.Blocks[0].Geometry.BoundingBox.Height: expected 0.875543475151062, got 1.0
  $.Blocks[0].Geometry.BoundingBox.Left: expected 0.011839513666927814, got 0.0
  $.Blocks[0].Geometry.BoundingBox.Top: expected 0.10043054074048996, got 0.0
  $.Blocks[0].Geometry.BoundingBox.Width: expected 0.8971883058547974, got 1.0
  $.Blocks[0].Geometry.Polygon[0].X/Y: expected 0.9090278148651124 / 0.975973904132843, got 0.0 / 0.0
  $.Blocks[0].Geometry.Polygon[1].X/Y: expected 0.011839591898024082 / 0.9759740233421326, got 1.0 / 0.0
  $.Blocks[0].Geometry.Polygon[2].X/Y: expected 0.011839513666927814 / 0.10043059289455414, got 1.0 / 1.0
  $.Blocks[0].Geometry.Polygon[3].X/Y: expected 0.9090277552604676 / 0.10043054074048996, got 0.0 / 1.0
  $.Blocks[1].Confidence: expected 99.9255599975586, got 89.87938690185547
  $.Blocks[1].Geometry.BoundingBox.Height: expected 0.1828515976667404, got 0.1733333319425583
  $.Blocks[1].Geometry.BoundingBox.Left: expected 0.03252305090427399, got 0.035555556416511536
  $.Blocks[1].Geometry.BoundingBox.Top: expected 0.21599966287612915, got 0.23333333432674408
  $.Blocks[1].Geometry.BoundingBox.Width: expected 0.27597329020500183, got 0.2733333110809326
  … same classes of mismatch continue through $.Blocks[2] and $.Blocks[3], including $.Blocks[2].Geometry.RotationAngle and $.Blocks[3].Geometry.RotationAngle.

Cause 2 — fixture textract-sync-text-detection-and-document-analysis, step task#2, AnalyzeDocument, verdict mismatch, expected status 200 / actual status 200, value mismatches:
  $.Blocks[0].Geometry.BoundingBox.Height: expected 0.9818877577781676, got 1.0
  $.Blocks[0].Geometry.BoundingBox.Left: expected 0.009066186845302582, got 0.0
  $.Blocks[0].Geometry.BoundingBox.Top: expected 0.011760788038372992, got 0.0
  $.Blocks[0].Geometry.BoundingBox.Width: expected 0.9776000380516052, got 1.0
  $.Blocks[0].Geometry.Polygon[0].X/Y: expected 0.010326294228434564 / 0.011760788038372992, got 0.0 / 0.0
  $.Blocks[0].Geometry.Polygon[1].X/Y: expected 0.986666202545166 / 0.01344684325158596, got 1.0 / 0.0
  $.Blocks[0].Geometry.Polygon[2].X/Y: expected 0.9859458804130554 / 0.9936485290527344, got 1.0 / 1.0
  $.Blocks[0].Geometry.Polygon[3].X/Y: expected 0.009066186845302582 / 0.9934206008911132, got 0.0 / 1.0
  $.Blocks[1].Confidence: expected 94.70218658447266, got 82.30089569091797
  $.Blocks[1].Geometry.BoundingBox.Height: expected 0.1839762181043625, got 0.1733333319425583
  $.Blocks[1].Geometry.BoundingBox.Width: expected 0.3802343904972077, got 0.3777777850627899
  plus non-geometry mismatches on $.Blocks[1].Text, $.Blocks[2].Text, $.Blocks[3].Text, $.Blocks[4].BlockType, $.Blocks[4].TextType, $.Blocks[4].Text, $.Blocks[5].EntityTypes[0], $.Blocks[5].Relationships[0].Type and $.Blocks[5].Relationships[1].

Neither cluster carries a stub_path or an owned_by, so neither is already filed.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus for trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture textract-sync-text-detection-and-document-analysis step task#1 — it POSTs Textract.DetectDocumentText with the fixture's document and compares the Blocks list. Observe that $.Blocks[0] (the PAGE block) answers BoundingBox {Left: 0.0, Top: 0.0, Width: 1.0, Height: 1.0} with an axis-aligned Polygon, and that Blocks[1..] diverge in BoundingBox, Polygon, RotationAngle and Confidence from the recorded measurements.
3. Cause 2: replay the same fixture's step task#2 — it POSTs Textract.AnalyzeDocument (FORMS/TABLES features) for the same document. Observe the identical PAGE geometry and Confidence divergence, plus divergent Blocks[*].Text, Blocks[4].BlockType/TextType and Blocks[5].EntityTypes/Relationships.
4. Both steps return HTTP 200, so the divergence is in the response body values only; re-replay both steps to confirm a fix.
