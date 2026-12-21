// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListBuiltInSlotTypes`.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The harness is the other suites', reused rather
//! than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * the listing of a locale holds exactly the built-in slot types Amazon Lex publishes for
//!   that locale, each reported under the signature it is published as, and the response
//!   names the locale it listed;
//! * the listing is ordered by signature in the direction the request sorts in, bounded by
//!   the modelled page size, and `nextToken` resumes the same total order;
//! * a locale, sort attribute, sort order or token this operation does not accept is refused
//!   with the modelled `ValidationException`.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, text};

/// `ListBuiltInSlotTypes` is a POST on the locale's built-in slot types; `body` carries the
/// sort and paging members.
async fn list(router: &MultiServiceRouter, locale_id: &str, body: Value) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/builtins/locales/{locale_id}/slottypes"),
        Some(body),
    )
    .await
}

/// The signatures of a listing, in the order the response put them.
fn listed_signatures(response: &Value) -> Vec<String> {
    member(response, "builtInSlotTypeSummaries")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| text(entry, "slotTypeSignature"))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: the built-ins of a locale are the ones Amazon Lex publishes for that locale, so a
/// signature published for one locale alone is in that locale's listing and in no other's.
#[tokio::test]
async fn a_locale_lists_the_built_ins_published_for_it() {
    let router = emulator();

    // Rows differ in the LOCALE asked for: the first supported one, the last, the one a
    // locale-bound signature is published for, another locale of the same language, and a
    // locale of another script.
    let locales = ["ar_AE", "en_GB", "en_US", "ja_JP", "zh_CN"];

    for locale_id in locales {
        let (status, body) = list(&router, locale_id, json!({})).await;
        assert_eq!(
            status, 200,
            "case {locale_id:?}: expected 200, got {status} {body}"
        );
        assert_eq!(
            text(&body, "localeId"),
            locale_id,
            "case {locale_id:?}: expected the listed locale reported back, got {body}"
        );

        let expected: Vec<String> = state::built_in_slot_types_in_locale(locale_id)
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            listed_signatures(&body),
            expected,
            "case {locale_id:?}: expected the built-ins published for the locale, got {body}"
        );

        // Every published signature is reported, and nothing else is: a signature bound to
        // another locale is absent from this one.
        for (signature, published_for) in state::LOCALE_BOUND_BUILT_IN_SLOT_TYPES {
            let listed = listed_signatures(&body).contains(&(*signature).to_string());
            assert_eq!(
                listed,
                *published_for == locale_id,
                "case {locale_id:?}: expected {signature} listed={}, got {listed}",
                *published_for == locale_id
            );
        }
    }
}

/// RULE: the listing is ordered by signature in the direction the request asks for, and a
/// request that asks for no order is served the ascending one.
#[tokio::test]
async fn the_listing_is_ordered_by_signature() {
    let router = emulator();
    let locale_id = "en_US";
    let ascending: Vec<String> = state::built_in_slot_types_in_locale(locale_id)
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut descending = ascending.clone();
    descending.reverse();

    // (case, the sortBy member, the order expected)
    let rows: [(&str, Value, &Vec<String>); 3] = [
        ("no sort member at all", json!({}), &ascending),
        (
            "ascending by signature",
            json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Ascending" } }),
            &ascending,
        ),
        (
            "descending by signature",
            json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Descending" } }),
            &descending,
        ),
    ];

    for (case, body, expected) in rows {
        let (status, response) = list(&router, locale_id, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {response}"
        );
        assert_eq!(
            &listed_signatures(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {response}"
        );
    }
}

/// RULE: a page holds no more than the modelled page size, and a `nextToken` resumes the
/// same total order at the entry it names, in whichever direction that order runs.
#[tokio::test]
async fn a_page_is_bounded_and_a_token_resumes_the_order() {
    let router = emulator();
    let locale_id = "en_GB";
    let ascending: Vec<String> = state::built_in_slot_types_in_locale(locale_id)
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut descending = ascending.clone();
    descending.reverse();

    // The modelled `BuiltInsMaxResults` admits the one page size, which is also the page a
    // request asking for none is served.
    let page_size = i64::try_from(state::BUILT_INS_PAGE_SIZE).expect("the page size is small");
    let (status, response) = list(
        &router,
        locale_id,
        json!({ "maxResults": page_size }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the modelled page size\": expected 200, got {status} {response}"
    );
    let page = listed_signatures(&response);
    assert!(
        page.len() <= state::BUILT_INS_PAGE_SIZE,
        "case \"the modelled page size\": expected at most {} entries, got {}",
        state::BUILT_INS_PAGE_SIZE,
        page.len()
    );
    assert_eq!(
        member(&response, "nextToken"),
        Value::Null,
        "case \"the modelled page size\": a page holding every entry carries no token, got \
         {response}"
    );

    // Rows differ in the direction the order runs in and in how far into it the token
    // resumes: the first entry, one in the middle and the last.
    let rows: [(&str, Value, &Vec<String>, usize); 4] = [
        ("ascending from the first entry", json!({}), &ascending, 0),
        ("ascending from the middle", json!({}), &ascending, ascending.len() / 2),
        (
            "ascending from the last entry",
            json!({}),
            &ascending,
            ascending.len() - 1,
        ),
        (
            "descending from the middle",
            json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Descending" } }),
            &descending,
            descending.len() / 2,
        ),
    ];

    for (case, sort, order, resume_at) in rows {
        let mut body = sort;
        let object = body.as_object_mut().expect("the body is a JSON object");
        object.insert(
            "nextToken".to_string(),
            json!(state::encode_page_token(&order[resume_at])),
        );

        let (status, response) = list(&router, locale_id, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {response}"
        );
        assert_eq!(
            listed_signatures(&response),
            order[resume_at..].to_vec(),
            "case {case:?}: expected the order resumed at {:?}, got {response}",
            order[resume_at]
        );
    }
}

/// RULE: a locale, sort attribute, sort order or token this operation does not accept is
/// refused with the modelled `ValidationException`; the ones this operation words itself
/// name what was sent and what may be sent instead.
#[tokio::test]
async fn an_unacceptable_parameter_is_refused() {
    let router = emulator();

    // (case, the locale, the body, the sentence the refusal states where this operation
    // words it; `None` where the modelled constraint itself is what refuses the value)
    let rows: [(&str, &str, Value, Option<String>); 5] = [
        (
            "a locale Amazon Lex does not support",
            "xx_XX",
            json!({}),
            Some(state::unsupported_locale_message("xx_XX")),
        ),
        (
            "a locale id of another shape entirely",
            "en-US",
            json!({}),
            Some(state::unsupported_locale_message("en-US")),
        ),
        (
            "a sort attribute outside the modelled enum",
            "en_US",
            json!({ "sortBy": { "attribute": "SlotTypeName", "order": "Ascending" } }),
            None,
        ),
        (
            "a sort order outside the modelled enum",
            "en_US",
            json!({ "sortBy": { "attribute": "SlotTypeSignature", "order": "Rising" } }),
            None,
        ),
        (
            "a token this listing never issued",
            "en_US",
            json!({ "nextToken": "not-a-token" }),
            Some(state::INVALID_NEXT_TOKEN_MESSAGE.to_string()),
        ),
    ];

    for (case, locale_id, body, message) in rows {
        let (status, response) = list(&router, locale_id, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {response}"
        );
        if let Some(message) = message {
            assert_eq!(
                text(&response, "message"),
                message,
                "case {case:?}: expected {message:?}, got {response}"
            );
        } else {
            assert!(
                text(&response, "message").contains("SlotTypeSignature")
                    || text(&response, "message").contains(state::SORT_ORDERS[0]),
                "case {case:?}: expected the refusal to name the enum it checked, got \
                 {response}"
            );
        }
    }
}
