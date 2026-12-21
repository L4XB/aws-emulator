Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads
Issue-Key: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads|run#8|Timeout|read = textract.detect_document_text(Document={"Bytes": pdf})
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 0ce43f3add2f0bcbdf9a5ad490bf1193417232c4

# comprehend__rekognition__textract__translate: the inline-PDF document chain never gets an answer — the check hangs out its whole 60 s budget with no response

> _Note: this issue was identified against the code base at commit `0ce43f3add2f0bcbdf9a5ad490bf1193417232c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectDocumentText

## Description
Cause 1 of 1: a call in the inline-PDF document chain never returns, so the check is killed at its 60 s budget with no response at all.

Failing check id for this cause: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads.

AWS: recorded behavior only for the hang itself — the recording completes this chain inside the check's budget, every call answering promptly: synchronous DetectDocumentText over inline PDF Document.Bytes returns 200 with the page's LINE blocks; Rekognition DetectText over the same bytes is refused 400 InvalidImageFormatException with the message "Request has invalid image format" (the model declares InvalidImageFormatException, HTTP 400, "The provided image format is not supported", for DetectText, which accepts only .png and .jpeg); DetectText over the PNG of that page returns its text; Comprehend DetectEntities and DetectDominantLanguage and Translate TranslateText then answer on the recovered line. What AWS never does on any of these synchronous operations is leave the request open indefinitely: each either answers 2xx or refuses with a modelled error.

Emulator: no response — the whole check is aborted with "Check timed out after 60.0s" and no traceback, i.e. a request was still outstanding when the budget ran out. The check itself does nothing expensive locally (it draws a 1400x600 two-line page with PIL and encodes it as PDF and PNG), so the time is spent waiting on the emulator. Hypothesis: the one call in this check that its two sibling document-chain checks do not make is synchronous Textract DetectDocumentText with an inline PDF in Document.Bytes — the siblings read PDFs only through the asynchronous StartDocumentTextDetection job and read images as PNG — so the inline-PDF synchronous read is the prime suspect; the replay output does not name the pending call, so this is not established.

Why: a client gets neither a result nor an error. A call that hangs cannot be retried, cannot be classified, and consumes the caller's socket and timeout budget; SDK default retries turn one such request into several outstanding ones. It also hides whatever the correct answer for an inline PDF is (a 200 with the page's blocks, or a modelled refusal such as UnsupportedDocumentException), so a caller cannot even learn that the format is unsupported.

Fix: the synchronous document-read path for an inline Document.Bytes payload must terminate for every submitted byte string — a PDF it can rasterise answers 200 with the page's blocks, one it cannot must answer the modelled refusal for that condition rather than blocking. Audit the inline-bytes decode/rasterise step of the synchronous document-text handler (and the equivalent inline image decode on Rekognition's DetectText path, which also sees these PDF bytes) for an unbounded wait or loop, and bound any blocking work so a request always resolves.

Traces: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads — replay reports only "Error: Check timed out after 60.0s". The two sibling checks in the same service group did complete their calls and failed on assertions instead, so the emulator was serving when this one hung.

## Evidence
Expected (AWS/recording): every call of the chain answers inside the check's 60 s budget — textract.detect_document_text(Document={"Bytes": <pdf>}) returns 200 with two LINE blocks; rekognition.detect_text(Image={"Bytes": <pdf>}) is refused 400 InvalidImageFormatException "Request has invalid image format" (fixed text, no variable part); rekognition.detect_text over the PNG, comprehend.detect_entities, translate.translate_text and comprehend.detect_dominant_language all answer.
Actual (emulator): no response for the full budget — the replay reports "Error: Check timed out after 60.0s" with no traceback and no HTTP status, meaning a request was still outstanding when the check was killed.
Context from the same run: the sibling checks comprehend__rekognition__textract__translate.rendered-image-matrix-... and ...two-page-pdf-text-detection-job-... reached their own assertions, so the emulator answered PNG-based Textract reads and the asynchronous PDF job; the inline-PDF synchronous read is the step unique to the hanging check.

## Steps to Reproduce
1. Draw a 1400x600 grayscale page with two lines of plain English text (PIL) and encode it twice: once as PDF, once as PNG.
2. Call textract.detect_document_text(Document={"Bytes": <pdf bytes>}) and observe that the call does not return (no 200, no modelled error) — the client blocks until its own timeout.
3. Then call rekognition.detect_text(Image={"Bytes": <pdf bytes>}) and check it is refused 400 InvalidImageFormatException "Request has invalid image format" rather than hanging.
4. Replay comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads: it is killed with "Check timed out after 60.0s".
