// SPDX-License-Identifier: CC0-1.0

//! A reported confidence rests on the material the detection is written with IN THE
//! DOCUMENT it was read in — not on how many characters that material happens to be.
//!
//! One rule, asserted over tables whose rows differ along what the rule generalises
//! over — which characters a detection covers, how many of them, which document it was
//! read in, and which operation reported it:
//!
//! 1. The same detection, read in two documents written with different material, is
//!    reported with two confidences: the characters are counted in what they NARROW in
//!    the document under analysis, so a confidence is a property of that document's own
//!    analysis. A part-of-speech confidence is NOT one of them: a tagging is a question
//!    about the token and the position it stands in, so the same token in the same frame
//!    is tagged with the same confidence whatever else the document is written with.
//! 2. Two detections of one length, placed by one rule inside one document, are
//!    separated by their own spellings rather than reported with one value, which is
//!    what a confidence quantised onto the multiples of one per-character weight cannot
//!    do.
//! 3. A part-of-speech confidence is the share the readings a token leaves open hold:
//!    full certainty where the analysis left exactly one reading, and strictly below it
//!    for every token that keeps a second one.
//! 4. Batching changes how many documents one request carries, never how a document is
//!    analysed, so a batched document's confidences are the single-document answer for
//!    the same text.
//!
//! No assertion compares a number with a recorded answer: every one is a relation
//! between answers this emulator computed.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// An English single-document request carrying `text`.
fn document(text: &str) -> Value {
    json!({ "Text": text, "LanguageCode": "en" })
}

/// How two confidences are compared for IDENTITY: two detections scored off one value
/// the scorer keeps report the same float to every digit the wire carries.
fn digits(score: f64) -> String {
    format!("{score:.12}")
}

/// Every `(detection, confidence)` the answer reports, in report order: the token texts
/// and their part-of-speech confidences.
fn token_scores(case: &str, answer: &Value) -> Vec<(String, f64)> {
    answer["SyntaxTokens"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a SyntaxTokens array, got {answer}"))
        .iter()
        .map(|token| {
            (
                token["Text"].as_str().unwrap_or_default().to_string(),
                token["PartOfSpeech"]["Score"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a Score, got {token}")),
            )
        })
        .collect()
}

/// Every `(phrase, confidence)` the answer reports, in report order.
fn phrase_scores(case: &str, answer: &Value) -> Vec<(String, f64)> {
    answer["KeyPhrases"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a KeyPhrases array, got {answer}"))
        .iter()
        .map(|phrase| {
            (
                phrase["Text"].as_str().unwrap_or_default().to_string(),
                phrase["Score"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a Score, got {phrase}")),
            )
        })
        .collect()
}

/// Every `(mention, confidence)` `DetectTargetedSentiment` reports, flattened over the
/// entities it grouped the mentions into.
fn mention_scores(case: &str, answer: &Value) -> Vec<(String, f64)> {
    answer["Entities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {answer}"))
        .iter()
        .flat_map(|entity| entity["Mentions"].as_array().cloned().unwrap_or_default())
        .map(|mention| {
            (
                mention["Text"].as_str().unwrap_or_default().to_string(),
                mention["Score"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a Score, got {mention}")),
            )
        })
        .collect()
}

/// The confidence `reported` carries for the detection written exactly `detection`.
fn score_of(case: &str, detection: &str, reported: &[(String, f64)]) -> f64 {
    reported
        .iter()
        .find(|(text, _)| text == detection)
        .map(|(_, score)| *score)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the detection {detection:?} among {reported:?}")
        })
}

/// The confidence `reported` carries for the one detection whose text holds `needle`,
/// for a member whose detections span more than one word.
fn score_holding(case: &str, needle: &str, reported: &[(String, f64)]) -> f64 {
    let found: Vec<&(String, f64)> = reported
        .iter()
        .filter(|(text, _)| text.contains(needle))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one detection holding {needle:?} among \
         {reported:?}"
    );
    found[0].1
}

// ---------------------------------------------------------------------------
// 1. The same detection, read in two documents
// ---------------------------------------------------------------------------

/// `(case, the document, the material added to it)`: the rows differ in how much
/// material stands beside the detection and which characters that material is written
/// with — the only thing a confidence counted in what a detection NARROWS can read and
/// a confidence counted in how LONG it is cannot.
const SURROUNDING_MATERIAL: &[(&str, &str)] = &[
    ("plain English beside it", "The release notes were filed."),
    (
        "rare letters beside it",
        "Quizzical zebras vexed jumpy foxes nightly.",
    ),
    (
        "a technical inventory beside it",
        "zzz qqq xxx vvv kkk jjj hhh ggg.",
    ),
];

/// The sentence every row of [`SURROUNDING_MATERIAL`] carries, so the detection, the
/// rule that places it and its length are the same in every row.
const CARRIED_SENTENCE: &str = "Contact Ann Wood about the migration plan.";

#[tokio::test]
async fn one_detection_is_reported_as_part_of_the_document_it_stands_in() {
    let comprehend = Comprehend::new();
    // Per operation: the detection the row is about, and how the answer reports it.
    let mut tokens: Vec<(&str, f64)> = Vec::new();
    let mut phrases: Vec<(&str, f64)> = Vec::new();
    let mut mentions: Vec<(&str, f64)> = Vec::new();

    for (case, beside) in SURROUNDING_MATERIAL {
        let text = format!("{CARRIED_SENTENCE} {beside}");
        let syntax = comprehend.ok("DetectSyntax", &document(&text)).await;
        tokens.push((
            case,
            score_of(case, "migration", &token_scores(case, &syntax)),
        ));

        let key_phrases = comprehend.ok("DetectKeyPhrases", &document(&text)).await;
        phrases.push((
            case,
            score_holding(case, "migration", &phrase_scores(case, &key_phrases)),
        ));

        let targeted = comprehend
            .ok("DetectTargetedSentiment", &document(&text))
            .await;
        mentions.push((
            case,
            score_of(case, "Ann Wood", &mention_scores(case, &targeted)),
        ));
    }

    for (member, reported) in [
        ("KeyPhrases[*].Score", &phrases),
        ("Entities[*].Mentions[*].Score", &mentions),
    ] {
        let distinct: BTreeSet<String> = reported.iter().map(|(_, score)| digits(*score)).collect();
        assert_eq!(
            distinct.len(),
            reported.len(),
            "member {member:?}: the detection, its length and the rule that placed it are \
             the same in every row, so what separates the rows is the material the \
             document is written with — one value standing for several documents is a \
             constant of the scorer rather than this document's own analysis: got \
             {reported:?}"
        );
        for (case, score) in reported {
            assert!(
                *score > 0.0 && *score < 1.0,
                "member {member:?}, case {case:?}: a detection carries a confidence and \
                 never a certainty, got {score}"
            );
        }
    }

    // The tagging confidence is the other way round, and for the same reason: it answers
    // what class THIS token has in THIS position, so the material the rest of the
    // document is written with has no bearing on it. The word is settled in every row, so
    // every row reports the full certainty the analysis has in it.
    for (case, score) in &tokens {
        assert_eq!(
            digits(*score),
            digits(tokens[0].1),
            "member \"SyntaxTokens[*].PartOfSpeech.Score\", case {case:?}: a tagging is a \
             question about the token and its position, so the same settled token is \
             reported alike in every document, got {tokens:?}"
        );
        assert!(
            *score > 0.0 && *score <= 1.0,
            "member \"SyntaxTokens[*].PartOfSpeech.Score\", case {case:?}: a confidence \
             is reported inside (0, 1], got {score}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. Two detections of one length in one document
// ---------------------------------------------------------------------------

/// A document writing several detections of ONE length that one rule class places in
/// one frame: three personal names of three characters, each heading a two-word name of
/// eight. A scorer counting how many characters a rule accounted for reports them all
/// alike; one counting what those characters narrow in this document separates them.
const EQUAL_LENGTH_DETECTIONS: &str = "Contact Ann Wood, Bob Zinn and Eve Sayx about the plan.";

#[tokio::test]
async fn detections_of_one_length_in_one_document_are_separated_by_their_own_spellings() {
    let comprehend = Comprehend::new();
    let case = "three names of one length";

    // The three given names: three characters each, all read as the same part of speech
    // by the same cue, and all settled — a tagging is a question about the token and its
    // position, so the three carry the same full certainty rather than being separated by
    // material that does not bear on the question.
    let syntax = comprehend
        .ok("DetectSyntax", &document(EQUAL_LENGTH_DETECTIONS))
        .await;
    let tokens = token_scores(case, &syntax);
    let given: Vec<(&str, f64)> = ["Ann", "Bob", "Eve"]
        .into_iter()
        .map(|name| (name, score_of(case, name, &tokens)))
        .collect();
    let distinct: BTreeSet<String> = given.iter().map(|(_, score)| digits(*score)).collect();
    assert_eq!(
        distinct.len(),
        1,
        "case {case:?}: the three tokens are read by the same cue in the same kind of \
         position, and nothing competes for any of them, so the analysis is equally \
         certain of all three: got {given:?}"
    );

    // And the two full names the key-phrase chunker reports: eight characters each,
    // chunked by the same rule in the same frame.
    let key_phrases = comprehend
        .ok("DetectKeyPhrases", &document(EQUAL_LENGTH_DETECTIONS))
        .await;
    let reported = phrase_scores(case, &key_phrases);
    let names: Vec<(&str, f64)> = ["Bob Zinn", "Eve Sayx"]
        .into_iter()
        .map(|name| (name, score_of(case, name, &reported)))
        .collect();
    assert_ne!(
        digits(names[0].1),
        digits(names[1].1),
        "case {case:?}: two phrases of one length chunked by one rule are separated by \
         the material they are written with, got {names:?} in {key_phrases}"
    );
}

// ---------------------------------------------------------------------------
// 3. A part-of-speech confidence is the share the token's readings leave
// ---------------------------------------------------------------------------

/// Documents whose tokens differ in how much material each one carries: a
/// one-character mark, ordinary words, an unbroken word of many characters (a mail
/// address, a URL) and a figure. Each row carries tokens no reading competes for, which
/// is where a scorer weighing anything but the token's own readings into the answer
/// shows: it reports them inside a band just below the certainty the analysis has.
const TOKEN_MATERIAL: &[(&str, &str)] = &[
    ("one-character marks", "Yes, no: maybe!"),
    ("ordinary words", "The quarterly report is published today."),
    (
        "an unbroken word of many characters",
        "Write to jane.roe@very-long-subdomain.example.com about it.",
    ),
    (
        "a long URL",
        "See https://example.com/a/very/long/path/that/keeps/going/and/going/further for details.",
    ),
    ("figures beside words", "The team filed 1,250.75 on 14 March 2023."),
];

#[tokio::test]
async fn a_part_of_speech_confidence_is_full_only_where_nothing_competes() {
    let comprehend = Comprehend::new();

    for (case, text) in TOKEN_MATERIAL {
        let answer = comprehend.ok("DetectSyntax", &document(text)).await;
        let reported = token_scores(case, &answer);
        assert!(
            !reported.is_empty(),
            "case {case:?}: expected the document's tokens, got {answer}"
        );
        for (token, score) in &reported {
            assert!(
                *score > 0.0 && *score <= 1.0,
                "case {case:?}: {token:?} is reported inside (0, 1], got {score} in \
                 {answer}"
            );
        }
        // Every one of these documents writes marks and words no second reading
        // competes for, so the analysis is certain of them and says so: a scorer that
        // weighs a residual of its own into the answer reports NONE of them at the
        // certainty it has.
        assert!(
            reported
                .iter()
                .any(|(_, score)| (score - 1.0).abs() < f64::EPSILON),
            "case {case:?}: expected the tokens nothing competes for to be reported at \
             full certainty, got {reported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 4. A batched document is the document it is
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_batched_document_carries_its_own_documents_confidences() {
    let comprehend = Comprehend::new();
    let members: Vec<&str> = TOKEN_MATERIAL.iter().map(|(_, text)| *text).collect();

    for (operation, batch_operation, member) in [
        ("DetectSyntax", "BatchDetectSyntax", "SyntaxTokens"),
        ("DetectKeyPhrases", "BatchDetectKeyPhrases", "KeyPhrases"),
    ] {
        let batch = comprehend
            .ok(
                batch_operation,
                &json!({ "TextList": members, "LanguageCode": "en" }),
            )
            .await;
        let results = batch["ResultList"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("{batch_operation}: expected a ResultList, got {batch}"));
        assert_eq!(
            results.len(),
            members.len(),
            "{batch_operation}: one result per submitted document, got {batch}"
        );
        for (index, (text, result)) in members.iter().zip(&results).enumerate() {
            let case = format!("{batch_operation} member {index}");
            let single = comprehend.ok(operation, &document(text)).await;
            assert_eq!(
                result[member], single[member],
                "case {case:?}: batching changes how many documents one request \
                 carries, never how a document is analysed, so the member is the \
                 single-document answer for the same text, got {result} against {single}"
            );
        }
    }
}
