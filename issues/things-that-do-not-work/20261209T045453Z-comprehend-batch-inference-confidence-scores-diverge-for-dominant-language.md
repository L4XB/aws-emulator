Issue-Source: trace-sweep-divergence
Issue-Trace: comprehend-batch-detect-suite
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehend-batch-detect-suite
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend|BatchDetectDominantLanguage|2xx->2xx|$.ResultList[*].Languages[*].Score
Issue-Key: comprehend|BatchDetectKeyPhrases|2xx->2xx|$.ResultList[*].KeyPhrases[*].Score
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Mixed
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Negative
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Neutral
Issue-Key: comprehend|BatchDetectSentiment|2xx->2xx|$.ResultList[*].SentimentScore.Positive
Issue-Key: comprehend|BatchDetectSyntax|2xx->2xx|$.ResultList[*].SyntaxTokens[*].PartOfSpeech.Score
Issue-Commit: 02fab77c8abb54c2841f0198b2c2945f05d6927f

# Batch inference confidence scores diverge for dominant language, key phrases, sentiment and syntax

> _Note: this issue was identified against the code base at commit `02fab77c8abb54c2841f0198b2c2945f05d6927f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectDominantLanguage

## Description
The fan-out batch inference operations return HTTP 200 with a structurally correct ResultList, but every confidence value in that list is produced by a per-shape constant/table rather than by scoring the document that was actually submitted. Four separate batch operations are affected; each needs its own confidence source fixed before this issue is closed. An open issue, 20261205T230044Z-comprehend-single-document-and-batch-inference-confidence-scores.md, covers a DIFFERENT set of clusters (BatchDetectEntities, DetectEntities, DetectDominantLanguage, DetectPiiEntities, DetectSentiment, DetectSyntax, DetectToxicContent) and does not carry the replay keys below, so these four causes are not exercised by it.

Cause 1 of 4: BatchDetectDominantLanguage.
AWS: Smithy BatchDetectDominantLanguage -> ResultList: ListOfDetectDominantLanguageResult, whose Languages members are DominantLanguage{LanguageCode, Score: Float}. DominantLanguage.Score is documented as "The level of confidence that Amazon Comprehend has in the accuracy of the detection" — a per-document property of the language identification for THAT entry of TextList, so two different documents in one batch normally carry different scores. The recording shows distinct per-entry scores across the three TextList entries.
Emulator: Returns the same near-constant confidence for every batch entry regardless of the text submitted; the recorded per-entry scores are not reproduced for any of the three entries ($.ResultList[0..2].Languages[0].Score all diverge).
Why: A client that gates on the dominant-language confidence (e.g. route only when Score exceeds a threshold, or pick the higher-confidence of two candidate languages) sees a value that does not depend on the document, so its routing decisions are made on a constant and cannot be regression-tested against AWS.
Fix: the BatchDetectDominantLanguage handler's language-identification result construction — it must derive each entry's Score from the detection performed on that entry's text instead of a shape-level default.
Traces: comprehend-batch-detect-suite#task#1.

Cause 2 of 4: BatchDetectKeyPhrases.
AWS: Smithy BatchDetectKeyPhrases -> ResultList: ListOfDetectKeyPhrasesResult of KeyPhrase{Score: Float, Text, BeginOffset, EndOffset}; KeyPhrase.Score is "The level of confidence that Amazon Comprehend has in the accuracy of the detection", i.e. per key phrase. Recorded behavior shows every phrase in every entry carrying its own score.
Emulator: Each KeyPhrase.Score comes from a per-shape confidence table, so phrases that AWS scores differently come back with the emulator's table values ($.ResultList[0].KeyPhrases[0..1].Score, $.ResultList[1].KeyPhrases[0].Score, $.ResultList[2].KeyPhrases[0..2].Score all diverge, including a case where the emulator ranks a phrase far lower than AWS does).
Why: Clients rank or filter key phrases by Score. With table-sourced scores the relative ORDER of phrases by confidence changes, so a "top N key phrases" feature selects different phrases than against AWS.
Fix: the BatchDetectKeyPhrases handler's key-phrase scoring (the same detector the single-document DetectKeyPhrases path needs), not the serializer — the shape is already correct.
Traces: comprehend-batch-detect-suite#task#3.

Cause 3 of 4: BatchDetectSentiment.
AWS: Smithy BatchDetectSentiment -> ResultList of DetectSentimentResult carrying SentimentScore{Positive, Negative, Neutral, Mixed}, each documented as the confidence in that sentiment class for the submitted text. Recorded behavior shows the four members distributed per document, with the mass on the class named by Sentiment.
Emulator: The four SentimentScore members are synthesized and do not match the recorded distribution for any batch entry; in at least one entry the emulator puts a large share of the mass on a different class than the recording does (e.g. Mixed vs Neutral), while still reporting the response as 200.
Why: A client that compares score members to decide confidence, or that re-derives the winning class from the score map, gets a different answer than AWS — including, where the mass moves between classes, a different sentiment conclusion.
Fix: the BatchDetectSentiment handler's sentiment scoring/normalization — the four members must be computed from the entry's text and sum consistently with the reported Sentiment.
Traces: comprehend-batch-detect-suite#task#4.

Cause 4 of 4: BatchDetectSyntax confidence.
AWS: Smithy BatchDetectSyntax -> ResultList of DetectSyntaxResult of SyntaxToken{TokenId, Text, BeginOffset, EndOffset, PartOfSpeech: PartOfSpeechTag{Tag, Score}}. PartOfSpeechTag.Score is "The confidence that Amazon Comprehend has that the part of speech was correctly identified", so it varies per token and is normally below 1.0 for ambiguous tokens.
Emulator: PartOfSpeech.Score is emitted from a fixed table, frequently exactly 1.0 or one of a handful of repeated constants, so ambiguous tokens are reported as certain and confident tokens as less certain than AWS reports them.
Why: A client that drops low-confidence tags (a common pre-processing step) keeps or drops the wrong tokens, because the confidence no longer reflects the token.
Fix: the BatchDetectSyntax handler's part-of-speech tagger confidence, in the same component as cause 2 of the sibling bundle (which covers the Tag value itself).
Traces: comprehend-batch-detect-suite#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (fixtures replayed 30, steps 116, passed 62, mismatched 54). All four causes answer the expected HTTP 200 with the right JSON shape; only values diverge.

Cause 1 — comprehend-batch-detect-suite#task#1, BatchDetectDominantLanguage, status 200 -> 200:
  $.ResultList[0].Languages[0].Score: expected 0.9994072318077089, got 0.9997373223304749
  $.ResultList[1].Languages[0].Score: expected 0.973076343536377, got 0.9997750520706177
  $.ResultList[2].Languages[0].Score: expected 0.9928982257843018, got 0.9979028701782227
(the three recorded entries differ from each other; the emulator's three are all ~0.9979-0.9998, i.e. document-independent)

Cause 2 — comprehend-batch-detect-suite#task#3, BatchDetectKeyPhrases, status 200 -> 200:
  $.ResultList[0].KeyPhrases[0].Score: expected 0.999966561794281, got 0.9998992085456848
  $.ResultList[0].KeyPhrases[1].Score: expected 0.9999895691871644, got 0.9998672604560852
  $.ResultList[1].KeyPhrases[0].Score: expected 0.9998527765274048, got 0.9999434351921082
  $.ResultList[2].KeyPhrases[0].Score: expected 0.9999842643737792, got 0.9999426603317261
  $.ResultList[2].KeyPhrases[1].Score: expected 0.9115143418312072, got 0.9755191206932068
  $.ResultList[2].KeyPhrases[2].Score: expected 0.999948501586914, got 0.9089497923851013
(the last two show the confidence ORDER of phrases 1 and 2 inverted relative to the recording)

Cause 3 — comprehend-batch-detect-suite#task#4, BatchDetectSentiment, status 200 -> 200:
  $.ResultList[0].SentimentScore.Mixed: expected 0.893014132976532, got 0.5322549939155579
  $.ResultList[0].SentimentScore.Neutral: expected 0.0034317385870963335, got 0.26545947790145874
  $.ResultList[0].SentimentScore.Positive: expected 0.1019948422908783, got 0.20155544579029083
  $.ResultList[0].SentimentScore.Negative: expected 0.0015593204880133271, got 0.0007301165605895221
  $.ResultList[1].SentimentScore.Negative: expected 0.9998328685760498, got 0.9781676530838013
  $.ResultList[1].SentimentScore.Neutral: expected 4.58155082014855e-05, got 0.021805059164762497
  $.ResultList[2].SentimentScore.Neutral: expected 0.9963847398757936, got 0.9998676180839539
  $.ResultList[2].SentimentScore.Positive: expected 0.0027404760476201773, got 5.315420276019722e-05
(plus $.ResultList[1].SentimentScore.Mixed/Positive and $.ResultList[2].SentimentScore.Mixed/Negative)

Cause 4 — comprehend-batch-detect-suite#task#5, BatchDetectSyntax, status 200 -> 200:
  $.ResultList[0].SyntaxTokens[4].PartOfSpeech.Score: expected 0.9999988079071044, got 1.0
  $.ResultList[0].SyntaxTokens[7].PartOfSpeech.Score: expected 1.0, got 0.9999899864196777
  $.ResultList[1].SyntaxTokens[1].PartOfSpeech.Score: expected 0.9999998807907104, got 0.9999899864196777
  $.ResultList[1].SyntaxTokens[3].PartOfSpeech.Score: expected 0.999995231628418, got 0.9999970197677612
  $.ResultList[2].SyntaxTokens[1..3].PartOfSpeech.Score: expected 1.0, got 0.9999899864196777 / 0.9999970197677612
(the emulator's values repeat across unrelated tokens: 1.0, 0.9999899864196777, 0.9999970197677612)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1: replay fixture comprehend-batch-detect-suite step task#1 (BatchDetectDominantLanguage with a 3-entry TextList in different languages/registers) and compare $.ResultList[*].Languages[0].Score against the recorded response — the emulator returns near-identical scores for all entries.
4. Cause 2: replay comprehend-batch-detect-suite step task#3 (BatchDetectKeyPhrases) and compare $.ResultList[*].KeyPhrases[*].Score, including the relative ordering of phrases within ResultList[2].
5. Cause 3: replay comprehend-batch-detect-suite step task#4 (BatchDetectSentiment) and compare the four $.ResultList[*].SentimentScore members.
6. Cause 4: replay comprehend-batch-detect-suite step task#5 (BatchDetectSyntax) and compare $.ResultList[*].SyntaxTokens[*].PartOfSpeech.Score; note the repeated constants.
7. All four steps answer 200 with the correct JSON shape, so only a value-level comparison against the recording shows the divergence.
