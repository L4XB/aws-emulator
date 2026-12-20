// SPDX-License-Identifier: CC0-1.0

//! What a sampling rule's `SamplingRateBoost` is accepted as, and what an update
//! leaves on the rule, end to end over the wire.
//!
//! Two rules, one per suite below:
//!
//! * a boost's cooldown window is at least ONE whole minute. The model declares
//!   `CooldownWindowMinutes` `@range(min: 0)`
//!   (`smithy_query(query="shape",shape="SamplingRateBoost")`), so the request
//!   boundary admits zero; the service requires a window, and refuses a create
//!   asking for less in its own fixed sentence — the operation's modelled
//!   `InvalidRequestException` (HTTP 400). Everything at or above the floor is
//!   accepted, and a value below the model's own minimum is the other class and
//!   stays the boundary's.
//! * in an update document, `SamplingRateBoost` is the rule's WHOLE boost
//!   configuration rather than a patch: the updated rule carries exactly the
//!   boost the update states, and NONE where the update states none — so a rule
//!   read back after an update that configured no boost reports no
//!   `SamplingRateBoost` at all, however many earlier updates configured one.
//!
//! The rows differ along what each rule generalises over: for the floor, the
//! cooldown window submitted (below the model's own minimum, at zero, at the
//! floor, and well above it) against the maximum rate submitted (both modelled
//! bounds and one past each); for the replacement, WHERE the boost the rule holds
//! came from (the create, an update) and what the next update states (no boost at
//! all, another boost, a boost beside other members).

use serde_json::{json, Value};

use super::xray_wire::{Answer, Xray};

/// The smallest cooldown window X-Ray accepts on a stored rule.
///
/// Recorded behaviour, not a modelled bound: the model declares the member
/// `@range(min: 0)` (`smithy_query(query="shape",shape="SamplingRateBoost")`).
const COOLDOWN_FLOOR: i64 = 1;

/// The fixed sentence a create asking for less is refused with, spelled here
/// rather than read off the service so the test pins the text.
const BELOW_THE_FLOOR: &str =
    "SamplingRateBoost cooldownWindowMinutes must be greater than or equal to 1";

/// The refusal message of an answer, or the empty string.
fn said(answer: &Answer) -> &str {
    answer.message().unwrap_or_default()
}

/// A `CreateSamplingRule` body for `name`, carrying `boost` as its
/// `SamplingRateBoost` when one is given.
fn create_body(name: &str, boost: Option<Value>) -> Value {
    let mut rule = json!({
        "RuleName": name,
        "ResourceARN": "*",
        "Priority": 500,
        "FixedRate": 0.05,
        "ReservoirSize": 1,
        "ServiceName": "*",
        "ServiceType": "*",
        "Host": "*",
        "HTTPMethod": "*",
        "URLPath": "*",
        // The model documents the sampling rule format as `1`.
        "Version": 1,
    });
    if let Some(boost) = boost {
        rule["SamplingRateBoost"] = boost;
    }
    json!({ "SamplingRule": rule })
}

/// The boost a `SamplingRuleRecord`-bearing answer reports, as `(MaxRate,
/// CooldownWindowMinutes)`, or `None` when the rule carries none.
fn reported_boost(rule: &Value) -> Option<(f64, i64)> {
    let boost = rule.get("SamplingRateBoost")?;
    if boost.is_null() {
        return None;
    }
    Some((
        boost.get("MaxRate").and_then(Value::as_f64).unwrap_or(-1.0),
        boost
            .get("CooldownWindowMinutes")
            .and_then(Value::as_i64)
            .unwrap_or(-1),
    ))
}

/// The rule a `SamplingRuleRecord`-bearing answer carries, or `Value::Null`.
fn recorded_rule(answer: &Answer) -> Value {
    answer
        .get("SamplingRuleRecord")
        .get("SamplingRule")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The rule `name` as `GetSamplingRules` lists it, or `Value::Null`.
async fn listed_rule(xray: &Xray, name: &str) -> Value {
    let listed = xray.call("/GetSamplingRules", &json!({})).await;
    listed
        .get("SamplingRuleRecords")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|record| record.get("SamplingRule"))
        .find(|rule| rule.get("RuleName").and_then(Value::as_str) == Some(name))
        .cloned()
        .unwrap_or(Value::Null)
}

/// What a submitted boost is answered with.
#[derive(Debug, PartialEq, Eq)]
enum Answered {
    /// Stored, and reported back by every reader.
    Stored,
    /// Refused by the SERVICE, in its own fixed sentence under the operation's
    /// modelled `InvalidRequestException`.
    BelowTheFloor,
    /// Refused by the request BOUNDARY, for a modelled bound of the member — a
    /// different error class, in the validation envelope.
    OutsideTheModel,
}

#[tokio::test]
async fn a_boost_is_accepted_only_at_or_above_the_cooldown_floor() {
    let xray = Xray::new();

    // (case, MaxRate, CooldownWindowMinutes, what it is answered with)
    let rows: Vec<(&str, f64, i64, Answered)> = vec![
        (
            "the cooldown window at the floor",
            0.5,
            COOLDOWN_FLOOR,
            Answered::Stored,
        ),
        (
            "a cooldown window of a whole day",
            0.5,
            1_440,
            Answered::Stored,
        ),
        (
            "the maximum rate at the modelled floor, cooldown above the floor",
            0.0,
            5,
            Answered::Stored,
        ),
        (
            "the maximum rate at the modelled ceiling, cooldown above the floor",
            1.0,
            5,
            Answered::Stored,
        ),
        (
            "no cooldown window at all",
            0.5,
            0,
            Answered::BelowTheFloor,
        ),
        (
            "no cooldown window, with the maximum rate at its ceiling",
            1.0,
            0,
            Answered::BelowTheFloor,
        ),
        (
            "a cooldown window below the model's own minimum",
            0.5,
            -1,
            Answered::OutsideTheModel,
        ),
        (
            "a maximum rate past the modelled ceiling",
            1.5,
            5,
            Answered::OutsideTheModel,
        ),
        (
            "a maximum rate below the modelled floor",
            -0.5,
            5,
            Answered::OutsideTheModel,
        ),
    ];

    for (index, (case, max_rate, cooldown, expected)) in rows.iter().enumerate() {
        let name = format!("boost-{index:02}");
        let answer = xray
            .call(
                "/CreateSamplingRule",
                &create_body(
                    &name,
                    Some(json!({ "MaxRate": max_rate, "CooldownWindowMinutes": cooldown })),
                ),
            )
            .await;
        match expected {
            Answered::Stored => {
                assert_eq!(
                    (answer.status, answer.error_type.as_deref()),
                    (200, None),
                    "case {case:?}: expected the create to be served, got {answer:?}"
                );
                assert_eq!(
                    reported_boost(&recorded_rule(&answer)),
                    Some((*max_rate, *cooldown)),
                    "case {case:?}: expected the boost echoed back, got {answer:?}"
                );
                assert_eq!(
                    reported_boost(&listed_rule(&xray, &name).await),
                    Some((*max_rate, *cooldown)),
                    "case {case:?}: expected the listed rule to carry the boost"
                );
            }
            Answered::BelowTheFloor => {
                assert_eq!(
                    (answer.status, answer.error_type.as_deref()),
                    (400, Some("InvalidRequestException")),
                    "case {case:?}: expected 400 InvalidRequestException, got {answer:?}"
                );
                assert_eq!(
                    said(&answer),
                    BELOW_THE_FLOOR,
                    "case {case:?}: expected {BELOW_THE_FLOOR:?}, got {:?}",
                    said(&answer)
                );
                assert_eq!(
                    listed_rule(&xray, &name).await,
                    Value::Null,
                    "case {case:?}: a refused create must store no rule"
                );
            }
            Answered::OutsideTheModel => {
                assert_eq!(
                    (answer.status, answer.error_type.as_deref()),
                    (400, Some("ValidationException")),
                    "case {case:?}: expected 400 ValidationException, got {answer:?}"
                );
                assert_eq!(
                    listed_rule(&xray, &name).await,
                    Value::Null,
                    "case {case:?}: a refused create must store no rule"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_update_states_the_whole_boost_configuration() {
    let xray = Xray::new();

    // (case, the boost the rule is CREATED with, the update document beside its
    //  selector, the boost the rule then carries)
    type Row<'a> = (&'a str, Option<Value>, Value, Option<(f64, i64)>);
    let rows: Vec<Row> = vec![
        (
            "an update that states no boost clears the one the create configured",
            Some(json!({ "MaxRate": 0.5, "CooldownWindowMinutes": 10 })),
            json!({ "FixedRate": 0.5 }),
            None,
        ),
        (
            "an update carrying no changeable member at all clears it too",
            Some(json!({ "MaxRate": 0.5, "CooldownWindowMinutes": 10 })),
            json!({}),
            None,
        ),
        (
            "an update that states another boost replaces it",
            Some(json!({ "MaxRate": 0.5, "CooldownWindowMinutes": 10 })),
            json!({ "SamplingRateBoost": { "MaxRate": 0.9, "CooldownWindowMinutes": 30 } }),
            Some((0.9, 30)),
        ),
        (
            "an update that states a boost on a rule created without one",
            None,
            json!({ "SamplingRateBoost": { "MaxRate": 0.25, "CooldownWindowMinutes": 5 } }),
            Some((0.25, 5)),
        ),
        (
            "a boost stated beside every other changeable member",
            None,
            json!({
                "FixedRate": 0.25,
                "Priority": 77,
                "ServiceName": "orders",
                "SamplingRateBoost": { "MaxRate": 1.0, "CooldownWindowMinutes": 1 }
            }),
            Some((1.0, 1)),
        ),
        (
            "an update that states no boost on a rule that never had one",
            None,
            json!({ "FixedRate": 0.5 }),
            None,
        ),
    ];

    for (index, (case, created_with, update, expected)) in rows.iter().enumerate() {
        let name = format!("boost-update-{index:02}");
        let created = xray
            .call("/CreateSamplingRule", &create_body(&name, created_with.clone()))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the fixture rule must be created, got {created:?}"
        );
        assert_eq!(
            reported_boost(&recorded_rule(&created)),
            created_with.as_ref().map(|boost| (
                boost.get("MaxRate").and_then(Value::as_f64).unwrap_or(-1.0),
                boost
                    .get("CooldownWindowMinutes")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1)
            )),
            "case {case:?}: the created rule must carry the boost it was created with"
        );

        let mut submitted = update.clone();
        submitted["RuleName"] = json!(name);
        let updated = xray
            .call(
                "/UpdateSamplingRule",
                &json!({ "SamplingRuleUpdate": submitted }),
            )
            .await;
        assert_eq!(
            (updated.status, updated.error_type.as_deref()),
            (200, None),
            "case {case:?}: expected the update to be served, got {updated:?}"
        );
        assert_eq!(
            reported_boost(&recorded_rule(&updated)),
            *expected,
            "case {case:?}: expected the updated rule to carry {expected:?}, got {updated:?}"
        );
        // And the same answer from the reader every X-Ray SDK polls, so the boost
        // the update left is the boost the STORE holds rather than one this
        // response computed.
        assert_eq!(
            reported_boost(&listed_rule(&xray, &name).await),
            *expected,
            "case {case:?}: expected the listed rule to carry {expected:?}"
        );
    }
}
