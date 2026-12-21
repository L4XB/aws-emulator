// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH refusal a `DurableExecutionArn` that addresses no execution of
//! this endpoint draws, over every operation addressed by one.
//!
//! The rule asserted here, over a table spanning the class: **a handle that does not READ as the
//! composite identifier — one of the parts the identifier composes is outside the form or the
//! width the model declares for the thing that part names — is answered `400
//! InvalidParameterValueException` with `Invalid durable execution arn: '<the value sent>'`,
//! fixed text followed by the value the request carried; while a handle that DOES read as the
//! identifier and names a partition or a Region this endpoint does not serve addresses an
//! execution of another endpoint and is answered that same status and code with the fixed
//! sentence `Invalid Durable Execution ARN`, which carries nothing of the request. Both are
//! given ahead of every function and execution lookup, and a value past the member's own
//! `@length` maximum never reaches either: it is the framework's constraint refusal (`400
//! ValidationException`) naming that bound.** The two classes are two different answers, so a
//! client can tell "this handle does not parse" from "this handle is not addressable here", and
//! the first of them says WHICH of several handles was the one refused.
//!
//! The widths and forms come from the model
//! (`smithy_query(query="shape",shape="DurableExecutionArn")`): the member is
//! `@length(min: 1, max: 1024)` and its `@pattern` writes the partition, the Region, the
//! function's name, the version, the execution's name and the execution's id as runs of their
//! alphabets; the execution's id is bounded by the id its own operation is identified by
//! (`smithy_query(query="shape",shape="Operation")`, `Operation$Id` — 1..64) and the function
//! part carries the bare name AWS documents a 64-character limit on.
//!
//! The rows differ along what the rule generalises over: which part of the handle is at fault
//! (the execution's id, the function's name, the version digits, the partition, the Region), how
//! far past its bound it reaches (one character, and padded until the whole value sits at and
//! just below the member's own maximum), WHICH part the padding goes into, the spelling of the
//! foreign field (another real partition, a token that is no partition, another real Region, a
//! token that is no Region), the qualifier form carried beside it, and the operation driven. The
//! recorded case — a handle padded in its trailing id to exactly 1024 characters — is ONE row.
//!
//! Every row drives a real HTTP request through the router, so what is asserted is the wire
//! behaviour (status, error code, message); the live execution the rows are derived from is read
//! back afterwards to show every refusal resolved and moved nothing.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::{current_token, start_execution};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where the operations addressed by a `DurableExecutionArn` are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The modelled error every refusal in this suite carries (HTTP 400).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The error shape the framework's own constraint walk answers a value outside a member's
/// declared form with, ahead of every handler.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@length` maximum the model gives `DurableExecutionArn` itself
/// (`smithy_query(query="shape",shape="DurableExecutionArn")` — 1..1024).
const DURABLE_EXECUTION_ARN_MAX: usize = 1_024;

/// The `@length` maximum the model gives the execution's id
/// (`smithy_query(query="shape",shape="Operation")`, `Operation$Id` — 1..64), which is also the
/// documented limit on a function name given without an ARN.
const PART_MAX: usize = 64;

/// The partition every ARN this endpoint mints carries.
const SERVED_PARTITION: &str = "aws";

/// The fixed text the refusal of a value that does not READ as the identifier opens with; the
/// value the request sent follows it, single-quoted, and is the message's only variable part.
const UNREADABLE_PREFIX: &str = "Invalid durable execution arn: ";

/// The WHOLE sentence a handle that reads as the identifier but is not addressable from this
/// endpoint is refused with: it carries nothing of the request.
const NOT_ADDRESSABLE_HERE: &str = "Invalid Durable Execution ARN";

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// The body of an answer, for a failing assertion to report.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// A `DurableExecutionArn` in a path label that is not greedy: the slashes it carries are
/// percent-encoded exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// A base64 `CheckpointToken` in a query string.
fn in_query(token: &str) -> String {
    token
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
}

/// The parts a `DurableExecutionArn` composes, so a row varies ONE of them rather than
/// rewriting text.
#[derive(Clone, Debug)]
struct Handle {
    partition: String,
    region: String,
    function: String,
    qualifier: String,
    name: String,
    id: String,
}

impl Handle {
    /// A handle of this endpoint's partition and Region, naming `function`.
    fn of(function: &str, name: &str, id: &str) -> Self {
        Self {
            partition: SERVED_PARTITION.to_string(),
            region: REGION.to_string(),
            function: function.to_string(),
            qualifier: "$LATEST".to_string(),
            name: name.to_string(),
            id: id.to_string(),
        }
    }

    /// The identifier these parts compose, written exactly as the member's `@pattern` lays it
    /// out.
    fn arn(&self) -> String {
        let Self {
            partition,
            region,
            function,
            qualifier,
            name,
            id,
        } = self;
        format!(
            "arn:{partition}:lambda:{region}:{ACCOUNT}:function:{function}:{qualifier}\
             /durable-execution/{name}/{id}"
        )
    }

    /// The same handle with its ID segment padded with the pattern's alphabet until the whole
    /// identifier is `width` characters wide.
    fn padded_in_id(&self, width: usize) -> Self {
        let around = Self {
            id: String::new(),
            ..self.clone()
        }
        .arn()
        .chars()
        .count();
        let padding = width
            .checked_sub(around)
            .expect("the identifier around its id is narrower than the width being built");
        Self {
            id: "x".repeat(padding),
            ..self.clone()
        }
    }

    /// The same handle with its VERSION segment padded with digits until the whole identifier is
    /// `width` characters wide.
    fn padded_in_qualifier(&self, width: usize) -> Self {
        let around = Self {
            qualifier: String::new(),
            ..self.clone()
        }
        .arn()
        .chars()
        .count();
        let padding = width
            .checked_sub(around)
            .expect("the identifier around its version is narrower than the width being built");
        Self {
            qualifier: "9".repeat(padding),
            ..self.clone()
        }
    }
}

/// Which of the two refusals a row owes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Refusal {
    /// The value does not read as the identifier, so AWS quotes it back.
    Unreadable,
    /// The value reads as one of another endpoint's, so AWS states the fixed sentence.
    NotAddressableHere,
}

impl Refusal {
    /// The whole message this refusal carries for `arn`.
    fn message(self, arn: &str) -> String {
        match self {
            Self::Unreadable => format!("{UNREADABLE_PREFIX}'{arn}'"),
            Self::NotAddressableHere => NOT_ADDRESSABLE_HERE.to_string(),
        }
    }
}

/// One row: the handle sent, and the refusal it owes.
struct Row {
    case: String,
    arn: String,
    refusal: Refusal,
}

/// Every operation addressed by a `DurableExecutionArn` this suite drives: the read the issue
/// was filed against, the two reads and the two lifecycle moves beside it, and the checkpoint,
/// which models no 404 at all — the refusal belongs to the VALUE, so each answers the same one
/// (`smithy_query(query="operation",operation="GetDurableExecution,GetDurableExecutionHistory,\
/// ResumeDurableExecution,StopDurableExecution,CheckpointDurableExecution,\
/// GetDurableExecutionState")`).
const OPERATIONS: &[&str] = &[
    "GetDurableExecution",
    "GetDurableExecutionHistory",
    "ResumeDurableExecution",
    "StopDurableExecution",
    "CheckpointDurableExecution",
    "GetDurableExecutionState",
];

/// Drive one durable-execution operation on `arn`, at the method and path the model binds it to,
/// carrying `token` where the operation takes a `CheckpointToken`.
async fn drive(router: &MultiServiceRouter, operation: &str, arn: &str, token: &str) -> Answer {
    let path = in_path(arn);
    match operation {
        "GetDurableExecution" => {
            json_call(router, "GET", &format!("{DURABLE_EXECUTIONS_URI}/{path}"), &Value::Null).await
        }
        "GetDurableExecutionHistory" => json_call(
            router,
            "GET",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/history"),
            &Value::Null,
        )
        .await,
        "ResumeDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/resume"),
            &json!({}),
        )
        .await,
        "StopDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/stop"),
            &json!({ "ErrorType": "OperatorStop" }),
        )
        .await,
        "CheckpointDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/checkpoint"),
            &json!({ "CheckpointToken": token, "Updates": [] }),
        )
        .await,
        "GetDurableExecutionState" => json_call(
            router,
            "GET",
            &format!(
                "{DURABLE_EXECUTIONS_URI}/{path}/state?CheckpointToken={}",
                in_query(token)
            ),
            &Value::Null,
        )
        .await,
        other => panic!("the suite drives no operation named {other}"),
    }
}

/// Create one durable-capable function and bring it to `Active`.
async fn create_active(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
            "DurableConfig": { "ExecutionTimeout": 3_600 },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        body_of(&created)
    );
    make_activation_due(engine);
}

/// The rows, derived from one live handle's own parts.
fn rows(base: &Handle) -> Vec<Row> {
    // A Region and a partition this endpoint does not serve, each spelled as the member's
    // pattern admits.
    let foreign_region = if REGION == "us-west-2" {
        "us-east-1"
    } else {
        "us-west-2"
    };
    let unreadable: Vec<(String, Handle)> = vec![
        // The RECORDED case: every part inside the member's `@pattern` and the whole value at
        // the member's own `@length` maximum, so the framework hands it to the handler, where
        // the id it ends in is far wider than an execution id may be.
        (
            "a handle padded in its id to the member's own maximum width".to_string(),
            base.padded_in_id(DURABLE_EXECUTION_ARN_MAX),
        ),
        (
            "a handle padded in its id to one character short of that maximum".to_string(),
            base.padded_in_id(DURABLE_EXECUTION_ARN_MAX - 1),
        ),
        (
            "a handle padded in its version digits to the member's own maximum width".to_string(),
            base.padded_in_qualifier(DURABLE_EXECUTION_ARN_MAX),
        ),
        (
            "an execution id one character past the id's own maximum".to_string(),
            Handle {
                id: "x".repeat(PART_MAX + 1),
                ..base.clone()
            },
        ),
        (
            "a function name one character past the limit on a bare name".to_string(),
            Handle {
                function: "f".repeat(PART_MAX + 1),
                ..base.clone()
            },
        ),
        (
            "a version of digits past every number this service counts versions in".to_string(),
            Handle {
                qualifier: "18446744073709551616".to_string(),
                ..base.clone()
            },
        ),
    ];
    // …and the handles that DO read as the identifier, of an endpoint this one is not: each
    // spelling of a foreign partition and of a foreign Region, under each qualifier form a
    // started execution can carry.
    let mut not_here: Vec<(String, Handle)> = Vec::new();
    for qualifier in ["$LATEST", "1"] {
        for partition in ["aws-cn", "aws-us-gov", "not-a-partition"] {
            not_here.push((
                format!("a handle of the {partition} partition qualified by {qualifier}"),
                Handle {
                    partition: partition.to_string(),
                    qualifier: qualifier.to_string(),
                    ..base.clone()
                },
            ));
        }
        for region in [foreign_region, "xx-fake-9"] {
            not_here.push((
                format!("a handle of the {region} Region qualified by {qualifier}"),
                Handle {
                    region: region.to_string(),
                    qualifier: qualifier.to_string(),
                    ..base.clone()
                },
            ));
        }
    }

    unreadable
        .into_iter()
        .map(|(case, handle)| Row {
            case,
            arn: handle.arn(),
            refusal: Refusal::Unreadable,
        })
        .chain(not_here.into_iter().map(|(case, handle)| Row {
            case,
            arn: handle.arn(),
            refusal: Refusal::NotAddressableHere,
        }))
        .collect()
}

/// RULE: a handle that does not read as the composite identifier is refused with the sentence
/// that QUOTES the value the request sent, while one that reads as the identifier of another
/// partition or Region is refused with the fixed sentence that quotes nothing — the same two
/// answers for every operation addressed by a `DurableExecutionArn`, each given before anything
/// is looked up.
#[tokio::test]
async fn the_two_invalid_handle_refusals_stay_distinct() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "handle-refusal-wording";
    create_active(&router, &engine, function).await;
    let live = start_execution(&engine, function, "wording-run", b"{}");
    let token =
        current_token(&engine, function, "wording-run").expect("a running execution holds a token");
    let id = live
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a minted handle ends in the execution's own id");
    let base = Handle::of(function, "wording-run", &id);
    assert_eq!(
        base.arn(),
        live,
        "the fixture's parts must compose the handle this emulator minted"
    );

    // The fixture resolves before the table runs, so every refusal below is the row's doing.
    let before = drive(&router, "GetDurableExecution", &live, &token).await;
    assert_eq!(
        (before.status, before.string("Status")),
        (200, Some("RUNNING".to_string())),
        "the started execution must read as running, got {} {}",
        before.status,
        body_of(&before)
    );

    for row in rows(&base) {
        assert!(
            row.arn.chars().count() <= DURABLE_EXECUTION_ARN_MAX,
            "case {:?}: the row must stay inside the member's own maximum, got {} characters",
            row.case,
            row.arn.chars().count()
        );
        for operation in OPERATIONS {
            let case = format!("{operation} on {}", row.case);
            let expected = row.refusal.message(&row.arn);
            let answer = drive(&router, operation, &row.arn, &token).await;
            assert_eq!(
                answer.status,
                400,
                "case {case:?}: expected 400, got {} {}",
                answer.status,
                body_of(&answer)
            );
            assert!(
                answer.error_code().contains(INVALID_PARAMETER),
                "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
                answer.error_code()
            );
            let reported = message(&answer);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            // …and only the refusal AWS quotes the value in carries anything of the request: the
            // other names the parameter and nothing else, so a client can tell them apart on
            // their wording alone.
            assert_eq!(
                reported.contains(&row.arn),
                row.refusal == Refusal::Unreadable,
                "case {case:?}: only the {:?} refusal echoes the handle, got {reported:?}",
                Refusal::Unreadable
            );
        }
    }

    // Nothing above resolved or moved the execution the rows were derived from — the refusals
    // are given ahead of every lookup, so no row stopped, resumed or checkpointed anything.
    let after = drive(&router, "GetDurableExecution", &live, &token).await;
    assert_eq!(
        (after.status, after.string("Status")),
        (200, Some("RUNNING".to_string())),
        "the live execution must still be running, got {} {}",
        after.status,
        body_of(&after)
    );
}

/// RULE (the boundary either refusal is kept inside): a value PAST the member's own `@length`
/// maximum never reaches the handler's reading at all — it is the framework's constraint
/// refusal, quoting the value and stating the bound the model declares — while the value one
/// character shorter, at the maximum, is the handler's own quoted-value refusal.
#[tokio::test]
async fn a_handle_past_the_members_maximum_is_the_constraint_refusal() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "handle-refusal-bound";
    create_active(&router, &engine, function).await;
    let live = start_execution(&engine, function, "bound-run", b"{}");
    let token =
        current_token(&engine, function, "bound-run").expect("a running execution holds a token");
    let id = live
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a minted handle ends in the execution's own id");
    let base = Handle::of(function, "bound-run", &id);

    // Each published bound of the member, and one character past it.
    for (case, width) in [
        ("at the member's own maximum", DURABLE_EXECUTION_ARN_MAX),
        (
            "one character short of that maximum",
            DURABLE_EXECUTION_ARN_MAX - 1,
        ),
    ] {
        let arn = base.padded_in_id(width).arn();
        let answer = drive(&router, "GetDurableExecution", &arn, &token).await;
        let expected = format!("{UNREADABLE_PREFIX}'{arn}'");
        let reported = message(&answer);
        assert_eq!(
            (answer.status, reported.as_str()),
            (400, expected.as_str()),
            "case {case:?}: expected 400 {expected:?}, got {} {}",
            answer.status,
            body_of(&answer)
        );
        assert!(
            answer.error_code().contains(INVALID_PARAMETER),
            "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
            answer.error_code()
        );
    }

    let past = base.padded_in_id(DURABLE_EXECUTION_ARN_MAX + 1).arn();
    let case = "one character past the member's own maximum";
    let answer = drive(&router, "GetDurableExecution", &past, &token).await;
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected 400, got {} {}",
        answer.status,
        body_of(&answer)
    );
    assert!(
        answer.error_code().contains(VALIDATION_EXCEPTION),
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
        answer.error_code()
    );
    let stated = message(&answer);
    let clause = format!(
        "1 validation error detected: Value '{past}' at 'durableExecutionArn' failed to satisfy \
         constraint: Member must have length less than or equal to {DURABLE_EXECUTION_ARN_MAX}"
    );
    assert_eq!(
        stated, clause,
        "case {case:?}: expected {clause:?}, got {stated:?}"
    );

    // The live handle still reads, so the bound above refused values rather than the surface.
    let read = drive(&router, "GetDurableExecution", &live, &token).await;
    assert_eq!(
        (read.status, read.string("Status")),
        (200, Some("RUNNING".to_string())),
        "the live execution must still be running, got {} {}",
        read.status,
        body_of(&read)
    );
}
