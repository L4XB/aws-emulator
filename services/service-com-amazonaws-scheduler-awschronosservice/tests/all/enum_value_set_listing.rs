// SPDX-License-Identifier: CC0-1.0

//! How a value OUTSIDE an enumerated type is refused, driven over the real `restJson1` front
//! door on every enumerated type a request of this service can carry a value for.
//!
//! The rule this suite spans: a member whose target is an enumerated type admits exactly the
//! values that type declares, matched BYTE FOR BYTE, and a value outside them is refused 400
//! `ValidationException` with the single-violation sentence `<N> validation error(s)
//! detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must
//! satisfy enum value set: [<value set>]` — the value as submitted, the lowerCamel member
//! path (with the 1-based position and the `member` hop for a member of a list element), and
//! the type's whole value set listed in the order THIS SERVICE's front door states it, which
//! is computed from the values themselves (each value's bucket ascending) rather than read
//! off the model's declaration order. The order therefore belongs to the enumerated TYPE: one
//! type reads alike wherever it is carried — in a body member, inside a list element, or in a
//! query parameter of another operation — and for several of this service's types it is not
//! the order the model declares them in.
//!
//! The rows span that class rather than the one member a report cited: every enumerated type
//! a request can break, each binding kind (body, nested list element, query string), a
//! position other than the first in a list, and — for each type that has one — a value
//! differing from a permitted one ONLY IN CASE, which the same sentence refuses because the
//! match is case-sensitive.
//!
//! The last test pins where this check sits: it runs BEFORE the rule about which templated
//! block a target kind takes, so a value outside the enum is reported as such even on a
//! target that takes no ECS block at all, while a PERMITTED value passes this check and
//! reaches that rule — and no refused write leaves a schedule behind.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{call, clause, envelope, error_code, error_message, scheduler_router};

/// The execution role every target below is invoked with.
const ROLE: &str = "arn:aws:iam::000000000000:role/r";

/// The ECS cluster an ECS target names, and the task definition its parameters run.
const CLUSTER: &str = "arn:aws:ecs:eu-west-2:000000000000:cluster/nightly";
const TASK_DEFINITION: &str = "arn:aws:ecs:eu-west-2:000000000000:task-definition/roll-up:1";

/// A standard queue: a target kind that takes no ECS parameter block at all, which the last
/// test drives the ordering of the two checks over.
const QUEUE: &str = "arn:aws:sqs:eu-west-2:000000000000:q";

/// Every enumerated type of this model, as the values it DECLARES and as a refusal LISTS
/// them.
///
/// Declared halves: `smithy_query(query="shape",
/// shape="com.amazonaws.scheduler#PlacementStrategyType,...")`. Listed halves: the order this
/// service's front door states the set in, which is the model's own order for three of them
/// and not for the rest — so a suite that compared against the declaration would pass on the
/// three and fail on the others, and one that compared against a sort would pass on
/// `PlacementStrategyType` and fail on `LaunchType`.
const VALUE_SETS: &[(&str, &[&str], &[&str])] = &[
    (
        "PlacementStrategyType",
        &["random", "spread", "binpack"],
        &["binpack", "random", "spread"],
    ),
    (
        "PlacementConstraintType",
        &["distinctInstance", "memberOf"],
        &["memberOf", "distinctInstance"],
    ),
    (
        "LaunchType",
        &["EC2", "FARGATE", "EXTERNAL"],
        &["FARGATE", "EXTERNAL", "EC2"],
    ),
    (
        "PropagateTags",
        &["TASK_DEFINITION"],
        &["TASK_DEFINITION"],
    ),
    (
        "ActionAfterCompletion",
        &["NONE", "DELETE"],
        &["DELETE", "NONE"],
    ),
    (
        "FlexibleTimeWindowMode",
        &["OFF", "FLEXIBLE"],
        &["FLEXIBLE", "OFF"],
    ),
    (
        "AssignPublicIp",
        &["ENABLED", "DISABLED"],
        &["ENABLED", "DISABLED"],
    ),
    (
        "ScheduleState",
        &["ENABLED", "DISABLED"],
        &["ENABLED", "DISABLED"],
    ),
];

/// The requirement clause the enumerated type `shape` is stated with: its whole value set, in
/// the order this service lists it.
fn enum_requirement(shape: &str) -> String {
    let (_, _, listed) = VALUE_SETS
        .iter()
        .find(|(name, _, _)| *name == shape)
        .unwrap_or_else(|| panic!("case {shape:?}: no listing is stated for this type"));
    format!(
        "Member must satisfy enum value set: [{}]",
        listed.join(", ")
    )
}

/// A `CreateSchedule` body whose target names `arn` and carries `ecs_parameters`, with the
/// task definition every ECS block has to state already in place.
fn ecs_body(arn: &str, ecs_parameters: Value) -> Value {
    let mut parameters = ecs_parameters;
    parameters
        .as_object_mut()
        .expect("the ECS parameters under construction")
        .insert("TaskDefinitionArn".to_string(), json!(TASK_DEFINITION));
    let mut body = write_body(arn);
    body["Target"]["EcsParameters"] = parameters;
    body
}

/// A `CreateSchedule` body whose target names `arn` and carries no templated block.
///
/// `DISABLED`, because what is under test is what the write ACCEPTS: a schedule whose
/// occurrences nothing here is watching for has no reason to be invoked.
fn write_body(arn: &str) -> Value {
    json!({
        "ScheduleExpression": "at(2030-06-01T00:00:00)",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "DISABLED",
        "Target": { "Arn": arn, "RoleArn": ROLE }
    })
}

/// The path a clause names a member of the ECS block's `awsvpcConfiguration` at.
fn awsvpc_path(member: &str) -> String {
    format!("target.ecsParameters.networkConfiguration.awsvpcConfiguration.{member}")
}

/// One row of the refusal table below: the request to send, and the clause it must be
/// refused with.
struct Row {
    /// What this row is a case of, named in every assertion it fails.
    case: &'static str,
    /// The request: its method, its URI, and its body (`None` for a request that carries
    /// none, which is how a query-bound member is driven).
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The member path the clause names, the value the request submitted, and the enumerated
    /// type whose value set the clause has to list.
    path: String,
    value: &'static str,
    shape: &'static str,
}

/// One [`Row`], in the reading order the table states.
fn row(
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    path: String,
    value: &'static str,
    shape: &'static str,
) -> Row {
    Row {
        case,
        method,
        uri,
        body,
        path,
        value,
        shape,
    }
}

/// `POST /schedules/{name}`.
async fn create(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(router, "POST", &format!("/schedules/{name}"), Some(body)).await
}

#[tokio::test]
async fn a_value_outside_an_enumerated_type_is_refused_with_that_types_whole_value_set() {
    let router = scheduler_router();

    // (case, method, uri, body, member path, the value submitted, the enumerated type). One
    // row per enumerated type a request can carry a value for, over each binding kind, plus
    // a position past the first in a list.
    let rows: Vec<Row> = vec![
        row(
            "a placement strategy type outside the enum",
            "POST",
            "/schedules/strategy-outside".to_string(),
            Some(ecs_body(
                CLUSTER,
                json!({ "PlacementStrategy": [{ "type": "least" }] }),
            )),
            "target.ecsParameters.placementStrategy.1.member.type".to_string(),
            "least",
            "PlacementStrategyType",
        ),
        row(
            "the SECOND placement strategy outside the enum, the first admitted",
            "POST",
            "/schedules/strategy-second-outside".to_string(),
            Some(ecs_body(
                CLUSTER,
                json!({
                    "PlacementStrategy": [
                        { "type": "spread", "field": "memory" },
                        { "type": "least" }
                    ]
                }),
            )),
            "target.ecsParameters.placementStrategy.2.member.type".to_string(),
            "least",
            "PlacementStrategyType",
        ),
        row(
            "a placement strategy type differing from a permitted one only in case",
            "POST",
            "/schedules/strategy-cased".to_string(),
            Some(ecs_body(
                CLUSTER,
                json!({ "PlacementStrategy": [{ "type": "Spread" }] }),
            )),
            "target.ecsParameters.placementStrategy.1.member.type".to_string(),
            "Spread",
            "PlacementStrategyType",
        ),
        row(
            "a placement constraint type differing from a permitted one only in case",
            "POST",
            "/schedules/constraint-cased".to_string(),
            Some(ecs_body(
                CLUSTER,
                json!({ "PlacementConstraints": [{ "type": "MemberOf" }] }),
            )),
            "target.ecsParameters.placementConstraints.1.member.type".to_string(),
            "MemberOf",
            "PlacementConstraintType",
        ),
        row(
            "a launch type differing from a permitted one only in case",
            "POST",
            "/schedules/launch-cased".to_string(),
            Some(ecs_body(CLUSTER, json!({ "LaunchType": "Fargate" }))),
            "target.ecsParameters.launchType".to_string(),
            "Fargate",
            "LaunchType",
        ),
        row(
            "a propagate-tags value outside its single-valued enum",
            "POST",
            "/schedules/propagate-outside".to_string(),
            Some(ecs_body(
                CLUSTER,
                json!({ "PropagateTags": "TASK_DEFINITIONS" }),
            )),
            "target.ecsParameters.propagateTags".to_string(),
            "TASK_DEFINITIONS",
            "PropagateTags",
        ),
        row(
            "a public-address setting differing from a permitted one only in case",
            "POST",
            "/schedules/public-ip-cased".to_string(),
            Some(ecs_body(
                CLUSTER,
                json!({
                    "NetworkConfiguration": {
                        "awsvpcConfiguration": {
                            "Subnets": ["subnet-00"],
                            "AssignPublicIp": "Enabled"
                        }
                    }
                }),
            )),
            awsvpc_path("assignPublicIp"),
            "Enabled",
            "AssignPublicIp",
        ),
        row(
            "an action after completion differing from a permitted one only in case",
            "POST",
            "/schedules/action-cased".to_string(),
            Some({
                let mut body = write_body(QUEUE);
                body["ActionAfterCompletion"] = json!("Delete");
                body
            }),
            "actionAfterCompletion".to_string(),
            "Delete",
            "ActionAfterCompletion",
        ),
        row(
            "a flexible time window mode differing from a permitted one only in case",
            "POST",
            "/schedules/window-cased".to_string(),
            Some({
                let mut body = write_body(QUEUE);
                body["FlexibleTimeWindow"] = json!({ "Mode": "Off" });
                body
            }),
            "flexibleTimeWindow.mode".to_string(),
            "Off",
            "FlexibleTimeWindowMode",
        ),
        row(
            "a schedule state differing from a permitted one only in case",
            "POST",
            "/schedules/state-cased".to_string(),
            Some({
                let mut body = write_body(QUEUE);
                body["State"] = json!("Disabled");
                body
            }),
            "state".to_string(),
            "Disabled",
            "ScheduleState",
        ),
        row(
            "an UpdateSchedule carrying a state outside the enum",
            "PUT",
            "/schedules/state-cased-update".to_string(),
            Some({
                let mut body = write_body(QUEUE);
                body["State"] = json!("PAUSED");
                body
            }),
            "state".to_string(),
            "PAUSED",
            "ScheduleState",
        ),
        row(
            "a ListSchedules state filter outside the enum, bound to the query string",
            "GET",
            "/schedules?State=Enable".to_string(),
            None,
            "state".to_string(),
            "Enable",
            "ScheduleState",
        ),
    ];

    for Row {
        case,
        method,
        uri,
        body,
        path,
        value,
        shape,
    } in rows
    {
        let (status, answer) = call(&router, method, &uri, body).await;
        let expected = envelope(&[clause(value, &path, &enum_requirement(shape))]);
        let message = error_message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected a 400 ValidationException stating {expected:?}, got \
             {status} {answer}"
        );
    }
}

#[tokio::test]
async fn one_enumerated_type_reads_alike_on_every_member_that_targets_it() {
    let router = scheduler_router();

    // `ScheduleState` is carried by three members across three operations — a body member of
    // CreateSchedule and of UpdateSchedule, and a query parameter of ListSchedules — so the
    // listing belongs to the type rather than to a member, an operation or a binding.
    let requirement = enum_requirement("ScheduleState");
    let carried: Vec<(&str, &str, String, Option<Value>)> = vec![
        ("CreateSchedule", "POST", "/schedules/one-type-create".to_string(), {
            let mut body = write_body(QUEUE);
            body["State"] = json!("SUSPENDED");
            Some(body)
        }),
        ("UpdateSchedule", "PUT", "/schedules/one-type-update".to_string(), {
            let mut body = write_body(QUEUE);
            body["State"] = json!("SUSPENDED");
            Some(body)
        }),
        ("ListSchedules", "GET", "/schedules?State=SUSPENDED".to_string(), None),
    ];

    for (operation, method, uri, body) in carried {
        let (status, answer) = call(&router, method, &uri, body).await;
        let message = error_message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "ValidationException"),
            "case {operation:?}: expected a 400 ValidationException, got {status} {answer}"
        );
        assert!(
            message.ends_with(&requirement),
            "case {operation:?}: expected a message ending {requirement:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn the_enum_check_precedes_the_target_rule_and_no_refused_write_is_stored() {
    let router = scheduler_router();

    // One schedule that IS accepted, so the listing below has something to be only.
    let (status, answer) = create(&router, "queue-only", write_body(QUEUE)).await;
    assert_eq!(
        status, 200,
        "setup: a queue target with no templated block must be accepted, got {status} {answer}"
    );

    // Every PERMITTED placement strategy type passes the enum check on a target that takes
    // no ECS block at all, and is then refused by the rule about which block a target kind
    // takes. Source of the values: the declared half of `PlacementStrategyType` above.
    let (_, permitted, _) = VALUE_SETS
        .iter()
        .find(|(name, _, _)| *name == "PlacementStrategyType")
        .expect("the type this test is about");
    let mut refused: Vec<String> = Vec::new();
    for value in *permitted {
        let name = format!("permitted-{value}");
        let (status, answer) = create(
            &router,
            &name,
            ecs_body(QUEUE, json!({ "PlacementStrategy": [{ "type": value }] })),
        )
        .await;
        let message = error_message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                "Parameters EcsParameters not supported for the target."
            ),
            "case {value:?}: a permitted value passes the enum check and reaches the target \
             rule, got {status} {answer}"
        );
        refused.push(name);
    }

    // A value outside the enum, and one differing from a permitted value only in case, are
    // reported as the broken enum on that SAME target, so the field check is answered first.
    for value in ["least", "Spread"] {
        let name = format!("outside-{value}");
        let (status, answer) = create(
            &router,
            &name,
            ecs_body(QUEUE, json!({ "PlacementStrategy": [{ "type": value }] })),
        )
        .await;
        let expected = envelope(&[clause(
            value,
            "target.ecsParameters.placementStrategy.1.member.type",
            &enum_requirement("PlacementStrategyType"),
        )]);
        let message = error_message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {value:?}: expected the enum clause before the target rule, got \
             {status} {answer}"
        );
        refused.push(name);
    }

    // None of the refused writes left a schedule behind.
    for name in &refused {
        let (status, answer) = call(&router, "GET", &format!("/schedules/{name}"), None).await;
        let message = error_message(&answer);
        assert_eq!(
            (status, error_code(&answer).as_str(), message.as_str()),
            (
                404,
                "ResourceNotFoundException",
                format!("Schedule {name} does not exist.").as_str()
            ),
            "case {name:?}: a refused write must store nothing, got {status} {answer}"
        );
    }

    let (status, answer) = call(&router, "GET", "/schedules", None).await;
    let names: Vec<&str> = answer
        .get("Schedules")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("ListSchedules must list the schedules, got {answer}"))
        .iter()
        .map(|schedule| {
            schedule
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(
        (status, names.as_slice()),
        (200, ["queue-only"].as_slice()),
        "expected only the accepted schedule listed, got {status} {answer}"
    );
}
