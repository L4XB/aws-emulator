// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `ValidationException` ENVELOPE this service answers a
//! member that failed a modelled constraint with.
//!
//! The rule under test: `com.amazonaws.deadline#ValidationException` (HTTP 400) requires
//! `message` AND `reason` and carries a `fieldList` of `(name, message)` pairs
//! (`smithy_query(query="shape",
//! shape="ValidationException,ValidationExceptionField,ValidationExceptionReason")`), so a
//! value the request carries OUTSIDE its body that breaks such a constraint is refused with
//!
//! * `reason` = `FIELD_VALIDATION_FAILED`;
//! * `fieldList` = one entry per failing member, naming the member and stating the detail;
//! * `message` = `Total <n> validation error found`, then a newline and a single space before
//!   each member's own name and again before that detail,
//!
//! where the detail is the constraint's own phrasing: the ceiling of a `@range` maximum, the
//! floor of a `@range` minimum, and the expression of a `@pattern` as the model declares it.
//! None of the three is the framework's `<n> validation error detected: …` sentence, which no
//! answer of this service carries.
//!
//! The same three members are what a rule a HANDLER enforces answers with — its own sentence
//! rather than the counted one, because the finding is a relation the boundary validator
//! cannot check — and a rule about the RELATION between two members names each of them in
//! `fieldList`, because either of the two is the one the caller may correct. The last two
//! tests pin that for a fleet's worker-count window and for an inverted capability range.
//!
//! The rows span the class rather than one request: both constraint kinds the layer words, a
//! value in a path label and one in a query-string parameter, eleven operations, one and two
//! findings in one request, and `maxResults` at each published bound of its range as well as
//! one past each.

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::fleet::{
    create_fleet, create_fleet_path, create_fleet_with_window, customer_managed, get_fleet_path,
    ROLE_ARN,
};

/// The modelled `@range` of `MaxResults`, which every paginated operation of this API binds
/// its `maxResults` query parameter to (`smithy_query(query="shape", shape="MaxResults")`:
/// `range {min 1, max 100}`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The `@pattern` the model declares for the ids and principals these rows send a malformed
/// value for (`smithy_query(query="shape",
/// shape="FarmId,TaskId,IdentityCenterPrincipalId")`).
const FARM_ID_PATTERN: &str = "^farm-[0-9a-f]{32}$";
const TASK_ID_PATTERN: &str = "^task-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$";
const PRINCIPAL_ID_PATTERN: &str =
    "^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$";

/// A principal id that SATISFIES that expression, so a row about another member's constraint
/// carries no second finding of its own.
const PRINCIPAL_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The reason the model names this class of failure with
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`: UNKNOWN_OPERATION,
/// CANNOT_PARSE, FIELD_VALIDATION_FAILED, OTHER).
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The detail stated about a value above a `@range` maximum.
fn above_the_ceiling(max: i64) -> String {
    format!("ensure this value is less than or equal to {max}")
}

/// The detail stated about a value below a `@range` minimum.
fn below_the_floor(min: i64) -> String {
    format!("ensure this value is greater than or equal to {min}")
}

/// The detail stated about a value outside a `@pattern`.
fn outside_the_expression(pattern: &str) -> String {
    format!("string does not match regex \"{pattern}\"")
}

/// The whole message a refusal of `findings` states: the count, then each member and its
/// detail.
fn counted(findings: &[(&str, String)]) -> String {
    let mut message = format!("Total {} validation error found", findings.len());
    for (member, detail) in findings {
        message.push_str(&format!("\n {member}\n {detail}"));
    }
    message
}

/// The `(name, message)` pairs one answer's `fieldList` carries, in the order it carries
/// them.
fn field_list(case: &str, body: &Value) -> Vec<(String, String)> {
    body.get("fieldList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the modelled fieldList is required, got {body}"))
        .iter()
        .map(|field| (string_at(field, "name"), string_at(field, "message")))
        .collect()
}

/// Hold one answer to being this service's field-validation refusal stating `message`, with
/// one `fieldList` entry per `(member, detail)` pair.
fn assert_field_refusal(
    case: &str,
    status: u16,
    body: &Value,
    message: &str,
    fields: &[(&str, String)],
) {
    let expected: Vec<(String, String)> = fields
        .iter()
        .map(|(member, detail)| ((*member).to_string(), detail.clone()))
        .collect();
    assert_eq!(
        (
            status,
            error_code(body),
            string_at(body, "reason"),
            string_at(body, "message"),
            field_list(case, body),
        ),
        (
            400,
            "ValidationException".to_string(),
            FIELD_VALIDATION_FAILED.to_string(),
            message.to_string(),
            expected,
        ),
        "case {case:?}: expected this service's modelled field-validation refusal, got \
         {status} with {body}"
    );
}

/// Hold one answer to being the refusal the REQUEST-PARAMETER layer states about `findings`:
/// the counted message, and the same findings as `fieldList` entries.
fn assert_refused(case: &str, status: u16, body: &Value, findings: &[(&str, String)]) {
    assert_field_refusal(case, status, body, &counted(findings), findings);
}

/// One row: the call to make, and the findings the refusal must state about it.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    findings: Vec<(&'static str, String)>,
}

#[tokio::test]
async fn a_value_outside_a_modelled_constraint_is_refused_in_the_modelled_envelope() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("envelope").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "envelope").await;

    // Ids that satisfy their own expressions and name nothing this account holds: a value
    // outside a modelled constraint is refused before any handler resolves the path, so the
    // refusal is the same whether the resource exists.
    let queue_id = format!("queue-{}", "a".repeat(32));
    let job_id = format!("job-{}", "b".repeat(32));
    let step_id = format!("step-{}", "c".repeat(32));

    let rows: Vec<Row> = vec![
        Row {
            case: "ListFarms: a page size one past the published ceiling",
            method: "GET",
            path: format!("/2023-10-12/farms?maxResults={}", MAX_RESULTS_MAX + 1),
            body: None,
            findings: vec![("maxResults", above_the_ceiling(MAX_RESULTS_MAX))],
        },
        Row {
            case: "ListFarms: a page size one below the published floor",
            method: "GET",
            path: format!("/2023-10-12/farms?maxResults={}", MAX_RESULTS_MIN - 1),
            body: None,
            findings: vec![("maxResults", below_the_floor(MAX_RESULTS_MIN))],
        },
        Row {
            case: "ListFarms: a page size far past the ceiling",
            method: "GET",
            path: "/2023-10-12/farms?maxResults=4096".to_string(),
            body: None,
            findings: vec![("maxResults", above_the_ceiling(MAX_RESULTS_MAX))],
        },
        Row {
            case: "ListFarmMembers: a page size past the ceiling",
            method: "GET",
            path: format!(
                "/2023-10-12/farms/{farm_id}/members?maxResults={}",
                MAX_RESULTS_MAX + 1
            ),
            body: None,
            findings: vec![("maxResults", above_the_ceiling(MAX_RESULTS_MAX))],
        },
        Row {
            case: "ListLimits: a page size past the ceiling",
            method: "GET",
            path: format!(
                "/2023-10-12/farms/{farm_id}/limits?maxResults={}",
                MAX_RESULTS_MAX + 1
            ),
            body: None,
            findings: vec![("maxResults", above_the_ceiling(MAX_RESULTS_MAX))],
        },
        Row {
            case: "ListMemberships: a page size past the ceiling",
            method: "GET",
            path: format!(
                "/2023-10-12/memberships?principalId={PRINCIPAL_ID}&maxResults={}",
                MAX_RESULTS_MAX + 1
            ),
            body: None,
            findings: vec![("maxResults", above_the_ceiling(MAX_RESULTS_MAX))],
        },
        Row {
            case: "ListSteps: a page size below the floor",
            method: "GET",
            path: format!(
                "/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}/steps\
                 ?maxResults={}",
                MAX_RESULTS_MIN - 1
            ),
            body: None,
            findings: vec![("maxResults", below_the_floor(MAX_RESULTS_MIN))],
        },
        Row {
            case: "ListQueues: a page size below the floor",
            method: "GET",
            path: format!(
                "/2023-10-12/farms/{farm_id}/queues?maxResults={}",
                MAX_RESULTS_MIN - 1
            ),
            body: None,
            findings: vec![("maxResults", below_the_floor(MAX_RESULTS_MIN))],
        },
        Row {
            case: "ListQueueMembers: a page size below the floor",
            method: "GET",
            path: format!(
                "/2023-10-12/farms/{farm_id}/queues/{queue_id}/members?maxResults={}",
                MAX_RESULTS_MIN - 1
            ),
            body: None,
            findings: vec![("maxResults", below_the_floor(MAX_RESULTS_MIN))],
        },
        Row {
            case: "DisassociateMemberFromFarm: a principal outside its expression",
            method: "DELETE",
            path: format!("/2023-10-12/farms/{farm_id}/members/not-a-principal-id"),
            body: None,
            findings: vec![(
                "principalId",
                outside_the_expression(PRINCIPAL_ID_PATTERN),
            )],
        },
        Row {
            case: "DisassociateMemberFromFleet: a principal outside its expression",
            method: "DELETE",
            path: format!(
                "/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/members/not-a-principal-id"
            ),
            body: None,
            findings: vec![(
                "principalId",
                outside_the_expression(PRINCIPAL_ID_PATTERN),
            )],
        },
        Row {
            case: "GetTask: a task id outside its expression",
            method: "GET",
            path: format!(
                "/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}/steps/{step_id}\
                 /tasks/not-a-task-id"
            ),
            body: None,
            findings: vec![("taskId", outside_the_expression(TASK_ID_PATTERN))],
        },
        Row {
            case: "GetFarm: a farm id outside its expression",
            method: "GET",
            path: "/2023-10-12/farms/farm-NOTHEX".to_string(),
            body: None,
            findings: vec![("farmId", outside_the_expression(FARM_ID_PATTERN))],
        },
    ];

    for row in rows {
        let (status, body) = emulator.call(row.method, &row.path, row.body, None).await;
        assert_refused(row.case, status, &body, &row.findings);
        assert!(
            !string_at(&body, "message").contains("validation error detected"),
            "case {:?}: expected none of the framework's sentence, got {body}",
            row.case
        );
    }
}

#[tokio::test]
async fn two_findings_in_one_request_are_counted_and_each_named() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("two findings").await;

    // One request breaking a rule on two members it carries outside its body: the count is
    // the number of findings and each member is named with its own detail. The order the
    // walk reports them in is the input shape's, so the pairs are compared as a set.
    let (status, body) = emulator
        .get(&format!(
            "/2023-10-12/farms/{farm_id}/queues?maxResults={}&principalId=not-a-principal-id",
            MAX_RESULTS_MIN - 1
        ))
        .await;
    assert_eq!(
        (status, error_code(&body), string_at(&body, "reason")),
        (
            400,
            "ValidationException".to_string(),
            FIELD_VALIDATION_FAILED.to_string()
        ),
        "two findings: expected a field-validation refusal, got {status} with {body}"
    );

    let expected: Vec<(String, String)> = {
        let mut pairs = vec![
            ("maxResults".to_string(), below_the_floor(MAX_RESULTS_MIN)),
            (
                "principalId".to_string(),
                outside_the_expression(PRINCIPAL_ID_PATTERN),
            ),
        ];
        pairs.sort();
        pairs
    };
    let mut stated = field_list("two findings", &body);
    stated.sort();
    assert_eq!(
        stated, expected,
        "two findings: expected an entry per failing member, got {body}"
    );

    let message = string_at(&body, "message");
    assert!(
        message.starts_with("Total 2 validation error found"),
        "two findings: expected the count of findings, got {message:?}"
    );
    for (member, detail) in &expected {
        let block = format!("\n {member}\n {detail}");
        assert!(
            message.contains(&block),
            "two findings: expected the message to state {block:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_page_size_at_either_published_bound_is_served() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("bounds").await;

    // The bound is a value the range ADMITS, so each end of the published range is served and
    // the farm the account holds is reported through it.
    for max_results in [MAX_RESULTS_MIN, MAX_RESULTS_MAX] {
        let (status, body) = emulator
            .get(&format!("/2023-10-12/farms?maxResults={max_results}"))
            .await;
        let farms: Vec<String> = body
            .get("farms")
            .and_then(Value::as_array)
            .map(|farms| farms.iter().map(|farm| string_at(farm, "farmId")).collect())
            .unwrap_or_default();
        assert_eq!(
            (status, farms),
            (200, vec![farm_id.clone()]),
            "case maxResults={max_results}: expected the bound to be served, got {status} with \
             {body}"
        );
    }
}

#[tokio::test]
async fn a_bound_between_two_members_names_each_of_them() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("window").await;
    let fleet_id = create_fleet_with_window(&emulator, &farm_id, "window", 0, 2).await;

    // The window the fleet would be LEFT with is not a window: the sentence names the pair
    // and both of its members are named in `fieldList`, because either of the two is the one
    // the caller may correct. The numbers come from the request and from the fleet as stored.
    let (status, body) = emulator
        .call(
            "PATCH",
            &get_fleet_path(&farm_id, &fleet_id),
            Some(json!({"minWorkerCount": 3})),
            None,
        )
        .await;
    let sentence = "minWorkerCount (3) must be less than or equal to maxWorkerCount (2)";
    assert_field_refusal(
        "an update that inverts the worker-count window",
        status,
        &body,
        sentence,
        &[
            ("minWorkerCount", sentence.to_string()),
            ("maxWorkerCount", sentence.to_string()),
        ],
    );

    // The same rule on a create, which words the refusal through the same one place.
    let (status, body) = emulator
        .post(
            &create_fleet_path(&farm_id),
            json!({
                "displayName": "inverted",
                "roleArn": ROLE_ARN,
                "minWorkerCount": 5,
                "maxWorkerCount": 4,
                "configuration": customer_managed("LINUX", "x86_64", json!({})),
            }),
        )
        .await;
    let sentence = "minWorkerCount (5) must be less than or equal to maxWorkerCount (4)";
    assert_field_refusal(
        "a create that asks for an inverted worker-count window",
        status,
        &body,
        sentence,
        &[
            ("minWorkerCount", sentence.to_string()),
            ("maxWorkerCount", sentence.to_string()),
        ],
    );
}

#[tokio::test]
async fn an_inverted_capability_range_names_both_of_its_bounds() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("capabilities").await;

    // Where a request nests a fleet's capabilities, per the configuration union member: the
    // refusal names the pair's own path in the request, and both bounds of it.
    let member = "configuration.customerManaged.workerCapabilities.vCpuCount";
    let (status, body) = emulator
        .post(
            &create_fleet_path(&farm_id),
            json!({
                "displayName": "inverted range",
                "roleArn": ROLE_ARN,
                "maxWorkerCount": 2,
                "configuration": customer_managed(
                    "LINUX",
                    "x86_64",
                    json!({"vCpuCount": {"min": 8, "max": 4}}),
                ),
            }),
        )
        .await;
    let sentence = format!("{member}.min (8) must be less than or equal to {member}.max (4)");
    assert_field_refusal(
        "a capability range whose floor is above its ceiling",
        status,
        &body,
        &sentence,
        &[
            (
                // Each bound is a member of the request, so each is named.
                "configuration.customerManaged.workerCapabilities.vCpuCount.min",
                sentence.clone(),
            ),
            (
                "configuration.customerManaged.workerCapabilities.vCpuCount.max",
                sentence.clone(),
            ),
        ],
    );
}
