// SPDX-License-Identifier: CC0-1.0

//! What the `BatchDetect*` fan-out reports as a CONFIDENCE, over tables of documents
//! rather than over one recorded request.
//!
//! One rule, in four places: a modelled confidence member is the detector's own
//! confidence for the detection being reported, computed from the document it is
//! reported about — so it follows that document's evidence, it is identical to the
//! single-document answer for the same text, and it is never a literal, band or floor
//! that stands for several detections, documents or members.
//!
//! 1. `BatchDetectDominantLanguage` reports `Languages[*].Score`, "the level of
//!    confidence that Amazon Comprehend has in the accuracy of the detection". It is
//!    ordered by how strongly the identification engine prefers the language it reports
//!    over the alternatives for THAT document, so a short document whose language is
//!    unmistakable is reported above a longer one whose vocabulary several languages
//!    share: how much text a document carries bounds how certain any identification of
//!    it can be, it does not decide which of two identifications is the surer.
//! 2. `BatchDetectKeyPhrases` reports `KeyPhrases[*].Score` for THAT phrase in THAT
//!    document, so a document whose spans differ in how strongly it supports them as
//!    key phrases has a least-confident phrase measurably below its near-certain
//!    siblings, rather than every phrase inside one near-certain band.
//! 3. `BatchDetectSentiment` reports `SentimentScore`, one normalised distribution per
//!    document concentrated on that document's reported `Sentiment`, whose residual
//!    members come from the document's own material: a polarity the document carries
//!    words of is reported orders of magnitude above the room kept for one it carries
//!    none of.
//! 4. `BatchDetectSyntax` reports `SyntaxTokens[*].PartOfSpeech.Score`, the share the
//!    readings a token leaves open hold: full certainty where the analysis left exactly
//!    one reading, a hair below where the position displaced a reading the word carries,
//!    and visibly below where a second reading stays live.
//!
//! No assertion compares a number with a recorded answer: every one is a relation
//! between answers this emulator computed.

use serde_json::{json, Value};

// The crate's one reader of the `BatchDetect*` `ResultList` envelope — one entry per
// submitted document at that document's own `Index`, beside an empty `ErrorList` — and
// its one count of how many values of a table are distinct.
use crate::batch_inference_calibration::{batch_results as fan_out, distinct};
use crate::comprehend_client::Comprehend;

/// Every `Score` under `member` of one answer, in report order.
fn scores(case: &str, answer: &Value, member: &str) -> Vec<f64> {
    answer[member]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} array, got {answer}"))
        .iter()
        .map(|detection| {
            detection["Score"]
                .as_f64()
                .or_else(|| detection["PartOfSpeech"]["Score"].as_f64())
                .unwrap_or_else(|| panic!("case {case:?}: expected a Score, got {detection}"))
        })
        .collect()
}

/// The largest and the smallest of `values`.
fn span(case: &str, values: &[f64]) -> (f64, f64) {
    assert!(!values.is_empty(), "case {case:?}: expected some values");
    (
        values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        values.iter().copied().fold(f64::INFINITY, f64::min),
    )
}

// ---------------------------------------------------------------------------
// 1. BatchDetectDominantLanguage
// ---------------------------------------------------------------------------

/// `(case, document, whether the identification engine has one clear answer for it)`.
///
/// The rows differ along what the rule generalises over: which language the document is
/// written in, which script it is written in, how much text it carries, and how much of
/// its vocabulary other languages share. The two rows that matter together are the LAST
/// two: the unmistakable one is the SHORTER of them, so a confidence ordered by how much
/// text a document carries reports them the wrong way round.
const LANGUAGE_DOCUMENTS: &[(&str, &str, bool)] = &[
    (
        "an english paragraph",
        "The quarterly report was published yesterday afternoon and the board approved \
         the revised budget without further discussion.",
        true,
    ),
    (
        "a german sentence",
        "Der Quartalsbericht wurde gestern Nachmittag veroeffentlicht und der Vorstand \
         hat den geaenderten Haushalt genehmigt.",
        true,
    ),
    (
        "a short sentence in an unmistakable script",
        "明日の会議は午後三時に始まります。",
        true,
    ),
    (
        "a longer sentence whose vocabulary several languages share",
        "Total final general, la base del material no es normal, la nota final es \
         natural, la base general es total.",
        false,
    ),
];

#[tokio::test]
async fn a_language_confidence_follows_the_engines_own_margin_for_that_document() {
    let comprehend = Comprehend::new();
    let text_list: Vec<&str> = LANGUAGE_DOCUMENTS
        .iter()
        .map(|(_, text, _)| *text)
        .collect();
    let results = fan_out(
        &comprehend,
        "BatchDetectDominantLanguage",
        &json!({ "TextList": text_list }),
    )
    .await;

    let mut leading: Vec<(&str, f64)> = Vec::new();
    for (position, (case, text, _)) in LANGUAGE_DOCUMENTS.iter().enumerate() {
        let entry = &results[position];
        // The batch is a fan-out of the single-document identification: the same text
        // identified alone carries the same languages with the same confidences.
        let single = comprehend
            .ok("DetectDominantLanguage", &json!({ "Text": text }))
            .await;
        assert_eq!(
            entry["Languages"], single["Languages"],
            "case {case:?}: batching changes how many documents one request carries, \
             never how a document is identified, got {entry} against {single}"
        );
        let reported = scores(case, entry, "Languages");
        assert!(
            !reported.is_empty(),
            "case {case:?}: expected the document's languages, got {entry}"
        );
        for score in &reported {
            assert!(
                *score > 0.0 && *score < 1.0,
                "case {case:?}: an identification carries a confidence and never a \
                 certainty, got {score} in {entry}"
            );
        }
        // "The array is sorted in descending order of the score (the dominant language
        // is always the first element in the array)."
        for pair in reported.windows(2) {
            assert!(
                pair[0] >= pair[1],
                "case {case:?}: expected the languages in descending order of score, \
                 got {reported:?}"
            );
        }
        leading.push((case, reported[0]));
    }

    let score_of = |wanted: &str| -> f64 {
        leading
            .iter()
            .find(|(case, _)| *case == wanted)
            .map(|(_, score)| *score)
            .unwrap_or_else(|| panic!("no confidence for case {wanted:?}"))
    };

    // The confidence is ordered by the engine's own margin, not by how long the
    // document is: the unmistakable document is SHORTER than the one whose vocabulary
    // several languages share, and is reported above it.
    const UNMISTAKABLE: &str = "a short sentence in an unmistakable script";
    const SHARED_VOCABULARY: &str = "a longer sentence whose vocabulary several languages share";
    let unmistakable_text = LANGUAGE_DOCUMENTS
        .iter()
        .find(|(case, _, _)| *case == UNMISTAKABLE)
        .map_or("", |(_, text, _)| *text);
    let shared_text = LANGUAGE_DOCUMENTS
        .iter()
        .find(|(case, _, _)| *case == SHARED_VOCABULARY)
        .map_or("", |(_, text, _)| *text);
    assert!(
        unmistakable_text.chars().count() < shared_text.chars().count(),
        "the table must pit a SHORTER unmistakable document against a longer ambiguous \
         one, got {} characters against {}",
        unmistakable_text.chars().count(),
        shared_text.chars().count()
    );
    assert!(
        score_of(UNMISTAKABLE) > score_of(SHARED_VOCABULARY),
        "expected the document the engine has one clear answer for to be reported above \
         the longer one whose vocabulary several languages share, got {} against {}",
        score_of(UNMISTAKABLE),
        score_of(SHARED_VOCABULARY)
    );

    // And the values are the engine's margins rather than one band every document of a
    // batch lands in: they are mutually distinct and spread far wider than the rounding
    // a length-capped tally leaves between documents.
    let reported: Vec<f64> = leading.iter().map(|(_, score)| *score).collect();
    assert_eq!(
        distinct(reported.iter().copied()),
        reported.len(),
        "expected one confidence per document rather than one band for the batch, got \
         {leading:?}"
    );
    let (highest, lowest) = span("the batch", &reported);
    assert!(
        highest - lowest > 0.01,
        "expected the batch's confidences to span the engine's margins rather than a \
         narrow band, got {lowest} to {highest} in {leading:?}"
    );
}

// ---------------------------------------------------------------------------
// 2. BatchDetectKeyPhrases
// ---------------------------------------------------------------------------

/// `(case, document)`: documents whose spans differ in how strongly the document itself
/// supports them as key phrases — a head the document returns to again and again beside
/// a span it mentions once, a document about one thing, and a document whose spans are
/// all equally supported.
const KEY_PHRASE_DOCUMENTS: &[(&str, &str)] = &[
    (
        "a repeated head beside a span mentioned once",
        "The migration plan describes the migration schedule and the migration budget. \
         A note follows.",
        ),
    (
        "one subject carried through the document",
        "The language processing service reads the language processing request and \
         writes a summary.",
    ),
    (
        "spans the document supports alike",
        "The report lists a table. The summary lists a figure.",
    ),
];

#[tokio::test]
async fn a_key_phrase_confidence_follows_how_the_document_supports_that_span() {
    let comprehend = Comprehend::new();
    let text_list: Vec<&str> = KEY_PHRASE_DOCUMENTS.iter().map(|(_, text)| *text).collect();
    let results = fan_out(
        &comprehend,
        "BatchDetectKeyPhrases",
        &json!({ "TextList": text_list, "LanguageCode": "en" }),
    )
    .await;

    for (position, (case, text)) in KEY_PHRASE_DOCUMENTS.iter().enumerate() {
        let entry = &results[position];
        let single = comprehend
            .ok(
                "DetectKeyPhrases",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        assert_eq!(
            entry["KeyPhrases"], single["KeyPhrases"],
            "case {case:?}: batching changes how many documents one request carries, \
             never how a document is analysed, got {entry} against {single}"
        );
        let reported = scores(case, entry, "KeyPhrases");
        assert!(
            reported.len() > 1,
            "case {case:?}: expected the document's phrases, got {entry}"
        );
        for score in &reported {
            assert!(
                *score > 0.0 && *score < 1.0,
                "case {case:?}: an extraction carries a confidence and never a \
                 certainty, got {score} in {entry}"
            );
        }
        // Every phrase of a document is reported with its own confidence: a document
        // whose phrases shared one value would have no least-supported phrase for a
        // client thresholding the list to drop.
        assert_eq!(
            distinct(reported.iter().copied()),
            reported.len(),
            "case {case:?}: expected one confidence per phrase rather than one band for \
             the document, got {reported:?} in {entry}"
        );
    }

    // The document that supports its spans UNEQUALLY has a least-confident phrase
    // measurably below its near-certain siblings, which is the signal a client
    // thresholding `Score` to drop noise acts on; the one whose spans it supports alike
    // does not, and that difference is what makes the member the document's and not the
    // scorer's.
    let unequal = scores(
        "a repeated head beside a span mentioned once",
        &results[0],
        "KeyPhrases",
    );
    let (highest, lowest) = span("a repeated head beside a span mentioned once", &unequal);
    assert!(
        highest - lowest > 0.01,
        "expected the span the document mentions once to be reported measurably below \
         the ones it returns to, got {lowest} to {highest} in {unequal:?}"
    );
    let threshold = (highest + lowest) / 2.0;
    assert!(
        unequal.iter().any(|score| *score > threshold)
            && unequal.iter().any(|score| *score < threshold),
        "expected a threshold inside the document's own range to keep some phrases and \
         drop others, got {unequal:?}"
    );
}

// ---------------------------------------------------------------------------
// 3. BatchDetectSentiment
// ---------------------------------------------------------------------------

/// The four modelled members of `SentimentScore`.
const SENTIMENT_MEMBERS: &[&str] = &["Positive", "Negative", "Neutral", "Mixed"];

/// One row of [`SENTIMENT_DOCUMENTS`]: `(case, document, the polarity the document ALSO
/// carries words of and the row whose document carries the same verdict but none of
/// them)`.
type SentimentRow = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
);

/// Documents whose own words carry different polarities.
///
/// The rows differ along which polarities the document's own words carry: praise alone,
/// a complaint alone, praise with a complaint in it, a complaint with praise in it, and
/// plain fact. Each row carrying BOTH is paired with the one-sided row of the same
/// verdict, which is what separates a residual member computed from the document from
/// one filled out of a floor: in the paired rows the same member answers the same
/// question in the same role, and only one of the two documents holds words for it.
const SENTIMENT_DOCUMENTS: &[SentimentRow] = &[
    (
        "praise alone",
        "The food was delicious and the staff were friendly and the room was lovely.",
        None,
    ),
    (
        "a complaint alone",
        "The seat was uncomfortable and the delay was terrible and the room was filthy.",
        None,
    ),
    (
        "praise carrying one complaint",
        "The food was delicious and the staff were friendly, but the music was awful.",
        Some(("Negative", "praise alone")),
    ),
    (
        "a complaint carrying one piece of praise",
        "The seat was uncomfortable and the delay was terrible, though the crew were \
         kind.",
        Some(("Positive", "a complaint alone")),
    ),
    (
        "plain fact",
        "The meeting is scheduled for three in the afternoon in the second room.",
        None,
    ),
];

#[tokio::test]
async fn a_sentiment_distribution_is_one_documents_own_material() {
    let comprehend = Comprehend::new();
    let text_list: Vec<&str> = SENTIMENT_DOCUMENTS
        .iter()
        .map(|(_, text, _)| *text)
        .collect();
    let results = fan_out(
        &comprehend,
        "BatchDetectSentiment",
        &json!({ "TextList": text_list, "LanguageCode": "en" }),
    )
    .await;

    let mut by_case: Vec<(&str, Vec<(&str, f64)>)> = Vec::new();
    for (position, (case, text, _)) in SENTIMENT_DOCUMENTS.iter().enumerate() {
        let entry = &results[position];
        let single = comprehend
            .ok(
                "DetectSentiment",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        assert_eq!(
            entry["SentimentScore"], single["SentimentScore"],
            "case {case:?}: batching changes how many documents one request carries, \
             never how a document is scored, got {entry} against {single}"
        );
        let reported: Vec<(&str, f64)> = SENTIMENT_MEMBERS
            .iter()
            .map(|member| {
                let score = entry["SentimentScore"][member].as_f64().unwrap_or_else(|| {
                    panic!("case {case:?}: expected SentimentScore.{member}, got {entry}")
                });
                (*member, score)
            })
            .collect();
        let total: f64 = reported.iter().map(|(_, score)| score).sum();
        assert!(
            (total - 1.0).abs() < 1e-5,
            "case {case:?}: the four members are ONE distribution, so they sum to 1, \
             got {total} from {entry}"
        );
        // The distribution is concentrated on the reported verdict, and the verdict is
        // its arg-max: the enum and the distribution cannot disagree.
        let winner = reported
            .iter()
            .copied()
            .reduce(|best, candidate| if candidate.1 > best.1 { candidate } else { best })
            .map(|(member, _)| member.to_uppercase())
            .unwrap_or_default();
        assert_eq!(
            winner,
            entry["Sentiment"].as_str().unwrap_or_default(),
            "case {case:?}: Sentiment is the arg-max of the four members, got {entry}"
        );
        // No member is a copy of another: the four answer four different questions
        // about one document, so two of them sharing a value is a pooled literal.
        let values: Vec<f64> = reported.iter().map(|(_, score)| *score).collect();
        assert_eq!(
            distinct(values.iter().copied()),
            values.len(),
            "case {case:?}: expected four confidences the document decides rather than \
             a pooled value, got {reported:?} in {entry}"
        );
        by_case.push((case, reported));
    }

    let confidence = |wanted: &str, member: &str| -> f64 {
        by_case
            .iter()
            .find(|(case, _)| *case == wanted)
            .and_then(|(_, reported)| {
                reported
                    .iter()
                    .find(|(name, _)| *name == member)
                    .map(|(_, score)| *score)
            })
            .unwrap_or_else(|| panic!("no {member} confidence for case {wanted:?}"))
    };

    // The reading a document holds WORDS for is reported orders of magnitude above the
    // room kept for one it holds none of: that is the whole difference between a
    // residual member computed from the document and one filled out of a floor, and it
    // is what a client reading 'a second sentiment above a threshold means ambiguous'
    // acts on.
    for (case, text, carried) in SENTIMENT_DOCUMENTS {
        let Some((member, one_sided)) = carried else {
            continue;
        };
        let with_words = confidence(case, member);
        let without_words = confidence(one_sided, member);
        assert!(
            with_words > 10.0 * without_words,
            "case {case:?}: {text:?} holds words of the {member} reading, so expected it \
             far above the room the document of case {one_sided:?}, which holds none of \
             them, keeps for the same reading, got {with_words} against {without_words}"
        );
    }

    // And the residual members of one document span magnitudes rather than sharing one
    // epsilon band: the document decides each of them apart.
    for (case, reported) in &by_case {
        let verdict = reported
            .iter()
            .copied()
            .reduce(|best, candidate| if candidate.1 > best.1 { candidate } else { best })
            .map_or("", |(member, _)| member);
        let residuals: Vec<f64> = reported
            .iter()
            .filter(|(member, _)| *member != verdict)
            .map(|(_, score)| *score)
            .collect();
        let (highest, lowest) = span(case, &residuals);
        assert!(
            lowest > 0.0 && highest > 2.0 * lowest,
            "case {case:?}: expected the readings the verdict did not take to be \
             reported at the room the document leaves each of them rather than inside \
             one epsilon band, got {residuals:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 4. BatchDetectSyntax
// ---------------------------------------------------------------------------

/// `(case, document, the word to read, what the analysis left open on it)`.
const TOKEN_READINGS: &[(&str, &str, &str, Readings)] = &[
    (
        "a word one word class claims",
        "The flight left.",
        "The",
        Readings::Uncontested,
    ),
    (
        "punctuation its Unicode category decides",
        "The flight left.",
        ".",
        Readings::Uncontested,
    ),
    (
        "a copula standing as its clause's only verb",
        "The staff were rude.",
        "were",
        Readings::Displaced,
    ),
    (
        "a word standing inside a name",
        "The parcel went to Main Street yesterday.",
        "Main",
        Readings::Displaced,
    ),
    (
        "a gerund the position prefers one reading of",
        "The language processing service works.",
        "processing",
        Readings::Open,
    ),
    (
        "a word two classes claim that no position settles",
        "The dog barks after dark.",
        "after",
        Readings::Open,
    ),
];

/// What a token's own evidence and its position left open on it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Readings {
    /// One reading and no competitor at all.
    Uncontested,
    /// A second reading the word carries, which its position rules out.
    Displaced,
    /// A second reading that stays live here.
    Open,
}

/// How close to full certainty a token whose class the analysis settled is reported: a
/// displaced reading keeps a hair of the confidence, so such a token stays far above any
/// threshold a caller gates on while no longer being reported as a certainty.
const SETTLED_FLOOR: f64 = 0.999;

/// What a token one of whose readings stays LIVE is reported below: the share a live
/// reading holds is a share of the question, so it shows in the second decimal place.
const OPEN_READING_CEILING: f64 = 0.99;

#[tokio::test]
async fn a_part_of_speech_confidence_is_the_share_the_tokens_readings_leave() {
    let comprehend = Comprehend::new();
    let text_list: Vec<&str> = TOKEN_READINGS.iter().map(|(_, text, _, _)| *text).collect();
    let results = fan_out(
        &comprehend,
        "BatchDetectSyntax",
        &json!({ "TextList": text_list, "LanguageCode": "en" }),
    )
    .await;

    let mut by_readings: Vec<(&str, Readings, f64)> = Vec::new();
    for (position, (case, text, word, readings)) in TOKEN_READINGS.iter().enumerate() {
        let entry = &results[position];
        let single = comprehend
            .ok(
                "DetectSyntax",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        assert_eq!(
            entry["SyntaxTokens"], single["SyntaxTokens"],
            "case {case:?}: batching changes how many documents one request carries, \
             never how a document is tagged, got {entry} against {single}"
        );
        for score in &scores(case, entry, "SyntaxTokens") {
            assert!(
                *score > 0.0 && *score <= 1.0,
                "case {case:?}: expected every confidence inside (0, 1], got {score} in \
                 {entry}"
            );
        }
        let token = entry["SyntaxTokens"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|token| token["Text"].as_str() == Some(*word))
            .unwrap_or_else(|| panic!("case {case:?}: no token {word:?} in {entry}"));
        let score = token["PartOfSpeech"]["Score"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: expected a Score, got {token}"));
        match readings {
            // Nothing is left to take a share of the confidence, so the analysis is
            // certain of the token and says so.
            Readings::Uncontested => assert!(
                (score - 1.0).abs() < f64::EPSILON,
                "case {case:?}: nothing competes for {word:?}, so expected it at exactly \
                 1, got {score} in {token}"
            ),
            // The word carries the displaced reading wherever else it stands, so it
            // keeps a hair of the confidence: the identification rests on the position.
            Readings::Displaced => assert!(
                score > SETTLED_FLOOR && score < 1.0,
                "case {case:?}: the position settles {word:?} against a reading the word \
                 keeps, so expected it inside ({SETTLED_FLOOR}, 1), got {score} in \
                 {token}"
            ),
            // Both readings stay open, so the one not reported keeps a visible share.
            Readings::Open => assert!(
                score > 0.0 && score < OPEN_READING_CEILING,
                "case {case:?}: {word:?} keeps a live second reading, so expected it \
                 below {OPEN_READING_CEILING}, got {score} in {token}"
            ),
        }
        by_readings.push((case, *readings, score));
    }

    // The three kinds are ORDERED and far apart, which is what a caller that treats full
    // certainty as 'no need to check' and ranks the rest to build a review queue reads:
    // confining every token to one narrow band leaves it either queueing everything or
    // ranking noise.
    let of = |wanted: Readings| -> Vec<(&str, f64)> {
        by_readings
            .iter()
            .filter(|(_, readings, _)| *readings == wanted)
            .map(|(case, _, score)| (*case, *score))
            .collect()
    };
    for (certain_case, certain) in of(Readings::Uncontested) {
        for (displaced_case, displaced) in of(Readings::Displaced) {
            assert!(
                certain > displaced,
                "case {certain_case:?} vs {displaced_case:?}: expected a token nothing \
                 competes for above one whose position displaced a reading, got \
                 {certain} against {displaced}"
            );
        }
    }
    for (displaced_case, displaced) in of(Readings::Displaced) {
        for (open_case, open) in of(Readings::Open) {
            assert!(
                displaced > open,
                "case {displaced_case:?} vs {open_case:?}: expected a settled reading \
                 above one the word keeps, got {displaced} against {open}"
            );
        }
    }
}
