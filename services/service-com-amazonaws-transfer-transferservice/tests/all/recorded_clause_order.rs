// SPDX-License-Identifier: CC0-1.0

//! WHICH clause of a refusal about ONE member comes first.
//!
//! RULE under test: one value can break two modelled requirements of the member that
//! carries it at once — a `@length` bound and the `@pattern` beside it — and the counted
//! envelope then carries one clause for each, stated in the order this service's refusals of
//! THAT member are recorded in: the length FLOOR the value fell under ahead of the
//! EXPRESSION it must match for every member but the ones `src/service/clause_order.rs`
//! records expression-first, and any other requirement on the member behind both (so a value
//! over a length CEILING is reported expression-first whichever member carries it). The order
//! is per MEMBER and not per constraint class: `serverId` and `workflowId` target shapes
//! declaring the very same two constraint classes with the same `len 19..19` bound
//! (`smithy_query(query="shape",shape="com.amazonaws.transfer#ServerId,com.amazonaws.transfer#WorkflowId")`),
//! and their refusals are recorded the two different ways round.
//!
//! The rows differ along what the rule generalises over: the member and its target shape, the
//! operation that reaches it (five operations reach `serverId`), which bound the value also
//! broke (the length minimum and the length maximum), how far outside the expression the
//! value is, and a request that breaks two MEMBERS at once — where each member's own clauses
//! keep that member's order.
//!
//! Every call goes over the real wire path through the shared [`crate::harness`], and the
//! whole message is written out from the rule here rather than read from the code under test.

use serde_json::{json, Value};

use crate::harness::{Answer, Emulator, ROLE};

/// `ServerId`'s modelled `@pattern` as a clause quotes it: the expression without the anchors
/// the model writes around it (`smithy_query(query="shape",
/// shape="com.amazonaws.transfer#ServerId")` declares `^s-([0-9a-f]{17})$`, `len 19..19`).
const SERVER_ID_PATTERN: &str = "Member must satisfy regular expression pattern: s-([0-9a-f]{17})";

/// `WorkflowId`'s, likewise (`shape="com.amazonaws.transfer#WorkflowId"` declares
/// `^w-([a-z0-9]{17})$`, `len 19..19`).
const WORKFLOW_ID_PATTERN: &str = "Member must satisfy regular expression pattern: w-([a-z0-9]{17})";

/// `ExecutionId`'s, likewise (`shape="com.amazonaws.transfer#ExecutionId"` declares the UUID
/// expression below, `len 36..36`).
const EXECUTION_ID_PATTERN: &str = r"Member must satisfy regular expression pattern: [0-9a-fA-F]{8}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{4}\-[0-9a-fA-F]{12}";

/// `UserName`'s, likewise (`shape="com.amazonaws.transfer#UserName"` declares
/// `^[\w][\w@.-]{2,99}$`, `len 3..100`).
const USER_NAME_PATTERN: &str = r"Member must satisfy regular expression pattern: [\w][\w@.-]{2,99}";

/// A `WorkflowId` satisfying that pattern and its `len 19..19`, so a row about another member
/// of the same request is refused for that member alone.
const WELL_FORMED_WORKFLOW_ID: &str = "w-0123456789abcdef0";

/// The clause ONE violated constraint contributes, written from the rule: the member PATH and
/// the modelled requirement, with nothing of the value that was submitted.
fn clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause for a value under a `@length` minimum of `min`.
fn floor(path: &str, min: u32) -> String {
    clause(
        path,
        &format!("Member must have length greater than or equal to {min}"),
    )
}

/// The clause for a value over a `@length` maximum of `max`.
fn ceiling(path: &str, max: u32) -> String {
    clause(
        path,
        &format!("Member must have length less than or equal to {max}"),
    )
}

/// The message a 400 `ValidationException` carries, under the member the framework's own
/// refusal renderer writes it in.
fn message_of(answer: &Answer) -> String {
    answer
        .body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Assert `answer` is the 400 `ValidationException` whose message is EXACTLY the counted
/// envelope over `clauses`, in that order.
fn assert_stated(case: &str, answer: &Answer, clauses: &[String]) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got body {}",
        answer.body
    );
    let n = clauses.len();
    let expected = format!("{n} validation errors detected: {}", clauses.join("; "));
    let actual = message_of(answer);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
}

/// RULE, one member at a time: the clauses about that member are stated in the order its own
/// refusals are recorded in — `serverId` expression-first whichever bound it also broke, every
/// other member floor-first under its minimum and expression-first over its maximum.
#[tokio::test]
async fn one_members_two_clauses_are_stated_in_that_members_recorded_order() {
    let emulator = Emulator::new();

    // (case, operation, request, the clauses the message must state, in order)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "DescribeServer: a ServerId under its length minimum and off its pattern",
            "DescribeServer",
            json!({"ServerId": "s-bogus"}),
            vec![
                clause("serverId", SERVER_ID_PATTERN),
                floor("serverId", 19),
            ],
        ),
        (
            "DescribeServer: a ServerId over its length maximum and off its pattern",
            "DescribeServer",
            json!({"ServerId": "s-0123456789abcdef0123"}),
            vec![
                clause("serverId", SERVER_ID_PATTERN),
                ceiling("serverId", 19),
            ],
        ),
        (
            "DescribeServer: one character of a ServerId, far outside the expression",
            "DescribeServer",
            json!({"ServerId": "s"}),
            vec![
                clause("serverId", SERVER_ID_PATTERN),
                floor("serverId", 19),
            ],
        ),
        (
            "UpdateServer: the same member, reached by a write",
            "UpdateServer",
            json!({"ServerId": "s-bogus"}),
            vec![
                clause("serverId", SERVER_ID_PATTERN),
                floor("serverId", 19),
            ],
        ),
        (
            "DeleteServer: the same member, reached by a delete",
            "DeleteServer",
            json!({"ServerId": "s-bogus"}),
            vec![
                clause("serverId", SERVER_ID_PATTERN),
                floor("serverId", 19),
            ],
        ),
        (
            "StartServer: the same member, reached by a state change",
            "StartServer",
            json!({"ServerId": "s-bogus"}),
            vec![
                clause("serverId", SERVER_ID_PATTERN),
                floor("serverId", 19),
            ],
        ),
        (
            "ListUsers: the same member, reached by a list",
            "ListUsers",
            json!({"ServerId": "s-bogus"}),
            vec![
                clause("serverId", SERVER_ID_PATTERN),
                floor("serverId", 19),
            ],
        ),
        (
            "ListExecutions: a WorkflowId under its length minimum and off its pattern",
            "ListExecutions",
            json!({"WorkflowId": "w-BAD"}),
            vec![
                floor("workflowId", 19),
                clause("workflowId", WORKFLOW_ID_PATTERN),
            ],
        ),
        (
            "DescribeExecution: an ExecutionId under its length minimum and off its pattern",
            "DescribeExecution",
            json!({"WorkflowId": WELL_FORMED_WORKFLOW_ID, "ExecutionId": "not-a-uuid"}),
            vec![
                floor("executionId", 36),
                clause("executionId", EXECUTION_ID_PATTERN),
            ],
        ),
        (
            "CreateUser: a UserName under its length minimum and off its pattern",
            "CreateUser",
            json!({"ServerId": "s-0123456789abcdef0", "UserName": "a", "Role": ROLE}),
            vec![
                floor("userName", 3),
                clause("userName", USER_NAME_PATTERN),
            ],
        ),
    ];

    for (case, operation, request, clauses) in rows {
        let answer = emulator.call(operation, request).await;
        assert_stated(case, &answer, &clauses);
    }
}

/// RULE, with two members broken at once: each member's clauses keep that member's own order,
/// so one message can carry one member stated expression-first and another stated floor-first.
///
/// Asserted as the RELATIVE position of the two clauses of each member, because which member
/// a message states first is the validating walk's own order and not what this rule is about.
#[tokio::test]
async fn each_member_of_one_message_keeps_its_own_clause_order() {
    let emulator = Emulator::new();

    let answer = emulator
        .call(
            "CreateUser",
            json!({"ServerId": "s-bogus", "UserName": "a", "Role": ROLE}),
        )
        .await;
    let case = "CreateUser: a ServerId and a UserName each breaking both of its requirements";
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        answer.status, answer.body
    );
    let message = message_of(&answer);
    let position = |clause: &str| {
        message.find(clause).unwrap_or_else(|| {
            panic!("case {case:?}: expected the message to state {clause:?}, got {message:?}")
        })
    };

    let server_expression = position(&clause("serverId", SERVER_ID_PATTERN));
    let server_floor = position(&floor("serverId", 19));
    assert!(
        server_expression < server_floor,
        "case {case:?}: serverId states its expression clause first, got {message:?}"
    );

    let user_floor = position(&floor("userName", 3));
    let user_expression = position(&clause("userName", USER_NAME_PATTERN));
    assert!(
        user_floor < user_expression,
        "case {case:?}: userName states its floor clause first, got {message:?}"
    );

    assert!(
        message.starts_with("4 validation errors detected: "),
        "case {case:?}: expected the envelope to count all four clauses, got {message:?}"
    );
}
