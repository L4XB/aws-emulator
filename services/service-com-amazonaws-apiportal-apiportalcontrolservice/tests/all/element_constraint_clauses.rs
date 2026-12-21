// SPDX-License-Identifier: CC0-1.0

//! WHERE a constraint broken by a COLLECTION's ELEMENTS is stated, and WHAT that clause
//! says.
//!
//! The rule under test, over the whole class of collection members rather than one recorded
//! request: a constraint an ELEMENT of a collection breaks is stated once at the COLLECTION
//! member — `Value '[<element>, …]' at '<the collection member>' failed to satisfy
//! constraint: Member must satisfy constraint: [<every requirement the element shape
//! declares>]` — never at the synthetic `<collection>.<position>.member` path the validating
//! walk reports it at, and never as the one requirement that happened to fail. So two
//! offending elements of one collection, and one element breaking two of its requirements,
//! are each ONE validation error about one member, and the caller is told everything an
//! element of that collection has to satisfy rather than only what the value it sent missed.
//!
//! The requirement set is read off the MODEL, because the refusal carries only the
//! constraints that FAILED — a set read off the violations would be missing the ones the
//! value satisfied — and a `@pattern` in it is quoted the way this service publishes one:
//! the expression a value has to satisfy, without the `^`/`$` pair the model writes around
//! it to demand a whole-string match.
//!
//! The rows differ along which requirement the element breaks (the length floor, the length
//! ceiling, the pattern, and two at once), along how many elements offend (one, two, one
//! among well-formed ones), along where the collection sits (a body member, a nested
//! structure member, a repeated query parameter) and along the operation that binds it.

use serde_json::{json, Value};

use crate::product_harness::{encode, Emulator, ACCOUNT_ID, REGION};

/// The error code this service's model declares for an invalid request.
const BAD_REQUEST: &str = "BadRequestException";

/// The opening AWS puts on a refusal carrying one broken constraint.
const ONE_ERROR: &str = "1 validation error detected: ";

/// Every requirement an element of `ManagedApiIdList` has to satisfy, in the order a clause
/// states them: the `@length` ceiling, its floor, then the `@pattern` — read from
/// `smithy_query(query="shape", shape="ManagedApiIdList")` (`ManagedApiId`: `@length 10..30`,
/// `@pattern ^[a-z0-9]+$`).
fn managed_api_id_set() -> String {
    "Member must satisfy constraint: [Member must have length less than or equal to 30, \
     Member must have length greater than or equal to 10, Member must satisfy regular \
     expression pattern: [a-z0-9]+]"
        .to_string()
}

/// The same set for an element of `TagKeys` (`TagKey`: `@length 1..128`, no `@pattern`).
fn tag_key_set() -> String {
    "Member must satisfy constraint: [Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1]"
        .to_string()
}

/// The same set for an element of `RuleFilterValueList` (`RuleFilterValue`:
/// `@length 1..4096`, `@pattern ^\S+$`).
fn rule_filter_value_set() -> String {
    "Member must satisfy constraint: [Member must have length less than or equal to 4096, \
     Member must have length greater than or equal to 1, Member must satisfy regular \
     expression pattern: \\S+]"
        .to_string()
}

/// `elements` as an AWS constraint clause quotes a collection.
fn as_list(elements: &[&str]) -> String {
    format!("[{}]", elements.join(", "))
}

/// Assert `answer` states ONE clause, at `member`, quoting `value` and nesting `set`.
fn assert_element_clause(case: &str, answer: &crate::product_harness::Answer, value: &str, member: &str, set: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: a broken element constraint must answer 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {:?}",
        answer.body
    );
    let expected =
        format!("{ONE_ERROR}Value '{value}' at '{member}' failed to satisfy constraint: {set}");
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
    assert!(
        !answer.message().contains(".member'"),
        "case {case:?}: the clause names the collection member, not an element position, got \
         {:?}",
        answer.message()
    );
}

/// A constraint an element breaks is stated once at the collection member, over the element
/// shape's whole declared set.
#[tokio::test]
async fn a_constraint_an_element_breaks_is_stated_at_the_collection_member() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Element clauses").await;
    let resource_arn = format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}");
    let associate = format!("/products/{}/associate", encode(&product_id));
    let disassociate = format!("/products/{}/disassociate", encode(&product_id));
    let over_long_value = format!("/{}", "a".repeat(4096));
    let over_long_quoted = over_long_value.clone();

    // (case, method, uri, body, the quoted collection, the member, the element set)
    let rows: Vec<(&str, &str, String, Value, String, &str, String)> = vec![
        (
            "one id below the element length floor",
            "POST",
            associate.clone(),
            json!({"managedApiIds": ["short"]}),
            as_list(&["short"]),
            "managedApiIds",
            managed_api_id_set(),
        ),
        (
            "one id outside the element pattern, on the mirror operation",
            "POST",
            disassociate.clone(),
            json!({"managedApiIds": ["API0000000001"]}),
            as_list(&["API0000000001"]),
            "managedApiIds",
            managed_api_id_set(),
        ),
        (
            "two offending ids, which is still one validation error",
            "POST",
            associate.clone(),
            json!({"managedApiIds": ["short", "API0000000001"]}),
            as_list(&["short", "API0000000001"]),
            "managedApiIds",
            managed_api_id_set(),
        ),
        (
            "one offending id after a well-formed one",
            "POST",
            associate.clone(),
            json!({"managedApiIds": ["api00000001", "Api_0000002"]}),
            as_list(&["api00000001", "Api_0000002"]),
            "managedApiIds",
            managed_api_id_set(),
        ),
        (
            "one id breaking both the floor and the pattern at once",
            "POST",
            associate,
            json!({"managedApiIds": ["A_B"]}),
            as_list(&["A_B"]),
            "managedApiIds",
            managed_api_id_set(),
        ),
        (
            "one empty tag key, below the element floor, bound to the query string",
            "DELETE",
            format!("/tags/{}?tagKeys=&tagKeys=keep", encode(&resource_arn)),
            Value::Null,
            as_list(&["", "keep"]),
            "tagKeys",
            tag_key_set(),
        ),
        (
            "one rule-filter value past the element ceiling, nested two structures deep",
            "POST",
            "/products".to_string(),
            json!({
                "displayName": "Rule based",
                "apiSelectionConfiguration": {
                    "apiSelectionMode": "RULE_BASED",
                    "ruleFilters": [{"key": "PATH", "values": [over_long_value]}],
                },
            }),
            format!("[{over_long_quoted}]"),
            "apiSelectionConfiguration.ruleFilters.1.member.values",
            rule_filter_value_set(),
        ),
    ];

    for (case, method, uri, body, value, member, set) in &rows {
        let answer = emulator.call(method, uri, body).await;
        assert_element_clause(case, &answer, value, member, set);
    }
}

/// The other side of the same rule: a collection whose elements all satisfy the element set
/// earns no such clause, so what the rows above assert is the model's check and not the
/// shape of the request.
#[tokio::test]
async fn elements_inside_the_element_set_earn_no_such_clause() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Inside the element set").await;

    // Each row sits at an edge of `ManagedApiId`'s own bounds: the shortest id it admits and
    // the longest.
    for (case, id) in [
        ("the shortest id the element admits", "a".repeat(10)),
        ("the longest id the element admits", "z".repeat(30)),
    ] {
        let answer = emulator
            .call(
                "POST",
                &format!("/products/{}/associate", encode(&product_id)),
                &json!({"managedApiIds": [id]}),
            )
            .await;
        assert_ne!(
            answer.status, 400,
            "case {case:?}: the element is inside its set, got {} with {:?}",
            answer.status, answer.body
        );
    }
}
