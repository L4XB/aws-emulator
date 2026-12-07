// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a constraint clause stated about a COLLECTION member.
//!
//! RULE under test, over the whole class of collection members rather than one recorded
//! request: **when a request breaks the `@length` bound the model declares on a LIST member,
//! the clause states the collection the request carried — the elements in order, in brackets,
//! each structure printed over every member its shape declares — in the same place a clause
//! about a scalar member states the scalar.** Nothing else about the clause is this service's:
//! the envelope (`<n> validation error(s) detected: `), the lowerCamel member path and the
//! requirement half (`Member must have length less than or equal to <max>` /
//! `… greater than or equal to <min>`) are the framework's own, and every bound is the model's.
//!
//! What it is NOT: the count summary the framework's validating walk keeps for a value it has
//! no text rendering of (`<n> items`), nor that summary's value half dropped altogether
//! (`Value at '<member>' …`). Neither is text any caller sent, so a client, a test or a
//! support tool reading the message cannot tell WHICH value was rejected.
//!
//! The rows differ along what the rule generalises over: the operation and the member, the
//! bound that was broken (the declared minimum and the declared maximum), the element kind (a
//! list of scalars and a list of structures), which optional members of a structure element the
//! request filled, and the SIZE of the collection — empty, one past a bound of five, one past a
//! bound of ten, and one past the ten thousand `ComplianceItemEntryList` admits, which is the
//! recorded case. Every bound is read off the model
//! (`smithy_query(query="operation",operation="GetParameters,DeleteParameters,ListComplianceItems,SendCommand,PutComplianceItems")`:
//! `ParameterNameList` 1..10, `ComplianceResourceIdList` 1.., `Targets` 0..5,
//! `ComplianceItemEntryList` 0..10000).
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.
//!
//! The last suite pins the other half of the one ceiling the collection rule rests on: a clause
//! about a LONG SCALAR quotes the whole value the request carried, at every length past the
//! member's own bound, rather than the elision the framework's walk stored.

use serde_json::{json, Value};

use crate::parameter_store::{call, error_code, error_message, router};

/// The wire error code every boundary refusal of this service travels with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@length` maximum `ComplianceItemEntryList` declares, which the `Items` rows below are
/// read from (`smithy_query(query="shape",shape="ComplianceItemEntryList")`).
const MAX_COMPLIANCE_ITEM_ENTRIES: usize = 10_000;

/// `elements` as a constraint clause quotes a list.
fn as_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// The requirement half of a clause about a collection above its declared maximum.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement half of a clause about a collection below its declared minimum.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The whole message one clause is stated in: the framework's envelope over the clause that
/// quotes `collection` at `member`.
fn one_violation(collection: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{collection}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// `count` parameter names, each inside the `ParameterName` constraints, so the only rule a
/// request carrying them breaks is the list's own bound.
fn parameter_names(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("/Clause/n-{at:04}")).collect()
}

/// `count` compliance item entries carrying only the two members `ComplianceItemEntry`
/// requires, with `severity` and `status` on each.
fn minimal_items(count: usize, severity: &str, status: &str) -> Value {
    Value::Array(
        (0..count)
            .map(|_| json!({ "Severity": severity, "Status": status }))
            .collect(),
    )
}

/// How such an entry is printed inside a quoted collection: the shape's name over every member
/// it declares, in declaration order, with the members the request left unset stated as `null`.
fn printed_minimal_item(severity: &str, status: &str) -> String {
    format!(
        "ComplianceItemEntry(id=null, title=null, severity={severity}, status={status}, \
         details=null)"
    )
}

/// RULE: a clause about a list member quotes the list the request carried, whatever the
/// element kind, the bound that was broken or the member it is stated at.
#[tokio::test]
async fn a_list_length_clause_quotes_the_list_that_was_sent() {
    let router = router();

    let over_the_name_maximum = parameter_names(11);
    let over_the_target_maximum: Vec<String> = (0..6)
        .map(|at| format!("Target(key=tag:Group, values=[g-{at}])"))
        .collect();
    let targets: Vec<Value> = (0..6)
        .map(|at| json!({ "Key": "tag:Group", "Values": [format!("g-{at}")] }))
        .collect();

    // (case, operation, request, member path, the collection as the clause quotes it, requirement)
    let rows: Vec<(&str, &str, Value, &str, String, String)> = vec![
        // ---- a list of scalars, one past its declared maximum ----
        (
            "GetParameters one name past the maximum",
            "GetParameters",
            json!({ "Names": over_the_name_maximum.clone() }),
            "names",
            as_list(&over_the_name_maximum),
            at_most(10),
        ),
        // ---- the same shape on another operation ----
        (
            "DeleteParameters one name past the maximum",
            "DeleteParameters",
            json!({ "Names": over_the_name_maximum.clone() }),
            "names",
            as_list(&over_the_name_maximum),
            at_most(10),
        ),
        // ---- the same member, below its declared minimum: the EMPTY list is quoted ----
        (
            "GetParameters with no names at all",
            "GetParameters",
            json!({ "Names": [] }),
            "names",
            "[]".to_string(),
            at_least(1),
        ),
        (
            "DeleteParameters with no names at all",
            "DeleteParameters",
            json!({ "Names": [] }),
            "names",
            "[]".to_string(),
            at_least(1),
        ),
        // ---- a different member, floor only, on a read of this service's compliance plane ----
        (
            "ListComplianceItems with no resource ids",
            "ListComplianceItems",
            json!({ "ResourceIds": [] }),
            "resourceIds",
            "[]".to_string(),
            at_least(1),
        ),
        // ---- a list of STRUCTURES, one past its declared maximum ----
        (
            "SendCommand one target past the maximum",
            "SendCommand",
            json!({ "DocumentName": "AWS-RunShellScript", "Targets": targets }),
            "targets",
            as_list(&over_the_target_maximum),
            at_most(5),
        ),
    ];

    for (case, operation, request, member, collection, requirement) in &rows {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a list outside its modelled bound is the boundary refusal, got \
             {status} with {body}"
        );
        let stated = error_message(&body);
        let expected = one_violation(collection, member, requirement);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the clause to quote the list that was sent, got {stated:?}"
        );
        assert!(
            !stated.contains(" items'"),
            "case {case:?}: a count summary is text no caller sent, got {stated:?}"
        );
    }
}

/// RULE, at the collection this service's model bounds the largest: a `PutComplianceItems`
/// whose `Items` list is one entry past its modelled maximum is refused with a clause quoting
/// every entry the request carried — the recorded case, and the one every row above
/// generalises from.
///
/// The rows differ along which optional members of the entries the request filled and along
/// the enumerated values they carry; the collection is quoted whole either way.
#[tokio::test]
async fn an_items_list_past_its_modelled_maximum_is_quoted_whole() {
    let router = router();
    let over_the_maximum = MAX_COMPLIANCE_ITEM_ENTRIES + 1;

    let titled: Value = Value::Array(
        (0..over_the_maximum)
            .map(|at| {
                json!({
                    "Id": format!("kb-{at:05}"),
                    "Title": "a patch",
                    "Severity": "HIGH",
                    "Status": "COMPLIANT",
                })
            })
            .collect(),
    );
    let printed_titled: Vec<String> = (0..over_the_maximum)
        .map(|at| {
            format!(
                "ComplianceItemEntry(id=kb-{at:05}, title=a patch, severity=HIGH, \
                 status=COMPLIANT, details=null)"
            )
        })
        .collect();

    // (case, the items the put carries, the entries as the clause prints them)
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "entries carrying only the members the shape requires",
            minimal_items(over_the_maximum, "LOW", "NON_COMPLIANT"),
            (0..over_the_maximum)
                .map(|_| printed_minimal_item("LOW", "NON_COMPLIANT"))
                .collect(),
        ),
        (
            "entries carrying another severity and status",
            minimal_items(over_the_maximum, "CRITICAL", "COMPLIANT"),
            (0..over_the_maximum)
                .map(|_| printed_minimal_item("CRITICAL", "COMPLIANT"))
                .collect(),
        ),
        (
            "entries whose optional id and title the request filled",
            titled,
            printed_titled,
        ),
    ];

    for (case, items, printed) in rows {
        let (status, body) = call(
            &router,
            "PutComplianceItems",
            &json!({
                "ResourceId": "i-0123456789abcdef0",
                "ResourceType": "ManagedInstance",
                "ComplianceType": "Patch",
                "ExecutionSummary": { "ExecutionTime": 1_700_000_000_i64 },
                "Items": items,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a list past its modelled bound is the boundary refusal, got {status}"
        );
        let stated = error_message(&body);
        let expected = one_violation(
            &as_list(&printed),
            "items",
            &at_most(MAX_COMPLIANCE_ITEM_ENTRIES),
        );
        // Compared without printing either message, which quotes ten thousand entries: the
        // head, the tail and the entry count say which half differs.
        assert!(
            stated == expected,
            "case {case:?}: expected a clause quoting all {} entries ({} characters), got {} \
             characters, {} entries, head {:?}, tail {:?}",
            printed.len(),
            expected.len(),
            stated.len(),
            stated.matches("ComplianceItemEntry(").count(),
            stated.chars().take(96).collect::<String>(),
            stated.chars().rev().take(96).collect::<String>(),
        );
    }
}

/// The other half of the one ceiling the shared walk takes from this service: a clause about a
/// LONG SCALAR quotes the value the request carried, however long that value was, where the
/// framework's own walk stored a 256-byte elision of it.
///
/// The rows differ along the length of the value — just past the member's own bound, past the
/// framework's elision, and past the flat ceiling the shared walk would otherwise hold a quoted
/// value to — so the clause is one rule across the class rather than a cliff at some size.
#[tokio::test]
async fn a_long_scalar_clause_quotes_the_whole_value_that_was_sent() {
    let router = router();
    // `ComplianceItemContentHash` is `@length 0..256`
    // (`smithy_query(query="operation",operation="PutComplianceItems")`), so every value below
    // breaks that one bound and nothing else.
    let bound = 256;

    // (case, how many characters the value carries)
    let rows: &[(&str, usize)] = &[
        ("one character past the member's bound", 257),
        ("past the framework's own 256-byte elision", 1_024),
        ("past the flat ceiling of the shared walk", 32 * 1_024),
    ];

    for (case, carried) in rows {
        let value = "h".repeat(*carried);
        let (status, body) = call(
            &router,
            "PutComplianceItems",
            &json!({
                "ResourceId": "i-0123456789abcdef0",
                "ResourceType": "ManagedInstance",
                "ComplianceType": "Patch",
                "ExecutionSummary": { "ExecutionTime": 1_700_000_000_i64 },
                "ItemContentHash": value,
                "Items": minimal_items(1, "LOW", "COMPLIANT"),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a value past its modelled bound is the boundary refusal, got {status}"
        );
        let stated = error_message(&body);
        let expected = one_violation(&value, "itemContentHash", &at_most(bound));
        assert!(
            stated == expected,
            "case {case:?}: expected the clause to quote all {carried} characters ({} in the \
             message), got {} characters, head {:?}, tail {:?}",
            expected.len(),
            stated.len(),
            stated.chars().take(72).collect::<String>(),
            stated.chars().rev().take(72).collect::<String>(),
        );
    }
}

/// The other side of the same rule: a list AT its declared maximum breaks no modelled bound, so
/// it is never answered with a clause about that member — the bound is the model's own, and it
/// is not off by one.
#[tokio::test]
async fn a_list_at_its_modelled_maximum_states_no_clause_about_itself() {
    let router = router();

    // (case, operation, request)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "GetParameters at the maximum",
            "GetParameters",
            json!({ "Names": parameter_names(10) }),
        ),
        (
            "DeleteParameters at the maximum",
            "DeleteParameters",
            json!({ "Names": parameter_names(10) }),
        ),
        (
            "PutComplianceItems at the maximum",
            "PutComplianceItems",
            json!({
                "ResourceId": "i-0123456789abcdef0",
                "ResourceType": "ManagedInstance",
                "ComplianceType": "Patch",
                "ExecutionSummary": { "ExecutionTime": 1_700_000_000_i64 },
                "Items": minimal_items(MAX_COMPLIANCE_ITEM_ENTRIES, "LOW", "COMPLIANT"),
            }),
        ),
    ];

    for (case, operation, request) in &rows {
        let (status, body) = call(&router, operation, request).await;
        let stated = error_message(&body);
        assert_ne!(
            error_code(&body).as_str(),
            VALIDATION_EXCEPTION,
            "case {case:?}: a list at its modelled maximum breaks no bound, got {status} with \
             {stated:?}"
        );
    }
}
