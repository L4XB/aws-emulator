// SPDX-License-Identifier: CC0-1.0

//! How a FILTER VALUE past the `@length` its shape declares is refused, over a table of lengths
//! rather than one recorded request.
//!
//! The rule: this service does not hold a filter value to that `@length` at the request
//! boundary. An entry of the request's OWN `filterValues` whose value is past the maximum is
//! refused with a sentence of this service's own — `InvalidInputException` (HTTP 400),
//! `Value for key (<key>) in filterValues exceeds maximum length of <max>`, naming the KEY the
//! value arrived under — and it is a fact about the request, so it is answered before anything
//! the request names is resolved. The `filterValues` a PROMOTION carries is held to the same
//! bound where that promotion's filter is BOUND, which is behind the resource resolution that
//! answers such a request first. What the model says about the map ITSELF holds for every one
//! of them: its KEYS against the key shape and its ENTRY COUNT against the map shape.
//!
//! So, in rows:
//!
//! 1. a value of any length under a promotion's `filterValues` gets past the boundary, and such
//!    a request reaches campaign resolution — `<campaignArn> does not exist or is not active
//!    yet.` for a campaign the registry does not hold;
//! 2. once the campaign and the promotion's filter DO resolve, a value past the maximum there
//!    earns the same key-naming sentence, so no value the model does not admit reaches a filter;
//! 3. a value past the maximum under the request's own `filterValues` earns that sentence ahead
//!    of everything, on every operation that takes the map;
//! 4. the keys and the entry count of either map are still refused at the member, so admitting
//!    the values at the boundary gives up nothing else the model states
//!    (`map_entry_constraint_refusals.rs` owns the key half over every map of this service);
//! 5. `context`, whose values this service IS recorded judging at the boundary, keeps the clause
//!    a constraint one of its values broke earns (`refusal_wording.rs` owns that wording), so
//!    the rule is about the filter-value map and not about map values at large.
//!
//! The constraints are the model's
//! (`smithy_query(query="shape",shape="Promotion,FilterValues,FilterAttributeValue")`):
//! `filterValues` targets `FilterValues`, a map `@length` 0..25 whose keys target
//! `FilterAttributeName` (`@length` 0..50, `@pattern` `^[A-Za-z0-9_]+$`) and whose values
//! target `FilterAttributeValue` (`@length` 0..1000, `@sensitive`).

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType,
};

use crate::support::{
    items, Emulator, ACTION_RECOMMENDATIONS, PERSONALIZE_RANKING, RECOMMENDATIONS,
};

/// A well-formed campaign ARN the registry does not hold, so a request the boundary admits is
/// refused for the campaign and nothing else — which is what tells an admitted request from one
/// the boundary refused.
const UNREGISTERED_CAMPAIGN: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/never-created";

/// A well-formed filter ARN the registry does not hold either; every row binds one, because a
/// promotion defines no promoted subset without it.
const UNREGISTERED_FILTER: &str = "arn:aws:personalize:us-east-1:000000000000:filter/never-created";

/// The `@length` maximum `FilterAttributeValue` declares, the bound this rule is about.
const MAX_VALUE_LENGTH: usize = 1000;

/// The `@length` maximum `FilterValues` declares for the map itself.
const MAX_ENTRIES: usize = 25;

/// The refusal a request naming [`UNREGISTERED_CAMPAIGN`] earns once it is past the boundary.
fn unresolvable_campaign() -> String {
    format!("{UNREGISTERED_CAMPAIGN} does not exist or is not active yet.")
}

/// A `GetRecommendations` request whose promotion carries one filter value under `GENRE`.
fn promotion_with_value(value: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "promotions": [{
            "name": "promo",
            "percentPromotedItems": 50,
            "filterArn": UNREGISTERED_FILTER,
            "filterValues": { "GENRE": value },
        }],
    })
}

#[tokio::test]
async fn a_promotion_filter_value_of_any_length_is_admitted_by_the_boundary() {
    let emulator = Emulator::new();

    // The rows span what the rule generalises over: no value at all, both ends of the modelled
    // bound, one character past it, far past it, and a value whose characters are outside ASCII
    // so that a length counted in characters and one counted in bytes differ.
    let rows: [(&str, String); 7] = [
        ("a value of no characters at all", String::new()),
        ("a one-character value", "v".to_string()),
        (
            "a value at the modelled maximum",
            "v".repeat(MAX_VALUE_LENGTH),
        ),
        (
            "a value one character past the modelled maximum",
            "v".repeat(MAX_VALUE_LENGTH + 1),
        ),
        (
            "a value far past the modelled maximum",
            "v".repeat(MAX_VALUE_LENGTH * 3),
        ),
        (
            "a comma-separated list past the modelled maximum",
            vec!["Drama"; 400].join(","),
        ),
        (
            "a value outside ASCII past the modelled maximum",
            "é".repeat(MAX_VALUE_LENGTH + 1),
        ),
    ];

    for (case, value) in rows {
        let refusal = emulator.refusal(RECOMMENDATIONS, promotion_with_value(&value)).await;
        assert_eq!(
            (
                refusal.status,
                refusal.code.as_str(),
                refusal.errortype.as_str(),
                refusal.message.as_str(),
            ),
            (
                400,
                "InvalidInputException",
                "InvalidInputException",
                unresolvable_campaign().as_str(),
            ),
            "case {case:?}: expected the campaign refusal the boundary lets the request reach, \
             got {refusal:?}"
        );
        // A short value can be a coincidental substring of the ARN the sentence names, so the
        // withholding is asserted over the rows whose value is longer than the whole message.
        assert!(
            value.len() <= refusal.message.len() || !refusal.message.contains(value.as_str()),
            "case {case:?}: a sensitive value must never be quoted back, got {:?}",
            refusal.message
        );
    }
}

#[tokio::test]
async fn a_promotion_filter_value_past_the_bound_is_refused_where_its_filter_is_bound() {
    // What the boundary lets past is not what the filter takes: once the campaign and the
    // promotion's own filter DO resolve, a value past the maximum earns the same key-naming
    // sentence, so no value the model does not admit is ever bound to a filter expression.
    let registered_campaign = "arn:aws:personalize:us-east-1:000000000000:campaign/bound-promotion";
    let registered_filter = "arn:aws:personalize:us-east-1:000000000000:filter/bound-promotion";
    let emulator = Emulator::new();
    let engine = &*emulator.engine;
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new(
                registered_campaign,
                "bound-promotion",
                RecipeType::UserPersonalization,
                items(6),
            ),
        ),
        "the campaign seam must register the campaign the rows promote within"
    );
    assert_eq!(
        registry::register_filter(
            engine,
            registered_filter,
            "INCLUDE ItemID WHERE Items.GENRE IN ($GENRE)",
        ),
        Ok(true),
        "the filter seam must register the filter the promotion binds"
    );

    // The rows span both ends of the bound: a value the shape admits leaves the request served,
    // and one past it is refused naming the key it arrived under.
    for (case, value, admitted) in [
        ("a value the shape admits", "Comedy".to_string(), true),
        (
            "a value one character past the modelled maximum",
            "v".repeat(MAX_VALUE_LENGTH + 1),
            false,
        ),
    ] {
        let body = json!({
            "campaignArn": registered_campaign,
            "userId": "user-1",
            "numResults": 4,
            "promotions": [{
                "name": "promo",
                "percentPromotedItems": 50,
                "filterArn": registered_filter,
                "filterValues": { "GENRE": value },
            }],
        });
        let (status, answered) = emulator.call(RECOMMENDATIONS, &body).await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the request to be served, got {status} with {answered}"
            );
            continue;
        }
        let expected = format!(
            "Value for key (GENRE) in filterValues exceeds maximum length of {MAX_VALUE_LENGTH}"
        );
        assert_eq!(
            (
                status,
                crate::support::error_code(&answered).as_str(),
                crate::support::error_message(&answered).as_str(),
            ),
            (400, "InvalidInputException", expected.as_str()),
            "case {case:?}: expected 400 InvalidInputException {expected:?}, got {status} with \
             {answered}"
        );
    }
}

#[tokio::test]
async fn every_operation_that_takes_the_map_states_the_filter_value_bound_the_same_way() {
    let emulator = Emulator::new();

    // The sentence belongs to the MEMBER, whose shape is the same on every operation that takes
    // it, so the rows span the three operations and the key the offending value arrived under —
    // including a request whose map carries a second, admitted entry, because one sentence names
    // one key.
    let past_the_bound = "v".repeat(MAX_VALUE_LENGTH + 1);
    let rows: [(&str, &str, &str, Value); 4] = [
        (
            "GetRecommendations",
            RECOMMENDATIONS,
            "GENRE",
            json!({
                "campaignArn": UNREGISTERED_CAMPAIGN,
                "userId": "user-1",
                "filterArn": UNREGISTERED_FILTER,
                "filterValues": { "GENRE": past_the_bound.clone() },
            }),
        ),
        (
            "GetPersonalizedRanking",
            PERSONALIZE_RANKING,
            "CATEGORY",
            json!({
                "campaignArn": UNREGISTERED_CAMPAIGN,
                "userId": "user-1",
                "inputList": ["item-1"],
                "filterArn": UNREGISTERED_FILTER,
                "filterValues": { "CATEGORY": past_the_bound.clone() },
            }),
        ),
        (
            "GetActionRecommendations",
            ACTION_RECOMMENDATIONS,
            "ZONE",
            json!({
                "campaignArn": UNREGISTERED_CAMPAIGN,
                "userId": "user-1",
                "filterArn": UNREGISTERED_FILTER,
                "filterValues": { "ZONE": past_the_bound.clone() },
            }),
        ),
        (
            "GetRecommendations with an admitted entry beside the offending one",
            RECOMMENDATIONS,
            "GENRE",
            json!({
                "campaignArn": UNREGISTERED_CAMPAIGN,
                "userId": "user-1",
                "filterArn": UNREGISTERED_FILTER,
                "filterValues": {
                    "GENRE": past_the_bound.clone(),
                    "YEAR": "1994",
                },
            }),
        ),
    ];

    for (case, route, key, body) in rows {
        let refusal = emulator.refusal(route, body).await;
        let expected = format!(
            "Value for key ({key}) in filterValues exceeds maximum length of {MAX_VALUE_LENGTH}"
        );
        assert_eq!(
            (
                refusal.status,
                refusal.code.as_str(),
                refusal.errortype.as_str(),
                refusal.message.as_str(),
            ),
            (
                400,
                "InvalidInputException",
                "InvalidInputException",
                expected.as_str(),
            ),
            "case {case:?}: expected 400 InvalidInputException {expected:?}, got {refusal:?}"
        );
        assert!(
            !refusal.message.contains(past_the_bound.as_str()),
            "case {case:?}: a sensitive value must never be quoted back, got {:?}",
            refusal.message
        );
    }
}

#[tokio::test]
async fn a_promotion_filter_value_map_is_still_held_to_the_map_shape_and_its_keys() {
    let emulator = Emulator::new();

    // Admitting the entry VALUES gives up nothing else the model states about that map: the rows
    // span the entry COUNT on both sides of the map shape's maximum and a key on both sides of
    // the key shape's own requirements, each carrying a value past the value bound so that what
    // the row proves is the other constraint.
    let past_the_value_bound = "v".repeat(MAX_VALUE_LENGTH + 1);
    let entry_count_clause = format!(
        "1 validation error detected: Value at 'promotions.1.member.filterValues' failed to \
         satisfy constraint: Member must have length less than or equal to {MAX_ENTRIES}"
    );
    let key_clause = "1 validation error detected: Value at 'promotions.1.member.filterValues' \
                      failed to satisfy constraint: Map keys must satisfy constraint: [Member \
                      must have length less than or equal to 50, Member must have length greater \
                      than or equal to 0, Member must satisfy regular expression pattern: \
                      [A-Za-z0-9_]+]"
        .to_string();

    let entries = |count: usize| -> Value {
        let map: serde_json::Map<String, Value> = (0..count)
            .map(|index| {
                (
                    format!("KEY_{index}"),
                    Value::String(past_the_value_bound.clone()),
                )
            })
            .collect();
        json!({
            "campaignArn": UNREGISTERED_CAMPAIGN,
            "userId": "user-1",
            "promotions": [{
                "name": "promo",
                "percentPromotedItems": 50,
                "filterArn": UNREGISTERED_FILTER,
                "filterValues": map,
            }],
        })
    };
    let keyed = |key: &str| -> Value {
        json!({
            "campaignArn": UNREGISTERED_CAMPAIGN,
            "userId": "user-1",
            "promotions": [{
                "name": "promo",
                "percentPromotedItems": 50,
                "filterArn": UNREGISTERED_FILTER,
                "filterValues": { key: past_the_value_bound.clone() },
            }],
        })
    };

    let rows: [(&str, Value, &str, String); 6] = [
        (
            "an entry count at the map shape's maximum",
            entries(MAX_ENTRIES),
            "InvalidInputException",
            unresolvable_campaign(),
        ),
        (
            "an entry count one past the map shape's maximum",
            entries(MAX_ENTRIES + 1),
            "ValidationException",
            entry_count_clause.clone(),
        ),
        (
            "a key the key shape admits",
            keyed("GENRE_2"),
            "InvalidInputException",
            unresolvable_campaign(),
        ),
        (
            "a key one character past the key shape's maximum",
            keyed(&"K".repeat(51)),
            "ValidationException",
            key_clause.clone(),
        ),
        (
            "a key outside the key shape's character class",
            keyed("GENRE-2"),
            "ValidationException",
            key_clause.clone(),
        ),
        (
            "a key of no characters at all",
            keyed(""),
            "ValidationException",
            key_clause,
        ),
    ];

    for (case, body, expected_code, expected_message) in rows {
        let refusal = emulator.refusal(RECOMMENDATIONS, body).await;
        assert_eq!(
            (
                refusal.status,
                refusal.code.as_str(),
                refusal.errortype.as_str(),
                refusal.message.as_str(),
            ),
            (
                400,
                expected_code,
                expected_code,
                expected_message.as_str(),
            ),
            "case {case:?}: expected 400 {expected_code} {expected_message:?}, got {refusal:?}"
        );
    }
}

/// One map of a request, as the contrast table drives it: the member path it is named by, how a
/// request carrying one entry of that length under it is built, and the refusal a value past the
/// bound earns there.
type CheckedMap = (&'static str, fn(&str) -> Value, fn() -> String);

#[tokio::test]
async fn each_map_of_a_request_states_the_refusal_its_own_member_earns() {
    let emulator = Emulator::new();

    // The contrast half of the rule, over every map of this operation whose values the model
    // constrains: the same over-long value earns the boundary's clause under `context`, this
    // service's own key-naming sentence under the request's `filterValues`, and nothing at all
    // under a promotion's, whose request is answered by the campaign behind it. Each map is
    // driven at both ends of the bound, so the row at the maximum proves the refusal belongs to
    // the length and not to the member.
    let maps: [CheckedMap; 3] = [
        (
            "context",
            |value| {
                json!({
                    "campaignArn": UNREGISTERED_CAMPAIGN,
                    "userId": "user-1",
                    "context": { "GENRE": value },
                })
            },
            || {
                format!(
                    "1 validation error detected: Value at 'context' failed to satisfy \
                     constraint: Map value must satisfy constraint: [Member must have length \
                     less than or equal to {MAX_VALUE_LENGTH}, Member must have length greater \
                     than or equal to 0]"
                )
            },
        ),
        (
            "filterValues",
            |value| {
                json!({
                    "campaignArn": UNREGISTERED_CAMPAIGN,
                    "userId": "user-1",
                    "filterArn": UNREGISTERED_FILTER,
                    "filterValues": { "GENRE": value },
                })
            },
            || {
                format!(
                    "Value for key (GENRE) in filterValues exceeds maximum length of \
                     {MAX_VALUE_LENGTH}"
                )
            },
        ),
        (
            "promotions.1.member.filterValues",
            |value| promotion_with_value(value),
            unresolvable_campaign,
        ),
    ];

    for (member, build, past_the_bound) in maps {
        for (case, value, admitted) in [
            (
                "a value at the modelled maximum",
                "v".repeat(MAX_VALUE_LENGTH),
                true,
            ),
            (
                "a value one character past the modelled maximum",
                "v".repeat(MAX_VALUE_LENGTH + 1),
                false,
            ),
        ] {
            let refusal = emulator.refusal(RECOMMENDATIONS, build(&value)).await;
            let expected = if admitted {
                unresolvable_campaign()
            } else {
                past_the_bound()
            };
            assert_eq!(
                refusal.message, expected,
                "case {member} with {case:?}: expected {expected:?}, got {refusal:?}"
            );
            assert_eq!(
                refusal.status, 400,
                "case {member} with {case:?}: expected HTTP 400, got {refusal:?}"
            );
            assert!(
                !refusal.message.contains(value.as_str()),
                "case {member} with {case:?}: a sensitive value must never be quoted back, got \
                 {:?}",
                refusal.message
            );
        }
    }
}
