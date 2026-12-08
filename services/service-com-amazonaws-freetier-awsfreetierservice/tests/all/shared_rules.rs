// SPDX-License-Identifier: CC0-1.0

//! The rules this crate states ONCE and more than one operation serves,
//! driven over the wire through an operation from every call site.
//!
//! Two rules live in `crate::state` and are reached from two handlers each, so
//! these tests assert the handlers agree rather than that one of them happens
//! to be right:
//!
//! 1. The page cut and the `nextToken` it issues (`crate::state::cut_page`,
//!    beside the token codec and the page-size resolution it belongs with):
//!    a page reports at most `maxResults` of the selected rows, in the stored
//!    order, and a token is issued exactly while a selected row is still
//!    unreported — the `@paginated` contract is that an absent token ends the
//!    iteration, so the exact-fit page carries none. Driven through
//!    `ListAccountActivities` AND `GetFreeTierUsage`.
//! 2. The `languageCode` membership check
//!    (`crate::state::language_code_refusal`, the sibling of the per-row
//!    `LocalizedText::in_language` resolution it guards): a code outside the
//!    modelled `LanguageCode` enum names no language the catalog could be read
//!    in and is refused, in one wording. Driven through `GetAccountActivity`
//!    AND `ListAccountActivities`.
//! 3. What a usage record is worth on one `Dimension`
//!    (`crate::state::UsageRecord::dimension_value`, and the percentage
//!    `UsageRecord::usage_percentage` computes for the one dimension whose
//!    value is a magnitude): a `Dimensions` comparison selects exactly the
//!    records that value matches. Driven through `GetFreeTierUsage` for every
//!    `Dimension` the model declares, with the expectation ASKED of the crate
//!    rather than recomputed beside it.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_freetier_awsfreetierservice::ops::types::{
    DIMENSION_VALUES, LANGUAGE_CODE_VALUES, MATCH_OPTION_VALUES,
};
use service_com_amazonaws_freetier_awsfreetierservice::state::{
    ComAmazonawsFreetierAwsfreetierserviceState, DimensionValue, UsageRecord,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::free_tier::{
    admitted_value, call, error_code, expected_for_dimension, filtered, harness, ok,
    reported_record, text, usage_key, ACTIVITIES_PAGE_SIZE_CEILING, MAX_VALUE_LENGTH,
};

/// The largest page `ListAccountActivities` serves
/// ([`ACTIVITIES_PAGE_SIZE_CEILING`]), which both paginated operations accept,
/// so this asks for the whole collection in one call.
const MAX_RESULTS_CEILING: usize = ACTIVITIES_PAGE_SIZE_CEILING as usize;

/// This service's paginated operations, each with the output member carrying
/// its page. Both cut their page and issue their token through the one shared
/// rule, so every row below is asserted against the same expectation.
const PAGINATED: [(&str, &str); 2] = [
    ("ListAccountActivities", "activities"),
    ("GetFreeTierUsage", "freeTierUsages"),
];

/// This service's activity readers, both of which model an optional
/// `languageCode` and check it through the one shared rule.
const ACTIVITY_READERS: [&str; 2] = ["GetAccountActivity", "ListAccountActivities"];

/// Every row one paginated operation reports when asked for the whole
/// collection at once, which is the order the pages below must reassemble.
async fn whole_collection(
    router: &MultiServiceRouter,
    operation: &str,
    items_member: &str,
) -> Vec<Value> {
    let payload = ok(router, operation, &json!({"maxResults": MAX_RESULTS_CEILING})).await;
    assert!(
        payload["nextToken"].is_null(),
        "case {operation} at the maxResults ceiling: a page holding every row must carry no \
         nextToken, got {payload}"
    );
    payload[items_member]
        .as_array()
        .unwrap_or_else(|| panic!("case {operation}: {items_member} must be a list, got {payload}"))
        .clone()
}

/// The id of one stored activity, so the detail reader has something to read.
async fn one_activity_id(router: &MultiServiceRouter) -> String {
    let rows = whole_collection(router, "ListAccountActivities", "activities").await;
    let first = rows
        .first()
        .expect("the account holds at least one activity");
    text(first, "activityId")
}

/// Both paginated operations cut a page and issue a token by the SAME rule, at
/// every page size: the page holds `min(maxResults, rows still unreported)`
/// rows, a token comes back exactly while a row is still unreported, and the
/// pages reassemble the collection in the stored order exactly once.
///
/// The page sizes span the class the rule generalises over — one row at a time,
/// sizes that divide the collection and sizes that do not, the EXACT fit (the
/// boundary where a token must not be issued) and a size past the end — and the
/// same table runs against both operations, so a change to one copy of the rule
/// cannot pass here.
#[tokio::test]
async fn both_paginated_operations_page_by_one_rule() {
    let router = harness().0;

    for (operation, items_member) in PAGINATED {
        let rows = whole_collection(&router, operation, items_member).await;
        let total = rows.len();
        assert!(
            total >= 2,
            "case {operation}: the account must hold at least two rows for paging to be \
             observable, got {total}"
        );

        for page_size in 1..=total + 1 {
            let mut reported: Vec<Value> = Vec::new();
            let mut token: Option<String> = None;
            let mut terminated = false;

            // A walk over `total` rows takes at most `total` pages plus the
            // empty tail, so anything beyond that is a non-terminating walk.
            for page_index in 0..total + 2 {
                let mut body = json!({"maxResults": page_size});
                if let Some(token) = token.as_deref() {
                    body["nextToken"] = json!(token);
                }
                let payload = ok(&router, operation, &body).await;
                let items = payload[items_member]
                    .as_array()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {operation} size {page_size} page {page_index}: {items_member} \
                             must be a list, got {payload}"
                        )
                    })
                    .clone();

                let already = reported.len();
                let expected = (total - already).min(page_size);
                assert_eq!(
                    items.len(),
                    expected,
                    "case {operation} size {page_size} page {page_index}: expected {expected} \
                     rows after {already} reported, got {}",
                    items.len()
                );
                reported.extend(items);

                let issued = payload["nextToken"].as_str().map(str::to_string);
                assert_eq!(
                    issued.is_some(),
                    reported.len() < total,
                    "case {operation} size {page_size} page {page_index}: a nextToken is issued \
                     exactly while a selected row is unreported ({} of {total} reported), got \
                     {issued:?}",
                    reported.len()
                );
                match issued {
                    Some(issued) => token = Some(issued),
                    None => {
                        terminated = true;
                        break;
                    }
                }
            }

            assert!(
                terminated,
                "case {operation} size {page_size}: the pagination walk did not terminate after \
                 {} rows",
                reported.len()
            );
            assert_eq!(
                reported, rows,
                "case {operation} size {page_size}: the pages must reassemble the collection in \
                 the stored order exactly once, got {reported:?}"
            );
        }
    }
}

/// Both activity readers check `languageCode` by the SAME rule: a code the
/// model's enum does not declare is refused with the reader's own modelled
/// `ValidationException` (HTTP 400) carrying ONE message, and every modelled
/// code is accepted by both.
///
/// The refused rows differ in HOW the code misses the enum — separator, case,
/// the primary subtag alone, an unmodelled region, an unmodelled language,
/// nothing at all — and the accepted rows are the model's whole `LanguageCode`
/// value set (`shared_types::LANGUAGE_CODE_VALUES`), including codes this
/// crate's other suites do not name.
#[tokio::test]
async fn both_activity_readers_check_the_language_code_by_one_rule() {
    let router = harness().0;
    let activity_id = one_activity_id(&router).await;

    /// A request body for one reader at one `languageCode`.
    fn body(operation: &str, activity_id: &str, code: &str) -> Value {
        match operation {
            "GetAccountActivity" => json!({"activityId": activity_id, "languageCode": code}),
            _ => json!({"maxResults": 1, "languageCode": code}),
        }
    }

    for code in ["en_US", "EN-US", "en", "fr-CA", "sv-SE", "", "zh", "en-US\t"] {
        assert!(
            !LANGUAGE_CODE_VALUES.contains(&code),
            "case {code:?}: the probe must not be a modelled LanguageCode"
        );

        let mut messages: Vec<(&str, String)> = Vec::new();
        for operation in ACTIVITY_READERS {
            let request = body(operation, &activity_id, code);
            let (status, payload) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {operation} {code:?}: expected HTTP 400, got {status} with {payload}"
            );
            assert_eq!(
                error_code(&payload),
                "ValidationException",
                "case {operation} {code:?}: expected a ValidationException, got {payload}"
            );
            let message = text(&payload, "message");
            assert!(
                message.contains(code) || code.is_empty(),
                "case {operation} {code:?}: the refusal must name the code it refused, got \
                 {message:?}"
            );
            for modelled in LANGUAGE_CODE_VALUES {
                assert!(
                    message.contains(modelled),
                    "case {operation} {code:?}: the refusal must name the modelled code \
                     {modelled}, got {message:?}"
                );
            }
            messages.push((operation, message));
        }

        let [(first_op, first), (second_op, second)] = messages.as_slice() else {
            unreachable!("every reader answered exactly once");
        };
        assert_eq!(
            first, second,
            "case {code:?}: {first_op} and {second_op} must refuse in one wording, got {first:?} \
             against {second:?}"
        );
    }

    // Every modelled code is accepted by both readers, so the check refuses
    // nothing the catalog can be read in.
    for code in LANGUAGE_CODE_VALUES {
        for operation in ACTIVITY_READERS {
            let request = body(operation, &activity_id, code);
            let (status, payload) = call(&router, operation, &request).await;
            assert_eq!(
                status, 200,
                "case {operation} {code}: a modelled language code must be served, got {status} \
                 with {payload}"
            );
        }
    }
}

// A probe cut from a reported record is one the service accepts only while it
// stays inside the modelled `Value` bounds, so every cut below is kept only
// while `crate::free_tier::admitted_value` — the test tree's one reading of
// those bounds — admits it.

/// Probes cut from one text dimension's value on a record, each with the match
/// option it is cut for: the whole value (`EQUALS`), its leading characters
/// (`STARTS_WITH`), its trailing characters (`ENDS_WITH`) and an inner run
/// (`CONTAINS`) — keeping only the cuts a `Value` can hold. Every one of them
/// holds of the record it was cut from, which is what the flag says.
fn text_probes(value: &str) -> Vec<(&'static str, String, bool)> {
    let characters: Vec<char> = value.chars().collect();
    let head: String = characters.iter().take(MAX_VALUE_LENGTH).collect();
    let tail: String = characters[characters.len().saturating_sub(MAX_VALUE_LENGTH)..]
        .iter()
        .collect();
    let inner: String = characters
        .iter()
        .skip(characters.len() / 2)
        .take(MAX_VALUE_LENGTH)
        .collect();
    [
        ("EQUALS", value.to_string()),
        ("STARTS_WITH", head),
        ("ENDS_WITH", tail),
        ("CONTAINS", inner),
    ]
    .into_iter()
    .filter(|(_, probe)| admitted_value(probe))
    .map(|(option, probe)| (option, probe, true))
    .collect()
}

/// A spelling of `magnitude` a `Value` can hold: the plain form where it fits,
/// else the scientific one, else the most decimals that fit.
fn probe_spelling(magnitude: f64) -> String {
    let mut candidates = vec![format!("{magnitude}"), format!("{magnitude:e}")];
    candidates.extend((0..=6).rev().map(|places| format!("{magnitude:.places$}")));
    candidates
        .into_iter()
        .find(|spelling| admitted_value(spelling))
        .unwrap_or_else(|| {
            panic!("case {magnitude}: no spelling of it is a value the model admits")
        })
}

/// Probes cut from the one dimension whose value is a magnitude, each with a
/// match option that compares magnitudes. The flag says whether the record the
/// probe was cut from must be among those it selects.
///
/// A spelling that reads back as the magnitude it spells is compared under both
/// options, and selects that record under both; one the modelled length left
/// shorter than the magnitude names no magnitude a record holds, so it is kept
/// only for the option that ORDERS magnitudes rather than the one that equates
/// them.
fn magnitude_probes(magnitude: f64) -> Vec<(&'static str, String, bool)> {
    let spelling = probe_spelling(magnitude);
    let read = spelling.trim().parse::<f64>().unwrap_or_else(|error| {
        panic!("case {spelling:?}: a probe spelling must name a magnitude: {error}")
    });
    let exact = read.to_bits() == magnitude.to_bits();
    ["EQUALS", "GREATER_THAN_OR_EQUAL"]
        .into_iter()
        .filter(|option| exact || *option == "GREATER_THAN_OR_EQUAL")
        .map(|option| (option, spelling.clone(), exact))
        .collect()
}

/// `GetFreeTierUsage` compares a record on a dimension by the ONE value this
/// crate states for it — `crate::state::UsageRecord::dimension_value`, and the
/// percentage `UsageRecord::usage_percentage` computes for the one dimension
/// whose value is a magnitude — so a probe cut from the value the crate reports
/// for a record selects exactly the records that same value matches.
///
/// The rows span every `Dimension` the model declares
/// (`shared_types::DIMENSION_VALUES`) and every record the account reports,
/// with the probes differing in form along what the comparison generalises over
/// — the whole value, a prefix, a suffix, an inner run, and for the numeric
/// dimension a magnitude under each option that applies to one. The expectation
/// is ASKED of the crate (`crate::free_tier::dimension_of`) rather than
/// recomputed here, so a change to either statement moves both sides together.
#[tokio::test]
async fn every_dimension_filters_by_the_value_the_crate_states_for_it() {
    let router = harness().0;
    let records = whole_collection(&router, "GetFreeTierUsage", "freeTierUsages").await;
    assert!(
        records.len() > 1,
        "case setup: the account must hold several usage records for a filter to narrow, got {}",
        records.len()
    );

    let mut selecting: BTreeSet<&str> = BTreeSet::new();
    for key in DIMENSION_VALUES {
        for record in &records {
            let value = reported_record(record)
                .dimension_value(key)
                .unwrap_or_else(|| {
                    panic!(
                        "case {key}: every modelled Dimension names a member of a usage record, \
                         got none"
                    )
                });
            let probes = match value {
                DimensionValue::Text(written) => text_probes(&written),
                DimensionValue::Number(magnitude) => magnitude_probes(magnitude),
            };
            assert!(
                !probes.is_empty(),
                "case {key} on {}: at least one cut of its value must be a value the model admits",
                usage_key(record)
            );

            for (option, probe, selects_source) in probes {
                assert!(
                    MATCH_OPTION_VALUES.contains(&option),
                    "case {key} {option}: the probe must name a modelled MatchOption"
                );
                let expected = expected_for_dimension(&records, key, option, &[probe.as_str()]);
                if selects_source {
                    assert!(
                        expected.contains(&usage_key(record)),
                        "case {key} {option} {probe:?}: a probe cut from a record must select that \
                         record, got {expected:?}"
                    );
                    selecting.insert(key);
                }
                let got = filtered(
                    &router,
                    &json!({"Dimensions": {"Key": key, "Values": [&probe], "MatchOptions": [option]}}),
                )
                .await;
                assert_eq!(
                    got, expected,
                    "case {key} {option} {probe:?}: expected {expected:?}, got {got:?}"
                );
            }
        }
    }

    let declared: BTreeSet<&str> = DIMENSION_VALUES.iter().copied().collect();
    assert_eq!(
        selecting, declared,
        "case setup: every dimension must contribute a probe that selects its own record, got \
         {selecting:?} of {declared:?}"
    );
}

/// Usage records whose share of their limit is written out by hand beside the
/// two members it is taken from, so the magnitude the numeric dimension
/// compares is anchored to arithmetic stated HERE and not to the helper the
/// suites above ask for it: the share of the limit the account has used, as a
/// percentage, and zero where the offer carries no limit.
///
/// The rows differ in where the share falls: a fraction of the limit, a
/// fraction that is not a whole percentage, the whole limit, past the limit,
/// and an offer carrying no limit at all. Each share is a magnitude a double
/// holds exactly, so the comparison that equates magnitudes is exact.
const ANCHORS: [(&str, f64, f64, &str); 5] = [
    // (usage type, actualUsageAmount, limit, the share of the limit used)
    ("anchor-quarter", 25.0, 100.0, "25"),
    ("anchor-eighth", 1.0, 8.0, "12.5"),
    ("anchor-whole", 400.0, 400.0, "100"),
    ("anchor-past-the-limit", 300.0, 200.0, "150"),
    ("anchor-no-limit", 7.0, 0.0, "0"),
];

/// The service and Region every anchor row carries, which with its usage type
/// is the identity [`usage_key`] reports it under.
const ANCHOR_SERVICE: &str = "AnchorService";
const ANCHOR_REGION: &str = "us-east-1";

/// One anchor row as a stored record.
fn anchor_record(usage_type: &str, actual: f64, limit: f64) -> UsageRecord {
    UsageRecord {
        service: ANCHOR_SERVICE.to_string(),
        operation: "AnchorUsage".to_string(),
        usage_type: usage_type.to_string(),
        region: ANCHOR_REGION.to_string(),
        actual_usage_amount: actual,
        forecasted_usage_amount: actual,
        limit,
        unit: "Hrs".to_string(),
        description: "an offer whose share of its limit is stated by hand".to_string(),
        free_tier_type: "Always Free".to_string(),
    }
}

/// The identity one anchor row is reported under.
fn anchor_key(usage_type: &str) -> String {
    format!("{ANCHOR_SERVICE}|{usage_type}|{ANCHOR_REGION}")
}

/// `USAGE_PERCENTAGE` compares the share of the offer's limit the account has
/// used, as a percentage, and zero where the offer carries no limit — pinned
/// against shares written out by hand, so the one statement of that rule the
/// suites above now ASK for is still held to arithmetic they do not share with
/// it.
#[tokio::test]
async fn the_numeric_dimension_compares_a_hand_computed_share_of_the_limit() {
    let (router, engine) = harness();
    {
        let state = engine.state::<ComAmazonawsFreetierAwsfreetierserviceState>();
        let mut store = state.lock();
        let records = store
            .usages
            .entry(::engine::emulator_account_id().to_string())
            .or_default();
        for (usage_type, actual, limit, _) in ANCHORS {
            records.push(anchor_record(usage_type, actual, limit));
        }
    }

    for (usage_type, actual, limit, share) in ANCHORS {
        let selected = filtered(
            &router,
            &json!({
                "Dimensions": {
                    "Key": "USAGE_PERCENTAGE",
                    "Values": [share],
                    "MatchOptions": ["EQUALS"],
                }
            }),
        )
        .await;
        assert!(
            selected.contains(&anchor_key(usage_type)),
            "case {usage_type}: {actual} of a limit of {limit} is {share}% of it, so the \
             comparison against {share} must select that record, got {selected:?}"
        );

        // The rows whose share differs are not selected by this value, so the
        // row above was selected by its share and not by the comparison
        // admitting every record.
        for (other, _, _, other_share) in ANCHORS {
            if other_share != share {
                assert!(
                    !selected.contains(&anchor_key(other)),
                    "case {usage_type}: the comparison against {share} must not select the row \
                     whose share is {other_share}, got {selected:?}"
                );
            }
        }
    }

    // An offer carrying no limit has no share of it, so nothing above zero
    // selects that row — not the usage it accrued, and not a share of nothing.
    let (no_limit, accrued, _, _) = ANCHORS[ANCHORS.len() - 1];
    for above_zero in ["1", "7", "100"] {
        let selected = filtered(
            &router,
            &json!({
                "Dimensions": {
                    "Key": "USAGE_PERCENTAGE",
                    "Values": [above_zero],
                    "MatchOptions": ["GREATER_THAN_OR_EQUAL"],
                }
            }),
        )
        .await;
        assert!(
            !selected.contains(&anchor_key(no_limit)),
            "case {no_limit}: an offer with no limit has used no share of it, however much it \
             accrued ({accrued}), so no comparison at or above {above_zero} selects it, got \
             {selected:?}"
        );
    }
}
