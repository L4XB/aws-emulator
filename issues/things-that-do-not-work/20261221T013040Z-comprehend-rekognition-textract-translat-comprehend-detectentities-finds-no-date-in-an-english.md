Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads
Issue-Key: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads|run#25|AssertionError|assert "DATE" in types, f"Comprehend found {types!r} in {date_line!r}, expected a DATE"
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 170fe4c589bede156776422503260db4a80bffb5

# Comprehend DetectEntities finds no DATE in an English date written with a spelled-out ordinal day ("the sixth of august"), returning an empty Entities list

> _Note: this issue was identified against the code base at commit `170fe4c589bede156776422503260db4a80bffb5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectEntities

## Description
One net-new cause, in the comprehend DetectEntities handler. The OCR document chain (Textract reads a PDF page, Rekognition DetectText reads the PNG of the same page, Comprehend types the line that carries the date, Translate translates it) breaks at the Comprehend step: a plain-English line that names a calendar day comes back with NO entities at all.

Cause 1 of 1: DetectEntities does not recognise a date expression whose day part is written as an English spelled-out ordinal, so no DATE entity is reported for it.
Failing check: comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads

AWS:      Smithy (services/service-com-amazonaws-comprehend-comprehend-20171127): DetectEntities.Text -> CustomerInputString (@length min 1, sensitive); DetectEntities.LanguageCode -> LanguageCode enum; output Entities -> ListOfEntities of Entity{Score, Type, Text, BeginOffset, EndOffset}; Entity.Type -> EntityType, a closed enum whose members are PERSON, LOCATION, ORGANIZATION, COMMERCIAL_ITEM, EVENT, DATE, QUANTITY, TITLE, OTHER, documented as "the entity type ... for entity detection using the built-in model, this field contains one of the standard entity types". DATE is the modelled member for a mention that names a full date, a day, a month or a year. The pre-trained English model is a statistical NER, not a calendar-format matcher: it types the date expressions running English actually writes, including the ones whose day part is a spelled-out ordinal joined to the month by "of" ("the sixth of august", "the first of May"), which is the same mention as "august 6" written in words. The operation answers HTTP 200 in both the AWS and the emulator case, so the divergence is entirely in the Entities payload; the exact Score AWS assigns is per-run and is NOT part of the requirement — the requirement is that an Entity with Type == "DATE" is present and that its Text/BeginOffset/EndOffset delimit the date mention in the submitted Text.

Emulator: for an English line containing a spelled-out-ordinal date it returns 200 with Entities: [] — not a mis-typed entity, not a low-confidence entity, but no entity of any type. The replayed check asserts a DATE is among the detected types and fails with: AssertionError: Comprehend found [] in 'the paroel arrives on the sixth of august', expected a DATE. (The 'paroel' spelling is the OCR reading of 'parcel' that Rekognition returned upstream and is incidental — the date mention 'the sixth of august' is intact, and no entity of any type is returned for the line.)

Why:      DATE is the member a client filters on to extract, highlight, redact or normalise the day a document names. A consumer that pipes OCR text, transcripts or free-form user prose through DetectEntities silently gets zero entities for every date written in words, which is how English prose most often writes a date — so date extraction appears to succeed (200, well-formed envelope, empty list) while the document's date is dropped. Because the list is empty rather than wrong, there is no signal to retry or fall back, and any chain that gates on a DATE being found (a scheduling, SLA, or redaction step) stops at this call.

Fix:      the DetectEntities handler's named-entity rule table and its DATE span completion — services/service-com-amazonaws-comprehend-comprehend-20171127/src/ops/detect_entities.rs. Every DATE PatternRule in that table requires a digit (\\d{1,2} day, \\d{4} year, \\d{4}-\\d{2}-\\d{2}, \\d{1,2}/\\d{1,2}/\\d{2,4}), a weekday name, a relative word (yesterday/today/tomorrow/tonight), or a deictic modifier plus a period/month; the handler's NUMBER_PATTERN-style English number words are wired into QUANTITY but no DATE rule admits an English ordinal word as the day part, and nothing admits the "<ordinal> of <month>" construction, so the month token 'august' is left untyped and the mention produces no entity. The DATE rules (and complete_date_mention, which extends a DATE span out to its modifier and day part) must recognise a day written as an English ordinal word and the "of" linkage to the month, so the whole mention is reported as one DATE entity. The specific line, score and offsets in this recording are examples, not the requirement.

Traces:   comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads (suite simparity-behavioral-aws-v1; the check is reported under the service heading ### comprehend__rekognition__textract__translate and is neither ALREADY FILED nor OWNED). Related but NOT covering: open issue 20261220T074524Z-comprehend-inference-handlers-mis-derive-analysis-output-key.md covers BatchDetectKeyPhrases offsets, BatchDetectSyntax POS tags and DetectTargetedSentiment entity ordering — different operations and different faults, none of them DetectEntities failing to detect a mention; open issue 20261215T021913Z-comprehend-batchdetecttargetedsentiment-fan-out-returns-a-different-entity.md covers BatchDetectTargetedSentiment membership; open issue 20261220T225835Z-comprehend-rekognition-textract-translat-....md owns the TranslateText canned-notice cause in this same suite group, which is a later step of the same chain and a different root cause.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 21/43 passed. Under heading '### comprehend__rekognition__textract__translate':

  [mismatch] comprehend__rekognition__textract__translate.rekognition-detect-text-rejects-pdf-page-that-textract-reads
  File "check_comprehend__rekognition__textract__translate_rekognition_detect_text_rejects_pdf_page_that_textract_reads.py", line 110, in run
    assert "DATE" in types, f"Comprehend found {types!r} in {date_line!r}, expected a DATE"
  AssertionError: Comprehend found [] in 'the paroel arrives on the sixth of august', expected a DATE

The check reached line 110, so every earlier assertion passed: Textract DetectDocumentText read both LINE blocks from the PDF with >= 0.8 token recall; Rekognition DetectText refused the PDF bytes with exactly ('InvalidImageFormatException', 'Request has invalid image format'); Rekognition DetectText on the PNG recovered >= 0.8 of the page tokens including 'august' and returned a single LINE holding it. The failing call is comprehend.detect_entities(Text=<that line>, LanguageCode='en').

Expected (AWS): HTTP 200 with Entities containing at least one Entity whose Type is the modelled EntityType member 'DATE', its Text/BeginOffset/EndOffset delimiting the date mention ('the sixth of august') inside the submitted Text. Score is per-run and not asserted.
Actual (emulator): HTTP 200 with Entities == [] — sorted({e['Type'] for e in entities}) is [], so no entity of ANY type is returned for the line.

Model grounding: Smithy EntityType enum = [PERSON, LOCATION, ORGANIZATION, COMMERCIAL_ITEM, EVENT, DATE, QUANTITY, TITLE, OTHER]; Entity.Type doc 'the entity type ... one of the standard entity types'; Entity.BeginOffset/EndOffset docs 'zero-based offset from the beginning of the source text to the first/last character in the entity'. That a spelled-out-ordinal date is typed DATE by the pre-trained English model is recorded behavior (the check's expectation) plus AWS's documented DATE class (a full date, day, month or year).

Handler grounding: services/service-com-amazonaws-comprehend-comprehend-20171127/src/ops/detect_entities.rs — the DATE PatternRule set (ISO \\d{4}-\\d{2}-\\d{2}; \\d{1,2}/\\d{1,2}/\\d{2,4}; MONTH_PATTERN + \\d{1,2}(st|nd|rd|th)?; \\d{1,2}(st|nd|rd|th)? + MONTH_PATTERN; MONTH_PATTERN + \\d{4}; WEEKDAY_PATTERN; RELATIVE_DATE_PATTERN; DATE_DEICTIC_PATTERN + DATE_PERIOD_PATTERN|MONTH_PATTERN; bare [12]\\d{3}) and complete_date_mention. None of these admits an English ordinal WORD as the day part or the '<ordinal> of <month>' linkage, so a bare month token in that construction types to nothing.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and look under the service heading '### comprehend__rekognition__textract__translate'.
3. Or exercise the single call directly against the running emulator:
     comprehend.detect_entities(Text='the parcel arrives on the sixth of august', LanguageCode='en')
   The call answers HTTP 200 with Entities == []. Expected: Entities contains an Entity with Type == 'DATE' spanning the date mention 'the sixth of august' (BeginOffset/EndOffset delimiting it inside the submitted Text).
4. Vary the form to confirm the shape of the gap: 'the parcel arrives on august 6' (digit day) and 'the parcel arrives on 6 august' DO return a DATE, while 'the sixth of august', 'the first of May' and other spelled-out-ordinal forms return no entity at all — the rule table keys on a digit, a weekday, a relative word or a deictic+period and has no rule for an ordinal word joined to a month by 'of'.
5. Full chain reproduction (as the check runs it): render the two lines 'the harbor lights glow at night' and 'the parcel arrives on the sixth of august' onto a 1400x600 greyscale page; encode it as PDF and PNG; textract.detect_document_text(Document={'Bytes': pdf}); rekognition.detect_text(Image={'Bytes': pdf}) (must be refused InvalidImageFormatException / 'Request has invalid image format'); rekognition.detect_text(Image={'Bytes': png}); take the LINE containing 'august' and pass it to comprehend.detect_entities(..., LanguageCode='en'). The chain fails at that last call with an empty Entities list.
