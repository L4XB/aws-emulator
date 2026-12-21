// SPDX-License-Identifier: CC0-1.0

//! WHAT a constraint clause of this control plane quotes in its value half.
//!
//! The rule under test, over the whole class of constrained members rather than the one
//! request a recording carried: the value half of a clause states the value the REQUEST
//! carried, rendered the way that kind of value renders — a list as `[<element>, …]` and an
//! empty one as `[]`, a map as `{<key>=<value>, …}` and an empty one as `{}`, a string whole
//! however long it was. What it is NOT is a SUMMARY of the value: neither the count the
//! framework's validating walk keeps for a collection it has no text rendering of
//! (`<n> items`, `<n> entries`) nor the prefix-plus-byte-count it keeps for a value past its
//! own echo ceiling. Those are wire text no caller ever sent, so a client, a test or a
//! support tool reading the message cannot tell WHICH value was rejected.
//!
//! The rows differ along the kind of collection (a list of enums, of ids, of ARNs, of tag
//! keys, a map), along where the request carries it (a JSON body member, a nested structure
//! member, a repeated query parameter), along the bound that was broken (the declared
//! minimum and the declared maximum), along the collection's size (empty, one past the
//! maximum) and along the operation that binds it. Every bound is the model's own
//! (`smithy_query(query="shape", shape="NonEmptyDiscoverySourceList,ManagedApiIdList,RuleFilterValueList,ProductPageArnList,Tags,TagKeys")`).

use serde_json::{json, Value};

use crate::product_harness::{encode, Answer, Emulator, ACCOUNT_ID, REGION};

/// The error code this service's model declares for an invalid request
/// (`smithy_query(query="shape", shape="BadRequestException")`, `@httpError 400`).
const BAD_REQUEST: &str = "BadRequestException";

/// The opening AWS puts on a refusal carrying one broken constraint.
const ONE_ERROR: &str = "1 validation error detected: ";

/// `NonEmptyDiscoverySourceList`'s modelled `@length` floor.
const DISCOVERY_SOURCES_MIN: usize = 1;

/// `ManagedApiIdList`'s modelled `@length` bounds.
const MANAGED_API_IDS_MIN: usize = 1;
const MANAGED_API_IDS_MAX: usize = 25;

/// `RuleFilterValueList`'s modelled `@length` ceiling.
const RULE_FILTER_VALUES_MAX: usize = 10;

/// `ProductPageArnList`'s modelled `@length` ceiling.
const PRODUCT_PAGE_ARNS_MAX: usize = 40;

/// `Tags`' modelled `@length` floor.
const TAGS_MIN: usize = 1;

/// `TagKeys`' modelled `@length` ceiling.
const TAG_KEYS_MAX: usize = 50;

/// `count` well-formed Managed API ids (`ManagedApiId`: `^[a-z0-9]+$`, 10..30 characters).
fn managed_api_ids(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("api{at:08}")).collect()
}

/// `count` rule-filter values (`RuleFilterValue`: `^\S+$`, 1..4096 characters).
fn rule_filter_values(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("/v1/r{at}")).collect()
}

/// `count` product-page ARNs of one product, each satisfying `ProductPageArn`.
fn product_page_arns(product_id: &str, count: usize) -> Vec<String> {
    (0..count)
        .map(|at| {
            format!(
                "arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}/productpages/pg{at:08}"
            )
        })
        .collect()
}

/// `count` tag keys (`TagKey`: 1..128 characters).
fn tag_keys(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("tag{at:03}")).collect()
}

/// `elements` as an AWS constraint clause quotes a list.
fn as_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// The requirement half of a clause about a collection below its declared minimum.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement half of a clause about a collection above its declared maximum.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// Assert `answer` is the modelled refusal quoting `value` at `member` for `requirement`.
fn assert_clause(case: &str, answer: &Answer, value: &str, member: &str, requirement: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: a broken constraint must answer 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {:?}",
        answer.body
    );
    let expected = format!(
        "{ONE_ERROR}Value '{value}' at '{member}' failed to satisfy constraint: {requirement}"
    );
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
    assert!(
        !answer.message().contains(" items'") && !answer.message().contains(" entries'"),
        "case {case:?}: a count summary is text no caller sent, got {:?}",
        answer.message()
    );
}

/// A clause about a COLLECTION member quotes the collection the request carried, whichever
/// bound it broke and whichever kind of collection it is.
#[tokio::test]
async fn a_collection_clause_quotes_the_collection_that_was_sent() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Collection clauses").await;
    let resource_arn =
        format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}");

    let too_many_ids = managed_api_ids(MANAGED_API_IDS_MAX + 1);
    let too_many_values = rule_filter_values(RULE_FILTER_VALUES_MAX + 1);
    let too_many_arns = product_page_arns(&product_id, PRODUCT_PAGE_ARNS_MAX + 1);
    let too_many_keys = tag_keys(TAG_KEYS_MAX + 1);

    // (case, method, uri, body, the quoted value, the member path, the requirement)
    let rows: Vec<(&str, &str, String, Value, String, &str, String)> = vec![
        (
            "an empty discoverySources list, below its floor",
            "PUT",
            "/discovery-configuration".to_string(),
            json!({"discoverySources": []}),
            "[]".to_string(),
            "discoverySources",
            at_least(DISCOVERY_SOURCES_MIN),
        ),
        (
            "an empty managedApiIds list, below its floor",
            "POST",
            format!("/products/{}/associate", encode(&product_id)),
            json!({"managedApiIds": []}),
            "[]".to_string(),
            "managedApiIds",
            at_least(MANAGED_API_IDS_MIN),
        ),
        (
            "one managed API id past the list ceiling",
            "POST",
            format!("/products/{}/associate", encode(&product_id)),
            json!({"managedApiIds": too_many_ids}),
            as_list(&too_many_ids),
            "managedApiIds",
            at_most(MANAGED_API_IDS_MAX),
        ),
        (
            "one id past the ceiling on the mirror operation",
            "POST",
            format!("/products/{}/disassociate", encode(&product_id)),
            json!({"managedApiIds": too_many_ids}),
            as_list(&too_many_ids),
            "managedApiIds",
            at_most(MANAGED_API_IDS_MAX),
        ),
        (
            "one rule-filter value past the ceiling, nested two structures deep",
            "POST",
            "/products".to_string(),
            json!({
                "displayName": "Rule based",
                "apiSelectionConfiguration": {
                    "apiSelectionMode": "RULE_BASED",
                    "ruleFilters": [{"key": "PATH", "values": too_many_values}],
                },
            }),
            as_list(&too_many_values),
            "apiSelectionConfiguration.ruleFilters.1.member.values",
            at_most(RULE_FILTER_VALUES_MAX),
        ),
        (
            "one product page ARN past the ceiling, nested in displayOrder",
            "PATCH",
            format!("/products/{}", encode(&product_id)),
            json!({"displayOrder": {"productPageArns": too_many_arns}}),
            as_list(&too_many_arns),
            "displayOrder.productPageArns",
            at_most(PRODUCT_PAGE_ARNS_MAX),
        ),
        (
            "an empty tag map, below its floor",
            "POST",
            format!("/tags/{}", encode(&resource_arn)),
            json!({"tags": {}}),
            "{}".to_string(),
            "tags",
            at_least(TAGS_MIN),
        ),
        (
            "one tag key past the ceiling, bound to the query string",
            "DELETE",
            format!(
                "/tags/{}?{}",
                encode(&resource_arn),
                too_many_keys
                    .iter()
                    .map(|key| format!("tagKeys={}", encode(key)))
                    .collect::<Vec<String>>()
                    .join("&")
            ),
            Value::Null,
            as_list(&too_many_keys),
            "tagKeys",
            at_most(TAG_KEYS_MAX),
        ),
    ];

    for (case, method, uri, body, value, member, requirement) in &rows {
        let answer = emulator.call(method, uri, body).await;
        assert_clause(case, &answer, value, member, requirement);
    }
}

/// A value past the walk's own echo ceiling is quoted WHOLE: the clause reports the input
/// the caller sent, not a prefix of it with the byte count appended.
#[tokio::test]
async fn a_long_value_is_quoted_whole() {
    let emulator = Emulator::new();
    // `ResourceArn` is modelled `@length 20..2048`, so one character past its ceiling is a
    // value far longer than the 256 bytes the framework's walk echoes.
    let over_long = format!("arn:aws:s3:::{}", "z".repeat(2049 - "arn:aws:s3:::".len()));
    assert_eq!(over_long.len(), 2049, "the fixture ARN is one past the ceiling");

    let answer = emulator
        .call(
            "POST",
            "/api-inventory",
            &json!({"filters": {"resourceArn": over_long}}),
        )
        .await;
    assert_clause(
        "a filters ARN one character past its ceiling",
        &answer,
        &over_long,
        "filters.resourceArn",
        "Member must have length less than or equal to 2048",
    );
    assert!(
        !answer.message().contains("bytes]"),
        "the clause quotes the value, not a byte count, got {:?}",
        answer.message()
    );
}

/// A collection INSIDE its declared bounds earns no clause about itself, so what the rows
/// above assert is the bound and not the size class.
#[tokio::test]
async fn a_collection_within_its_bounds_states_no_clause_about_itself() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Within bounds").await;

    // Exactly at each declared bound: the most ids the list admits, and the most values one
    // rule filter admits.
    let at_the_id_maximum = managed_api_ids(MANAGED_API_IDS_MAX);
    let associated = emulator
        .call(
            "POST",
            &format!("/products/{}/associate", encode(&product_id)),
            &json!({"managedApiIds": at_the_id_maximum}),
        )
        .await;
    assert_ne!(
        associated.status, 400,
        "case \"the most ids the list admits\": the list is within its bound, got {} with {:?}",
        associated.status, associated.body
    );

    let created = emulator
        .create_product(&json!({
            "displayName": "At the value ceiling",
            "apiSelectionConfiguration": {
                "apiSelectionMode": "RULE_BASED",
                "ruleFilters": [{
                    "key": "PATH",
                    "values": rule_filter_values(RULE_FILTER_VALUES_MAX),
                }],
            },
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "case \"the most values one filter admits\": the list is within its bound, got {} \
         with {:?}",
        created.status, created.body
    );
}
