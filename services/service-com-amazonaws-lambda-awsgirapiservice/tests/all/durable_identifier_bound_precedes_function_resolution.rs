// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN a `DurableExecutionArn` is judged against its own form: before
//! anything it names is resolved, and on each PART's own declared width rather than on the
//! width of the whole value.
//!
//! The rule asserted here, over a table spanning the class: **the gate on a
//! `DurableExecutionArn`'s form runs ahead of every function and execution lookup, so an
//! identifier one of whose parts is wider than the model declares the thing that part names to
//! be is answered `400 InvalidParameterValueException` with `Invalid durable execution arn:
//! '<the value sent>'` — fixed text and the value the request carried, which is the one thing
//! that says which handle was refused — the SAME status, code and
//! sentence whether or not the
//! function it names exists — while an identifier whose parts are all within their own bounds
//! is looked up however wide the whole value is, and a value past the MEMBER's own `@length`
//! maximum is the framework's constraint refusal (`400 ValidationException`) naming that
//! bound.** The widths come from the model: the member itself is `@length(min: 1, max: 1024)`
//! (`smithy_query(query="shape",shape="DurableExecutionArn")`), the execution id inside it is
//! the id its own operation is identified by (`Operation$Id`, 1..64) and the function part
//! carries the bare name AWS documents a 64-character limit on, while the version it is
//! qualified by names one this endpoint could have minted. The execution's NAME is read on no
//! width at all: a name no execution was started under names the execution that is MISSING.
//!
//! The rows differ along what the rule generalises over: WHICH part is over-wide (the
//! execution's id, the function's name, the version digits), how far past its bound the part
//! reaches (one character, and padded out until the whole identifier sits at and just below the
//! member's own maximum), which part the padding goes into (the version digits and the id),
//! whether the function the identifier names is one this account holds, and the operation
//! driven. The recorded case — an identifier padded out to exactly the member's maximum, naming
//! a function nobody created — is ONE row.
//!
//! Every row drives a real HTTP request through the router, so what is asserted is the wire
//! behaviour (status, error code, message); the live execution the held rows were derived from
//! is read back afterwards to show the refusals resolved and moved nothing.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::start_execution;
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where the operations addressed by a `DurableExecutionArn` are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The modelled error a value that addresses no execution of this endpoint draws.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The modelled error a well-formed identifier that resolves to nothing draws.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error shape the framework's own constraint walk answers a value outside a member's
/// declared form with, ahead of every handler.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The WHOLE sentence the durable-execution API date answers for a function it cannot resolve.
const FUNCTION_NOT_FOUND: &str = "Function not found";

/// The whole sentence every operation of this surface answers for an execution this account
/// does not hold.
const EXECUTION_DOES_NOT_EXIST: &str = "Durable Execution does not exist";

/// The fixed text the refusal of a value that does not READ as a durable-execution ARN opens
/// with; the value the request sent follows it, single-quoted.
const UNREADABLE_DURABLE_EXECUTION_ARN: &str = "Invalid durable execution arn: ";

/// The whole refusal a value that does not read as a durable-execution ARN draws.
fn unreadable_arn(arn: &str) -> String {
    format!("{UNREADABLE_DURABLE_EXECUTION_ARN}'{arn}'")
}

/// The `@length` maximum the model gives `DurableExecutionArn` itself
/// (`smithy_query(query="shape",shape="DurableExecutionArn")` — 1..1024).
const DURABLE_EXECUTION_ARN_MAX: usize = 1_024;

/// The `@length` maximum the model gives the execution's ID
/// (`smithy_query(query="shape",shape="Operation")`, `Operation$Id` — 1..64), which is also the
/// documented limit on a function name given without an ARN.
const PART_MAX: usize = 64;

/// The unpublished version's own label, the qualifier a started execution runs under.
const LATEST: &str = "$LATEST";

/// The `message` of a wire error, under either casing this model's error shapes spell it
/// (`InvalidParameterValueException$message`, `ResourceNotFoundException$Message`).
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

/// The parts a `DurableExecutionArn` composes, so a row varies ONE of them rather than
/// surgically rewriting text.
#[derive(Clone, Debug)]
struct Handle {
    /// The bare name of the function the execution belongs to.
    function: String,
    /// The version the execution runs under.
    qualifier: String,
    /// The execution's own name.
    name: String,
    /// The execution's own id.
    id: String,
}

impl Handle {
    /// The identifier these parts compose, written exactly as the member's `@pattern` lays it
    /// out.
    fn arn(&self) -> String {
        let Self {
            function,
            qualifier,
            name,
            id,
        } = self;
        format!(
            "arn:aws:lambda:{REGION}:{ACCOUNT}:function:{function}:{qualifier}\
             /durable-execution/{name}/{id}"
        )
    }

    /// The same handle with `id` in place of its execution id.
    fn with_id(&self, id: String) -> Self {
        Self {
            id,
            ..self.clone()
        }
    }

    /// The same handle with its ID segment padded until the whole identifier is `width`
    /// characters wide — how a value at (and past) the member's own `@length` maximum is
    /// written while staying inside its `@pattern`.
    fn padded_in_id(&self, width: usize) -> Self {
        let around = self.with_id(String::new()).arn().chars().count();
        let padding = width
            .checked_sub(around)
            .expect("the identifier around its id is narrower than the width being built");
        self.with_id("x".repeat(padding))
    }

    /// The same handle with its VERSION segment padded with digits until the whole identifier is
    /// `width` characters wide: the same total width, with every part still inside its own
    /// declared bound.
    fn padded_in_qualifier(&self, width: usize) -> Self {
        let bare = Self {
            qualifier: String::new(),
            ..self.clone()
        };
        let padding = width
            .checked_sub(bare.arn().chars().count())
            .expect("the identifier around its qualifier is narrower than the width being built");
        Self {
            qualifier: "9".repeat(padding),
            ..self.clone()
        }
    }
}

/// Which resource a row leaves unresolvable, and so which answer it owes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unresolvable {
    /// The value addresses no execution of this endpoint at all, so it is refused on its form
    /// before anything is looked up.
    Identifier,
    /// The FUNCTION the identifier names, at the version it names.
    Function,
    /// The execution itself, under a function this emulator holds.
    Execution,
}

/// One row: an identifier built from the fixture's parts, and the resource it leaves
/// unresolvable.
struct Row {
    case: &'static str,
    handle: Handle,
    unresolvable: Unresolvable,
}

/// The operations the shared gate is driven over: the read the issue was filed against and the
/// two the same identifier addresses beside it, each modelling `ResourceNotFoundException`
/// (`smithy_query(query="operation",operation="GetDurableExecution,GetDurableExecutionHistory,\
/// StopDurableExecution")`).
const OPERATIONS: &[&str] = &[
    "GetDurableExecution",
    "GetDurableExecutionHistory",
    "StopDurableExecution",
];

/// Drive one durable-execution operation on `arn`, at the method and path the model binds it to.
async fn drive(router: &MultiServiceRouter, operation: &str, arn: &str) -> Answer {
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
        "StopDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/stop"),
            &json!({ "ErrorType": "OperatorStop" }),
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

/// The rows, built from one fixture's own parts so the table is identical for a function this
/// account holds and for one it does not.
fn rows(base: &Handle) -> Vec<Row> {
    vec![
        // The recorded case: the identifier padded until the whole value sits exactly at the
        // member's own maximum, which keeps it inside the `@pattern` and inside `@length`, so
        // the framework hands it to the handler — where the VERSION it names is no version this
        // endpoint could have minted (recorded: corpus `simparity-behavioral-aws-v1`, trace
        // `lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected`).
        Row {
            case: "an identifier at the member's own maximum width padded in its version digits",
            handle: base.padded_in_qualifier(DURABLE_EXECUTION_ARN_MAX),
            unresolvable: Unresolvable::Identifier,
        },
        Row {
            case: "an identifier padded in its id out to the member's own maximum width",
            handle: base.padded_in_id(DURABLE_EXECUTION_ARN_MAX),
            unresolvable: Unresolvable::Identifier,
        },
        Row {
            case: "an identifier padded in its id to one character short of that maximum",
            handle: base.padded_in_id(DURABLE_EXECUTION_ARN_MAX - 1),
            unresolvable: Unresolvable::Identifier,
        },
        Row {
            case: "an execution id one character past the id's own maximum",
            handle: base.with_id("x".repeat(PART_MAX + 1)),
            unresolvable: Unresolvable::Identifier,
        },
        // …and AT that bound the identifier is read, so what it resolves to decides the answer.
        Row {
            case: "an execution id at the id's own maximum",
            handle: base.with_id("x".repeat(PART_MAX)),
            unresolvable: Unresolvable::Execution,
        },
        // The execution's NAME is not read on any width: a name no execution was started
        // under names the execution that is MISSING, whatever its width (recorded: corpus
        // `simparity-behavioral-aws-v1`, trace
        // `lambda.stop-durable-execution-name-past-64-chars-rejected`).
        Row {
            case: "an execution name one character past the name's own maximum",
            handle: Handle {
                name: "e".repeat(PART_MAX + 1),
                ..base.clone()
            },
            unresolvable: Unresolvable::Execution,
        },
        Row {
            case: "an execution name at the name's own maximum",
            handle: Handle {
                name: "e".repeat(PART_MAX),
                ..base.clone()
            },
            unresolvable: Unresolvable::Execution,
        },
        // …and a part inside its own bound is LOOKED UP, whatever it names: a version in the form
        // the identifier admits that the function never published names the FUNCTION that is
        // missing rather than a value that is no identifier.
        Row {
            case: "a version number the function never published",
            handle: Handle {
                qualifier: "7".to_string(),
                ..base.clone()
            },
            unresolvable: Unresolvable::Function,
        },
        Row {
            case: "a function name one character past the limit on a bare name",
            handle: Handle {
                function: "f".repeat(PART_MAX + 1),
                ..base.clone()
            },
            unresolvable: Unresolvable::Identifier,
        },
    ]
}

/// What `row` owes, given whether the fixture's function is one this account holds: a refusal
/// on the identifier's form is the same answer either way, while a row that is LOOKED UP reports
/// the resource that is really missing — the function, when the fixture names one nobody
/// created. It is the same answer whichever OPERATION of the surface was asked, because each of
/// the three sentences belongs to the condition rather than to the operation.
fn expected(row: &Row, function_is_held: bool) -> (u16, &'static str, String) {
    match row.unresolvable {
        Unresolvable::Identifier => (400, INVALID_PARAMETER, unreadable_arn(&row.handle.arn())),
        Unresolvable::Function => (404, RESOURCE_NOT_FOUND, FUNCTION_NOT_FOUND.to_string()),
        Unresolvable::Execution if !function_is_held => {
            (404, RESOURCE_NOT_FOUND, FUNCTION_NOT_FOUND.to_string())
        }
        // Every operation of this surface words a missing execution with the one sentence AWS
        // words it with, carrying nothing of the request.
        Unresolvable::Execution => (404, RESOURCE_NOT_FOUND, EXECUTION_DOES_NOT_EXIST.to_string()),
    }
}

/// Drive the whole table against one fixture and assert each row's answer.
async fn assert_table(router: &MultiServiceRouter, base: &Handle, function_is_held: bool) {
    let held = if function_is_held {
        "a function this account holds"
    } else {
        "a function nobody created"
    };
    for row in rows(base) {
        let arn = row.handle.arn();
        for operation in OPERATIONS {
            let case = format!("{operation} on {} naming {held}", row.case);
            let (status, code, sentence) = expected(&row, function_is_held);
            let answer = drive(router, operation, &arn).await;
            assert_eq!(
                answer.status,
                status,
                "case {case:?}: expected {status}, got {} {}",
                answer.status,
                body_of(&answer)
            );
            assert!(
                answer.error_code().contains(code),
                "case {case:?}: expected {code}, got {:?}",
                answer.error_code()
            );
            let reported = message(&answer);
            assert_eq!(
                reported, sentence,
                "case {case:?}: expected {sentence:?}, got {reported:?}"
            );
        }
    }

    // One character PAST the member's own maximum is a different refusal altogether: the
    // framework's constraint walk answers it ahead of every handler, quoting the value and
    // stating the bound the model declares, so this service's own sentence is never given.
    let past = base.padded_in_id(DURABLE_EXECUTION_ARN_MAX + 1).arn();
    let case = format!("an identifier one character past the member's maximum, naming {held}");
    let answer = drive(router, "GetDurableExecution", &past).await;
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
}

/// RULE: the gate on a `DurableExecutionArn`'s own form runs before any function or execution is
/// resolved, so an identifier with an over-wide part is the parameter violation it is — the same
/// status, code and sentence whether or not the function it names exists — while an identifier
/// whose parts are all in bounds is looked up however wide the whole value is.
#[tokio::test]
async fn an_over_wide_identifier_part_is_refused_before_the_function_is_resolved() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "bound-order-held";
    create_active(&router, &engine, function).await;
    let handle = start_execution(&engine, function, "bound-order-run", b"{}");
    let id = handle
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a minted handle ends in the execution's own id");
    let held = Handle {
        function: function.to_string(),
        qualifier: LATEST.to_string(),
        name: "bound-order-run".to_string(),
        id,
    };
    assert_eq!(
        held.arn(),
        handle,
        "the fixture's parts must compose the handle this emulator minted"
    );

    // The fixture resolves before the table runs, so every refusal below is the row's doing.
    let live = drive(&router, "GetDurableExecution", &handle).await;
    assert_eq!(
        (live.status, live.string("Status")),
        (200, Some("RUNNING".to_string())),
        "the started execution must read as running, got {} {}",
        live.status,
        body_of(&live)
    );

    assert_table(&router, &held, true).await;

    // The same table against a function nobody created: a row refused on the identifier's form
    // is refused identically, which is what "before the lookup" MEANS, and only the rows that
    // are looked up change their answer — to the missing function.
    let absent = Handle {
        function: "bound-order-absent".to_string(),
        ..held.clone()
    };
    assert_table(&router, &absent, false).await;

    // Nothing above resolved or moved the execution the rows were derived from.
    let still = drive(&router, "GetDurableExecution", &handle).await;
    assert_eq!(
        (still.status, still.string("Status")),
        (200, Some("RUNNING".to_string())),
        "the live execution must still be running, got {} {}",
        still.status,
        body_of(&still)
    );
}
