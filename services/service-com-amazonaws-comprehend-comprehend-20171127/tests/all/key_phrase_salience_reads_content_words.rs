// SPDX-License-Identifier: CC0-1.0

//! What a `KeyPhrase$Score` is about, and what it is NOT about: the modelled member is
//! "the level of confidence that Amazon Comprehend has in the accuracy of the detection"
//! (`smithy_query(query="shape",shape="KeyPhrase",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`),
//! and the detection is that THIS span is a key NOUN phrase of THIS document.
//!
//! So the half of that confidence which says how strongly the document supports the span
//! is weighed over the words carrying what the document is ABOUT. The function words a
//! noun phrase holds besides them — the determiner that opens it, the conjunction that
//! joins two coordinated nominals into it — carry none of the document's subject matter,
//! and a document writes the same handful of them in front of and between phrase after
//! phrase: weighing them in lets a word repeated for grammar's sake raise the confidence
//! of every phrase holding one, which separates two spans the document supports alike and
//! reorders the phrases a client ranks by `Score` to choose what to index, tag or review.
//!
//! One rule, asserted over tables whose rows differ along what it generalises over — how
//! many content words a span is built from, which function word it holds (a determiner, a
//! conjunction, none), how long the document's other phrases are, and how often the
//! document writes that function word:
//!
//! 1. Two spans the document supports alike in content are reported alike, whichever
//!    function words each of them was written with.
//! 2. The span the document spells out in more content words is reported above one a
//!    function word merely opens.
//!
//! Every value is a relation between answers this emulator computed for documents written
//! here; nothing is compared with a recorded number. The same rule holds for the batched
//! fan-out, which analyses one document exactly as the single-document path does, so each
//! row is read through both.

use serde_json::json;

use crate::comprehend_client::Comprehend;

/// How far apart two confidences may sit and still count as the SAME answer for two
/// spans the document supports alike.
///
/// Two such spans are still two detections resting on their own characters, so they are
/// separated in the fourth decimal and below by the material each is written with
/// (`document_material_sets_the_confidence.rs`). What this bound rules out is the
/// separation a salience measure applies between spans the document supports to
/// DIFFERENT degrees, which is two orders of magnitude wider — a hundredth and up.
const ALIKE: f64 = 0.01;

/// `(case, document, two spans the document supports alike in content, differing in the
/// function words they hold)`.
///
/// Every row pairs spans built from the same number of content words, each mentioned once
/// by the document: what separates the two is a determiner the document writes before one
/// of them, or a conjunction standing inside one of them.
const SUPPORTED_ALIKE: &[(&str, &str, &str, &str)] = &[
    (
        "a bare name beside a determiner-opened phrase",
        "Boston closed the gate.",
        "Boston",
        "the gate",
    ),
    (
        "a bare name beside two determiner-opened phrases",
        "Seattle closed the gate and the lounge.",
        "Seattle",
        "the lounge",
    ),
    (
        "two determiner-opened phrases of one content word",
        "Seattle closed the gate and the lounge.",
        "the gate",
        "the lounge",
    ),
    (
        "a coordinated pair beside a bare compound",
        "Migration budget covers insights and relationships.",
        "Migration budget",
        "insights and relationships",
    ),
];

/// `(case, document, the span the document spells out in content words, the span a
/// function word merely opens)`.
///
/// Each row writes a LONG determiner-opened phrase beside a short one opened by the same
/// determiner, so that determiner stands in several of the document's phrases, plus a
/// bare phrase of two content words the document writes once. The bare phrase rests on
/// more of the document's own material than the one-word phrase does, so it is the more
/// strongly supported of the two — however often the document writes the determiner.
const RANKED_BY_CONTENT: &[(&str, &str, &str, &str)] = &[
    (
        "a long determiner-opened phrase beside a one-content-word one",
        "The quarterly compliance report covers the gate. Migration budget lists the invoice.",
        "Migration budget",
        "the gate",
    ),
    (
        "a determiner-opened compound beside a one-content-word phrase",
        "The natural language processing service reads the table. Migration budget lists the \
         invoice.",
        "Migration budget",
        "the table",
    ),
];

/// Every `(Text, Score)` the single-document and the batched path report for `document`,
/// asserted to be the same list on both.
async fn phrase_scores(comprehend: &Comprehend, case: &str, document: &str) -> Vec<(String, f64)> {
    let single = comprehend
        .ok(
            "DetectKeyPhrases",
            &json!({ "Text": document, "LanguageCode": "en" }),
        )
        .await;
    let batched = comprehend
        .ok(
            "BatchDetectKeyPhrases",
            &json!({ "TextList": [document], "LanguageCode": "en" }),
        )
        .await;
    assert_eq!(
        single["KeyPhrases"], batched["ResultList"][0]["KeyPhrases"],
        "case {case:?}: one document is analysed alike alone and in a batch, so the \
         confidences are one answer, got {single} against {batched}"
    );

    let listed = single["KeyPhrases"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a KeyPhrases array, got {single}"));
    assert!(
        !listed.is_empty(),
        "case {case:?}: expected the document's key phrases, got {single}"
    );
    listed
        .iter()
        .map(|phrase| {
            let text = phrase["Text"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected KeyPhrase.Text, got {phrase}"))
                .to_string();
            let score = phrase["Score"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: expected KeyPhrase.Score, got {phrase}"));
            assert!(
                score > 0.0 && score < 1.0,
                "case {case:?}: a key phrase is a detection and never a certainty, so \
                 expected the confidence of {text:?} strictly inside (0, 1), got {score}"
            );
            (text, score)
        })
        .collect()
}

/// The confidence `reported` carries for the span written exactly `span`.
fn score_of(case: &str, span: &str, reported: &[(String, f64)]) -> f64 {
    reported
        .iter()
        .find(|(text, _)| text == span)
        .map(|(_, score)| *score)
        .unwrap_or_else(|| panic!("case {case:?}: expected the span {span:?} among {reported:?}"))
}

#[tokio::test]
async fn spans_one_document_supports_alike_are_reported_alike() {
    let comprehend = Comprehend::new();

    for (case, document, left, right) in SUPPORTED_ALIKE {
        let reported = phrase_scores(&comprehend, case, document).await;
        let (first, second) = (
            score_of(case, left, &reported),
            score_of(case, right, &reported),
        );
        assert!(
            (first - second).abs() < ALIKE,
            "case {case:?}: {left:?} and {right:?} rest on the same amount of the \
             document's own content, so expected them reported within {ALIKE} of each \
             other rather than separated by the function words they hold, got {first} \
             against {second} in {reported:?}"
        );
    }
}

#[tokio::test]
async fn the_span_with_more_content_behind_it_is_reported_above_one_a_function_word_opens() {
    let comprehend = Comprehend::new();

    for (case, document, supported, opened) in RANKED_BY_CONTENT {
        let reported = phrase_scores(&comprehend, case, document).await;
        let (stronger, weaker) = (
            score_of(case, supported, &reported),
            score_of(case, opened, &reported),
        );
        assert!(
            stronger > weaker,
            "case {case:?}: the document writes {supported:?} out of its own content \
             words and gives {opened:?} one, so expected the first reported above the \
             second rather than below it because the document repeats a determiner, got \
             {stronger} against {weaker} in {reported:?}"
        );
    }
}

