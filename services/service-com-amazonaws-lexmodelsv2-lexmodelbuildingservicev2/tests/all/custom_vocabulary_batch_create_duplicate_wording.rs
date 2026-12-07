// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the sentence `BatchCreateCustomVocabularyItem` states for an
//! entry whose phrase another entry of the SAME request also carries.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing and the partial-outcome response envelope are
//! exercised exactly as a client sees them. The harness is the bot lifecycle suite's, reused
//! rather than copied.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one case: a batch create
//! is a partial outcome (HTTP 200 with `resources` and `errors`), so a phrase MORE THAN ONE
//! entry of the request carries is created for none of those entries and reported ONCE under
//! `errors` with the modelled `DUPLICATE_INPUT` and the sentence
//! `Failed to create resource with phrase: <entry> because it is a duplicate input.`, whose
//! only variable part is the entry the request carried — the JSON document naming the phrase,
//! a create entry carrying no `itemId`. The sibling condition of the same operation, a phrase
//! the vocabulary already holds, states the same sentence with its own trailing clause, so the
//! two differ in that clause alone; the model carries no message text for
//! `FailedCustomVocabularyItem.errorMessage`
//! (`smithy_query(query="shape",shape="FailedCustomVocabularyItem")`), so the wording is
//! recorded behaviour.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, create_body, create_bot, emulator, member, text};
use crate::bot_locale::{locale_body, locales_uri};

/// The locale every vocabulary of this suite belongs to.
const LOCALE: &str = "en_US";

/// The subject every sentence a batch create states for a refused entry opens with.
const SUBJECT: &str = "Failed to create resource with phrase: ";

/// The clause an entry whose phrase the request itself carries more than once is refused with.
const DUPLICATE_CLAUSE: &str = "because it is a duplicate input.";

/// The clause an entry whose phrase the vocabulary already holds is refused with.
const ALREADY_EXISTS_CLAUSE: &str = "because it already exists.";

/// `BatchCreateCustomVocabularyItem`'s URI: `PUT /bots/{botId}/botversions/{botVersion}
/// /botlocales/{localeId}/customvocabulary/DEFAULT/batchcreate`.
fn batch_create_uri(bot_id: &str, bot_version: &str, locale_id: &str) -> String {
    format!(
        "/bots/{bot_id}/botversions/{bot_version}/botlocales/{locale_id}\
         /customvocabulary/DEFAULT/batchcreate"
    )
}

/// `BatchUpdateCustomVocabularyItem`'s URI, which one case reads the sibling batch's own
/// sentence off.
fn batch_update_uri(bot_id: &str, bot_version: &str, locale_id: &str) -> String {
    format!(
        "/bots/{bot_id}/botversions/{bot_version}/botlocales/{locale_id}\
         /customvocabulary/DEFAULT/batchupdate"
    )
}

/// How this service names a create entry in an error: the JSON document stating its phrase,
/// built here from the phrase rather than read off the response.
fn entry_id(phrase: &str) -> String {
    serde_json::to_string(&json!({ "phrase": phrase })).expect("the entry id is a JSON document")
}

/// The sentence this operation states for one entry it could not apply.
fn refusal_message(phrase: &str, clause: &str) -> String {
    format!("{SUBJECT}{} {clause}", entry_id(phrase))
}

/// What one entry of `errors` carries: the entry it names, the modelled `ErrorCode` and the
/// sentence stating why.
fn refusal_of(entry: &Value) -> (String, String, String) {
    (
        text(entry, "itemId"),
        text(entry, "errorCode"),
        text(entry, "errorMessage"),
    )
}

/// Call `BatchCreateCustomVocabularyItem` with one entry per phrase of `phrases`.
async fn batch_create(
    router: &MultiServiceRouter,
    bot_id: &str,
    phrases: &[String],
) -> (u16, Value) {
    let entries: Vec<Value> = phrases
        .iter()
        .map(|phrase| json!({ "phrase": phrase }))
        .collect();
    call(
        router,
        "PUT",
        &batch_create_uri(bot_id, "DRAFT", LOCALE),
        Some(json!({ "customVocabularyItemList": entries })),
    )
    .await
}

/// Create a bot with one DRAFT locale for its vocabulary to belong to.
async fn bot_with_locale(router: &MultiServiceRouter, name: &str) -> String {
    let bot_id = create_bot(router, &create_body(name, 300, json!({}))).await;
    let (status, created) = call(
        router,
        "PUT",
        &locales_uri(&bot_id, "DRAFT"),
        Some(locale_body(LOCALE, 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected the locale the vocabulary belongs to to be created, got {status} {created:?}"
    );
    bot_id
}

/// The list the response reports under `name`.
fn list_of(case: &str, answer: &Value, name: &str) -> Vec<Value> {
    let list = member(answer, name);
    list.as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} list, got {answer:?}"))
        .clone()
}

/// One row of the table: the form of the phrase the request repeats and how many entries of
/// the request carry it.
struct Row {
    case: &'static str,
    /// The phrase more than one entry of the request carries.
    repeated: &'static str,
    /// How many entries carry it.
    carried: usize,
}

/// A phrase more than one entry of one batch create carries is refused with AWS's duplicate
/// clause, whatever the phrase looks like and however many entries carry it.
///
/// RULE: a batch create reports a phrase MORE THAN ONE entry of the same request carries once
/// under `errors` with the modelled `DUPLICATE_INPUT` and the sentence `Failed to create
/// resource with phrase: <entry> because it is a duplicate input.`, the entry being the JSON
/// document naming the phrase; the sibling refusal for a phrase the vocabulary already holds
/// states the same subject and entry with the clause `because it already exists.`, so the two
/// differ in their trailing clause alone.
///
/// The rows differ along what the rule generalises over: the form of the repeated phrase
/// (plain, spaced and punctuated, holding the characters a JSON document escapes, non-ASCII,
/// a single character, long) and how many entries carry it.
#[tokio::test]
async fn a_repeated_phrase_is_refused_with_the_duplicate_input_sentence() {
    let router = emulator();
    let bot_id = bot_with_locale(&router, "VocabularyDuplicateWordingBot").await;

    let rows = [
        Row {
            case: "a plain phrase carried twice",
            repeated: "quillborne",
            carried: 2,
        },
        Row {
            case: "a phrase holding spaces and punctuation, carried twice",
            repeated: "the west wing, upper floor",
            carried: 2,
        },
        Row {
            case: "a phrase holding the characters a JSON document escapes",
            repeated: "the \"best\" quill\\borne",
            carried: 3,
        },
        Row {
            case: "a non-ASCII phrase carried twice",
            repeated: "café brûlé",
            carried: 2,
        },
        Row {
            case: "a one-character phrase carried four times",
            repeated: "q",
            carried: 4,
        },
        Row {
            case: "a long phrase carried twice",
            repeated: "quillborne marrowfield hollowmere by the long water",
            carried: 2,
        },
    ];

    for (at, row) in rows.iter().enumerate() {
        let Row {
            case,
            repeated,
            carried,
        } = row;
        // One phrase the vocabulary already holds before the batch under test runs, so the
        // sibling clause is read off the same response.
        let held = format!("phrase already held {at}");
        let (status, seeded) = batch_create(&router, &bot_id, ::std::slice::from_ref(&held)).await;
        assert_eq!(
            (status, list_of(case, &seeded, "resources").len()),
            (200, 1),
            "case {case:?}: seeding the phrase the vocabulary holds must create it, got \
             {status} {seeded:?}"
        );

        // One free phrase, the held one, and the row's phrase carried by `carried` entries.
        let fresh = format!("phrase created by the batch {at}");
        let mut phrases = vec![fresh.clone(), held.clone()];
        phrases.extend(::std::iter::repeat_n((*repeated).to_string(), *carried));
        let (status, answer) = batch_create(&router, &bot_id, &phrases).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a batch create is a partial outcome, so it must answer 200, got \
             {status} {answer:?}"
        );

        let created: Vec<String> = list_of(case, &answer, "resources")
            .iter()
            .map(|item| text(item, "phrase"))
            .collect();
        assert_eq!(
            created,
            vec![fresh.clone()],
            "case {case:?}: only the free phrase must be created, got {answer:?}"
        );

        let served: Vec<(String, String, String)> = list_of(case, &answer, "errors")
            .iter()
            .map(refusal_of)
            .collect();
        let wanted = vec![
            (
                entry_id(&held),
                state::ERROR_CODE_RESOURCE_ALREADY_EXISTS.to_string(),
                refusal_message(&held, ALREADY_EXISTS_CLAUSE),
            ),
            (
                entry_id(repeated),
                state::ERROR_CODE_DUPLICATE_INPUT.to_string(),
                refusal_message(repeated, DUPLICATE_CLAUSE),
            ),
        ];
        assert_eq!(
            served, wanted,
            "case {case:?}: the repeated phrase must be refused once with the duplicate-input \
             sentence, got {served:?}"
        );

        // The two refusals of this one response differ in their trailing clause alone.
        let duplicate = refusal_message(repeated, DUPLICATE_CLAUSE);
        let exists = refusal_message(repeated, ALREADY_EXISTS_CLAUSE);
        let shared = format!("{SUBJECT}{} ", entry_id(repeated));
        assert!(
            duplicate.strip_prefix(&shared) == Some(DUPLICATE_CLAUSE)
                && exists.strip_prefix(&shared) == Some(ALREADY_EXISTS_CLAUSE),
            "case {case:?}: the two refusals must differ in their trailing clause alone, got \
             {duplicate:?} and {exists:?}"
        );
    }
}

/// The clause a batch CREATE states for a repeated entry is its own: the sibling batch UPDATE
/// words the same modelled code differently.
///
/// RULE: each batch over the items of a locale's custom vocabulary states its own sentence for
/// an entry it could not apply — the verb and what names the entry, then the clause stating
/// why — so the clause one batch gives the modelled `DUPLICATE_INPUT` is not read off another.
#[tokio::test]
async fn the_create_duplicate_clause_is_not_the_update_batch_s_clause() {
    let router = emulator();
    let bot_id = bot_with_locale(&router, "VocabularyClauseBot").await;

    // One item to name twice in a batch update, created through the batch under test above so
    // the id is the one this control plane minted.
    let (status, created) = batch_create(&router, &bot_id, &["hollowmere".to_string()]).await;
    let resources = list_of("seed", &created, "resources");
    assert_eq!(
        (status, resources.len()),
        (200, 1),
        "expected the item the update batch names to be created, got {status} {created:?}"
    );
    let item_id = text(&resources[0], "itemId");

    let (status, answer) = call(
        &router,
        "PUT",
        &batch_update_uri(&bot_id, "DRAFT", LOCALE),
        Some(json!({
            "customVocabularyItemList": [
                { "itemId": item_id, "phrase": "hollowmere", "weight": 1 },
                { "itemId": item_id, "phrase": "hollowmere", "weight": 2 },
            ]
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "a batch update is a partial outcome, so it must answer 200, got {status} {answer:?}"
    );
    let refused = list_of("the update batch", &answer, "errors");
    let served: Vec<(String, String, String)> = refused.iter().map(refusal_of).collect();
    assert_eq!(
        served.len(),
        1,
        "the id both entries name must be refused once, got {served:?}"
    );
    let (named, code, message) = &served[0];
    assert_eq!(
        (named.as_str(), code.as_str()),
        (item_id.as_str(), state::ERROR_CODE_DUPLICATE_INPUT),
        "the update batch must refuse the repeated id under the modelled code, got {served:?}"
    );
    assert!(
        message.starts_with("Failed to update resource with id: ")
            && !message.ends_with(DUPLICATE_CLAUSE),
        "the update batch must state its own sentence, not the create batch's clause, got \
         {message:?}"
    );
}
