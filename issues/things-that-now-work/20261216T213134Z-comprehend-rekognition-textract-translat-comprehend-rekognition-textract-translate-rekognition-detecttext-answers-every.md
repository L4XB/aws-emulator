Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities
Issue-Key: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities|run#6|AssertionError|assert score >= floor, (
Issue-Key: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities|run#25|AssertionError|assert score >= _TOKEN_RECALL, (
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 0ce43f3add2f0bcbdf9a5ad490bf1193417232c4

# comprehend__rekognition__textract__translate: Rekognition DetectText answers every image with an empty TextDetections list, so no OCR-driven chain recovers a word

> _Note: this issue was identified against the code base at commit `0ce43f3add2f0bcbdf9a5ad490bf1193417232c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectText

## Description
Cause 1 of 1: DetectText never reports any detected text for an image that visibly carries rendered text.

Failing check ids for this cause: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities, comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities.

AWS: Smithy (services/service-com-amazonaws-rekognition-rekognitionservice/smithy-model/com-amazonaws-rekognition-rekognitionservice.json) models DetectText with input Image (required) + Filters and output TextDetections (TextDetectionList) + TextModelVersion, and documents it as "Detects text in the input image and converts it into machine-readable text... The DetectText operation returns text in an array of TextDetection elements, TextDetections. Each TextDetection element provides information about a single word or line of text that was detected in the image... To determine whether a TextDetection element is a line of text or a word, use the TextDetection object Type field." For a .png page that draws readable horizontal lines of words, AWS returns 200 with TextDetections holding both WORD and LINE entries whose DetectedText spells the rendered words (each with Confidence and a Geometry.BoundingBox). An empty TextDetections is AWS's answer only for an image that carries no text.

Emulator: HTTP 200 with TextDetections = [] for every image. Both checks render text with PIL, confirm the SAME emulator reads that text through Textract (the Textract LINE/WORD assertions ahead of the DetectText call pass), then measure Rekognition's recall of the rendered tokens and get 0.00: "image 0 (vector 44): Rekognition DetectText recovers 0.00 of rendered tokens, expected >= 0.8" and "page 1: Rekognition DetectText recovers 0.00 of rendered tokens, expected >= 0.8". This is by construction, not an edge case: crate::state::text_detection::text_in_decoded_frame documents "NONE of them: reading a glyph off pixels is the text-detection model's work and no such model runs in this process, so this analysis reports the empty list", and ops/detect_text.rs passes that empty vector straight into TextDetections while still reporting TEXT_MODEL_VERSION, i.e. the answer claims a detector read the frame and found no word.

Why: a client cannot distinguish "this image has no text" from "this emulator does not read text". Every OCR-driven workflow built on Rekognition — read a page or a frame, then feed the recovered lines to Comprehend entity/PII detection or to Translate, or cross-check Rekognition against Textract on the same page — silently produces zero text and therefore zero entities and nothing to translate, while the call looks successful (200, no error). Any assertion a user writes on DetectedText, Type=WORD/LINE grouping, Confidence or Geometry can never hold.

Fix: the shared text reader behind this operation — crate::state::text_detection (text_in_decoded_frame / text_in_image / text_in_submitted_image) — must actually read words and lines off the decoded frame and emit one TextDetection per WORD and per LINE with Type, DetectedText, Id/ParentId, Confidence and Geometry.BoundingBox, with the LINE text spelled by its WORD children and lines ordered down the page; ops/detect_text.rs then only has to apply Filters (WordFilter / RegionsOfInterest) to that list. The same reader backs this service's asynchronous text analysis, so both surfaces are fixed together. A glyph reader already exists in this checkout for Textract's OCR of the very same rendered pages, so the capability is not missing from the emulator, only from this service's reader.

Related but NOT covering this: 20261127T000000Z-rekognition-detectlabels-names-no-real-world-entity-of-a-photograph.md (DetectLabels, a different operation and a different reader).

Traces: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities (assertion at check line 238, after the Textract LINE/WORD checks for the same PNG pass); comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities (assertion at check line 202, after the two-page Textract job returns the pages' LINE blocks). Handler and reader: services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/detect_text.rs lines 214-235 and src/state/text_detection.rs lines 75-90.

## Evidence
Expected (AWS): DetectText({"Image":{"Bytes":<png of a page drawing lines of words>}}) -> 200 with TextDetections containing LINE entries whose DetectedText spells the rendered lines and WORD entries spelling their words; the checks only require that >= 0.8 of the rendered tokens appear among the LINE detections.
Actual (emulator): 200 with TextDetections = [] and TextModelVersion = "3.0"; measured token recall 0.00.
Replay output: "AssertionError: image 0 (vector 44): Rekognition DetectText recovers 0.00 of rendered tokens, expected >= 0.8" and "AssertionError: page 1: Rekognition DetectText recovers 0.00 of rendered tokens, expected >= 0.8".
In the same emulator and the same check runs, Textract's OCR of the identical rendered page passes its LINE/WORD and bounding-box assertions before the DetectText call is made, so the images are readable and the divergence is Rekognition's alone.
Source confirmation: src/state/text_detection.rs documents and implements the empty-list answer ("this analysis reports the empty list rather than a word"), and src/ops/detect_text.rs returns it as text_detections while still setting text_model_version.

## Steps to Reproduce
1. Render a grayscale page (e.g. 1400x600) drawing two horizontal lines of plain English words and encode it as PNG.
2. Call rekognition.detect_text(Image={"Bytes": png}).
3. Observe HTTP 200 with TextDetections == [] (and TextModelVersion "3.0") instead of WORD/LINE detections spelling the rendered words.
4. For contrast, call textract.detect_document_text / analyze_document with the same page bytes in the same emulator: the LINE and WORD blocks come back with the rendered text, showing the page is readable.
5. Replay comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities and comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities to see the 0.00 recall assertions.
