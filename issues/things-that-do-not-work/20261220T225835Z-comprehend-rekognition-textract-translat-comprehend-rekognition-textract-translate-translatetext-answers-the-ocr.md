Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities
Issue-Key: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities|run#6|AssertionError|assert top == "es", (
Issue-Key: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities|run#25|AssertionError|assert top == "es", (
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06

# comprehend__rekognition__textract__translate: TranslateText answers the OCR document chain with a canned English "no translation model runs in this emulator" notice, so en->es output is still English

> _Note: this issue was identified against the code base at commit `ffdc28cd8af36187ee9e3a1e103f6d83aca6aa06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslateText

## Description
Cause 1 of 1: TranslateText returns an English placeholder notice instead of target-language text, so every document chain that OCRs English text and translates it into Spanish ends holding English. Failing checks: comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities, comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities.

AWS: Smithy (com-amazonaws-translate-awsshinefrontendservice-20170701) models TranslateText with required input Text (BoundedLengthString, @length 1..10000), SourceLanguageCode and TargetLanguageCode (LanguageCodeString, @length 2..5), and required output TranslatedText (TranslatedTextString, @length 0..20000), SourceLanguageCode, TargetLanguageCode. For a supported pair (here en -> es, with SourceLanguageCode either "auto" or "en") AWS returns HTTP 200 whose TranslatedText is the SAME content expressed in the requested target language; it echoes SourceLanguageCode as the detected/declared two-letter code and TargetLanguageCode as asked. The modeled refusals for a pair that cannot be served are UnsupportedLanguagePairException (400) and, for auto-detection it cannot trust, DetectedLanguageLowConfidenceException (400) — the model declares no success shape in which the response text is in the SOURCE language, and no notice-bearing success. Rule: for a pair AWS serves, the response body language is the requested target language; for one it does not serve, the call is refused with one of those modeled errors, never answered 200 with untranslated text.

Emulator: the emulator answers 200 and echoes the language pair correctly ((SourceLanguageCode, TargetLanguageCode) == ("en", "es") passes), but TranslatedText is a fixed English sentence of the form "No translation model runs in this emulator. The <N> character(s) of <source> text this request carried were not translated into <target>." — fixed text with only the character count and the two language codes varying, as captured verbatim in the sibling translate check (translate.translate-text-auto-source-reports-english-and-writes-target-script: 'No translation model runs in this emulator. The 82 character(s) of en text this request carried were not translated into es.'). Feeding that TranslatedText to Comprehend DetectDominantLanguage returns [{'LanguageCode': 'en', 'Score': 0.9998742938041687}], so both checks fail at `assert top == "es"` with "translation's dominant language 'en', expected 'es'". Note the emulator passes the weaker guard `_norm(TranslatedText) != _norm(source)` precisely because the notice is a different English string, so the defect is not caught by a plain inequality check — only the language of the body exposes it.

Why: a client that OCRs a page with Textract/Rekognition and localizes the recovered text through Translate receives a 200 and a well-formed response, so it has no signal that nothing was translated, and it stores or displays an English English-language emulator notice as if it were Spanish copy. Any downstream language-sensitive step (Comprehend DetectDominantLanguage / DetectEntities / DetectSyntax with LanguageCode=es, Polly synthesis with a Spanish voice) then runs on the wrong language and the chain's results are silently wrong. A refusal would at least be actionable; a success that lies is not.

Fix: the TranslateText handler of the translate service (services/service-com-amazonaws-translate-awsshinefrontendservice-20170701, the translate_text operation handler and the response serializer that fills TranslatedText). It must either produce target-language text for the pairs it claims to support, or refuse the pair with the modeled UnsupportedLanguagePairException (HTTP 400) rather than returning 200 with a source-language notice. Related open issues describe the same canned notice reached through other suites — 20261129T204240Z-translate-translatetext-does-not-translate-it-returns-a-canned.md, 20261217T031745Z-translate-2-net-new-causes-translatetext-still-answers.md, 20261217T031745Z-comprehend-polly-translate-translatetext-s-canned-no-translation.md and 20261217T031745Z-comprehend-polly-transcribe-translate-2-net-new-causes.md — but none carries these two document-chain checks, which are reported here as net-new for this service heading. The only other open issue under this heading (20261216T213134Z-...-the-inline-pdf-document.md) is the inline-PDF hang, a different cause.

Traces: the two failing checks named above; both reach the translate step only after Textract DetectDocumentText / AnalyzeDocument, Rekognition DetectText and Comprehend DetectEntities/DetectPiiEntities assertions have already passed, so the OCR half of each chain is fine and only the translation is wrong.

## Evidence
Check comprehend__rekognition__textract__translate.rendered-image-matrix-text-reads-back-through-ocr-translation-and-entities, line 276:
  AssertionError: image 0 (vector 44): translation's dominant language 'en', expected 'es': [{'LanguageCode': 'en', 'Score': 0.9998742938041687}]
Call under test: translate.translate_text(Text=<recovered English sentences>, SourceLanguageCode="auto", TargetLanguageCode="es"), then comprehend.detect_dominant_language(Text=tr["TranslatedText"]).

Check comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities, line 238:
  AssertionError: page 1: translation's dominant language 'en', expected 'es': [{'LanguageCode': 'en', 'Score': 0.9998742938041687}]
Call under test: translate.translate_text(Text=". ".join(plain), SourceLanguageCode="en", TargetLanguageCode="es").

Expected (AWS): HTTP 200, TranslatedText in Spanish (DetectDominantLanguage ranks 'es' first), SourceLanguageCode 'en', TargetLanguageCode 'es'; or, if the pair is not served, HTTP 400 UnsupportedLanguagePairException.
Actual (emulator): HTTP 200 with the correct language pair echoed but TranslatedText = the fixed English notice "No translation model runs in this emulator. The <N> character(s) of <source> text this request carried were not translated into <target>." (fixed text; <N>, <source>, <target> taken from the request), which DetectDominantLanguage ranks as 'en' at 0.9998.

The 0.9998742938041687 score and the 82-character count are per-run/per-input values, not part of the requirement; the requirement is that the response body is in the requested target language.

## Steps to Reproduce
1. Render an English page image (e.g. three lines of plain English text) and read it back with Textract DetectDocumentText to recover the English sentences — this step already succeeds.
2. Call TranslateText with Text=<the recovered English sentences>, SourceLanguageCode="auto" (or "en") and TargetLanguageCode="es".
3. Observe HTTP 200 with SourceLanguageCode="en", TargetLanguageCode="es" and TranslatedText set to the English notice "No translation model runs in this emulator. The <N> character(s) of en text this request carried were not translated into es."
4. Call Comprehend DetectDominantLanguage on that TranslatedText: it ranks 'en' first (~0.9998) instead of 'es'.
5. Same with the two-page PDF chain: StartDocumentTextDetection/GetDocumentTextDetection recovers the English lines, TranslateText(SourceLanguageCode="en", TargetLanguageCode="es") returns the same English notice, and the page-1 dominant-language assertion fails.
