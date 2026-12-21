// SPDX-License-Identifier: CC0-1.0

//! The modelled `@length` MAXIMUM of a sampling rule's MATCHER members, end to
//! end over the wire.
//!
//! The rule: every bound a member of this model declares is applied to the
//! request. A sampling rule matches on properties of the service and of the
//! request, and every one of those matchers is a string member declared with a
//! `@length` maximum; a request carrying a matcher longer than its maximum is
//! REFUSED in the validation envelope the framework renders — HTTP 400,
//! `ValidationException`, one clause naming the member path and the maximum it
//! broke — while a matcher exactly AT its maximum is served and echoed verbatim.
//!
//! The rows differ along what the rule generalises over: WHICH matcher carries
//! the value (all six of them, each with its own declared maximum), how far past
//! the maximum it reaches (one character, and several times the bound), which
//! operation carries it (the created rule and the update document), and what the
//! value looks like (a plain name, an ARN, a URL path, an HTTP method). The second
//! suite pins the same envelope for the other bounds of the same two documents,
//! so the rule is shown to hold for every one of them rather than for the
//! matchers alone.

use serde_json::{json, Value};

use super::xray_wire::{Answer, Xray};

/// One matcher of a sampling rule: the member name on the wire, the `@length`
/// maximum the model declares for it, and the member path a refusal names it by.
///
/// Source: the members of `SamplingRule` documented as matching a property of
/// the service or of the request, with the bound each targets
/// (`smithy_query(query="shape",shape="SamplingRule,SamplingRuleUpdate")`) —
/// `ResourceARN` 0..500, `ServiceName` 0..64, `ServiceType` 0..64, `Host` 0..64,
/// `HTTPMethod` 0..10, `URLPath` 0..128.
struct Matcher {
    member: &'static str,
    max: usize,
    /// How a violation path spells the member (the walk lowercases a member's
    /// first character).
    reported_as: &'static str,
    /// What a value of this matcher opens with, so the value is one the member's
    /// own CLASS admits: a `ResourceARN` has to be ARN syntax, a `URLPath` a
    /// path. Everything after it is padding.
    opens_with: &'static str,
}

/// The six matchers, as the model declares them.
const MATCHERS: &[Matcher] = &[
    Matcher {
        member: "ResourceARN",
        max: 500,
        reported_as: "resourceARN",
        opens_with: "arn:aws:lambda:us-east-1:000000000000:function:",
    },
    Matcher {
        member: "ServiceName",
        max: 64,
        reported_as: "serviceName",
        opens_with: "svc-",
    },
    Matcher {
        member: "ServiceType",
        max: 64,
        reported_as: "serviceType",
        opens_with: "AWS::EC2::",
    },
    Matcher {
        member: "Host",
        max: 64,
        reported_as: "host",
        opens_with: "host-",
    },
    Matcher {
        member: "HTTPMethod",
        max: 10,
        reported_as: "hTTPMethod",
        opens_with: "GET",
    },
    Matcher {
        member: "URLPath",
        max: 128,
        reported_as: "uRLPath",
        opens_with: "/v1/",
    },
];

/// A value for `matcher` exactly `length` characters long: what the member opens
/// with, padded out with a character every one of them admits.
fn value_of(matcher: &Matcher, length: usize) -> String {
    let mut value = matcher.opens_with.to_string();
    value.truncate(length);
    while value.chars().count() < length {
        value.push('x');
    }
    value
}

/// A `CreateSamplingRule` body for `name` with every matcher wildcarded, except
/// the one `member` names, which carries `value`.
fn create_body(name: &str, member: &str, value: &str) -> Value {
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
    rule[member] = json!(value);
    json!({ "SamplingRule": rule })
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

/// The one-clause message the validation envelope carries for a value past a
/// `@length` maximum: the framework's own sentence, over the member path the walk
/// reports and the maximum the model declares.
fn over_the_maximum(submitted: &str, path: &str, max: usize) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at '{path}' failed to satisfy \
         constraint: Member must have length less than or equal to {max}"
    )
}

#[tokio::test]
async fn a_matcher_past_its_modelled_maximum_is_refused_in_the_validation_envelope() {
    let xray = Xray::new();

    // (how far past the declared maximum the submitted value reaches)
    let overshoots: [usize; 2] = [1, 3];

    for matcher in MATCHERS {
        for overshoot in overshoots {
            let length = matcher.max + overshoot;
            let case = format!(
                "{} at {length} characters (declared maximum {})",
                matcher.member, matcher.max
            );
            let name = format!(
                "matcher-{}-{length}",
                matcher.member.to_ascii_lowercase().replace("::", "-")
            );
            let submitted = value_of(matcher, length);

            let refused = xray
                .call(
                    "/CreateSamplingRule",
                    &create_body(&name, matcher.member, &submitted),
                )
                .await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: expected 400 ValidationException from the create, got {refused:?}"
            );
            let expected = over_the_maximum(
                &submitted,
                &format!("samplingRule.{}", matcher.reported_as),
                matcher.max,
            );
            assert_eq!(
                refused.message(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message()
            );
            assert_eq!(
                listed_rule(&xray, &name).await,
                Value::Null,
                "case {case:?}: expected the refused create to store nothing"
            );

            // The same value through the UPDATE document, which declares the same
            // bound on the same member: refused the same way, under that
            // document's own member path.
            let refused = xray
                .call(
                    "/UpdateSamplingRule",
                    &json!({
                        "SamplingRuleUpdate": {
                            "RuleName": name,
                            "FixedRate": 0.5,
                            matcher.member: submitted,
                        }
                    }),
                )
                .await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: expected 400 ValidationException from the update, got {refused:?}"
            );
            let expected = over_the_maximum(
                &submitted,
                &format!("samplingRuleUpdate.{}", matcher.reported_as),
                matcher.max,
            );
            assert_eq!(
                refused.message(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message()
            );
        }
    }
}

#[tokio::test]
async fn a_matcher_at_its_modelled_maximum_is_served_and_echoed_verbatim() {
    let xray = Xray::new();

    for matcher in MATCHERS {
        let case = format!(
            "{} at its declared maximum of {}",
            matcher.member, matcher.max
        );
        let name = format!(
            "atmax-{}",
            matcher.member.to_ascii_lowercase().replace("::", "-")
        );
        let submitted = value_of(matcher, matcher.max);

        let created = xray
            .call(
                "/CreateSamplingRule",
                &create_body(&name, matcher.member, &submitted),
            )
            .await;
        assert_eq!(
            (created.status, created.error_type.as_deref()),
            (200, None),
            "case {case:?}: expected the create to be served, got {created:?}"
        );
        let stored = recorded_rule(&created);
        assert_eq!(
            stored.get(matcher.member).and_then(Value::as_str),
            Some(submitted.as_str()),
            "case {case:?}: expected {submitted:?} echoed verbatim, got {stored:?}"
        );

        // The stored rule, read back through the reader every X-Ray SDK uses.
        let listed = listed_rule(&xray, &name).await;
        assert_eq!(
            listed.get(matcher.member).and_then(Value::as_str),
            Some(submitted.as_str()),
            "case {case:?}: expected the listed rule to carry {submitted:?}, got {listed:?}"
        );

        let deleted = xray
            .call("/DeleteSamplingRule", &json!({ "RuleName": name }))
            .await;
        assert_eq!(
            (deleted.status, deleted.error_type.as_deref()),
            (200, None),
            "case {case:?}: expected the delete to be served, got {deleted:?}"
        );
    }
}

#[tokio::test]
async fn every_other_bound_of_the_same_documents_also_refuses() {
    // The bounds of the same two documents that are not a matcher's maximum, each
    // in the same validation envelope, so the rule is shown to be every declared
    // bound rather than one class of them.
    let xray = Xray::new();

    // 33 characters: one past `RuleName`'s declared maximum of 32
    // (`smithy_query(query="shape",shape="RuleName")`).
    let long_name = "r".repeat(33);
    // 33 characters: one past `AttributeValue`'s declared maximum of 32
    // (`smithy_query(query="shape",shape="AttributeMap")`).
    let long_attribute = "a".repeat(33);

    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the rule name past its maximum",
            "/CreateSamplingRule",
            create_body(&long_name, "ServiceName", "*"),
        ),
        (
            "an attribute value past its maximum",
            "/CreateSamplingRule",
            {
                let mut body = create_body("attribute-bound", "ServiceName", "*");
                body["SamplingRule"]["Attributes"] = json!({ "channel": long_attribute });
                body
            },
        ),
        (
            "the priority past its range",
            "/CreateSamplingRule",
            {
                let mut body = create_body("priority-bound", "ServiceName", "*");
                body["SamplingRule"]["Priority"] = json!(10_000);
                body
            },
        ),
        (
            "an attribute value past its maximum on the update document",
            "/UpdateSamplingRule",
            json!({
                "SamplingRuleUpdate": {
                    "RuleName": "attribute-bound",
                    "Attributes": { "channel": long_attribute },
                }
            }),
        ),
    ];

    for (case, path, body) in rows {
        let refused = xray.call(path, &body).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {refused:?}"
        );
    }
}
