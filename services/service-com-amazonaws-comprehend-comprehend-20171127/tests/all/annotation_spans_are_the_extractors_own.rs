// SPDX-License-Identifier: CC0-1.0

//! Where an annotation's SPAN, its TEXT and its CLASS come from: the submitted
//! document, read by the analysis that found the annotation.
//!
//! Three rules, each asserted over a TABLE of documents whose rows differ along what
//! the rule generalises over, rather than over one recorded request:
//!
//! 1. `PartOfSpeechTagType` draws `NOUN` and `PROPN` apart, and which of the two a
//!    token gets is read from the WORD and the position it stands in — never from a
//!    default and never from the writer's orthography alone. A word one of this
//!    service's name lexicons carries names one particular thing in whatever case the
//!    document writes it, so it is read `PROPN` in a document written in lower case as
//!    well; where English's own vocabulary holds the form — a closed-class word, a
//!    common noun, a plural — that class is what the word is read as, and only a capital
//!    the sentence's own case distinction makes readable can speak for the name reading
//!    there. So the same word comes back `NOUN` in one document and `PROPN` in another,
//!    in both directions.
//! 2. A `KeyPhrase` is one noun phrase of the document, so its `EndOffset` is the end
//!    of that phrase's own last word. A document whose nominal material runs on and
//!    then STOPS — a long unpunctuated run followed by a predicate — reports a phrase
//!    that stops there too, not one reaching the document's length, and `Text` is
//!    exactly the characters the two offsets delimit.
//! 3. Every `TargetedSentimentMention` is a span of the submitted document: its offsets
//!    delimit exactly its own `Text`, its `Type` classifies THAT span, each occurrence
//!    the extractor finds is its own mention of the group, `GroupScore` is the
//!    grouping's own confidence (and a certainty for a group of one, which no link
//!    holds together), and the four `SentimentScore` members are ONE normalised
//!    distribution for that mention, concentrated on the sentiment reported with it and
//!    with no member a share handed out of another's value.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// An English single-document request carrying `text`.
fn document(text: &str) -> Value {
    json!({ "Text": text, "LanguageCode": "en" })
}

/// `(case, document, the (token, tag) readings the answer must carry)`.
type TagRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Rule 1. The rows differ along the CASE the document writes its words in (all lower
/// case, ordinary sentence case, all capitals, title case) and along what else holds
/// the form a name lexicon carries (nothing, English's closed-class vocabulary, a
/// common noun written as a plural). `paris` and `seattle` are cities and `john` a
/// given name this service's own name lexicons carry
/// (`crate::ops::detect_entities::names_an_entity`); `globex` is carried by no lexicon,
/// so nothing but a capital can speak for the name reading of it; `nice` is a city the
/// same lexicon carries AND an English adjective; `miles` is a city-less given name the
/// lexicon carries AND the plural of an English common noun.
///
/// The tags are the Universal Dependencies v2 classes the modelled
/// `PartOfSpeechTagType` values name
/// (`smithy_query(query="shape",shape="PartOfSpeechTagType",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`).
const TAG_ROWS: &[TagRow] = &[
    (
        "a name among lower-case words",
        "the report from globex arrived in paris yesterday",
        &[
            ("paris", "PROPN"),
            ("report", "NOUN"),
            ("globex", "NOUN"),
            ("arrived", "VERB"),
        ],
    ),
    (
        "the same document written in sentence case",
        "The report from Globex arrived in Paris yesterday.",
        &[
            ("Paris", "PROPN"),
            ("Globex", "PROPN"),
            ("report", "NOUN"),
            ("arrived", "VERB"),
        ],
    ),
    (
        "the same document set in capitals",
        "THE REPORT FROM GLOBEX ARRIVED IN PARIS.",
        &[
            ("PARIS", "PROPN"),
            ("REPORT", "NOUN"),
            ("GLOBEX", "NOUN"),
            ("ARRIVED", "VERB"),
        ],
    ),
    (
        "a given name and a city among lower-case words",
        "we met john in seattle last week",
        &[
            ("john", "PROPN"),
            ("seattle", "PROPN"),
            ("week", "NOUN"),
        ],
    ),
    (
        // The name lexicon carries `miles` as a given name, and English carries it as
        // the plural of a common noun: with no capital to speak for the name, the word
        // is the noun it is.
        "a plural common noun a name lexicon also carries",
        "three miles of river stone",
        &[("miles", "NOUN"), ("river", "NOUN"), ("stone", "NOUN")],
    ),
    (
        // The same words set in capitals: a line that capitalises every one of its words
        // draws no case distinction, so the capital speaks for the name reading no more
        // than the lower-case row's absence of one does, and the plural is still the noun
        // it is — while a form English's vocabulary does not hold stays the name it is.
        "a plural common noun and a city, both set in capitals",
        "THREE MILES OF RIVER STONE NEAR PARIS",
        &[("MILES", "NOUN"), ("STONE", "NOUN"), ("PARIS", "PROPN")],
    ),
    (
        // The name lexicon carries `nice` as a city, and English's closed-class
        // vocabulary claims it as an adjective, which is what it is read as.
        "a closed-class word a name lexicon also carries",
        "the office is nice and quiet",
        &[("nice", "ADJ"), ("office", "NOUN")],
    ),
    (
        // The other direction: a line that capitalises every word draws no case
        // distinction, so a common noun written with a capital is still a common noun.
        "a title-cased line",
        "The Quarterly Report Arrived Today",
        &[("Report", "NOUN"), ("Quarterly", "ADJ"), ("Arrived", "VERB")],
    ),
];

/// Every token of a `DetectSyntax` answer as `(Text, Tag)`, with each token's `Text`
/// checked against the characters its own offsets delimit.
fn tags_of(case: &str, text: &str, answer: &Value) -> Vec<(String, String)> {
    let characters: Vec<char> = text.chars().collect();
    let tokens = answer["SyntaxTokens"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a SyntaxTokens array, got {answer}"));
    let mut read = Vec::new();
    for token in tokens {
        let begin = token["BeginOffset"].as_u64().unwrap_or_default() as usize;
        let end = token["EndOffset"].as_u64().unwrap_or_default() as usize;
        assert!(
            begin < end && end <= characters.len(),
            "case {case:?}: expected a span inside the document, got {begin}..{end} for \
             {token}"
        );
        let slice: String = characters[begin..end].iter().collect();
        assert_eq!(
            token["Text"].as_str(),
            Some(slice.as_str()),
            "case {case:?}: a token's Text is the document between its own offsets \
             {begin}..{end}, got {token}"
        );
        read.push((
            slice,
            token["PartOfSpeech"]["Tag"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        ));
    }
    read
}

#[tokio::test]
async fn a_name_is_read_from_the_word_and_its_position_not_from_its_case() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in TAG_ROWS {
        let single = comprehend.ok("DetectSyntax", &document(text)).await;
        let read = tags_of(case, text, &single);
        for (word, tag) in *expected {
            let readings: Vec<&str> = read
                .iter()
                .filter(|(token, _)| token == word)
                .map(|(_, reading)| reading.as_str())
                .collect();
            assert!(
                !readings.is_empty(),
                "case {case:?}: expected a token {word:?} among {read:?}"
            );
            for reading in readings {
                assert_eq!(
                    reading, *tag,
                    "case {case:?}: expected {word:?} read {tag:?}, got {reading:?} in \
                     {read:?}"
                );
            }
        }
        // `PartOfSpeech.Score` is the share the readings a token leaves open hold, so it
        // is inside (0, 1]: full certainty only where nothing competes for the class.
        for token in single["SyntaxTokens"].as_array().cloned().unwrap_or_default() {
            let score = token["PartOfSpeech"]["Score"].as_f64().unwrap_or(f64::NAN);
            assert!(
                score > 0.0 && score <= 1.0,
                "case {case:?}: expected a Score inside (0, 1], got {score} in {token}"
            );
        }
    }

    // The same documents in ONE batch: batching changes how many documents a request
    // carries, never how one of them is read.
    let text_list: Vec<&str> = TAG_ROWS.iter().map(|(_, text, _)| *text).collect();
    let batched = comprehend
        .ok(
            "BatchDetectSyntax",
            &json!({ "TextList": text_list, "LanguageCode": "en" }),
        )
        .await;
    let results = batched["ResultList"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        results.len(),
        TAG_ROWS.len(),
        "case \"every row in one batch\": expected one result per document, got {batched}"
    );
    for ((case, text, expected), result) in TAG_ROWS.iter().zip(&results) {
        let read = tags_of(&format!("{case} / batched"), text, result);
        for (word, tag) in *expected {
            let readings: Vec<&str> = read
                .iter()
                .filter(|(token, _)| token == word)
                .map(|(_, reading)| reading.as_str())
                .collect();
            assert!(
                !readings.is_empty(),
                "case {case:?} / batched: expected a token {word:?} among {read:?}"
            );
            for reading in readings {
                assert_eq!(
                    reading, *tag,
                    "case {case:?} / batched: expected {word:?} read {tag:?}, got \
                     {reading:?} in {read:?}"
                );
            }
        }
    }
}

/// The nominal run of the long row, written with no punctuation and no determiner, so
/// nothing inside it bounds a phrase: the row that asks where a phrase of a document
/// whose material runs on ENDS.
///
/// Sized to the scale at which the question is asked of a real document — a few
/// thousand characters, just inside the per-document quota a real-time call carries
/// (`crate::state::REALTIME_TEXT_QUOTA_BYTES`), with room for the predicate the row
/// writes after it — so the rule is asserted over a run far longer than any phrase and
/// not only over a handful of words.
fn long_nominal_run() -> String {
    let mut run = String::from("quarry");
    while run.chars().count() < 4_800 {
        run.push_str(" river stone");
    }
    run
}

/// `(case, document, the phrases the extractor must report, in document order)`.
type PhraseRow = (String, String, Vec<String>);

/// Rule 2. The rows differ along what stands after the document's nominal material —
/// a predicate, nothing at all, a determiner opening the next phrase — and along the
/// LENGTH of that material, since the question the rule answers is where a phrase of a
/// document that writes nominals on without punctuation ends.
fn phrase_rows() -> Vec<PhraseRow> {
    let run = long_nominal_run();
    vec![
        (
            "a phrase followed by a predicate".to_string(),
            "The team reviewed the report quickly".to_string(),
            vec!["The team".to_string(), "the report".to_string()],
        ),
        (
            "an unpunctuated run followed by a predicate".to_string(),
            "river stone river stone river stone turns slowly".to_string(),
            vec!["river stone river stone river stone".to_string()],
        ),
        (
            "a long unpunctuated run followed by a predicate".to_string(),
            format!("{run} turns slowly"),
            vec![run.clone()],
        ),
        (
            // The run really is the document's whole material here, so the phrase ends
            // at the document's last word — which is the run's own last word, not a
            // length the extractor fell back on.
            "a document that ends in its nominal material".to_string(),
            run.clone(),
            vec![run.clone()],
        ),
        (
            "a determiner opening the phrase after the run".to_string(),
            "river stone the small mill race".to_string(),
            vec!["river stone".to_string(), "the small mill race".to_string()],
        ),
    ]
}

/// The `(Text, BeginOffset, EndOffset)` of every key phrase of one answer, in the order
/// the answer lists them, with each phrase's `Text` checked against the characters its
/// own offsets delimit.
fn phrases_of(case: &str, text: &str, answer: &Value) -> Vec<(String, usize, usize)> {
    let characters: Vec<char> = text.chars().collect();
    let listed = answer["KeyPhrases"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a KeyPhrases array, got {answer}"));
    let mut read = Vec::new();
    let mut previous_end = 0usize;
    for phrase in listed {
        let begin = phrase["BeginOffset"].as_u64().unwrap_or_default() as usize;
        let end = phrase["EndOffset"].as_u64().unwrap_or_default() as usize;
        assert!(
            begin < end && end <= characters.len(),
            "case {case:?}: expected 0 <= BeginOffset < EndOffset <= {}, got {begin}..{end}",
            characters.len()
        );
        assert!(
            begin >= previous_end,
            "case {case:?}: the phrases are in document order and do not overlap, got \
             {begin} after {previous_end}"
        );
        previous_end = end;
        let slice: String = characters[begin..end].iter().collect();
        assert_eq!(
            phrase["Text"].as_str(),
            Some(slice.as_str()),
            "case {case:?}: a phrase's Text is the document between its own offsets \
             {begin}..{end}, got {phrase}"
        );
        read.push((slice, begin, end));
    }
    read
}

#[tokio::test]
async fn a_key_phrase_ends_where_its_noun_phrase_ends() {
    let comprehend = Comprehend::new();
    let rows = phrase_rows();

    for (case, text, expected) in &rows {
        let single = comprehend.ok("DetectKeyPhrases", &document(text)).await;
        let read = phrases_of(case, text, &single);
        let texts: Vec<&str> = read.iter().map(|(phrase, _, _)| phrase.as_str()).collect();
        assert_eq!(
            texts, *expected,
            "case {case:?}: expected the phrases {expected:?}, got {read:?}"
        );
        // Where the document carries material past its last noun phrase, no phrase
        // reaches the document's length: a phrase ends at the end of the phrase, and
        // there is no fallback that stretches it to the text.
        let characters = text.chars().count();
        let ends_in_its_nominal_material = expected
            .last()
            .is_some_and(|phrase| text.ends_with(phrase.as_str()));
        if !ends_in_its_nominal_material {
            for (phrase, begin, end) in &read {
                assert!(
                    *end < characters,
                    "case {case:?}: the document carries {} characters past its last \
                     noun phrase, so no phrase ends at {characters}, got {phrase:?} at \
                     {begin}..{end}",
                    characters - end
                );
            }
        }
    }

    // And through the batch form of the operation, which analyses each document with
    // the same extractor.
    let text_list: Vec<&str> = rows.iter().map(|(_, text, _)| text.as_str()).collect();
    let batched = comprehend
        .ok(
            "BatchDetectKeyPhrases",
            &json!({ "TextList": text_list, "LanguageCode": "en" }),
        )
        .await;
    let results = batched["ResultList"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        results.len(),
        rows.len(),
        "case \"every row in one batch\": expected one result per document, got \
         {} result(s)",
        results.len()
    );
    for ((case, text, expected), result) in rows.iter().zip(&results) {
        let read = phrases_of(&format!("{case} / batched"), text, result);
        let texts: Vec<&str> = read.iter().map(|(phrase, _, _)| phrase.as_str()).collect();
        assert_eq!(
            texts, *expected,
            "case {case:?} / batched: expected the phrases {expected:?}, got {read:?}"
        );
    }
}

/// The values the modelled `TargetedSentimentEntityType` enum names
/// (`smithy_query(query="shape",shape="TargetedSentimentEntityType",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`).
const ENTITY_TYPES: &[&str] = &[
    "PERSON",
    "LOCATION",
    "ORGANIZATION",
    "FACILITY",
    "BRAND",
    "COMMERCIAL_ITEM",
    "MOVIE",
    "MUSIC",
    "BOOK",
    "SOFTWARE",
    "GAME",
    "PERSONAL_TITLE",
    "EVENT",
    "DATE",
    "QUANTITY",
    "ATTRIBUTE",
    "OTHER",
];

/// The four members of the modelled `SentimentScore` shape, and the `SentimentType`
/// value each of them is the confidence of.
const SENTIMENT_MEMBERS: &[(&str, &str)] = &[
    ("Positive", "POSITIVE"),
    ("Negative", "NEGATIVE"),
    ("Neutral", "NEUTRAL"),
    ("Mixed", "MIXED"),
];

/// `(case, document, the (mention text, Type) every group's mentions must carry, in
/// document order, and how many mentions each GROUP holds, in the order the answer lists
/// the entities)`.
type MentionRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [usize],
);

/// Rule 3. The rows differ along what kind of thing the document names (a person, a
/// company, a place, a thing no lexicon names), along how the document writes the
/// mention (a name, a common noun inside a noun phrase) and along how MANY times it
/// mentions one entity, which is what the "one mention per occurrence" half of the rule
/// generalises over.
const MENTION_ROWS: &[MentionRow] = &[
    (
        "a person, a company and a place in one clause",
        "Maria Reyes works at Initech in Boston.",
        &[
            ("Maria Reyes", "PERSON"),
            ("Initech", "ORGANIZATION"),
            ("Boston", "LOCATION"),
        ],
        // Three things, each named once.
        &[1, 1, 1],
    ),
    (
        "one entity the document mentions twice",
        "Example Corp shipped the parcel. Example Corp apologised.",
        &[
            ("Example Corp", "ORGANIZATION"),
            ("parcel", "OTHER"),
            ("Example Corp", "ORGANIZATION"),
        ],
        // The two occurrences of the name are two mentions of ONE entity, so the
        // document's two entities are a group of two and a group of one.
        &[2, 1],
    ),
];

/// How many mentions each entity of one answer holds, in the order the answer lists the
/// entities: the grouping itself, which is what tells one entity mentioned twice from two
/// entities mentioned once.
fn group_sizes(case: &str, answer: &Value) -> Vec<usize> {
    answer["Entities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {answer}"))
        .iter()
        .map(|entity| {
            entity["Mentions"]
                .as_array()
                .map_or(0, |mentions| mentions.len())
        })
        .collect()
}

/// Every mention of one answer, in document order, as `(Text, Type, GroupScore, the
/// mentions in its group, MentionSentiment)`, with each mention's `Text` checked against
/// the characters its own offsets delimit.
fn mentions_of(case: &str, text: &str, answer: &Value) -> Vec<(String, String, f64, usize, Value)> {
    let characters: Vec<char> = text.chars().collect();
    let entities = answer["Entities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {answer}"));
    let mut read = Vec::new();
    for entity in entities {
        let group = entity["Mentions"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a Mentions array, got {entity}"));
        let mut offsets: Vec<usize> = Vec::new();
        for mention in &group {
            let begin = mention["BeginOffset"].as_u64().unwrap_or_default() as usize;
            let end = mention["EndOffset"].as_u64().unwrap_or_default() as usize;
            assert!(
                begin < end && end <= characters.len(),
                "case {case:?}: expected a span inside the document, got {begin}..{end} \
                 for {mention}"
            );
            let slice: String = characters[begin..end].iter().collect();
            assert_eq!(
                mention["Text"].as_str(),
                Some(slice.as_str()),
                "case {case:?}: a mention's Text is the document between its own offsets \
                 {begin}..{end}, got {mention}"
            );
            // Each occurrence the extractor found is its own mention of the group: no
            // two mentions of one entity are the same span.
            assert!(
                !offsets.contains(&begin),
                "case {case:?}: every mention of a group is its own occurrence, got two \
                 at {begin} in {entity}"
            );
            offsets.push(begin);
            read.push((
                slice,
                mention["Type"].as_str().unwrap_or_default().to_string(),
                mention["GroupScore"].as_f64().unwrap_or(f64::NAN),
                group.len(),
                mention["MentionSentiment"].clone(),
            ));
        }
    }
    read
}

#[tokio::test]
async fn every_mention_is_the_span_the_extractor_found_in_the_document() {
    let comprehend = Comprehend::new();

    for (case, text, expected, groups) in MENTION_ROWS {
        let answer = comprehend
            .ok("DetectTargetedSentiment", &document(text))
            .await;
        let read = mentions_of(case, text, &answer);
        // The grouping: every occurrence of one entity is a mention of the SAME entity,
        // so a document that names one thing twice reports one group of two mentions
        // rather than two groups of one.
        let sizes = group_sizes(case, &answer);
        assert_eq!(
            sizes, *groups,
            "case {case:?}: expected the entities to hold {groups:?} mention(s), got \
             {sizes:?} in {answer}"
        );
        let named: Vec<(&str, &str)> = read
            .iter()
            .map(|(mention, entity_type, ..)| (mention.as_str(), entity_type.as_str()))
            .collect();
        let mut sorted = named.clone();
        sorted.sort_unstable();
        let mut wanted: Vec<(&str, &str)> = expected.to_vec();
        wanted.sort_unstable();
        assert_eq!(
            sorted, wanted,
            "case {case:?}: expected one mention per occurrence, each typed from its own \
             span, got {named:?}"
        );

        for (mention, entity_type, group_score, group_size, sentiment) in &read {
            assert!(
                ENTITY_TYPES.contains(&entity_type.as_str()),
                "case {case:?}: {mention:?} is typed {entity_type:?}, which the modelled \
                 TargetedSentimentEntityType does not name"
            );
            // GroupScore is the confidence that every mention of the group names one
            // entity: a group ONE mention holds is held together by no link at all, so
            // there is nothing to doubt about it.
            if *group_size == 1 {
                assert_eq!(
                    *group_score, 1.0,
                    "case {case:?}: {mention:?} is the whole of its group, so expected a \
                     GroupScore of 1, got {group_score}"
                );
            } else {
                assert!(
                    *group_score > 0.0 && *group_score <= 1.0,
                    "case {case:?}: expected {mention:?} in a group of {group_size} to \
                     carry a GroupScore in (0, 1], got {group_score}"
                );
            }

            let reported = sentiment["Sentiment"].as_str().unwrap_or_default();
            let scores = &sentiment["SentimentScore"];
            let members: Vec<(&str, &str, f64)> = SENTIMENT_MEMBERS
                .iter()
                .map(|(member, value)| {
                    let read = scores[*member].as_f64().unwrap_or_else(|| {
                        panic!("case {case:?}: expected SentimentScore.{member}, got {scores}")
                    });
                    (*member, *value, read)
                })
                .collect();
            let total: f64 = members.iter().map(|(_, _, read)| read).sum();
            assert!(
                (total - 1.0).abs() < 1e-5,
                "case {case:?}: the four members are ONE distribution for {mention:?}, so \
                 they sum to 1, got {total} from {scores}"
            );
            let highest = members
                .iter()
                .max_by(|left, right| left.2.total_cmp(&right.2))
                .map(|(_, value, _)| *value)
                .unwrap_or_default();
            assert_eq!(
                highest, reported,
                "case {case:?}: the distribution of {mention:?} is concentrated on the \
                 sentiment reported with it, got {scores} for {reported:?}"
            );
            // No member of the distribution is HALF of another member's: each one is the
            // confidence of its own reading of this mention, read from the words bearing
            // on it, rather than a share of one value handed out across the members.
            for (member, _, read) in &members {
                for (other, _, value) in &members {
                    if member == other || *value == 0.0 || *read == 0.0 {
                        continue;
                    }
                    let half = value / 2.0;
                    assert!(
                        (read - half).abs() > half * 1e-6,
                        "case {case:?}: {mention:?} reports {member} as {read}, which is \
                         half of {other}'s own value {value}, in {scores}"
                    );
                }
            }
        }
    }
}
