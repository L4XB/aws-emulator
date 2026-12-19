// SPDX-License-Identifier: CC0-1.0

//! Convert the map form of an enhanced subscription filter to an OR of AND groups.
//! See <https://docs.aws.amazon.com/appsync/latest/devguide/transformation-helpers-in-utils-transform-js.html>.
//! The caller decides whether to install the result for publications or invalidations.

use ::serde_json::{json, Value as Json};
use ::std::collections::BTreeSet;

use super::super::{weigh, MAX_VALUE_BYTES};

// Bound the intermediate product separately. A short sequence of binary alternatives
// can exceed the mapping runtime's value budget before a single operand is copied.
const MAX_TERMS: usize = 1024;
const MAX_DEPTH: usize = 16;
const INVALID: &str = "Invalid subscription filter.";
const TOO_LARGE: &str = "Subscription filter expansion exceeds the evaluation limit.";

#[derive(Clone, Copy)]
struct Rule<'a> {
    field: &'a str,
    operator: &'a str,
    value: &'a Json,
}

type Groups<'a> = Vec<Vec<Rule<'a>>>;

fn join<'a>(
    mut left: Groups<'a>,
    right: Groups<'a>,
    either: bool,
) -> Result<Groups<'a>, &'static str> {
    // An ignored field contributes no branch, including inside an OR.
    if left.is_empty() {
        return Ok(right);
    }
    if right.is_empty() {
        return Ok(left);
    }
    let a: usize = left.iter().map(Vec::len).sum();
    let b: usize = right.iter().map(Vec::len).sum();
    if either {
        if a + b > MAX_TERMS {
            return Err(TOO_LARGE);
        }
        left.extend(right);
        return Ok(left);
    }
    if a * right.len() + b * left.len() > MAX_TERMS {
        return Err(TOO_LARGE);
    }
    let mut product = Vec::with_capacity(left.len() * right.len());
    for first in &left {
        for second in &right {
            product.push(first.iter().chain(second).copied().collect());
        }
    }
    Ok(product)
}

fn field_rules<'a>(
    name: &'a str,
    conditions: &'a Json,
    strict: bool,
) -> Result<Groups<'a>, &'static str> {
    let operators = conditions.as_object().ok_or(INVALID)?;
    if name.is_empty() || operators.is_empty() || (strict && operators.len() != 1) {
        return Err(INVALID);
    }
    if operators.len() > MAX_TERMS {
        return Err(TOO_LARGE);
    }
    operators
        .iter()
        .map(|(operator, value)| {
            match operator.as_str() {
                "eq" | "ne" | "le" | "ge" | "lte" | "gte" | "lt" | "gt" | "beginsWith"
                | "contains" | "notContains"
                    if !value.is_object() && !value.is_array() =>
                {
                    ()
                }
                "in" | "notIn" | "containsAny" if value.is_array() => (),
                "between" if value.as_array().is_some_and(|pair| pair.len() == 2) => (),
                _ => return Err(INVALID),
            }
            Ok(vec![Rule {
                field: name,
                operator,
                value,
            }])
        })
        .collect()
}

fn expression<'a>(
    input: &'a Json,
    ignored: &BTreeSet<&str>,
    depth: usize,
) -> Result<Groups<'a>, &'static str> {
    if depth > MAX_DEPTH {
        return Err(TOO_LARGE);
    }
    let mut groups = Vec::new();
    for (name, value) in input.as_object().ok_or(INVALID)? {
        let term = match name.as_str() {
            "and" | "or" => {
                let children = value.as_array().filter(|v| !v.is_empty()).ok_or(INVALID)?;
                let mut terms = Vec::new();
                for child in children {
                    terms = join(terms, expression(child, ignored, depth + 1)?, name == "or")?;
                }
                terms
            }
            field if ignored.contains(field) => continue,
            field => field_rules(field, value, false)?,
        };
        groups = join(groups, term, false)?;
    }
    Ok(groups)
}

/// Expand nested logic with borrowed operands. Copy values only within the runtime budget.
pub(super) fn transform(args: &[Json]) -> Result<Json, &'static str> {
    if args.is_empty() || args.len() > 3 {
        return Err(INVALID);
    }
    let mut ignored = BTreeSet::new();
    if let Some(fields) = args.get(1) {
        for field in fields.as_array().ok_or(INVALID)? {
            ignored.insert(field.as_str().ok_or(INVALID)?);
        }
    }
    let mut groups = expression(&args[0], &ignored, 0)?;
    if let Some(rules) = args.get(2) {
        let mut alternatives = Vec::new();
        for (name, value) in rules.as_object().ok_or(INVALID)? {
            if matches!(name.as_str(), "and" | "or") {
                return Err(INVALID);
            }
            alternatives = join(alternatives, field_rules(name, value, true)?, true)?;
        }
        groups = join(groups, alternatives, false)?;
    }
    let mut budget = MAX_VALUE_BYTES;
    let mut objects = Vec::with_capacity(groups.len());
    for group in groups {
        let mut filters = Vec::with_capacity(group.len());
        for rule in group {
            let bytes = weigh(rule.value, 5).map_err(|_| TOO_LARGE)?;
            budget = budget
                .checked_sub(bytes + rule.field.len() + rule.operator.len())
                .ok_or(TOO_LARGE)?;
            filters.push(
                json!({"fieldName": rule.field, "operator": rule.operator, "value": rule.value}),
            );
        }
        objects.push(json!({"filters": filters}));
    }
    let result = json!({"filterGroup": objects});
    weigh(&result, 0).map_err(|_| TOO_LARGE)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::graphql_api::subscription_filters::accepts;

    fn built(args: &[Json]) -> Json {
        transform(args).expect("well-formed filter")
    }

    fn matches_filter(filter: &Json, event: &Json) -> bool {
        accepts(filter.get("filterGroup"), event)
    }

    #[test]
    fn nested_and_or_reach_the_publication_reader() {
        let filter = built(&[json!({
            "level": {"lte": 2, "gte": 5},
            "and": [
                {"record.state": {"eq": "ready"}},
                {"or": [{"zone": {"in": ["a", "b"]}}, {"priority": {"gt": 5}}]}
            ]
        })]);
        assert_eq!(filter["filterGroup"].as_array().map(Vec::len), Some(4));
        for level in 1..=6 {
            for state in ["ready", "waiting"] {
                for zone in ["a", "b", "c"] {
                    for priority in [5, 6] {
                        let event = json!({"level":level, "record":{"state":state}, "zone":zone, "priority":priority});
                        let wanted = (level <= 2 || level >= 5)
                            && state == "ready"
                            && (zone != "c" || priority > 5);
                        assert_eq!(matches_filter(&filter, &event), wanted, "{event}");
                    }
                }
            }
        }
    }

    #[test]
    fn ignored_input_fields_do_not_remove_strict_rules_or_create_a_wildcard() {
        let filter = built(&[
            json!({"or":[{"label":{"eq":"old"}},{"state":{"eq":"ready"}}]}),
            json!(["label"]),
            json!({"label":{"eq":"current"},"group":{"eq":"editor"}}),
        ]);
        assert_eq!(filter["filterGroup"].as_array().map(Vec::len), Some(2));
        for state in ["ready", "draft"] {
            for label in ["current", "old"] {
                for group in ["reader", "editor"] {
                    let event = json!({"state":state,"label":label,"group":group});
                    assert_eq!(
                        matches_filter(&filter, &event),
                        state == "ready" && (label == "current" || group == "editor")
                    );
                }
            }
        }
        let input = json!({"label":{"eq":"old"}});
        let empty = built(&[input.clone(), json!(["label"])]);
        assert_eq!(empty, json!({"filterGroup":[]}));
        let only = built(&[input, json!(["label"]), json!({"label":{"eq":"active"}})]);
        assert!(matches_filter(&only, &json!({"label":"active"})));
        assert!(!matches_filter(&only, &json!({"label":"old"})));
    }

    #[test]
    fn malformed_subexpressions_cannot_disappear() {
        for args in [
            vec![],
            vec![Json::Null],
            vec![json!({"or":{}})],
            vec![json!({"and":[]})],
            vec![json!({"name":"reader"})],
            vec![json!({"age":{"between":[10]}})],
            vec![json!({"dept":{"misspelled":5}})],
            vec![json!({}), json!([5])],
            vec![json!({}), json!([]), json!({"or":[{"name":{"eq":"team"}}]})],
            vec![
                json!({}),
                json!([]),
                json!({"name":{"eq":"team","ne":"org"}}),
            ],
        ] {
            assert_eq!(transform(&args), Err(INVALID), "{args:?}");
        }
    }

    #[test]
    fn reject_excessive_depth_and_multiplication_before_copying_values() {
        let pair = json!({"temperature":{"le":0,"ge":90}});
        let mut nested = pair.clone();
        for _ in 0..=MAX_DEPTH {
            nested = json!({"and":[nested]});
        }
        assert_eq!(transform(&[nested]), Err(TOO_LARGE));
        let product = json!({"and":vec![pair;32]});
        assert_eq!(transform(&[product]), Err(TOO_LARGE));
        let oversized = json!({"or":[{"a":{"eq":1}},{"b":{"eq":1}}],"text":{"eq":"x".repeat(MAX_VALUE_BYTES/2)}});
        assert_eq!(transform(&[oversized]), Err(TOO_LARGE));
    }
}
