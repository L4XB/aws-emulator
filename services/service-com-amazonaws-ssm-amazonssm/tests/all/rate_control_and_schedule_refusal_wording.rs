// SPDX-License-Identifier: CC0-1.0

//! The SENTENCES this service refuses an unschedulable association schedule and a
//! rate-controlled automation start with, and the expression its error-bound clause quotes.
//!
//! Three rules, each asserted over a table whose rows span what it generalises over rather than
//! the one request a recording happened to make:
//!
//! 1. **An unschedulable cron expression.** A State Manager write naming a `cron(...)`
//!    expression whose occurrence pattern State Manager does not apply an association on is
//!    refused `InvalidSchedule` with ONE sentence: fixed text stating the patterns it does
//!    apply one on and an example expression of each, with the rejected expression — and
//!    nothing else of the request — echoed into it. The rows vary the expression, the field it
//!    is unschedulable for and the write that carries it.
//! 2. **A start that names targets and no target parameter.** `TargetParameterName` is
//!    "the name of the parameter used as the target resource for the rate-controlled
//!    execution" and `Targets` is "required if you specify TargetParameterName", so a start
//!    naming one half of that pair is refused
//!    `InvalidAutomationExecutionParametersException` with the sentence that names the feature
//!    the pair serves. The rows vary the targets, the operation and the runbook.
//! 3. **What a `@pattern` clause about an error bound QUOTES.** A value outside the modelled
//!    expression of `MaxErrors` is refused quoting that expression as the model declares it —
//!    the `^`…`$` pair included — so a validator a caller compiles out of the clause refuses
//!    every value the service refused and admits the ones it serves. The rows vary the
//!    operation carrying the member and the value that broke the expression.
//!
//! A fourth rule rides with rule 2, because it decides WHICH of two faults of one start is
//! stated: a required parameter the start left without a value is stated ahead of an input the
//! runbook declares no parameter of.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, through the shared harnesses
//! in `all/parameter_store.rs` and `all/state_manager_associations.rs`.

use regex::Regex;
use serde_json::{json, Value};

use crate::parameter_store::{call, error_code, error_message, router};
use crate::state_manager_associations::{call as association_call, service, AGENT};

/// The expression the model declares for `MaxErrors`
/// (`smithy_query(query="shape",shape="MaxErrors")`: `length 1..7` with this pattern), which is
/// the text a clause about that member quotes.
const MAX_ERRORS_EXPRESSION: &str = "^([1-9][0-9]*|[0]|[1-9][0-9]%|[0-9]%|100%)$";

/// Where a constraint clause's expression starts, for reading back the text the service quoted.
const PATTERN_REQUIREMENT: &str = "Member must satisfy regular expression pattern: ";

/// A managed-node id every constraint of this service's targeting admits.
const NODE: &str = "i-0123456789abcdef0";

/// The sentence a State Manager write refuses an unschedulable `cron(...)` expression with:
/// the rejected expression is the ONLY part of it that comes from the request.
fn cron_not_accepted(expression: &str) -> String {
    format!(
        "Schedule expression {expression} is currently not accepted. Supported expressions are \
         every half, 1, 2, 4, 8 or 12 hour(s), every specified day and time of the week, or a \
         specific day in a specific week of the month Supported examples are: \
         cron(0 0/30 * 1/1 * ? *), cron(0 0 0/4 1/1 * ? *), cron(0 0 10 ? * SUN *), \
         cron(0 0 10 ? * * *), cron(0 0 ? * TUE#2 *)"
    )
}

/// RULE 1: every write that takes a schedule refuses an unschedulable cron expression with that
/// one sentence, whatever the expression and whichever write carries it.
#[tokio::test]
async fn an_unschedulable_cron_expression_is_refused_with_the_forms_and_the_examples() {
    // (case, the expression the write names)
    let rows: Vec<(&str, &str)> = vec![
        ("a range of weekdays", "cron(0 0 ? * MON-FRI *)"),
        ("a range of two weekdays", "cron(15 10 ? * TUE-WED *)"),
        ("a range of weekdays written in numbers", "cron(0 0 ? * 2-6 *)"),
        ("a range of weekdays, seconds stated", "cron(0 0 9 ? * MON-WED *)"),
    ];

    for (case, expression) in rows {
        let (router, _engine) = service();
        // The CREATE: the expression is echoed into the sentence and nothing else of the
        // request is.
        let (status, refused) = association_call(
            &router,
            "CreateAssociation",
            &json!({ "Name": AGENT, "ScheduleExpression": expression }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidSchedule"),
            "case {case:?}: expected 400 InvalidSchedule, got {status} {refused}"
        );
        assert_eq!(
            error_message(&refused),
            cron_not_accepted(expression),
            "case {case:?}: expected the sentence stating the supported forms and examples, got \
             {refused}"
        );

        // The UPDATE of an association the create served reads the same rule the same way.
        let (status, created) = association_call(
            &router,
            "CreateAssociation",
            &json!({ "Name": AGENT, "ScheduleExpression": "cron(0 2 ? * * *)" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the schedulable create must be served, got {status} {created}"
        );
        let association_id = created["AssociationDescription"]["AssociationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports an id, got {created}"))
            .to_string();
        let (status, refused) = association_call(
            &router,
            "UpdateAssociation",
            &json!({
                "AssociationId": association_id,
                "ScheduleExpression": expression,
            }),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&refused).as_str(),
                error_message(&refused)
            ),
            (400, "InvalidSchedule", cron_not_accepted(expression)),
            "case {case:?}: expected the update to refuse it the same way, got {status} {refused}"
        );
    }
}

/// A runbook that declares `Span` with no default and one step that waits it out, so a start has
/// to supply that parameter and a start that supplies another names an input it declares nothing
/// for.
fn waiting_runbook() -> Value {
    json!({
        "schemaVersion": "0.3",
        "parameters": { "Span": { "type": "String", "description": "how long to wait" } },
        "mainSteps": [{
            "name": "wait",
            "action": "aws:sleep",
            "inputs": { "Duration": "PT0S" },
        }],
    })
}

/// Create the runbook `name` through this service's own `CreateDocument`.
async fn given_runbook(router: &smithy_server_runtime::MultiServiceRouter, case: &str, name: &str) {
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": waiting_runbook().to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the runbook must be created, got {status} {created}"
    );
}

/// RULE 2: a start naming targets with no parameter to bind them to is refused for RATE
/// CONTROL, in the one sentence this service states that rule in — and RULE 4: a required
/// parameter left without a value is stated ahead of an input the runbook declares none of.
#[tokio::test]
async fn a_start_naming_targets_without_a_target_parameter_is_refused_for_rate_control() {
    const RATE_CONTROL: &str = "TargetParameterName must be specified for rate control. ";
    const RUNBOOK: &str = "Waiting-For-A-Span";

    let router = router();
    given_runbook(&router, "the rate-control case", RUNBOOK).await;

    // (case, the operation, the members the start states beside the runbook, the sentence)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "one target value, no target parameter",
            "StartAutomationExecution",
            json!({ "Targets": [{ "Key": "ParameterValues", "Values": ["one"] }] }),
            RATE_CONTROL.to_string(),
        ),
        (
            "three target values, no target parameter",
            "StartAutomationExecution",
            json!({ "Targets": [{ "Key": "ParameterValues", "Values": ["a", "b", "c"] }] }),
            RATE_CONTROL.to_string(),
        ),
        (
            "nodes named as targets, no target parameter",
            "StartAutomationExecution",
            json!({ "Targets": [{ "Key": "InstanceIds", "Values": [NODE] }] }),
            RATE_CONTROL.to_string(),
        ),
        (
            "a required parameter left out beside an input the runbook declares none of",
            "StartAutomationExecution",
            json!({ "Parameters": { "Interval": ["PT1S"] } }),
            "Missing required parameter: Span in user inputs.".to_string(),
        ),
        (
            "a required parameter left out and nothing else",
            "StartAutomationExecution",
            json!({}),
            "Missing required parameter: Span in user inputs.".to_string(),
        ),
        (
            "an input the runbook declares none of, every required parameter supplied",
            "StartAutomationExecution",
            json!({ "Parameters": { "Span": ["PT1S"], "Interval": ["PT1S"] } }),
            "Undefined execution inputs: [Interval].".to_string(),
        ),
    ];

    for (case, operation, members, sentence) in rows {
        let mut body = json!({ "DocumentName": RUNBOOK });
        for (member, value) in members.as_object().into_iter().flatten() {
            body[member] = value.clone();
        }
        let (status, refused) = call(&router, operation, &body).await;
        assert_eq!(
            (
                status,
                error_code(&refused).as_str(),
                error_message(&refused)
            ),
            (
                400,
                "InvalidAutomationExecutionParametersException",
                sentence.clone()
            ),
            "case {case:?}: expected 400 with {sentence:?}, got {status} {refused}"
        );
    }

    // The EXECUTION PREVIEW takes the same execution inputs and so cannot read them another
    // way: the same start, previewed, is refused the same sentence.
    let (status, refused) = call(
        &router,
        "StartExecutionPreview",
        &json!({
            "DocumentName": RUNBOOK,
            "ExecutionInputs": { "Automation": {
                "Targets": [{ "Key": "ParameterValues", "Values": ["one"] }],
            }},
        }),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&refused).as_str(),
            error_message(&refused)
        ),
        (
            400,
            "ValidationException",
            RATE_CONTROL.to_string()
        ),
        "case \"the same inputs, previewed\": expected the same sentence, got {status} {refused}"
    );
}

/// One operation that carries the error bound, with the rest of the request it travels in.
struct Carrier {
    /// What the row is about.
    case: &'static str,
    /// The operation the value travels to.
    operation: &'static str,
    /// The whole request, carrying `value` in `MaxErrors`.
    request: fn(&str) -> Value,
}

/// RULE 3: a clause about an error bound quotes the modelled expression as declared, so a
/// validator compiled out of the clause refuses what the service refused and admits what it
/// serves.
#[tokio::test]
async fn an_error_bound_clause_quotes_the_modelled_expression_with_its_anchors() {
    let router = router();
    let requirement = format!("{PATTERN_REQUIREMENT}{MAX_ERRORS_EXPRESSION}");
    let compiled = Regex::new(MAX_ERRORS_EXPRESSION).expect("the modelled expression compiles");

    // The operations that carry the member, each with the rest of its own request.
    let carriers: Vec<Carrier> = vec![
        Carrier {
            case: "an automation start's error bound",
            operation: "StartAutomationExecution",
            request: |value| json!({ "DocumentName": "Any-Runbook", "MaxErrors": value }),
        },
        Carrier {
            case: "a Run Command send's error bound",
            operation: "SendCommand",
            request: |value| {
                json!({
                    "DocumentName": "AWS-RunShellScript",
                    "InstanceIds": [NODE],
                    "MaxErrors": value,
                })
            },
        },
        Carrier {
            case: "an association create's error bound",
            operation: "CreateAssociation",
            request: |value| json!({ "Name": "AWS-UpdateSSMAgent", "MaxErrors": value }),
        },
        Carrier {
            case: "a maintenance-window task register's error bound",
            operation: "RegisterTaskWithMaintenanceWindow",
            request: |value| {
                json!({
                    "WindowId": "mw-00000000000000000",
                    "TaskType": "RUN_COMMAND",
                    "TaskArn": "AWS-RunShellScript",
                    "MaxErrors": value,
                })
            },
        },
    ];

    // The values outside the expression: text, a negative count, a percentage past the one
    // ceiling it admits, a leading zero and a count no band of it states.
    let outside = ["abc", "-1", "101%", "00", "1%%"];
    // The values inside it, at each published form: the bare zero, counts, and percentages at
    // one and two digits and at the ceiling.
    let inside = ["0", "1", "42", "0%", "9%", "10%", "100%"];

    for Carrier {
        case,
        operation,
        request,
    } in carriers
    {
        for value in outside {
            let case = &format!("{case} of {value:?}");
            let (status, refused) = call(&router, operation, &request(value)).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} {refused}"
            );
            let stated = error_message(&refused);
            assert!(
                stated.contains("at 'maxErrors'") && stated.contains(&requirement),
                "case {case:?}: expected a clause at 'maxErrors' quoting {MAX_ERRORS_EXPRESSION:?}, \
                 got {stated:?}"
            );
            assert!(
                !compiled.is_match(value),
                "case {case:?}: the quoted expression must refuse the value the service refused"
            );
        }
        for value in inside {
            let case = &format!("{case} of {value:?}, inside the expression");
            assert!(
                compiled.is_match(value),
                "case {case:?}: the quoted expression must admit a value the service serves"
            );
            let (status, answered) = call(&router, operation, &request(value)).await;
            let refused_for_the_bound = status == 400
                && error_code(&answered) == "ValidationException"
                && error_message(&answered).contains("at 'maxErrors'");
            assert!(
                !refused_for_the_bound,
                "case {case:?}: a value the expression admits is refused for nothing about \
                 'maxErrors', got {status} {answered}"
            );
        }
    }
}
