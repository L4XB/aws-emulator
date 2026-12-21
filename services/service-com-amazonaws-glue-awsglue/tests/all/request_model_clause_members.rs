// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two halves of a Glue constraint clause a caller reads its own
//! mistake out of: the VALUE it quotes and the MEMBER PATH it names.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: a constraint clause quotes the value the request carried for the
//! member it names, whatever shape that value had — a collection as its bracketed elements,
//! a long string whole — and names that member at the path the service's own request model
//! spells, reporting one clause per place that model carries the offending value and counting
//! every clause in the envelope. A constraint broken by one ELEMENT of a list is one clause
//! about the list member, over the element shape's whole declared requirement set.
//!
//! The rows differ along what the rule generalises over: which operation carried the member,
//! the member's own shape (a list of names, a list of values, a nested list under a resource
//! definition, a plain name), how far past the bound the request was, how many elements a
//! batch carried, and which position of a list broke its element's constraint. The recorded
//! cases are one row each; the rest are the same rule at other operations and other sizes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::partitions::seed_table;
use crate::wire::{call, constraint_message, emulator, error_code, error_message, ok};

/// The longest a Glue NAME may be: `com.amazonaws.glue#NameString`, `@length` max 255
/// (`smithy_query(query="shape",shape="NameString")`). Written here independently of the
/// service, so the suite pins the bound and not the code.
const MAX_NAME_CHARS: usize = 255;

/// The longest a PARTITION VALUE may be, and the shortest: `com.amazonaws.glue#ValueString`,
/// `@length` min 1 max 1024 (`smithy_query(query="shape",shape="ValueString")`).
const MAX_VALUE_CHARS: usize = 1024;

/// See [`MAX_VALUE_CHARS`].
const MIN_VALUE_CHARS: usize = 1;

/// The requirement a clause nests when a constraint of the PARTITION VALUE shape was broken:
/// that shape's whole declared set, in the order AWS states one — the `@length` maximum, then
/// its minimum.
fn partition_value_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to \
         {MAX_VALUE_CHARS}, Member must have length greater than or equal to {MIN_VALUE_CHARS}]"
    )
}

/// AWS's validation report over the clauses `clauses` states: the count the envelope opens
/// with, then the clauses joined by `; `.
fn report(clauses: &[String]) -> String {
    let detected = if clauses.len() == 1 {
        "1 validation error detected".to_string()
    } else {
        format!("{} validation errors detected", clauses.len())
    };
    format!("{detected}: {}", clauses.join("; "))
}

/// One clause: the value the request carried, the member path it is stated at, and the
/// requirement that value broke.
fn clause(value: &str, member_path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member_path}' failed to satisfy constraint: {requirement}")
}

/// The requirement a collection past its own `@length` maximum broke.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// `elements` as a clause quotes a list: the elements in order, comma-separated, in brackets.
fn rendered_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// `count` names of the shape a batch addresses its resources by, each distinct.
fn names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("probe-{index:03}")).collect()
}

/// Submit one request and assert it is refused with the constraint validator's
/// `ValidationException` carrying exactly `expected`.
async fn assert_report(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    expected: &str,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a value outside a modelled constraint is refused, got {status} with \
         {body}"
    );
    assert!(
        error_code(&body).ends_with("ValidationException"),
        "case {case:?}: expected the validator's ValidationException, got {} in {body}",
        error_code(&body)
    );
    assert_eq!(
        constraint_message(&body),
        expected,
        "case {case:?}: unexpected validation report"
    );
}

/// One refused request of the suite below: which operation carried the list, under which
/// member, at which path the clause names it, the member's modelled maximum and the list the
/// request sent.
struct ListRow {
    case: &'static str,
    operation: &'static str,
    member: &'static str,
    member_path: &'static str,
    max: usize,
    list: Vec<String>,
}

/// A LIST member past its modelled maximum is refused with a clause quoting the list the
/// request carried, at the member it was sent at.
///
/// The rows differ along the operation, the member, that member's modelled maximum, how many
/// elements the request carried past it and the form of each element.
#[tokio::test]
async fn a_list_past_its_maximum_is_quoted_whole_in_the_clause() {
    let router = emulator();

    let rows: Vec<ListRow> = vec![
        ListRow {
            case: "one connection name past the delete's maximum",
            operation: "BatchDeleteConnection",
            member: "ConnectionNameList",
            member_path: "connectionNameList",
            max: 25,
            list: names(26),
        },
        ListRow {
            case: "many crawler names past the batch read's maximum",
            operation: "BatchGetCrawlers",
            member: "CrawlerNames",
            member_path: "crawlerNames",
            max: 100,
            list: names(104),
        },
        ListRow {
            case: "one workflow name past the batch read's maximum",
            operation: "BatchGetWorkflows",
            member: "Names",
            member_path: "names",
            max: 25,
            list: names(26),
        },
        ListRow {
            case: "one crawler name past the metrics read's maximum",
            operation: "GetCrawlerMetrics",
            member: "CrawlerNameList",
            member_path: "crawlerNameList",
            max: 100,
            list: names(101),
        },
        // Uncited by the report this suite was written for: the same rule at other
        // operations of the same class.
        ListRow {
            case: "one blueprint name past the batch read's maximum",
            operation: "BatchGetBlueprints",
            member: "Names",
            member_path: "names",
            max: 25,
            list: names(26),
        },
        ListRow {
            case: "development endpoint names of differing length past the maximum",
            operation: "BatchGetDevEndpoints",
            member: "DevEndpointNames",
            member_path: "devEndpointNames",
            max: 25,
            list: (0..26)
                .map(|index| format!("dev-{}", "e".repeat(index % 7 + 1)))
                .collect(),
        },
        ListRow {
            case: "connection names carrying a space and non-ASCII characters",
            operation: "BatchDeleteConnection",
            member: "ConnectionNameList",
            member_path: "connectionNameList",
            max: 25,
            list: (0..30).map(|index| format!("conn {index} señal")).collect(),
        },
    ];

    for row in &rows {
        assert_report(
            &router,
            row.case,
            row.operation,
            &json!({ row.member: &row.list }),
            &report(&[clause(
                &rendered_list(&row.list),
                row.member_path,
                &at_most(row.max),
            )]),
        )
        .await;
    }
}

/// A list AT its maximum is served, so the clauses above are decisions at the bound and not a
/// blanket refusal of a large batch.
#[tokio::test]
async fn a_list_at_its_maximum_is_served() {
    let router = emulator();

    for (case, operation, member, max, reported) in [
        (
            "the workflow read at its maximum",
            "BatchGetWorkflows",
            "Names",
            25,
            "MissingWorkflows",
        ),
        (
            "the blueprint read at its maximum",
            "BatchGetBlueprints",
            "Names",
            25,
            "MissingBlueprints",
        ),
        (
            "the connection delete at its maximum",
            "BatchDeleteConnection",
            "ConnectionNameList",
            25,
            "Errors",
        ),
    ] {
        let sent = names(max);
        let answer = ok(&router, operation, &json!({ member: &sent })).await;
        assert!(
            answer.get(reported).is_some(),
            "case {case:?}: a batch at its maximum is served and reports {reported}, got {answer}"
        );
    }
}

/// A clause names the member at the path Glue's OWN request model spells, which for several
/// members is not the member the wire input shape declares.
///
/// The rows differ along the operation, the member's own shape (a name, a nested list under a
/// resource definition), how the paths differ (a member renamed, a definition member named
/// for the resource it carries) and how far past the bound the value was.
#[tokio::test]
async fn a_clause_names_the_member_the_request_model_spells() {
    let router = emulator();

    let over_long = "q".repeat(MAX_NAME_CHARS + 1);
    let far_over_long = "d".repeat(MAX_NAME_CHARS * 2);
    // The scopes a credential broker is asked for: `CredentialBrokerProperties$Scopes`,
    // `@length` min 1 max 20
    // (`smithy_query(query="shape",shape="CredentialBrokerProperties")`).
    const MAX_SCOPES: usize = 20;
    let scopes: Vec<String> = (0..=MAX_SCOPES)
        .map(|index| format!("scope.read.{index:02}"))
        .collect();

    // (case, operation, the request, the clause it must be refused with).
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "the connection an entity description addresses, one character past its maximum",
            "DescribeEntity",
            json!({ "ConnectionName": &over_long, "EntityName": "orders" }),
            clause(&over_long, "name", &at_most(MAX_NAME_CHARS)),
        ),
        (
            "the connection an entity listing addresses, far past its maximum",
            "ListEntities",
            json!({ "ConnectionName": &far_over_long }),
            clause(&far_over_long, "name", &at_most(MAX_NAME_CHARS)),
        ),
        (
            "the database a partition create addresses",
            "CreatePartition",
            json!({
                "DatabaseName": &over_long,
                "TableName": "events",
                "PartitionInput": { "Values": ["2026-01-01"] },
            }),
            clause(
                &over_long,
                "partition.namespaceName",
                &at_most(MAX_NAME_CHARS),
            ),
        ),
        (
            "the broker scopes an inline connection definition asks for",
            "TestConnection",
            json!({
                "TestConnectionInput": {
                    "ConnectionType": "SALESFORCE",
                    "ConnectionProperties": {},
                    "AuthenticationConfiguration": {
                        "AuthenticationType": "OAUTH2",
                        "CredentialBrokerProperties": { "Scopes": &scopes },
                    },
                },
            }),
            clause(
                &rendered_list(&scopes),
                "connectionInput.authenticationConfiguration.credentialBrokerProperties.scopes",
                &at_most(MAX_SCOPES),
            ),
        ),
    ];

    for (case, operation, request, stated) in &rows {
        assert_report(
            &router,
            case,
            operation,
            request,
            &report(std::slice::from_ref(stated)),
        )
        .await;
    }
}

/// A value Glue's own request model carries in MORE THAN ONE place is stated once per place,
/// and the envelope counts every clause.
///
/// The rows differ along the operation, how many elements the batch carried — which is how
/// many places the model repeats the value at — and the member each element carries it under.
#[tokio::test]
async fn a_value_the_request_model_repeats_is_one_clause_per_place() {
    let router = emulator();
    let over_long = "d".repeat(MAX_NAME_CHARS + 1);

    for entries in 1..=3 {
        let case = format!("a batch create of {entries} partition(s)");
        let partitions: Vec<Value> = (0..entries)
            .map(|index| json!({ "Values": [format!("2026-01-{:02}", index + 1)] }))
            .collect();
        let mut clauses: Vec<String> = (1..=entries)
            .map(|position| {
                clause(
                    &over_long,
                    &format!("partitions.{position}.member.namespaceName"),
                    &at_most(MAX_NAME_CHARS),
                )
            })
            .collect();
        clauses.push(clause(&over_long, "databaseName", &at_most(MAX_NAME_CHARS)));
        assert_report(
            &router,
            &case,
            "BatchCreatePartition",
            &json!({
                "DatabaseName": &over_long,
                "TableName": "events",
                "PartitionInputList": partitions,
            }),
            &report(&clauses),
        )
        .await;

        let case = format!("a batch update of {entries} partition(s)");
        let updates: Vec<Value> = (0..entries)
            .map(|index| {
                let values = json!([format!("2026-01-{:02}", index + 1)]);
                json!({ "PartitionValueList": values, "PartitionInput": { "Values": values } })
            })
            .collect();
        let mut clauses: Vec<String> = (1..=entries)
            .map(|position| {
                clause(
                    &over_long,
                    &format!("entries.{position}.member.partition.namespaceName"),
                    &at_most(MAX_NAME_CHARS),
                )
            })
            .collect();
        clauses.push(clause(&over_long, "databaseName", &at_most(MAX_NAME_CHARS)));
        assert_report(
            &router,
            &case,
            "BatchUpdatePartition",
            &json!({
                "DatabaseName": &over_long,
                "TableName": "events",
                "Entries": updates,
            }),
            &report(&clauses),
        )
        .await;
    }
}

/// The most clauses one report of this service states, whatever a request carries: the
/// ceiling the shared renderer collects a refusal's violations under
/// (`service_common::validation::MAX_VIOLATIONS`). Written here independently of the service.
const MAX_STATED_CLAUSES: usize = 100;

/// The most characters such a report may run to: its clause ceiling times one clause's own
/// bound — the longest value a name member admits plus generous room for the fixed text, the
/// member path and the requirement around it. A constant of the service and of the model, so
/// no request decides it.
const MAX_REPORT_CHARS: usize = MAX_STATED_CLAUSES * (MAX_NAME_CHARS + 256);

/// A batch FAR past the element ceiling its own member declares cannot make the report grow
/// with it: the clauses are bounded by the service's own ceiling, not by how many elements
/// the request carried.
///
/// The rows differ along how far past the member's modelled maximum the batch runs.
#[tokio::test]
async fn a_batch_past_its_element_ceiling_cannot_size_the_report() {
    let router = emulator();
    let over_long = "d".repeat(MAX_NAME_CHARS + 1);

    // The most partition inputs one batch may carry: `PartitionInputList`, `@length` max 100
    // (`smithy_query(query="shape",shape="PartitionInputList")`).
    const MAX_PARTITIONS_PER_BATCH: usize = 100;

    let mut stated: Vec<usize> = Vec::new();
    for entries in [
        MAX_PARTITIONS_PER_BATCH + 50,
        MAX_PARTITIONS_PER_BATCH * 20,
    ] {
        let case = format!("a batch of {entries} partition inputs");
        let partitions: Vec<Value> = (0..entries)
            .map(|index| json!({ "Values": [format!("value-{index:06}")] }))
            .collect();
        let (status, body) = call(
            &router,
            "BatchCreatePartition",
            &json!({
                "DatabaseName": &over_long,
                "TableName": "events",
                "PartitionInputList": partitions,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a batch past its own maximum is refused, got {status}"
        );
        assert!(
            error_code(&body).ends_with("ValidationException"),
            "case {case:?}: expected the validator's ValidationException, got {} in {body}",
            error_code(&body)
        );
        let message = constraint_message(&body);
        let clauses = message.split("; ").count();
        assert!(
            clauses <= MAX_STATED_CLAUSES,
            "case {case:?}: expected at most {MAX_STATED_CLAUSES} clauses, got {clauses}"
        );
        assert!(
            message.chars().count() <= MAX_REPORT_CHARS,
            "case {case:?}: expected a report within {MAX_REPORT_CHARS} characters, got {}",
            message.chars().count()
        );
        stated.push(clauses);
    }

    assert!(
        stated.iter().all(|clauses| *clauses <= MAX_STATED_CLAUSES),
        "the clause count must not grow with the batch, got {stated:?}"
    );
}

/// A constraint broken by one ELEMENT of a list is ONE clause about the LIST member, quoting
/// the whole list and nesting the element shape's whole declared requirement set.
///
/// The rows differ along the operation addressing the partition, which position of the list
/// is outside the element's bounds, which bound it breaks and how many positions break one.
#[tokio::test]
async fn an_element_outside_its_bounds_is_stated_at_the_list_member() {
    let router = emulator();

    let over_long = "0".repeat(MAX_VALUE_CHARS + 1);
    // (case, the values the request addresses the partition by).
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "the only value one character past its maximum",
            vec![over_long.clone()],
        ),
        (
            "the second of two values past its maximum",
            vec!["2026-01-01".to_string(), over_long.clone()],
        ),
        (
            "two values past the maximum at once",
            vec![over_long.clone(), over_long.clone()],
        ),
        (
            "a value below the minimum",
            vec![String::new(), "eu-west-1".to_string()],
        ),
    ];

    for (case, values) in &rows {
        for operation in ["DeletePartition", "GetPartition"] {
            let case = format!("{case} on {operation}");
            assert_report(
                &router,
                &case,
                operation,
                &json!({
                    "DatabaseName": "element_bounds_db",
                    "TableName": "element_bounds_table",
                    "PartitionValues": values,
                }),
                &report(&[clause(
                    &rendered_list(values),
                    "partitionValues",
                    &partition_value_set(),
                )]),
            )
            .await;
        }
    }
}

/// A value list INSIDE the element's bounds reaches the lookup, so the clauses above are
/// decisions at the element's own bounds and not a blanket refusal of a value list.
#[tokio::test]
async fn a_value_list_inside_the_element_bounds_reaches_the_lookup() {
    let router = emulator();
    seed_table(&router, "inside_bounds_db", "inside_bounds_table", &["dt"]).await;

    let (status, body) = call(
        &router,
        "GetPartition",
        &json!({
            "DatabaseName": "inside_bounds_db",
            "TableName": "inside_bounds_table",
            "PartitionValues": ["2026-01-01"],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a value list inside the bounds reaches the lookup, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("EntityNotFoundException"),
        "the lookup answers its own miss, got {} in {body}",
        error_code(&body)
    );
    assert!(
        !error_message(&body).contains("failed to satisfy constraint"),
        "a value inside the bounds carries no constraint clause, got {body}"
    );
}
