// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListEventTriggers`: the listing of the event triggers a domain
//! holds.
//!
//! The rule under test: the listing reports every event trigger of the domain it addressed
//! and no other domain's, in `EventTriggerName` order, each item projected from the same
//! stored record the reader serves, with `MaxResults` bounding the page and `NextToken`
//! resuming the order exactly once; it REPORTS, so a repeated listing answers the same and
//! the writes are the only thing that change what it reports. A domain that is not stored is
//! `ResourceNotFoundException` (404), worded as every operation of this surface words an
//! absent domain.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::put_object_type;

/// `CreateEventTrigger` over the wire:
/// `POST /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn create(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/event-triggers/{name}"), body)
        .await
}

/// `GetEventTrigger` over the wire:
/// `GET /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn get(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/event-triggers/{name}"),
            None,
        )
        .await
}

/// `UpdateEventTrigger` over the wire:
/// `PUT /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn update(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/event-triggers/{name}"),
            Some(body),
        )
        .await
}

/// `DeleteEventTrigger` over the wire:
/// `DELETE /domains/{DomainName}/event-triggers/{EventTriggerName}`.
async fn delete(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/event-triggers/{name}"),
            None,
        )
        .await
}

/// `ListEventTriggers` over the wire: `GET /domains/{DomainName}/event-triggers`, with the
/// paging parameters the model binds to the query string (`max-results`, `next-token`).
async fn list(
    emulator: &Emulator,
    domain: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("max-results={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("next-token={token}"));
    }
    let path = if query.is_empty() {
        format!("/domains/{domain}/event-triggers")
    } else {
        format!("/domains/{domain}/event-triggers?{}", query.join("&"))
    };
    emulator.send("GET", &path, None).await
}

/// Seed `domain` with the profile object type `name`, which an event trigger of that domain
/// can then watch.
async fn seed_object_type(emulator: &Emulator, domain: &str, name: &str) {
    put_object_type(
        emulator,
        domain,
        name,
        json!({ "Description": "a type an event trigger watches" }),
    )
    .await;
}

/// One `EventTriggerConditions` entry: a dimension comparing `field_name` against `values`
/// with `comparison_operator`, combined by `logical_operator`. The enum values are the
/// model's own (`smithy_query(query="shape",
/// shape="EventTriggerLogicalOperator,ComparisonOperator")`).
fn condition(
    logical_operator: &str,
    field_name: &str,
    comparison_operator: &str,
    values: &[&str],
) -> Value {
    json!({
        "EventTriggerDimensions": [{
            "ObjectAttributes": [{
                "Source": "source",
                "FieldName": field_name,
                "ComparisonOperator": comparison_operator,
                "Values": values,
            }],
        }],
        "LogicalOperator": logical_operator,
    })
}

/// The members `EventTriggerSummaryItem` declares, which a listed item carries from the same
/// record the reader serves (`smithy_query(query="shape",
/// shape="EventTriggerSummaryItem")`).
const SUMMARY_MEMBERS: [&str; 6] = [
    "ObjectTypeName",
    "EventTriggerName",
    "Description",
    "CreatedAt",
    "LastUpdatedAt",
    "Tags",
];

/// The `EventTriggerName`s one listing reports, in the order it reported them.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("EventTriggerName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The listed item named `name`, or `Value::Null` when the listing does not report one.
fn listed_item(body: &Value, name: &str) -> Value {
    body.get("Items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("EventTriggerName").and_then(Value::as_str) == Some(name))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// Walk every page of `domain`'s listing with pages of `page_size`, returning the names in
/// the order they were reported.
async fn walk(emulator: &Emulator, domain: &str, page_size: u32) -> Vec<String> {
    let mut walked = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let (status, page) = list(emulator, domain, Some(page_size), token.as_deref()).await;
        assert_eq!(
            status, 200,
            "case {page_size:?}: expected ListEventTriggers 200, got {status} {page:?}"
        );
        let names = listed_names(&page);
        assert!(
            names.len() <= page_size as usize,
            "case {page_size:?}: expected at most {page_size} items, got {names:?}"
        );
        walked.extend(names);
        match page.get("NextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    walked
}

/// RULE: the listing reports every event trigger of the domain it addressed, in
/// `EventTriggerName` order, each item projected from the same record the reader serves, and
/// `MaxResults` with the previous page's `NextToken` walks that order exactly once.
#[tokio::test]
async fn a_listing_reports_the_event_triggers_of_its_domain_in_name_order() {
    let emulator = Emulator::new();
    emulator.create_domain("listdom", 90).await;
    emulator.create_domain("otherdom", 90).await;
    for domain in ["listdom", "otherdom"] {
        seed_object_type(&emulator, domain, "Contact_Record").await;
        seed_object_type(&emulator, domain, "Order_Record").await;
    }

    // The rows differ along what the rule generalises over: the shape of the trigger's
    // name, which object type it watches, whether it carries a description, and whether it
    // carries tags. Created out of order, so what is asserted is the ORDER the listing
    // imposes.
    let rows: Vec<(&str, Value)> = vec![
        (
            "zulu-trigger",
            json!({
                "ObjectTypeName": "Order_Record",
                "Description": "fires last by name",
                "EventTriggerConditions": [condition("ANY", "Amount", "GREATER_THAN", &["100"])],
                "Tags": { "team": "crm", "cost-center": "42" },
            }),
        ),
        (
            "alpha_trigger",
            json!({
                "ObjectTypeName": "Contact_Record",
                "EventTriggerConditions": [condition("ALL", "Channel", "INCLUSIVE", &["web"])],
            }),
        ),
        (
            "Mike",
            json!({
                "ObjectTypeName": "Contact_Record",
                "Description": "an upper-case name sorts before the lower-case ones",
                "EventTriggerConditions": [condition("NONE", "Amount", "LESS_THAN", &["3"])],
            }),
        ),
        (
            "bravo",
            json!({
                "ObjectTypeName": "Order_Record",
                "EventTriggerConditions": [condition("ANY", "Amount", "BETWEEN", &["1", "9"])],
                "Tags": { "team": "ops" },
            }),
        ),
    ];

    for (name, request) in &rows {
        let (status, created) = create(&emulator, "listdom", name, request.clone()).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateEventTrigger 200, got {status} {created:?}"
        );
    }
    // The identity is the (domain, name) PAIR, so another domain's trigger of the same name
    // belongs to no listing but its own.
    let (status, elsewhere) = create(
        &emulator,
        "otherdom",
        "alpha_trigger",
        json!({
            "ObjectTypeName": "Contact_Record",
            "EventTriggerConditions": [condition("ANY", "Amount", "EQUAL", &["7"])],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"another domain's trigger\": expected 200, got {status} {elsewhere:?}"
    );

    let mut expected: Vec<String> = rows.iter().map(|(name, _)| name.to_string()).collect();
    expected.sort();

    let (status, listed) = list(&emulator, "listdom", None, None).await;
    assert_eq!(
        status, 200,
        "case \"one page\": expected ListEventTriggers 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed_names(&listed),
        expected,
        "case \"one page\": expected the domain's triggers in name order, got {:?}",
        listed_names(&listed)
    );
    assert_eq!(
        listed.get("NextToken"),
        None,
        "case \"one page\": expected no NextToken on the last page, got {:?}",
        listed.get("NextToken")
    );

    // Each item is the same record the reader serves, member for member.
    for name in &expected {
        let (status, read) = get(&emulator, "listdom", name).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected GetEventTrigger 200, got {status} {read:?}"
        );
        let item = listed_item(&listed, name);
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                item.get(member),
                read.get(member),
                "case {name:?}: expected the listing's {member} to be the reader's ({:?}), \
                 got {:?}",
                read.get(member),
                item.get(member)
            );
        }
        // A summary carries only the members the model binds to it.
        for member in ["EventTriggerConditions", "SegmentFilter", "EventTriggerLimits"] {
            assert_eq!(
                item.get(member),
                None,
                "case {name:?}: expected no {member} on a summary, got {:?}",
                item.get(member)
            );
        }
    }

    // Paging walks that same order exactly once, whatever the page size: each published
    // bound of `MaxResults` (range 1..100), the number of triggers stored, and the sizes
    // around it.
    for page_size in [1_u32, 2, 3, expected.len() as u32, 100] {
        let walked = walk(&emulator, "listdom", page_size).await;
        assert_eq!(
            walked, expected,
            "case {page_size:?}: expected paging to walk the name order exactly once, got \
             {walked:?}"
        );
    }

    // A listing reports, so a second one answers exactly the same.
    let (status, again) = list(&emulator, "listdom", None, None).await;
    assert_eq!(
        (status, &again),
        (200, &listed),
        "case \"a repeated listing\": a read must not change what a later caller sees"
    );

    // The other domain reports only its own trigger.
    let (status, other) = list(&emulator, "otherdom", None, None).await;
    assert_eq!(
        (status, listed_names(&other)),
        (200, vec!["alpha_trigger".to_string()]),
        "case \"another domain\": expected only that domain's own trigger, got {other:?}"
    );
}

/// RULE: the listing serves the stored records, so an edit and a delete are reported by it —
/// an edited trigger is listed with the members the edit left behind, a deleted one is listed
/// no more, and a domain holding none reports an empty listing with no `NextToken`.
#[tokio::test]
async fn a_listing_follows_the_writes_that_change_what_a_domain_holds() {
    let emulator = Emulator::new();
    emulator.create_domain("walkdom", 90).await;
    seed_object_type(&emulator, "walkdom", "Contact_Record").await;
    seed_object_type(&emulator, "walkdom", "Order_Record").await;

    // A domain that holds no trigger yet lists none.
    let (status, empty) = list(&emulator, "walkdom", None, None).await;
    assert_eq!(
        status, 200,
        "case \"a domain holding none\": expected ListEventTriggers 200, got {status} {empty:?}"
    );
    assert_eq!(
        listed_names(&empty),
        Vec::<String>::new(),
        "case \"a domain holding none\": expected no items, got {empty:?}"
    );
    assert_eq!(
        empty.get("NextToken"),
        None,
        "case \"a domain holding none\": expected no NextToken, got {:?}",
        empty.get("NextToken")
    );

    let names = ["first", "second", "third"];
    for name in names {
        let (status, created) = create(
            &emulator,
            "walkdom",
            name,
            json!({
                "ObjectTypeName": "Contact_Record",
                "Description": format!("the {name} trigger"),
                "EventTriggerConditions": [condition("ANY", "Amount", "EQUAL", &[name])],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateEventTrigger 200, got {status} {created:?}"
        );
    }

    // An edit is reported by the listing, through the same projection the reader answers.
    let (status, edited) = update(
        &emulator,
        "walkdom",
        "second",
        json!({
            "ObjectTypeName": "Order_Record",
            "Description": "the edited description",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an edit\": expected UpdateEventTrigger 200, got {status} {edited:?}"
    );
    let (_, listed) = list(&emulator, "walkdom", None, None).await;
    let item = listed_item(&listed, "second");
    for member in SUMMARY_MEMBERS {
        assert_eq!(
            item.get(member),
            edited.get(member),
            "case \"an edit\": expected the listing's {member} to be the edit's ({:?}), got {:?}",
            edited.get(member),
            item.get(member)
        );
    }

    // A delete is reported by it too: the deleted trigger leaves the listing and every
    // sibling stays, at every page size.
    let mut remaining: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    for name in names {
        let (status, deleted) = delete(&emulator, "walkdom", name).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected DeleteEventTrigger 200, got {status} {deleted:?}"
        );
        remaining.retain(|held| held != name);

        for page_size in [1_u32, 2, 100] {
            let walked = walk(&emulator, "walkdom", page_size).await;
            assert_eq!(
                walked, remaining,
                "case {name:?}/{page_size}: expected the remaining triggers in name order, got \
                 {walked:?}"
            );
        }
    }
}

/// RULE: a listing of a domain that is not stored is `ResourceNotFoundException` (404),
/// worded as every operation bound under `/domains/{DomainName}/event-triggers` words an
/// absent domain.
#[tokio::test]
async fn listing_an_absent_domain_is_not_found() {
    let emulator = Emulator::new();
    emulator.create_domain("here", 90).await;

    for (case, domain) in [
        ("a domain that was never created", "nowhere"),
        ("a domain whose name differs in case", "Here"),
        ("a hyphenated domain that was never created", "not-here-2"),
    ] {
        let (status, refused) = list(&emulator, domain, None, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected ListEventTriggers 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refused:?}"
        );
        let expected = format!("Domain with name {domain} not found");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );
    }
}
