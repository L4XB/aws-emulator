// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what the PER-ITEM projections of this service's listings
//! report, for the three records a listing reads back that the control plane writes itself.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The harness, the bot, locale, intent, slot and
//! test-set-import helpers are the other suites', reused rather than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * the intent Amazon Lex adds to a locale as it creates it carries the identifier and the
//!   description the SERVICE states for it, in every locale of every bot and every version,
//!   so a client addresses it by that id without searching the listing first — while an
//!   intent a caller authors carries a minted id of its own;
//! * `SlotSummary.lastUpdatedDateTime` is the instant of the slot's last UPDATE, so a slot
//!   that has only been created reports none and one that has been updated reports it;
//! * a value read out of a caller's test set file is reported only where it satisfies what
//!   the member is modelled to carry, so a conversation column holding something the
//!   modelled `TestSetConversationId` cannot carry leaves the turn in no conversation — and
//!   with no position inside one — while a value it can carry is reported with the turn's
//!   number in that conversation; the expected intent of a user turn reports its slot values
//!   as a map, empty where the row names none.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, member, seconds, text};
use crate::bot_locale::{locale_body, locales_uri};
use crate::intents_and_builds::{create_intent, intent_body, intent_uri, intents_uri};
use crate::slot_type::host_locale;
use crate::slots::{slot_body, slot_uri, slots_uri};
use crate::test_set_import_plane::{
    issued_import_id, listed_records, settled_import, staged, start_import, test_set_import,
};

/// The `intentSummaries` `ListIntents` serves for one locale of one bot version.
async fn listed_intents(
    router: &MultiServiceRouter,
    case: &str,
    bot_id: &str,
    bot_version: &str,
    locale_id: &str,
) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "POST",
        &intents_uri(bot_id, bot_version, locale_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListIntents to answer 200, got {status} {listed:?}"
    );
    member(&listed, "intentSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Add one locale to the `DRAFT` version of a bot that already holds one.
async fn add_locale(router: &MultiServiceRouter, bot_id: &str, locale_id: &str) {
    let (status, created) = call(
        router,
        "PUT",
        &locales_uri(bot_id, state::DRAFT_BOT_VERSION),
        Some(locale_body(locale_id, 0.4, json!({}))),
    )
    .await;
    assert_eq!(
        status, 202,
        "locale {locale_id}: expected CreateBotLocale to answer 202, got {status} {created:?}"
    );
}

#[tokio::test]
async fn every_locale_reports_its_fallback_intent_under_the_identifier_the_service_reserves() {
    let router = emulator();

    // Rows differ in WHICH locale the fallback intent is read out of: one locale of one bot,
    // a second locale of the same bot, a locale of another bot, and the copy a numbered
    // version holds — so the reserved id names one intent per locale rather than one per
    // store.
    let first_bot = host_locale(&router, "FallbackIntentBot", "en_US").await;
    add_locale(&router, &first_bot, "de_DE").await;
    let second_bot = host_locale(&router, "OtherFallbackIntentBot", "en_US").await;

    // An intent a caller authors in one of those locales, which must NOT be handed the
    // reserved id.
    let authored = create_intent(
        &router,
        &first_bot,
        "en_US",
        &intent_body("OrderPizza", json!({ "description": "order a pizza" })),
    )
    .await;
    assert_ne!(
        authored,
        state::FALLBACK_INTENT_ID,
        "an authored intent must be minted an id of its own, got {authored}"
    );

    let (status, created) = call(
        &router,
        "PUT",
        &format!("/bots/{first_bot}/botversions"),
        Some(json!({
            "botVersionLocaleSpecification": {
                "en_US": { "sourceBotVersion": state::DRAFT_BOT_VERSION },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected CreateBotVersion to answer 202, got {status} {created:?}"
    );
    let numbered = text(&created, "botVersion");

    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the locale the bot was created with",
            first_bot.as_str(),
            state::DRAFT_BOT_VERSION,
            "en_US",
        ),
        (
            "a second locale of the same bot version",
            first_bot.as_str(),
            state::DRAFT_BOT_VERSION,
            "de_DE",
        ),
        (
            "the same locale id of another bot",
            second_bot.as_str(),
            state::DRAFT_BOT_VERSION,
            "en_US",
        ),
        (
            "the copy a numbered version snapshotted",
            first_bot.as_str(),
            numbered.as_str(),
            "en_US",
        ),
    ];

    for (case, bot_id, bot_version, locale_id) in rows {
        let summaries = listed_intents(&router, case, bot_id, bot_version, locale_id).await;
        let fallback = summaries
            .iter()
            .find(|entry| text(entry, "intentName") == state::FALLBACK_INTENT_NAME)
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            (
                text(&fallback, "intentId"),
                text(&fallback, "description"),
                text(&fallback, "parentIntentSignature"),
            ),
            (
                state::FALLBACK_INTENT_ID.to_string(),
                state::FALLBACK_INTENT_DESCRIPTION.to_string(),
                state::FALLBACK_INTENT_SIGNATURE.to_string(),
            ),
            "case {case:?}: the fallback intent must carry the identifier and description \
             the service states for it, got {summaries:?}"
        );

        // The reserved id is what a client addresses that intent by, and it resolves to the
        // fallback intent OF THAT LOCALE rather than to another locale's copy of it.
        let (status, described) = call(
            &router,
            "GET",
            &intent_uri(bot_id, bot_version, locale_id, state::FALLBACK_INTENT_ID),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeIntent must resolve the reserved id, got {status} \
             {described:?}"
        );
        assert_eq!(
            (
                text(&described, "intentName"),
                text(&described, "description"),
                text(&described, "botId"),
                text(&described, "botVersion"),
                text(&described, "localeId"),
            ),
            (
                state::FALLBACK_INTENT_NAME.to_string(),
                state::FALLBACK_INTENT_DESCRIPTION.to_string(),
                bot_id.to_string(),
                bot_version.to_string(),
                locale_id.to_string(),
            ),
            "case {case:?}: the reserved id must name the fallback intent of that locale, \
             got {described:?}"
        );
    }

    // And an intent of another locale is still reachable only under its own locale: the
    // authored intent of `en_US` is not an intent of `de_DE`.
    let (status, described) = call(
        &router,
        "GET",
        &intent_uri(&first_bot, state::DRAFT_BOT_VERSION, "de_DE", &authored),
        None,
    )
    .await;
    assert_eq!(
        status, 404,
        "an intent of another locale must not resolve, got {status} {described:?}"
    );
}

#[tokio::test]
async fn a_slot_summary_reports_the_instant_its_definition_was_last_written() {
    let router = emulator();
    let bot_id = host_locale(&router, "SlotUpdateInstantBot", "en_US").await;
    let intent_id = create_intent(
        &router,
        &bot_id,
        "en_US",
        &intent_body(
            "OrderPizza",
            json!({ "sampleUtterances": [{ "utterance": "I want to order a pizza" }] }),
        ),
    )
    .await;

    // Rows differ in the slot's own definition AND in whether it has been updated since it
    // was created: the member is about the UPDATE, so it is the update that decides, not
    // what the slot carries.
    let rows: Vec<(&str, Value, bool)> = vec![
        ("only the required members, never updated", json!({}), false),
        (
            "a description, never updated",
            json!({ "description": "the size of the pizza" }),
            false,
        ),
        ("only the required members, updated once", json!({}), true),
        (
            "a built-in slot type and an obfuscation setting, updated once",
            json!({
                "slotTypeId": "AMAZON.Number",
                "obfuscationSetting": { "obfuscationSettingType": "DefaultObfuscation" },
            }),
            true,
        ),
    ];

    for (index, (case, extra, updated)) in rows.into_iter().enumerate() {
        let name = format!("PizzaSlot{index}");
        let (status, created) = call(
            &router,
            "PUT",
            &slots_uri(&bot_id, state::DRAFT_BOT_VERSION, "en_US", &intent_id),
            Some(slot_body(&name, extra)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSlot to answer 200, got {status} {created:?}"
        );
        let slot_id = text(&created, "slotId");
        let created_at = seconds(&created, "creationDateTime");

        if updated {
            let (status, replaced) = call(
                &router,
                "PUT",
                &slot_uri(&bot_id, state::DRAFT_BOT_VERSION, "en_US", &intent_id, &slot_id),
                Some(slot_body(&name, json!({ "description": "updated" }))),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateSlot to answer 200, got {status} {replaced:?}"
            );
        }

        let (status, listed) = call(
            &router,
            "POST",
            &slots_uri(&bot_id, state::DRAFT_BOT_VERSION, "en_US", &intent_id),
            Some(json!({
                "filters": [{ "name": "SlotName", "operator": "EQ", "values": [name.clone()] }],
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSlots to answer 200, got {status} {listed:?}"
        );
        let summary = member(&listed, "slotSummaries")
            .as_array()
            .and_then(|entries| entries.first().cloned())
            .unwrap_or(Value::Null);
        assert_eq!(
            text(&summary, "slotId"),
            slot_id,
            "case {case:?}: the listing must report the slot that was created, got {listed:?}"
        );

        let reported = member(&summary, "lastUpdatedDateTime");
        let at = reported.as_f64();
        if updated {
            assert!(
                at.is_some_and(|at| at >= created_at),
                "case {case:?}: an updated slot must report the instant it was updated at, \
                 got {summary:?}"
            );
        } else {
            // A created slot reports the instant its definition was written, which is the
            // instant it was created at — the same member every other resource of this
            // service reports from its create onwards.
            assert!(
                at.is_some_and(|at| (at - created_at).abs() < f64::EPSILON),
                "case {case:?}: a created slot reports the instant it was written at \
                 ({created_at}), got {summary:?}"
            );
        }

        // What the listing says about the slot is what a read of the slot itself says.
        let (status, described) = call(
            &router,
            "GET",
            &slot_uri(&bot_id, state::DRAFT_BOT_VERSION, "en_US", &intent_id, &slot_id),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeSlot to answer 200, got {status} {described:?}"
        );
        assert_eq!(
            member(&described, "lastUpdatedDateTime"),
            reported,
            "case {case:?}: the listing and the read must report the same update instant, \
             got {described:?}"
        );
    }
}

/// One row of the test-set table: the conversation column's cell, and whether the modelled
/// `TestSetConversationId` can carry it.
struct ConversationCell {
    case: &'static str,
    cell: String,
    carried: bool,
}

/// The longest `conversationId` the model admits (length 1..50,
/// `smithy_query(query="shape",shape="TestSetConversationId")`).
const MAX_CONVERSATION_ID_LEN: usize = 50;

/// The cells the import table runs over.
///
/// The accepted ones are drawn from what the modelled `TestSetConversationId` admits
/// (length 1..50, pattern `^([0-9a-zA-Z][_-]?)+$`,
/// `smithy_query(query="shape",shape="TestSetConversationId")`) — each published bound of
/// that length among them — and the refused ones from just outside it: a placeholder
/// carrying a character the pattern does not admit, one opening with a separator, one
/// carrying two separators in a row, and one a character past the published maximum length.
fn conversation_cells() -> Vec<ConversationCell> {
    let at_maximum = format!("c{}", "0".repeat(MAX_CONVERSATION_ID_LEN - 1));
    let past_maximum = format!("c{}", "0".repeat(MAX_CONVERSATION_ID_LEN));
    vec![
        ConversationCell {
            case: "a placeholder carrying a character the pattern does not admit",
            cell: "N/A".to_string(),
            carried: false,
        },
        ConversationCell {
            case: "a placeholder that opens with a separator",
            cell: "-none".to_string(),
            carried: false,
        },
        ConversationCell {
            case: "a value carrying two separators in a row",
            cell: "c--1".to_string(),
            carried: false,
        },
        ConversationCell {
            case: "a value one character past the published maximum length",
            cell: past_maximum,
            carried: false,
        },
        ConversationCell {
            case: "a value at the published minimum length",
            cell: "c".to_string(),
            carried: true,
        },
        ConversationCell {
            case: "a value carrying both separators the pattern admits",
            cell: "sim2real-live_1".to_string(),
            carried: true,
        },
        ConversationCell {
            case: "a value at the published maximum length",
            cell: at_maximum,
            carried: true,
        },
    ]
}

#[tokio::test]
async fn a_test_set_record_carries_a_conversation_only_where_the_file_states_one() {
    let router = emulator();

    for (index, row) in conversation_cells().into_iter().enumerate() {
        let case = row.case;
        let csv = format!(
            "Line #,Conversation #,Source,Input,Expected Output Intent\n\
             1,{cell},User,reserve a court for saturday morning,ReserveCourt\n\
             2,{cell},User,what time does the club open,OpeningHours\n",
            cell = row.cell
        );
        let key = format!("input/conversation-{index}.csv");
        staged(&router, &key, &csv).await;
        let import_id = issued_import_id(&router, case).await;
        let name = format!("ConversationCellSet{index}");
        let (status, started) = start_import(
            &router,
            &import_id,
            test_set_import(&name, "Text", &key),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected StartImport to answer 202, got {status} {started:?}"
        );
        let described = settled_import(&router, case, &import_id).await;
        assert_eq!(
            text(&described, "importStatus"),
            state::IMPORT_STATUS_COMPLETED,
            "case {case:?}: the import must complete, got {described:?}"
        );
        let test_set_id = text(&described, "importedResourceId");

        let records = listed_records(&router, case, &test_set_id, None).await;
        assert_eq!(
            records.len(),
            2,
            "case {case:?}: expected one record per row of the file, got {records:?}"
        );
        for (position, record) in records.iter().enumerate() {
            assert_eq!(
                member(record, "recordNumber"),
                json!(position + 1),
                "case {case:?}: record {position} must carry its position in the file, got \
                 {record:?}"
            );
            let expected_conversation = row.carried.then_some(row.cell.as_str());
            assert_eq!(
                record.get("conversationId").and_then(Value::as_str),
                expected_conversation,
                "case {case:?}: record {position} must carry a conversation only where the \
                 file states one the member can carry, got {record:?}"
            );
            // The turn number is the turn's position INSIDE its conversation, so a turn in
            // no conversation has none at all.
            let expected_turn = row.carried.then_some(i64::try_from(position).unwrap_or(0));
            assert_eq!(
                record.get("turnNumber").and_then(Value::as_i64),
                expected_turn,
                "case {case:?}: record {position} must be numbered inside its conversation \
                 only where it belongs to one, got {record:?}"
            );

            // Every row of this file is a user turn, and its expected intent reports the
            // slot values it expects as a MAP — empty, since no column of the file names a
            // slot.
            let user = member(&member(record, "turnSpecification"), "userTurn");
            let intent = member(&member(&user, "expected"), "intent");
            assert_eq!(
                member(&intent, "slots"),
                json!({}),
                "case {case:?}: record {position} must report the expected slot values as a \
                 map, got {record:?}"
            );
        }
    }
}
