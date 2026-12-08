// SPDX-License-Identifier: CC0-1.0

//! Every annotation of one document is bounded at the SAME words.
//!
//! The rule: the key-phrase extractor, the part-of-speech tagger and the
//! targeted-sentiment mention extractor read ONE segmentation of the submitted document
//! (`crate::ops::detect_syntax::analyse`), so every span any of them reports begins and
//! ends where a `SyntaxToken` of that document begins or ends — never inside a word and
//! never past the text. A client that slices the document at one operation's offsets and
//! lines the result up against another's therefore reads the same words.
//!
//! The rows span what the rule generalises over: a document whose phrases are bounded by
//! determiners rather than by punctuation, one bounded by punctuation, one whose material
//! is a single nominal run that reaches the last character, and one carrying a name and a
//! word written unbroken (a mail address), which the segmentation keeps whole.
//!
//! The second suite holds the ORDER the spans are reported in: the modelled
//! `ListOfTargetedSentimentEntities` states no order, so the one this emulator reports is
//! the document's own — one group per entity, in the order the document first mentions
//! each — which is what lets a client line an entity up with the text it read it from.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// `(case, document)`.
const DOCUMENTS: &[(&str, &str)] = &[
    (
        "phrases bounded by determiners",
        "The team reviewed the report the client sent",
    ),
    (
        "phrases bounded by punctuation",
        "The dog barks. The cat sleeps in the kitchen.",
    ),
    (
        "one nominal run reaching the last character",
        "stone river stone river stone",
    ),
    (
        "a name and a word the document writes unbroken",
        "Maria Reyes can be reached at maria.reyes@example.com.",
    ),
];

/// The character offsets at which a token of `document` begins, and those at which one
/// ends, as read from `DetectSyntax`.
async fn token_boundaries(
    comprehend: &Comprehend,
    case: &str,
    text: &str,
) -> (Vec<usize>, Vec<usize>) {
    let answer = comprehend
        .ok(
            "DetectSyntax",
            &json!({ "Text": text, "LanguageCode": "en" }),
        )
        .await;
    let tokens = answer["SyntaxTokens"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected SyntaxTokens, got {answer}"));
    assert!(
        !tokens.is_empty(),
        "case {case:?}: expected the document's tokens, got {answer}"
    );
    let characters: Vec<char> = text.chars().collect();
    let mut begins = Vec::new();
    let mut ends = Vec::new();
    for token in &tokens {
        let begin = token["BeginOffset"].as_u64().unwrap_or_default() as usize;
        let end = token["EndOffset"].as_u64().unwrap_or_default() as usize;
        let sliced: String = characters[begin..end].iter().collect();
        assert_eq!(
            token["Text"].as_str().unwrap_or_default(),
            sliced,
            "case {case:?}: a token's Text is the document between its own offsets \
             {begin}..{end}, got {token}"
        );
        begins.push(begin);
        ends.push(end);
    }
    (begins, ends)
}

/// Assert that `span`, reported by `operation` for `text`, is bounded at the token
/// boundaries of that same document.
fn assert_bounded_at_a_word(
    case: &str,
    operation: &str,
    text: &str,
    span: (usize, usize),
    begins: &[usize],
    ends: &[usize],
) {
    let (begin, end) = span;
    assert!(
        begins.contains(&begin),
        "case {case:?}: {operation} reports a span opening at {begin}, which is no word of \
         {text:?} (words open at {begins:?})"
    );
    assert!(
        ends.contains(&end),
        "case {case:?}: {operation} reports a span ending at {end}, which is no word of \
         {text:?} (words end at {ends:?})"
    );
}

/// Every `(BeginOffset, EndOffset)` of the array `member` holds, read from `answer`.
fn spans_of(answer: &Value, member: &str) -> Vec<(usize, usize)> {
    answer[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["BeginOffset"].as_u64().unwrap_or_default() as usize,
                entry["EndOffset"].as_u64().unwrap_or_default() as usize,
            )
        })
        .collect()
}

#[tokio::test]
async fn every_reported_span_is_bounded_at_a_word_of_the_document() {
    let comprehend = Comprehend::new();
    let mut mentions_read = 0usize;

    for (case, text) in DOCUMENTS {
        let (begins, ends) = token_boundaries(&comprehend, case, text).await;

        let phrases = comprehend
            .ok(
                "DetectKeyPhrases",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        let phrase_spans = spans_of(&phrases, "KeyPhrases");
        assert!(
            !phrase_spans.is_empty(),
            "case {case:?}: expected the document's key phrases, got {phrases}"
        );
        for span in phrase_spans {
            assert_bounded_at_a_word(case, "DetectKeyPhrases", text, span, &begins, &ends);
        }

        let targeted = comprehend
            .ok(
                "DetectTargetedSentiment",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        let mentions: Vec<Value> = targeted["Entities"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .flat_map(|entity| entity["Mentions"].as_array().cloned().unwrap_or_default())
            .collect();
        // A document naming nothing has no mention at all, which is an answer and not an
        // invented entity; the rule is about the spans of the mentions there ARE.
        mentions_read += mentions.len();
        for mention in &mentions {
            let span = (
                mention["BeginOffset"].as_u64().unwrap_or_default() as usize,
                mention["EndOffset"].as_u64().unwrap_or_default() as usize,
            );
            assert_bounded_at_a_word(
                case,
                "DetectTargetedSentiment",
                text,
                span,
                &begins,
                &ends,
            );
        }
    }

    // The rows that name something were read as naming it, so the mention spans above
    // were really asserted rather than vacuously skipped.
    assert!(
        mentions_read >= DOCUMENTS.len(),
        "expected the documents naming an entity to report their mentions, got \
         {mentions_read} mention(s) over {} documents",
        DOCUMENTS.len()
    );
}

/// `(case, document, the (mention text, TargetedSentimentEntityType) of each entity, in
/// the order the document first mentions them)`.
///
/// The rows differ along how many entities the document names, along what kind each one
/// is (a company, a person, a place, a word the document writes unbroken) and along the
/// order the document writes them in — the same four entities written in two orders, so
/// the reported order follows the document rather than the kind of thing, the length of
/// the mention or the order a rule happens to place them in.
type OrderRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

const ORDER_ROWS: &[OrderRow] = &[
    (
        "a name, a company, a place and a mail address",
        "Maria Reyes works at Initech in Boston and can be reached at \
         maria.reyes@example.com.",
        &[
            ("Maria Reyes", "PERSON"),
            ("Initech", "ORGANIZATION"),
            ("Boston", "LOCATION"),
            ("maria.reyes@example.com", "OTHER"),
        ],
    ),
    (
        "the same four, written in another order",
        "In Boston, maria.reyes@example.com reaches Maria Reyes at Initech.",
        &[
            ("Boston", "LOCATION"),
            ("maria.reyes@example.com", "OTHER"),
            ("Maria Reyes", "PERSON"),
            // `at` marks WHERE here rather than the body one works for, so nothing in
            // this sentence types the name as an organisation: the catch-all is the
            // reading, and the ORDER is still the document's.
            ("Initech", "OTHER"),
        ],
    ),
];

#[tokio::test]
async fn the_entities_come_back_in_the_order_the_document_mentions_them() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in ORDER_ROWS {
        let answer = comprehend
            .ok(
                "DetectTargetedSentiment",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        let entities = answer["Entities"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {answer}"));
        let read: Vec<(String, String, usize)> = entities
            .iter()
            .map(|entity| {
                let mention = entity["Mentions"]
                    .as_array()
                    .and_then(|mentions| mentions.first().cloned())
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a mention on {entity}")
                    });
                (
                    mention["Text"].as_str().unwrap_or_default().to_string(),
                    mention["Type"].as_str().unwrap_or_default().to_string(),
                    mention["BeginOffset"].as_u64().unwrap_or_default() as usize,
                )
            })
            .collect();

        let named: Vec<(&str, &str)> = read
            .iter()
            .map(|(mention, entity_type, _)| (mention.as_str(), entity_type.as_str()))
            .collect();
        assert_eq!(
            named, *expected,
            "case {case:?}: expected one entity per thing the document names, in the \
             order it mentions them, got {read:?}"
        );
        // And the order really is the document's: each group's first mention stands after
        // the one before it.
        let mut previous = 0usize;
        for (mention, _, begin) in &read {
            assert!(
                *begin >= previous,
                "case {case:?}: the entities are in the order the document mentions them, \
                 so {mention:?} at {begin} may not stand before {previous}"
            );
            previous = *begin;
        }
    }
}
