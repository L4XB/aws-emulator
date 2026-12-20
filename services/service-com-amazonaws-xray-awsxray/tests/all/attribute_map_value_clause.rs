// SPDX-License-Identifier: CC0-1.0

//! What X-Ray answers a sampling rule whose ATTRIBUTE MAP carries a value
//! outside the bounds its value shape declares, end to end over the wire.
//!
//! The rule: a constraint broken by one of a map's VALUES is stated at the MAP
//! MEMBER — one clause quoting the whole map the request carried and listing
//! EVERY requirement the value shape declares, satisfied ones included — rather
//! than one clause per offending entry at `<map member>.<key>` naming only the
//! bound that entry broke. So one offending map is ONE validation error however
//! many of its entries offend and however many of a value's bounds each breaks.
//!
//! The rows differ along what the rule generalises over: WHICH bound the value
//! breaks (past the maximum, and under the minimum, which the same clause states
//! both of), how many entries of the map offend (one, two), how many entries the
//! map holds beside them, which document carries the map (the created rule and
//! the update document), and the text of the keys and values.

use serde_json::{json, Value};

use super::xray_wire::{Answer, Xray};

/// The bounds `AttributeMap`'s VALUE shape declares
/// (`smithy_query(query="shape",shape="AttributeMap")`) — `AttributeValue`
/// `@length(min: 1, max: 32)`. A clause states the set in that order: the
/// maximum, then the minimum.
const VALUE_MAXIMUM: usize = 32;
/// The minimum of the same shape.
const VALUE_MINIMUM: usize = 1;

/// The refusal message of an answer, or the empty string.
fn said(answer: &Answer) -> &str {
    answer.message().unwrap_or_default()
}

/// AWS's one-error validation envelope over the clause a constraint broken by one
/// of a map's values earns: the map as submitted, the lowerCamel member path of
/// the MAP, and the value shape's whole declared set.
///
/// Spelled here rather than read off the service, so the test pins the text.
fn map_value_clause(map: &str, member_path: &str) -> String {
    format!(
        "1 validation error detected: Value '{map}' at '{member_path}' failed to satisfy \
         constraint: Map value must satisfy constraint: [Member must have length less than or \
         equal to {VALUE_MAXIMUM}, Member must have length greater than or equal to \
         {VALUE_MINIMUM}]"
    )
}

/// The map a request carried, as the clause about it quotes it: `{<key>=<value>,
/// …}` over the entries in the order the table holding them is walked, which is
/// the tree's one derivation of that order
/// (`service_common::submitted_collections::hashed_entry_order`).
fn quoted_as_stated(entries: &[(&str, &str)]) -> String {
    let rendered: Vec<String> = service_common::submitted_collections::hashed_entry_order(entries)
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// The entries as a JSON object.
fn object(entries: &[(&str, &str)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect(),
    )
}

/// A `CreateSamplingRule` body whose rule matches on `entries`.
fn create_with(name: &str, entries: &[(&str, &str)]) -> Value {
    json!({
        "SamplingRule": {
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
            "Attributes": object(entries),
        }
    })
}

/// An `UpdateSamplingRule` body setting `entries` on `name`.
fn update_with(name: &str, entries: &[(&str, &str)]) -> Value {
    json!({
        "SamplingRuleUpdate": {
            "RuleName": name,
            "Attributes": object(entries),
        }
    })
}

#[tokio::test]
async fn an_attribute_value_outside_its_bounds_is_stated_at_the_map() {
    let xray = Xray::new();

    // 33 characters: one past the declared maximum.
    let past_max: String = "v".repeat(VALUE_MAXIMUM + 1);
    // Far past it, so the clause is shown to state the SET rather than the amount
    // by which one value overshot.
    let far_past_max: String = "w".repeat(VALUE_MAXIMUM * 3);

    // (case, path, the entries as the request carries them, the member path)
    type Row<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>, &'a str);
    let rows: Vec<Row> = vec![
        (
            "one value one character past the maximum",
            "/CreateSamplingRule",
            vec![("shard", past_max.as_str())],
            "samplingRule.attributes",
        ),
        (
            "one value far past the maximum",
            "/CreateSamplingRule",
            vec![("shard", far_past_max.as_str())],
            "samplingRule.attributes",
        ),
        (
            "an empty value, under the minimum",
            "/CreateSamplingRule",
            vec![("shard", "")],
            "samplingRule.attributes",
        ),
        (
            "two offending values in one map",
            "/CreateSamplingRule",
            vec![("shard", past_max.as_str()), ("zone", "")],
            "samplingRule.attributes",
        ),
        (
            "one offending value beside values the bounds admit",
            "/CreateSamplingRule",
            vec![
                ("tier", "gold"),
                ("shard", past_max.as_str()),
                ("http.method", "GET"),
            ],
            "samplingRule.attributes",
        ),
        (
            "an offending key carrying the separator a member path uses",
            "/CreateSamplingRule",
            vec![("http.url", past_max.as_str()), ("tier", "gold")],
            "samplingRule.attributes",
        ),
        (
            "the same fault on the update document",
            "/UpdateSamplingRule",
            vec![("shard", past_max.as_str())],
            "samplingRuleUpdate.attributes",
        ),
        (
            "an empty value on the update document, beside an admitted one",
            "/UpdateSamplingRule",
            vec![("channel", "web"), ("zone", "")],
            "samplingRuleUpdate.attributes",
        ),
    ];

    for (case, path, entries, member_path) in rows {
        let body = if path == "/CreateSamplingRule" {
            create_with("attribute-value-probe", &entries)
        } else {
            update_with("attribute-value-probe", &entries)
        };
        let refused = xray.call(path, &body).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {refused:?}"
        );
        let expected = map_value_clause(&quoted_as_stated(&entries), member_path);
        assert_eq!(
            said(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            said(&refused)
        );
    }
}

#[tokio::test]
async fn values_the_bounds_admit_are_accepted_and_round_trip() {
    // The bounds themselves are accepted, so the rows above refuse the VALUES
    // and not the member: a value of exactly one character and one of exactly the
    // maximum are stored and read back.
    let xray = Xray::new();
    let at_max: String = "m".repeat(VALUE_MAXIMUM);
    let entries = vec![("shard", at_max.as_str()), ("zone", "a")];

    let created = xray
        .call(
            "/CreateSamplingRule",
            &create_with("attribute-value-bounds", &entries),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "values at both bounds must be accepted, got {created:?}"
    );
    let stored = created
        .get("SamplingRuleRecord")
        .get("SamplingRule")
        .and_then(|rule| rule.get("Attributes"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        stored,
        object(&entries),
        "the accepted attributes must round-trip, got {stored:?}"
    );
}
