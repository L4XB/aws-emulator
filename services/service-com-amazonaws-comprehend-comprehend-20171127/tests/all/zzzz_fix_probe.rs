// SPDX-License-Identifier: CC0-1.0

//! One whole document of the single-document key-phrase family, and the phrase list it
//! is cut into, pinned as a baseline.
//!
//! `key_phrase_boundaries.rs` asserts each boundary rule on its own — where a phrase
//! ends, what a conjunction joins, what is no noun phrase at all — one rule per row.
//! This one pins what those rules add up to on ONE document that carries all of them
//! at once: a nominal compound whose last word is a verb form, a coordinated pair of
//! bare common nouns, two names in running text, a place name, and a mail address
//! standing where a noun stands. A change to one rule that quietly moves another
//! phrase's boundary fails here rather than silently.
//!
//! Only the DISCRETE parts of the answer are pinned: the phrase count, each phrase's
//! own characters and the span it occupies. The confidences beside them follow the
//! analysis and are asserted as the rules they obey, in
//! `batch_confidence_is_computed_per_detection.rs` and `per_detection_confidence.rs`.

use serde_json::json;

use crate::comprehend_client::Comprehend;

/// One document carrying a determiner-led phrase, a nominal compound closing on a
/// gerund, a coordinated pair of bare common nouns, a personal name in running text,
/// a company name, a city and a mail address.
const DOCUMENT: &str = "The service uses machine learning to find insights and \
                        relationships in text. Mary Poole works at Globex in Boston. \
                        You can reach her at mary.poole@example.com";

/// Every key phrase of [`DOCUMENT`], in document order.
///
/// `machine` rather than `machine learning`: the gerund closing that compound is a
/// verb form the position only prefers a nominal reading for, so it modifies the
/// phrase without heading it. `insights and relationships` whole: a conjunction
/// between two bare common nouns coordinates them into one phrase. No entry for the
/// mail address: a word the document writes unbroken is no noun phrase of it.
const PHRASES: &[&str] = &[
    "The service",
    "machine",
    "insights and relationships",
    "text",
    "Mary Poole",
    "Globex",
    "Boston",
];

#[tokio::test]
async fn the_whole_phrase_list_of_one_document_is_pinned() {
    let comprehend = Comprehend::new();
    let answer = comprehend
        .ok(
            "DetectKeyPhrases",
            &json!({ "Text": DOCUMENT, "LanguageCode": "en" }),
        )
        .await;
    let reported = answer["KeyPhrases"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("expected a KeyPhrases array, got {answer}"));

    let texts: Vec<&str> = reported
        .iter()
        .map(|phrase| phrase["Text"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        texts, *PHRASES,
        "case \"key-phrase baseline\": expected {PHRASES:?}, got {texts:?} in {answer}"
    );

    for phrase in &reported {
        let text = phrase["Text"].as_str().unwrap_or_default();
        let begin = phrase["BeginOffset"].as_u64().unwrap_or_default() as usize;
        let end = phrase["EndOffset"].as_u64().unwrap_or_default() as usize;
        let sliced: String = DOCUMENT
            .chars()
            .skip(begin)
            .take(end.saturating_sub(begin))
            .collect();
        assert_eq!(
            sliced, text,
            "case \"key-phrase baseline\": the document sliced at {begin}..{end} must be \
             the phrase's own Text, got {sliced:?} for {text:?}"
        );
    }
}
