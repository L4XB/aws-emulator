Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-detect-suite-single-document
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-detect-suite-single-document
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|DetectKeyPhrases|2xx->2xx|$.KeyPhrases[*].Score
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 727b5a301510142e60bcd63296c59beb7559e257

# Comprehend DetectKeyPhrases still fills KeyPhrase.Score from a per-shape table, not the detector

> _Note: this issue was identified against the code base at commit `727b5a301510142e60bcd63296c59beb7559e257`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectKeyPhrases

## Description
ONE root cause (one divergence cluster), net-new because the issue that previously covered it is RESOLVED and the divergence still reproduces: the single-document DetectKeyPhrases handler fills KeyPhrase.Score from a small per-shape value table in the response builder instead of reporting the key-phrase detector's own confidence for each extracted phrase.

PRIOR ART (named, NOT covering): 20261207T210359Z-comprehend-detectkeyphrases-fills-keyphrase-score-from-a-per.md and 20261205T061246Z-comprehend-detectkeyphrases-segments-a-single-document-into-a.md are both marked FIXED/resolved, and a resolved issue never covers a live failure; replay reports owned_by EMPTY and stub_path EMPTY for this step, so nothing open carries its replay key. 20261022T171625Z-comprehend-detectkeyphrases-stub.md is OPEN but asserts the operation is an unimplemented scaffold stub, which it is not: the operation answers HTTP 200 with a correctly shaped KeyPhrases list and replay reports stub_path EMPTY. 20261205T230044Z-comprehend-single-document-and-batch-inference-confidence-scores.md (OPEN, 8 causes) explicitly excludes comprehend-detect-suite-single-document#task#3 from its bundle, and 20261209T045453Z-comprehend-batch-inference-confidence-scores-diverge-for-dominant-language.md owns the BATCH BatchDetectKeyPhrases clusters, not this single-document one.

Cause 1 of 1: DetectKeyPhrases returns per-phrase confidences drawn from a repeating literal table, so the within-document ranking of key phrases is not the detector's. Fixture comprehend-detect-suite-single-document, step task#3.
  AWS: Smithy: DetectKeyPhrases(Text required: CustomerInputString @length min 1, sensitive; LanguageCode required: LanguageCode) -> KeyPhrases: ListOfKeyPhrases (output marked sensitive); errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400), InternalServerException (500). KeyPhrase = {Score, Text @length min 1, BeginOffset, EndOffset}; Score is documented as 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.' It is therefore one value per extracted phrase, computed from that phrase's evidence in the submitted text: distinct phrases of one document carry mutually distinct confidences, and the recording shows them all tightly near-certain for this document.
  Emulator: HTTP 200 as recorded and every KeyPhrase Text, BeginOffset and EndOffset matches, but ALL EIGHT $.KeyPhrases[*].Score values diverge, and the returned values come from a tiny repeating set rather than from the phrases: ~0.9523 is returned for three different phrases (0.952328622341156, 0.9523403644561768, 0.9522883296012878, plus 0.9523072242736816) and ~0.8694 for two more (0.8694364428520203, 0.8693533539772034), against recorded values that are all distinct and all above 0.9990. Two phrases the recording reports as near-certain come back around 0.869 - roughly 0.13 below - so the document acquires 'weak' key phrases AWS does not report and the ordering of the eight phrases is replaced by the table's ordering.
  Why: key-phrase consumers threshold Score to drop noise and rank by Score to choose the phrases to index, display or feed downstream. Values from a shape table change which phrases survive any realistic threshold and reverse which phrases are trusted, while the response looks healthy - correct phrases, correct offsets, HTTP 200, no error. A near-identical literal recurring across unrelated phrases is also an observable tell that the value is not a confidence at all.
  Fix: the DetectKeyPhrases handler's key-phrase scorer in the comprehend crate - derive each KeyPhrase.Score from that phrase's own evidence in the submitted text (the same path the batch fan-out must use for the same text), and remove the per-shape literal fallback in the response builder.
  Traces: comprehend-detect-suite-single-document#task#3.

The recorded float literals below are THIS recording's values for ITS OWN input text and are not themselves the requirement. The requirement is the convention: exactly one confidence per extracted key phrase, computed from that phrase in the submitted document, mutually distinct across the document's phrases, consistent with what the batch path returns for the same text, and never a literal that recurs across unrelated phrases or inverts the ordering AWS reports.

## Evidence
Cluster: service=comprehend|DetectKeyPhrases|status=200->200|keys=$.KeyPhrases[0..7].Score; expected HTTP 200, got HTTP 200; verdict 'mismatch'; no error code or message involved; stub_path EMPTY, owned_by EMPTY, affected_count 1.

comprehend-detect-suite-single-document#task#3, DetectKeyPhrases (every KeyPhrase Text/BeginOffset/EndOffset matches; only Score diverges):
  $.KeyPhrases[0].Score: expected 0.9998900890350342, got 0.952328622341156
  $.KeyPhrases[1].Score: expected 0.9994580149650574, got 0.9955198764801025
  $.KeyPhrases[2].Score: expected 0.999082088470459,  got 0.8694364428520203   <-- ~0.13 collapse
  $.KeyPhrases[3].Score: expected 0.999917447566986,  got 0.9523403644561768
  $.KeyPhrases[4].Score: expected 0.9999727010726928, got 0.8693533539772034   <-- ~0.13 collapse
  $.KeyPhrases[5].Score: expected 0.9998921751976012, got 0.9522883296012878
  $.KeyPhrases[6].Score: expected 0.9999499917030334, got 0.9523072242736816
  $.KeyPhrases[7].Score: expected 0.9996790885925292, got 0.869441568851471    <-- ~0.13 collapse

Table signature: the eight returned values collapse onto three clusters (~0.9523 four times, ~0.8694 three times, one at ~0.9955) while the eight recorded values are mutually distinct and all > 0.9990. A value that recurs to four decimal places across unrelated phrases of one document cannot be a per-detection confidence.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixture comprehend-detect-suite-single-document replays with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for step task#3.
2. Run step task#3 - DetectKeyPhrases over the fixture's single document with its LanguageCode. Confirm HTTP 200, no error, and that every returned KeyPhrase Text, BeginOffset and EndOffset matches the recording, so only the scorer is at fault.
3. Read all eight $.KeyPhrases[*].Score values. Observe that three of them come back around 0.8694 against recorded values above 0.9990, and that ~0.9523 recurs for four different phrases - i.e. the values come from a literal table, not from the phrases.
4. Apply any plausible confidence threshold (e.g. 0.95 or 0.99) and compare the surviving phrase set and ordering against the recorded response: they differ.
5. Cross-check BatchDetectKeyPhrases on the same text: the single-document and batch paths must report the same confidence per phrase once fixed.
6. After the fix, re-replay comprehend-detect-suite-single-document#task#3: all eight KeyPhrase.Score values must match, with HTTP 200, no error, and the phrase texts and offsets unchanged.
