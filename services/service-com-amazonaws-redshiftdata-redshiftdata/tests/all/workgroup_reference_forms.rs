// SPDX-License-Identifier: CC0-1.0

//! How a `WorkgroupName` is READ: every operation of this service that carries
//! the member admits exactly the references `WorkgroupNameString` declares, and
//! refuses every other value before any handler runs.
//!
//! The rule asserted here is the shape's own: a `WorkgroupName` is either the
//! bare name of a serverless workgroup or that workgroup's Amazon Resource Name
//! in ANY partition the shape's form covers, within the length bounds the shape
//! declares — so what decides the answer is the FORM of the reference and never
//! which partition, Region or spelling a particular caller happens to use. The
//! reference a submit is admitted with is then the one this service reports back
//! and the one its filters match, so an accepted form is backed by stored state
//! rather than merely tolerated at the door.
//!
//! The rows of each table below differ along what the rule generalises over: the
//! spelling (bare name against ARN), the partition and the Region form inside an
//! ARN, the way the workgroup itself is addressed inside the ARN, and the length
//! of the whole reference — tested on each published bound and one past it.

use serde_json::{json, Value};

use super::emulator::{error_code, id_of, list, unanchored, Emulator};

/// The `@pattern` of `WorkgroupNameString`, as the model writes it. Source:
/// `smithy_query(query="shape",shape="WorkgroupNameString")` -> `pattern`.
const WORKGROUP_NAME_PATTERN: &str = r"^([a-z0-9-]{3,63}|arn:(aws(-[a-z]+)*):redshift-serverless:([a-z]{2}(-gov|(-iso[a-z]?))?|eusc-[a-z]+)-[a-z]+-\d{1}:\d{12}:workgroup/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|[a-z0-9-]{1,63}/[a-z0-9-]{1,63}))$";

/// The shortest reference `WorkgroupNameString` admits. Source:
/// `smithy_query(query="shape",shape="WorkgroupNameString")` -> `length.min`.
const SHORTEST_REFERENCE: usize = 3;

/// The longest reference `WorkgroupNameString` admits. Source:
/// `smithy_query(query="shape",shape="WorkgroupNameString")` -> `length.max`.
const LONGEST_REFERENCE: usize = 128;

/// The longest BARE name the shape's name alternative admits
/// (`[a-z0-9-]{3,63}`), read off [`WORKGROUP_NAME_PATTERN`].
const LONGEST_BARE_NAME: usize = 63;

/// The prefix every workgroup ARN of the commercial partition carries, up to and
/// including the `/` the workgroup itself is addressed after.
const COMMERCIAL_ARN_PREFIX: &str =
    "arn:aws:redshift-serverless:us-east-1:123456789012:workgroup/";

/// A bare workgroup name of exactly `length` characters, built from the
/// characters the name alternative admits.
fn bare_name(length: usize) -> String {
    let mut name = String::from("wg-");
    while name.len() < length {
        name.push('a');
    }
    name
}

/// A workgroup ARN of exactly `length` characters, addressing the workgroup in
/// the `<name>/<name>` form the pattern admits beside a UUID — so the whole
/// reference can be grown to any length the bounds allow without leaving the
/// form.
fn arn_of_length(length: usize) -> String {
    debug_assert!(
        length > COMMERCIAL_ARN_PREFIX.len() + 1,
        "an ARN has to be longer than the prefix plus the separator its two name parts are \
         joined by"
    );
    let body = length - COMMERCIAL_ARN_PREFIX.len() - 1;
    let head = body / 2;
    format!(
        "{COMMERCIAL_ARN_PREFIX}{}/{}",
        "a".repeat(head),
        "b".repeat(body - head)
    )
}

/// Every reference the shape admits, each paired with the case it stands for.
///
/// The ARN rows span the partitions and Region forms the pattern covers — the
/// commercial one, GovCloud, the two isolated forms and the European sovereign
/// one — because the rule is about the FORM of an ARN and not about one Region.
fn admitted_references() -> Vec<(String, String)> {
    vec![
        (
            format!("a bare name at the length minimum of {SHORTEST_REFERENCE}"),
            bare_name(SHORTEST_REFERENCE),
        ),
        (
            "a bare name carrying digits and hyphens".to_string(),
            "wg-9-analytics".to_string(),
        ),
        (
            format!("a bare name at the name maximum of {LONGEST_BARE_NAME}"),
            bare_name(LONGEST_BARE_NAME),
        ),
        (
            "an ARN addressing the workgroup by its identifier".to_string(),
            format!("{COMMERCIAL_ARN_PREFIX}11111111-2222-4333-8444-555555555555"),
        ),
        (
            "an ARN addressing the workgroup by namespace and name".to_string(),
            format!("{COMMERCIAL_ARN_PREFIX}analytics/wg-7"),
        ),
        (
            "an ARN of the GovCloud partition".to_string(),
            "arn:aws-us-gov:redshift-serverless:us-gov-west-1:123456789012:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
        ),
        (
            "an ARN of an isolated partition".to_string(),
            "arn:aws-iso:redshift-serverless:us-iso-east-1:123456789012:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
        ),
        (
            "an ARN of the other isolated partition".to_string(),
            "arn:aws-iso-b:redshift-serverless:us-isob-east-1:123456789012:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
        ),
        (
            "an ARN of the European sovereign partition".to_string(),
            "arn:aws-eusc:redshift-serverless:eusc-de-east-1:123456789012:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
        ),
        (
            format!("an ARN at the length maximum of {LONGEST_REFERENCE}"),
            arn_of_length(LONGEST_REFERENCE),
        ),
    ]
}

/// Every reference the shape does NOT admit, each paired with whether it is the
/// `@pattern` it breaks (rather than only a length bound), so the refusal of a
/// value the pattern alone rejects can be checked against the pattern itself.
fn rejected_references() -> Vec<(String, String, bool)> {
    vec![
        (
            "a bare name in mixed case".to_string(),
            "My-Workgroup".to_string(),
            true,
        ),
        (
            "a bare name carrying an underscore".to_string(),
            "my_workgroup".to_string(),
            true,
        ),
        (
            format!("a bare name one past the name maximum of {LONGEST_BARE_NAME}"),
            bare_name(LONGEST_BARE_NAME + 1),
            true,
        ),
        (
            "an ARN of another service".to_string(),
            "arn:aws:redshift:us-east-1:123456789012:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
            true,
        ),
        (
            "an ARN whose account is not twelve digits".to_string(),
            "arn:aws:redshift-serverless:us-east-1:12345:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
            true,
        ),
        (
            "an ARN addressing the workgroup in neither admitted form".to_string(),
            format!("{COMMERCIAL_ARN_PREFIX}NOT-A-WORKGROUP"),
            true,
        ),
        (
            format!("a reference one short of the length minimum of {SHORTEST_REFERENCE}"),
            "a".repeat(SHORTEST_REFERENCE - 1),
            false,
        ),
        (
            format!("an ARN one past the length maximum of {LONGEST_REFERENCE}"),
            arn_of_length(LONGEST_REFERENCE + 1),
            false,
        ),
    ]
}

/// The message an error body carries, from either the constraint envelope's
/// lowercase key or a handler's own capitalised one.
fn message(response: &Value) -> String {
    response["message"]
        .as_str()
        .or_else(|| response["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// RULE: a reference `WorkgroupNameString` admits is admitted whatever form it
/// takes, and the reference the caller sent is what this service then REPORTS
/// for the statement and what its own filter matches it by.
#[tokio::test]
async fn every_admitted_workgroup_reference_is_accepted_and_reported_back() {
    let emulator = Emulator::new();

    for (case, reference) in admitted_references() {
        assert!(
            reference.len() >= SHORTEST_REFERENCE && reference.len() <= LONGEST_REFERENCE,
            "case {case:?}: the row itself must sit inside the modelled length bounds, got \
             {} characters",
            reference.len()
        );

        let submitted = emulator
            .execute_and_wait(&json!({
                "WorkgroupName": reference,
                "Database": "dev",
                "Sql": "SELECT 1",
            }))
            .await;
        assert_eq!(
            submitted["WorkgroupName"].as_str(),
            Some(reference.as_str()),
            "case {case:?}: the submit must report the reference it was given, got {submitted}"
        );
        let id = id_of(&submitted);

        let described = emulator.ok("DescribeStatement", &json!({"Id": id})).await;
        assert_eq!(
            described["WorkgroupName"].as_str(),
            Some(reference.as_str()),
            "case {case:?}: the stored statement must carry the reference, got {described}"
        );

        // The reference is stored, not merely tolerated: the filter over this
        // service's own records selects exactly the statement submitted with it.
        let page = emulator
            .ok("ListStatements", &json!({"WorkgroupName": reference}))
            .await;
        let selected: Vec<String> = list(&page, "Statements")
            .iter()
            .map(|statement| statement["Id"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            selected,
            vec![id.clone()],
            "case {case:?}: the filter must select exactly the statement submitted with the \
             reference, got {page}"
        );

        // A session listing takes the same member, and reports no session for a
        // statement that opened none — the reference is accepted there too.
        let sessions = emulator
            .ok("ListSessions", &json!({"WorkgroupName": reference}))
            .await;
        assert!(
            list(&sessions, "Sessions").is_empty(),
            "case {case:?}: a statement that kept no session alive leaves none to list, got \
             {sessions}"
        );
    }
}

/// RULE: a value outside `WorkgroupNameString` is refused `ValidationException`
/// at HTTP 400 by EVERY operation that models the member — the submits, the
/// catalogue reads and the record listings alike — and a value the `@pattern`
/// alone rejects is refused against that pattern, quoted without its anchors.
#[tokio::test]
async fn a_workgroup_reference_outside_the_shape_is_refused_everywhere() {
    let emulator = Emulator::new();

    // Every operation of this service that carries `WorkgroupName`, with the
    // rest of a request that operation needs — so the only thing wrong with
    // each request below is the reference itself.
    let operations: [(&str, Value); 8] = [
        (
            "ExecuteStatement",
            json!({"Database": "dev", "Sql": "SELECT 1"}),
        ),
        (
            "BatchExecuteStatement",
            json!({"Database": "dev", "Sqls": ["SELECT 1"]}),
        ),
        (
            "DescribeTable",
            json!({"Database": "dev", "DbUser": "awsuser", "Table": "sales"}),
        ),
        ("ListDatabases", json!({"DbUser": "awsuser"})),
        (
            "ListSchemas",
            json!({"Database": "dev", "DbUser": "awsuser"}),
        ),
        ("ListTables", json!({"Database": "dev", "DbUser": "awsuser"})),
        ("ListStatements", json!({})),
        ("ListSessions", json!({})),
    ];

    for (case, reference, breaks_pattern) in rejected_references() {
        for (operation, base) in &operations {
            let mut request = base.clone();
            request["WorkgroupName"] = json!(reference);
            let (status, response) = emulator.call(operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected 400, got {status} {response}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?} on {operation}: expected ValidationException, got {response}"
            );
            if breaks_pattern {
                let stated = message(&response);
                let required = unanchored(WORKGROUP_NAME_PATTERN);
                assert!(
                    stated.contains(required),
                    "case {case:?} on {operation}: the refusal must state the member's pattern \
                     without its anchors, got {stated:?}"
                );
            }
        }
    }

    // Nothing above was admitted, and nothing above opened a session.
    let page = emulator.ok("ListStatements", &json!({})).await;
    assert!(
        list(&page, "Statements").is_empty(),
        "a refused request must store no statement, got {page}"
    );
    let sessions = emulator.ok("ListSessions", &json!({})).await;
    assert!(
        list(&sessions, "Sessions").is_empty(),
        "a refused request must open no session, got {sessions}"
    );
}
