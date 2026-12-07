// SPDX-License-Identifier: CC0-1.0

//! Where a key phrase BEGINS and ENDS in the document it was found in, as a
//! convention rather than as one recorded answer.
//!
//! The rule the single-document and the batched key-phrase operations share: a
//! reported key phrase is ONE complete noun phrase of the submitted document, whose
//! `BeginOffset`/`EndOffset` delimit exactly the characters its own `Text` carries,
//! and the list holds one entry per phrase the extractor found, in document order. So
//! the phrase ends at the word that HEADS it — a word whose verbal reading the
//! position it stands in only outweighed (a gerund inside a nominal compound) modifies
//! the phrase without heading it, so the phrase is not extended over it — a
//! coordinated common-noun phrase is reported WHOLE rather than split at the
//! conjunction, and a word the document writes unbroken (a mail address, a URL) is no
//! noun phrase of the document and is reported as none.
//!
//! `noun_phrase_key_phrases.rs` asserts what a noun phrase is built FROM (a
//! determiner, its modifiers, a compound) through the batched operation;
//! `detect_key_phrases.rs` the span and language rules every document shares. This
//! suite asserts where one is CUT, which is what decides how many phrases a document
//! has and which characters each one covers.

use serde_json::json;

use crate::comprehend_client::Comprehend;

/// `(case, document, the key phrases it holds, in document order)`.
///
/// The rows differ along what the rule generalises over: which word closes the phrase
/// (a head noun, a name, a compound whose last word is a verb form), how many phrases
/// a conjunction leaves (one coordinated phrase, or two the conjunction only stands
/// between), what the coordinated phrases are headed by (common nouns, names), what
/// the conjunction is (`and`, `or`), and whether the document's nominal is a word at
/// all (a mail address, a URL).
const PHRASE_BOUNDARIES: &[(&str, &str, &[&str])] = &[
    (
        "a compound whose last word is a verb form the position only prefers",
        "The service uses machine learning to find patterns.",
        &["The service", "machine", "patterns"],
    ),
    (
        "the same verb form standing inside the compound, before its head",
        "The language processing service reads plain text.",
        &["The language processing service", "plain text"],
    ),
    (
        "two bare common nouns a conjunction coordinates",
        "The service finds insights and relationships in text.",
        &["The service", "insights and relationships", "text"],
    ),
    (
        "the same coordination written with the other conjunction",
        "The dashboard shows patterns or anomalies.",
        &["The dashboard", "patterns or anomalies"],
    ),
    (
        "coordinated phrases that carry determiners of their own",
        "The invoice and the receipt reached the board.",
        &["The invoice", "the receipt", "the board"],
    ),
    (
        "a conjunction that coordinates clauses rather than nominals",
        "Prices fell and relationships grew.",
        &["Prices", "relationships"],
    ),
    (
        "a mail address standing where a noun stands",
        "Write to jane.roe@example.com for details.",
        &["details"],
    ),
    (
        "a URL standing where a noun stands",
        "The dashboard lives at https://example.com/docs for now.",
        &["The dashboard"],
    ),
    (
        "both rules in one document of several sentences",
        "Analysts use data processing to find patterns and trends. Mary Poole works at \
         Globex in Boston.",
        &[
            "Analysts",
            "data",
            "patterns and trends",
            "Mary Poole",
            "Globex",
            "Boston",
        ],
    ),
];

/// The `[begin, end)` character slice of `document` — the characters a phrase's own
/// offsets delimit.
fn character_slice(document: &str, begin: usize, end: usize) -> String {
    document
        .chars()
        .skip(begin)
        .take(end.saturating_sub(begin))
        .collect()
}

/// The `KeyPhrases` list `operation` reports for `document`, through the single
/// document form or through the batched one.
async fn phrases(comprehend: &Comprehend, operation: &str, document: &str) -> Vec<serde_json::Value> {
    let (request, member) = match operation {
        "BatchDetectKeyPhrases" => (
            json!({ "TextList": [document], "LanguageCode": "en" }),
            "batched",
        ),
        _ => (json!({ "Text": document, "LanguageCode": "en" }), "single"),
    };
    let answer = comprehend.ok(operation, &request).await;
    let list = match member {
        "batched" => answer["ResultList"][0]["KeyPhrases"].clone(),
        _ => answer["KeyPhrases"].clone(),
    };
    list.as_array()
        .cloned()
        .unwrap_or_else(|| panic!("{operation}: expected a KeyPhrases array, got {answer}"))
}

#[tokio::test]
async fn a_key_phrase_ends_at_the_word_that_heads_it() {
    let comprehend = Comprehend::new();

    for (case, document, expected) in PHRASE_BOUNDARIES {
        let reported = phrases(&comprehend, "DetectKeyPhrases", document).await;
        let texts: Vec<&str> = reported
            .iter()
            .map(|phrase| phrase["Text"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            texts, *expected,
            "case {case:?}: expected the document's noun phrases {expected:?}, got \
             {texts:?} in {reported:?}"
        );

        // Every entry delimits exactly the characters its own Text carries, and the
        // entries walk the document forwards without overlapping, so a client slicing
        // its copy of the document at the offsets highlights the phrase reported.
        let mut previous_end = 0usize;
        for phrase in &reported {
            let text = phrase["Text"].as_str().unwrap_or_default();
            let begin = phrase["BeginOffset"].as_u64().unwrap_or_default() as usize;
            let end = phrase["EndOffset"].as_u64().unwrap_or_default() as usize;
            let sliced = character_slice(document, begin, end);
            assert_eq!(
                sliced, text,
                "case {case:?}: the document sliced at {begin}..{end} must be the \
                 phrase's own Text, got {sliced:?} for {text:?}"
            );
            assert!(
                begin >= previous_end,
                "case {case:?}: expected the spans in document order and disjoint, got \
                 {begin}..{end} after a span ending at {previous_end} in {reported:?}"
            );
            previous_end = end;
            let score = phrase["Score"].as_f64().unwrap_or(f64::NAN);
            assert!(
                score > 0.0 && score <= 1.0,
                "case {case:?}: the confidence of {text:?} is reported inside (0, 1], \
                 got {score} in {phrase}"
            );
        }
    }
}

#[tokio::test]
async fn one_document_is_cut_into_the_same_phrases_in_a_batch() {
    let comprehend = Comprehend::new();

    // The extraction is the document's, not the request's: the batched form is a
    // fan-out over the same extractor, so every row above is cut identically there.
    for (case, document, _) in PHRASE_BOUNDARIES {
        let alone = phrases(&comprehend, "DetectKeyPhrases", document).await;
        let batched = phrases(&comprehend, "BatchDetectKeyPhrases", document).await;
        assert_eq!(
            alone, batched,
            "case {case:?}: one document's phrases cannot depend on how it was \
             submitted, got {alone:?} against {batched:?}"
        );
    }
}
