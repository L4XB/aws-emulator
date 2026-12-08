// SPDX-License-Identifier: CC0-1.0

//! Where an annotation's BOUNDARY comes from, and which reading a span leaves open.
//!
//! Three rules, each asserted over a TABLE of documents rather than over one recorded
//! request, and each through the batch form of its operation as well as the
//! single-document one, since batching changes how many documents a request carries and
//! never how one is analysed:
//!
//! 1. A key phrase is ONE noun phrase, so it is bounded where that phrase is bounded. A
//!    determiner OPENS a noun phrase, so a determiner standing behind a phrase that
//!    already has its head closes that phrase at its head and opens a phrase of its own:
//!    a document that writes nominals on without punctuation yields one phrase per phrase
//!    it holds, rather than one phrase reaching to wherever the nominal material stops. A
//!    determiner standing in a phrase that has NO head yet is still opening that phrase
//!    (`all the king's men`), and a document whose material really is one run yields the
//!    one phrase it is, ending at that run's own last word.
//! 2. A capital is evidence of a NAME only where the sentence it stands in draws a case
//!    distinction. A sentence that writes every one of its words with a capital — a line
//!    set in capitals, a title-cased heading — draws none, so the capital is the writer's
//!    orthography there exactly as it is at the start of a sentence, and `NOUN` against
//!    `PROPN` follows from the word's own classes and its position. A sentence holding a
//!    word in lower case does draw it, and so does a short line, which can be one name.
//! 3. `MentionSentiment.SentimentScore.Mixed` is the confidence that a positive AND a
//!    negative sentiment stand in the span at once. A mention's sentiment is read over the
//!    ONE predication that bears on it, which cannot express both while its own material
//!    carries one: there the member is exactly 0, and above 0 only where both polarities
//!    stand in that clause. The DOCUMENT-level reading keeps the room a missed word in any
//!    one of its predications leaves it, so the same text reports the two differently.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// `(case, document, the phrases the extractor must report, in document order)`.
type PhraseRow = (&'static str, &'static str, &'static [&'static str]);

/// Rule 1. The rows differ along what stands at the phrase boundary — a determiner
/// opening the next phrase straight after a head noun (a relative clause the document
/// writes with no relativizer, an apposition it writes with no comma, three phrases in a
/// row), a determiner carrying modifiers after it, a PREDETERMINER standing in front of
/// another determiner (which opens no phrase of its own), punctuation — and along the
/// document whose material really is one nominal run, which must stay the one phrase it
/// is.
const PHRASE_ROWS: &[PhraseRow] = &[
    (
        "a determiner opening a clause the document writes with no relativizer",
        "The team reviewed the report the client sent",
        &["The team", "the report", "the client"],
    ),
    (
        "a determiner straight after a nominal compound",
        "Patient records the chart summary",
        &["Patient records", "the chart summary"],
    ),
    (
        "a determiner carrying modifiers of its own",
        "river stone the small mill race",
        &["river stone", "the small mill race"],
    ),
    (
        // A predeterminer stands in front of the determiner of the SAME phrase, so the
        // run it opens has no head yet and nothing is closed off at the second
        // determiner.
        "a predeterminer in front of another determiner",
        "all the king's men",
        &["all the king's men"],
    ),
    (
        "punctuation between the phrases",
        "The dog barks. The cat sleeps in the kitchen.",
        &["The dog", "The cat", "the kitchen"],
    ),
    (
        // No determiner anywhere: the document's material is one nominal run and the
        // phrase is that run, ending at its own last word rather than being cut.
        "one nominal run and no determiner at all",
        "stone river stone river stone",
        &["stone river stone river stone"],
    ),
];

/// The `(Text, BeginOffset, EndOffset)` of every key phrase of one answer, in the order
/// the answer lists them.
fn phrases_of(case: &str, answer: &Value) -> Vec<(String, usize, usize)> {
    answer["KeyPhrases"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a KeyPhrases array, got {answer}"))
        .iter()
        .map(|phrase| {
            (
                phrase["Text"].as_str().unwrap_or_default().to_string(),
                phrase["BeginOffset"].as_u64().unwrap_or_default() as usize,
                phrase["EndOffset"].as_u64().unwrap_or_default() as usize,
            )
        })
        .collect()
}

/// Every phrase the answer carries is the document's own characters between its own
/// offsets, in document order, and ends on a word of the document.
fn assert_phrase_spans(case: &str, text: &str, phrases: &[(String, usize, usize)]) {
    let characters: Vec<char> = text.chars().collect();
    let mut previous_end = 0usize;
    for (reported, begin, end) in phrases {
        assert!(
            *begin < *end && *end <= characters.len(),
            "case {case:?}: expected 0 <= BeginOffset < EndOffset <= {}, got {begin}..{end}",
            characters.len()
        );
        assert!(
            *begin >= previous_end,
            "case {case:?}: the phrases are in document order and do not overlap, got \
             {begin} after {previous_end}"
        );
        previous_end = *end;
        let sliced: String = characters[*begin..*end].iter().collect();
        assert_eq!(
            &sliced, reported,
            "case {case:?}: a phrase's Text is the document between its own offsets \
             {begin}..{end}, got {sliced:?} for {reported:?}"
        );
        assert!(
            !characters[*begin].is_whitespace() && !characters[*end - 1].is_whitespace(),
            "case {case:?}: a phrase begins and ends on a word of the document, got \
             {begin}..{end} in {text:?}"
        );
    }
}

#[tokio::test]
async fn a_determiner_bounds_the_key_phrase_in_front_of_it() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in PHRASE_ROWS {
        let single = comprehend
            .ok(
                "DetectKeyPhrases",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        let read = phrases_of(case, &single);
        assert_phrase_spans(case, text, &read);
        let texts: Vec<&str> = read.iter().map(|(phrase, _, _)| phrase.as_str()).collect();
        assert_eq!(
            texts, *expected,
            "case {case:?}: expected the phrases {expected:?}, got {read:?}"
        );
    }

    // The same documents in ONE batch: a document carries the phrases it carries alone,
    // since batching changes only how many documents one request carries.
    let text_list: Vec<&str> = PHRASE_ROWS.iter().map(|(_, text, _)| *text).collect();
    let batched = comprehend
        .ok(
            "BatchDetectKeyPhrases",
            &json!({ "TextList": text_list, "LanguageCode": "en" }),
        )
        .await;
    let results = batched["ResultList"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        results.len(),
        PHRASE_ROWS.len(),
        "case \"every row in one batch\": expected one result per document, got {batched}"
    );
    for ((case, text, expected), result) in PHRASE_ROWS.iter().zip(&results) {
        let read = phrases_of(case, result);
        assert_phrase_spans(&format!("{case} / batched"), text, &read);
        let texts: Vec<&str> = read.iter().map(|(phrase, _, _)| phrase.as_str()).collect();
        assert_eq!(
            texts, *expected,
            "case {case:?} / batched: expected the phrases {expected:?}, got {read:?}"
        );
    }
}

/// `(case, document, the (token, tag) pairs the reading must contain)`.
type TagRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Rule 2. The rows differ along the orthography of the sentence the words stand in: a
/// sentence that draws a case distinction, the same sentence set in capitals, the same
/// one title-cased, a short line of capitalised words (which can be one name), and a
/// sentence whose lower-case words leave an acronym the only capitalised one.
///
/// The tags are the Universal Dependencies v2 classes the modelled `PartOfSpeechTagType`
/// values name (<https://universaldependencies.org/u/pos/>). `Paris` is a city the
/// recogniser's own place lexicon carries
/// (`crate::ops::detect_entities::names_an_entity`), so it NAMES something wherever it
/// stands and in whatever case the document writes it; `Globex` is carried by no lexicon,
/// so nothing but the capital speaks for the name reading of it.
const TAG_ROWS: &[TagRow] = &[
    (
        "a sentence that draws a case distinction",
        "The invoice from Globex arrived in Paris.",
        &[
            ("invoice", "NOUN"),
            ("Globex", "PROPN"),
            ("arrived", "VERB"),
            ("Paris", "PROPN"),
        ],
    ),
    (
        "the same sentence set in capitals",
        "THE INVOICE FROM GLOBEX ARRIVED IN PARIS.",
        &[
            ("INVOICE", "NOUN"),
            ("GLOBEX", "NOUN"),
            ("ARRIVED", "VERB"),
            ("PARIS", "PROPN"),
        ],
    ),
    (
        "the same sentence title-cased",
        "The Invoice From Globex Arrived In Paris.",
        &[
            ("Invoice", "NOUN"),
            ("Globex", "NOUN"),
            ("Arrived", "VERB"),
            ("Paris", "PROPN"),
        ],
    ),
    (
        // Short enough to be one name written as a line of its own, so the capitals are
        // still read as a name's.
        "a short line of capitalised words",
        "Grace Hopper",
        &[("Grace", "PROPN"), ("Hopper", "PROPN")],
    ),
    (
        // The lower-case words draw the distinction, so the one capitalised token is
        // read as the name it is.
        "an acronym among lower-case words",
        "The report from IBM arrived today.",
        &[("IBM", "PROPN"), ("report", "NOUN"), ("arrived", "VERB")],
    ),
];

/// The `(Text, Tag)` of every token of one answer, in document order.
fn tags_of(case: &str, answer: &Value) -> Vec<(String, String)> {
    answer["SyntaxTokens"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a SyntaxTokens array, got {answer}"))
        .iter()
        .map(|token| {
            (
                token["Text"].as_str().unwrap_or_default().to_string(),
                token["PartOfSpeech"]["Tag"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Every expected `(token, tag)` pair is the reading of that token of `read`.
fn assert_tags(case: &str, read: &[(String, String)], expected: &[(&str, &str)]) {
    for (token, tag) in expected {
        let readings: Vec<&str> = read
            .iter()
            .filter(|(text, _)| text == token)
            .map(|(_, reading)| reading.as_str())
            .collect();
        assert!(
            !readings.is_empty(),
            "case {case:?}: expected a token {token:?} among {read:?}"
        );
        for reading in readings {
            assert_eq!(
                reading, *tag,
                "case {case:?}: expected {token:?} to be read {tag:?}, got {reading:?} in \
                 {read:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_capital_is_a_names_only_where_the_sentence_draws_a_case_distinction() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in TAG_ROWS {
        let single = comprehend
            .ok(
                "DetectSyntax",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        assert_tags(case, &tags_of(case, &single), expected);

        // Every tag is inside (0, 1]: full certainty only where nothing competes for
        // the class, and strictly below it for a token whose capital leaves a second
        // reading live.
        for token in single["SyntaxTokens"].as_array().cloned().unwrap_or_default() {
            let score = token["PartOfSpeech"]["Score"].as_f64().unwrap_or(f64::NAN);
            assert!(
                score > 0.0 && score <= 1.0,
                "case {case:?}: expected a Score inside (0, 1], got {score} in {token}"
            );
        }
    }

    let text_list: Vec<&str> = TAG_ROWS.iter().map(|(_, text, _)| *text).collect();
    let batched = comprehend
        .ok(
            "BatchDetectSyntax",
            &json!({ "TextList": text_list, "LanguageCode": "en" }),
        )
        .await;
    let results = batched["ResultList"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        results.len(),
        TAG_ROWS.len(),
        "case \"every row in one batch\": expected one result per document, got {batched}"
    );
    for ((case, _, expected), result) in TAG_ROWS.iter().zip(&results) {
        assert_tags(&format!("{case} / batched"), &tags_of(case, result), expected);
    }
}

/// `(case, document, whether the clause bearing on each mention carries BOTH
/// polarities)`.
///
/// Rule 3. The rows differ along the polarity the mention's own clause carries: none at
/// all, one of the two, both in one clause, and both in a document whose two clauses
/// carry one each — where the span bearing on a mention is cut at the clause boundary, so
/// neither mention's own clause carries both.
const MENTION_ROWS: &[(&str, &str, bool)] = &[
    ("plain fact", "Globex published the quarterly report.", false),
    ("one positive clause", "Globex was wonderful.", false),
    ("one negative clause", "Globex was terrible.", false),
    ("both polarities in one clause", "Globex was wonderful and awful.", true),
    (
        "two clauses carrying one polarity each",
        "The food was great but the service was terrible.",
        false,
    ),
];

/// The four members of the modelled `SentimentScore` shape.
const SENTIMENT_MEMBERS: &[&str] = &["Positive", "Negative", "Neutral", "Mixed"];

/// Every mention of one answer, with the distribution reported for it.
fn mention_scores(case: &str, answer: &Value) -> Vec<Value> {
    let mentions: Vec<Value> = answer["Entities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {answer}"))
        .iter()
        .flat_map(|entity| entity["Mentions"].as_array().cloned().unwrap_or_default())
        .collect();
    assert!(
        !mentions.is_empty(),
        "case {case:?}: expected the document's mentions, got {answer}"
    );
    mentions
}

/// Assert rule 3 over one mention's distribution.
fn assert_mention_mixed(case: &str, mention: &Value, clause_carries_both: bool) {
    let scores = &mention["MentionSentiment"]["SentimentScore"];
    let member = |name: &str| -> f64 {
        scores[name]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: expected {name}, got {scores}"))
    };
    let total: f64 = SENTIMENT_MEMBERS.iter().copied().map(member).sum();
    assert!(
        (total - 1.0).abs() < 1e-5,
        "case {case:?}: the four members are one distribution over the mention's clause, \
         so they sum to 1, got {total} from {scores}"
    );
    let mixed = member("Mixed");
    if clause_carries_both {
        assert!(
            mixed > 0.0,
            "case {case:?}: both polarities stand in the mention's own clause, so MIXED is \
             supported, got {mixed} in {scores}"
        );
    } else {
        assert_eq!(
            mixed, 0.0,
            "case {case:?}: the mention's clause expresses at most one polarity, so MIXED \
             is exactly 0, got {mixed} in {scores}"
        );
    }
    for name in ["Positive", "Negative", "Neutral"] {
        let reported = member(name);
        assert!(
            reported > 0.0 && reported < 1.0,
            "case {case:?}: {name} is a reading the clause leaves open and none is \
             certain, so it is strictly inside (0, 1), got {reported} in {scores}"
        );
    }
}

#[tokio::test]
async fn a_mention_reports_mixed_only_where_its_own_clause_carries_both_polarities() {
    let comprehend = Comprehend::new();

    for (case, text, clause_carries_both) in MENTION_ROWS {
        let single = comprehend
            .ok(
                "DetectTargetedSentiment",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        for mention in mention_scores(case, &single) {
            assert_mention_mixed(case, &mention, *clause_carries_both);
        }

        // The batch fan-out analyses each document through the same analyser, so it
        // reports the same mentions with the same distributions.
        let batched = comprehend
            .ok(
                "BatchDetectTargetedSentiment",
                &json!({ "TextList": [text], "LanguageCode": "en" }),
            )
            .await;
        assert_eq!(
            batched["ResultList"][0]["Entities"], single["Entities"],
            "case {case:?}: a batched document carries the mentions it carries alone, got \
             {batched} against {single}"
        );

        // And the DOCUMENT-level reading of the SAME text keeps the room a word the
        // lexicon missed in any one of the document's predications leaves MIXED: the two
        // scopes are read apart, so a text carrying one polarity reports the member above
        // 0 for the document and exactly 0 for the mention.
        let document = comprehend
            .ok(
                "DetectSentiment",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        let document_mixed = document["SentimentScore"]["Mixed"]
            .as_f64()
            .unwrap_or(f64::NAN);
        assert!(
            document_mixed > 0.0,
            "case {case:?}: a document is many predications, so MIXED keeps the room it \
             leaves that reading, got {document_mixed} in {document}"
        );
    }
}
