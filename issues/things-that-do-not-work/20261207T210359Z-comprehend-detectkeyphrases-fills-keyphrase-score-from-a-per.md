Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-detect-suite-single-document
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-detect-suite-single-document
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|DetectKeyPhrases|2xx->2xx|$.KeyPhrases[*].Score
Issue-Commit: a27eed819111c7c061021afbd07ba461868249a0

# Comprehend DetectKeyPhrases fills KeyPhrase.Score from a per-shape confidence table instead of the key-phrase detector

> _Note: this issue was identified against the code base at commit `a27eed819111c7c061021afbd07ba461868249a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectKeyPhrases

## Description
ONE net-new root cause (one divergence cluster) in the comprehend crate's single-document key-phrase extraction path, specifically in the CONFIDENCE member of the DetectKeyPhrases response builder. A fixer must close this one cause before submitting.

Cause 1 of 1: DetectKeyPhrases returns per-key-phrase confidences that are not the extractor's own, so the within-document ordering of key phrases by confidence is not the one AWS reports. Fixture comprehend-detect-suite-single-document, step task#3.
  AWS: Smithy (services/service-com-amazonaws-comprehend-comprehend-20171127): DetectKeyPhrases(Text: CustomerInputString required, @length min 1, sensitive; LanguageCode: LanguageCode enum required) -> DetectKeyPhrasesResponse{KeyPhrases: ListOfKeyPhrases} (output @sensitive); modelled errors InvalidRequestException / TextSizeLimitExceededException / UnsupportedLanguageException (400) and InternalServerException (500). Shape KeyPhrase = {Score: Float 'The level of confidence that Amazon Comprehend has in the accuracy of the detection.', Text: String @length min 1 'The text of a key noun phrase.', BeginOffset, EndOffset}. So Score is one value per detected key phrase, derived from that phrase's own evidence in the submitted text: phrases backed by different amounts of evidence come back at visibly different confidences and in a stable relative order, and the member therefore discriminates between the phrases of a single document. The recording shows the same: eight key phrases whose confidences spread over roughly a thousandth, with a clearly identifiable weakest phrase.
  Emulator: the step answers HTTP 200 exactly as recorded, with NO error code and NO error message, and every non-confidence member is CORRECT - all eight KeyPhrases[*].Text, BeginOffset and EndOffset match, the list length and ordering match. The divergence is confined to $.KeyPhrases[*].Score: all eight values diverge. The emulator's values do not track the recording's: the phrase the recording reports as the document's LEAST confident is returned near the top of the band, while a phrase the recording places mid-band is returned roughly four thousandths below everything else and becomes the document's weakest by a wide margin. The remaining six move up or down in the fourth or fifth decimal with no consistent offset. Since every span and every phrase text is right, only the scorer is at fault: the member is filled from a per-shape/per-phrase-kind constant or ratio in the response builder rather than from the extractor's confidence for the phrase being reported.
  Why: key-phrase clients threshold Score to drop noise ('index only above a configured confidence') and rank by Score to choose which phrases to surface, tag or feed downstream. A table-sourced confidence changes which phrases a document contributes and reverses which of two phrases is the more trusted, silently - every returned value is a legal Float in range and nothing in the 200 response signals the substitution, so behaviour tuned against the emulator does not transfer to AWS.
  Fix: the DetectKeyPhrases handler's key-phrase scorer in the comprehend crate - compute each KeyPhrase.Score from that phrase's own evidence in the submitted text through the same path the batch fan-out uses for the same text, instead of filling the member from a constant/ratio in the response serializer. The envelope, the KeyPhrases list, and all Text/BeginOffset/EndOffset spans are already correct and must stay correct.
  Traces: comprehend-detect-suite-single-document#task#3.

PRIOR ART (named, NOT covering): 20261022T171625Z-comprehend-detectkeyphrases-stub.md is OPEN ('Implement comprehend DetectKeyPhrases: unimplemented scaffold stub') but is stale for this step - replay reports stub_path EMPTY for this cluster and the operation answers a fully populated 200, so no unimplemented operation blocks it. 20261205T230044Z-comprehend-single-document-and-batch-inference-confidence-scores.md is OPEN and describes the same scorer family for other operations, but it explicitly excludes comprehend-detect-suite-single-document#task#3 from its bundle and neither its Issue-Trace/Issue-Step nor its Issue-Trace-Ids bind that step; 20261206T025224Z-comprehend-batchdetect-fan-out-confidence-members-are-filled.md covers the BatchDetectKeyPhrases fan-out steps, not this single-document one. Replay reports owned_by EMPTY for this cluster.

The recorded float literals under Evidence are THIS recording's values for ITS OWN input text and are not themselves the requirement. The requirement is the convention: exactly one confidence per detected key phrase, computed from that phrase in the submitted text, mutually distinct where the evidence differs, consistent with the value the batch path returns for the same text, and never a literal or ratio that recurs across unrelated detections or that inverts the ordering AWS reports between a document's phrases.

## Evidence
Cluster key: service=comprehend|DetectKeyPhrases|status=200->200|keys=$.KeyPhrases[0].Score,$.KeyPhrases[1].Score,$.KeyPhrases[2].Score,$.KeyPhrases[3].Score,$.KeyPhrases[4].Score,$.KeyPhrases[5].Score,$.KeyPhrases[6].Score,$.KeyPhrases[7].Score
Fixture comprehend-detect-suite-single-document, step task#3, operation DetectKeyPhrases. Expected HTTP 200, got HTTP 200; replay verdict 'mismatch'; affected_count 1; NO error code and NO error message involved; stub_path EMPTY and owned_by EMPTY.
All eight KeyPhrases[*].Text / BeginOffset / EndOffset match; only the Score member diverges:
  $.KeyPhrases[0].Score: expected 0.9998900890350342, got 0.9999340176582336
  $.KeyPhrases[1].Score: expected 0.9994580149650574, got 0.9955053329467773   <-- returned ~0.0040 low; becomes the document's weakest phrase by a wide margin
  $.KeyPhrases[2].Score: expected 0.999082088470459,  got 0.9998370409011841   <-- the recording's WEAKEST phrase returned near the top of the band
  $.KeyPhrases[3].Score: expected 0.999917447566986,  got 0.9999446272850037
  $.KeyPhrases[4].Score: expected 0.9999727010726928, got 0.9997319579124451   <-- the recording's STRONGEST phrase returned below four of its siblings
  $.KeyPhrases[5].Score: expected 0.9998921751976012, got 0.999883234500885
  $.KeyPhrases[6].Score: expected 0.9999499917030334, got 0.9999074935913086
  $.KeyPhrases[7].Score: expected 0.9996790885925292, got 0.9998435974121094
Ordering signature: recorded ascending order of confidence is [2] < [1] < [7] < [0] < [5] < [3] < [6] < [4]; returned ascending order is [1] < [4] < [7] < [2] < [5] < [6] < [0] < [3]. The recorded weakest ([2]) and strongest ([4]) both move to the opposite end of the band, so the ranking is not a shifted or rescaled version of the recording - it is unrelated to it. The spread also changes shape: the recording spreads the eight values over ~0.0009 with no outlier, the emulator over ~0.0044 with a single outlier at [1]. These are properties of the emulator's table, not of the submitted text.

## Steps to Reproduce
1. Clone the repo, boot the emulator from the checkout and replay the wire corpus (replay_wire_corpus). Fixture comprehend-detect-suite-single-document replays with no blocked and no errored step; replay reports stub_path EMPTY and owned_by EMPTY for step task#3.
2. Replay comprehend-detect-suite-single-document step task#3 - DetectKeyPhrases over the fixture's single Text with its LanguageCode. Confirm HTTP 200 with no error code and no error message, and a KeyPhrases list of eight entries whose Text, BeginOffset and EndOffset all match the recording, so only the confidence member is in question.
3. Read $.KeyPhrases[*].Score for all eight entries: every value diverges. Confirm $.KeyPhrases[1].Score comes back ~0.9955 against a recorded ~0.99946, and $.KeyPhrases[2].Score - the recording's least-confident phrase at ~0.99908 - comes back ~0.99984, near the top of the returned band.
4. Sort the eight returned Scores and compare the ordering with the recorded ordering: the recorded weakest ([2]) and strongest ([4]) both land at the opposite end, so a client ranking key phrases by confidence picks a different set on the emulator than on AWS for the same text.
5. Apply any plausible confidence threshold just under the recorded band (e.g. 0.999) and confirm the emulator drops $.KeyPhrases[1] while the recording keeps all eight.
6. For cross-checking the fix, call BatchDetectKeyPhrases with the same single text: the per-phrase Score the fan-out returns must equal what the single-document handler returns for that text.
7. After the fix, re-replay comprehend-detect-suite-single-document#task#3: every $.KeyPhrases[*].Score must match, with HTTP 200, no error, and the KeyPhrases list, Text values and offsets unchanged.
