Issue-Source: trace-sweep-divergence
Issue-Trace: rekognition-image-analysis-detect-operations
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rekognition-image-analysis-detect-operations
Issue-Shape-Id: com.amazonaws.rekognition#RekognitionService
Issue-Key: rekognition|DetectText|2xx->2xx|$.TextDetections[*]
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.rekognition#RekognitionService
Issue-Commit: 1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8

# Rekognition DetectText reports phantom character detections for an image that carries no text

> _Note: this issue was identified against the code base at commit `1982c74dff3c43ed8b541d1e2bcdd9b3dd6b54c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectText

## Description
Cause 1 of 1: DetectText answers an image that carries no machine-readable text with synthetic single-glyph detections instead of an empty TextDetections list.

AWS: Smithy: DetectText "Detects text in the input image and converts it into machine-readable text" and "returns text in an array of TextDetection elements, TextDetections. Each TextDetection element provides information about a single word or line of text that was detected in the image"; TextDetection.DetectedText is "The word or line of text recognized by Amazon Rekognition"; DetectTextResponse.TextDetections is a list (TextDetectionList) with no minimum, so an image in which no word or line of text is recognized is answered 200 with TextDetections empty/absent. Only text that is actually rendered in the frame is reported, as a LINE plus its member WORDs; stray non-character ink is not a word and yields no TextDetection. The recorded AWS response for this fixture's image is 200 with no TextDetection elements at all.

Emulator: for the same image the emulator answers 200 with three TextDetection elements: a Type=LINE element whose DetectedText is a string of hash characters (recorded run: "# #", Id 0, Confidence ~84.37) and two Type=WORD children of it (ParentId 0) whose DetectedText is a single hash character each (recorded run Ids 1 and 2, Confidence ~84.37), each carrying a BoundingBox and a four-point Polygon. The glyph, ids, confidences and box/polygon coordinates are values of one run, not the requirement — the requirement is that no TextDetection element is reported for a frame that renders no text. No status or error code is involved: expected 200, actual 200, diverging at $.TextDetections[0], $.TextDetections[1], $.TextDetections[2] (all "extra", expected None).

Why: a client relying on AWS's behavior branches on whether DetectText found text. Against this emulator every text-free image looks like it carries text, so "does this upload contain text?" gates fire wrongly, redaction/moderation pipelines keyed on TextDetections do work on empty frames, Filters (WordFilter MinConfidence, RegionsOfInterest) cannot suppress the phantom detections because they are reported at ~84 confidence, and anything that concatenates DetectedText downstream (search indexing, OCR-to-translate chains) ingests meaningless hash characters as if they were recognized words.

Fix: the text-reading state behind DetectText — services/service-com-amazonaws-rekognition-rekognitionservice/src/state/text_detection.rs and the shared offline recogniser it drives (service-com-amazonaws-textract-textract state::ocr, called via ocr::read_pixels). Its own module contract already states the required behavior ("a frame whose ink the recogniser matched to no character reports NO detection, which is the answer AWS gives for an image carrying no text"), so the defect is that the recogniser's glyph matching accepts non-character ink as a character and the module reports the match instead of rejecting it; the component responsible is that recognition/acceptance step, not the serializer (the serialized shape itself is well-formed).

Traces: fixture rekognition-image-analysis-detect-operations, step task#6 (DetectText over the fixture's image).

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture `rekognition-image-analysis-detect-operations`, step `task#6`, operation DetectText.

Expected status 200, actual status 200 (verdict: mismatch).

Expected body: no TextDetection elements ($.TextDetections[0] is None — the recorded AWS answer reports no detected word or line for this image).

Actual body: three elements —
  $.TextDetections[0]: {"DetectedText": "# #", "Type": "LINE", "Id": 0, "Confidence": 84.3660888671875, "Geometry": {"BoundingBox": {"Width": 0.35, "Height": 0.1045, "Left": 0.3273, "Top": 0.3591}, "Polygon": [4 points]}}
  $.TextDetections[1]: {"DetectedText": "#", "Type": "WORD", "Id": 1, "ParentId": 0, "Confidence": 84.36605834960938, ...}
  $.TextDetections[2]: {"DetectedText": "#", "Type": "WORD", "Id": 2, "ParentId": 0, "Confidence": 84.36611938476562, ...}

The divergence is that detections exist at all; the particular glyph, ids, confidences and coordinates above are one run's values.

Related but NOT covering this: the open issue `20261127T000000Z-rekognition-detectlabels-names-no-real-world-entity-of-a-photograph.md` covers DetectLabels on step task#3 of the same fixture (missing real-world entity labels); it says nothing about DetectText or TextDetections and does not carry this step's replay key.

## Steps to Reproduce
1. Boot the emulator from this checkout (/__admin/health answers 200 and the data listener accepts).
2. Replay the wire corpus of trace set simparity-wire-aws-v1.
3. Replay fixture `rekognition-image-analysis-detect-operations`, step `task#6` — DetectText over the fixture's image (the same image steps task#1..task#5 analyse).
4. Observe: 200 with three TextDetection elements, one LINE of hash characters and two single-hash WORD children of it, each at ~84 Confidence with a BoundingBox and Polygon.
5. Expected: 200 with an empty/absent TextDetections list, because the image renders no word or line of text.
