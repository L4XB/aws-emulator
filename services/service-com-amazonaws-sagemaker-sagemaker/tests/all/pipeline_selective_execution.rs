// SPDX-License-Identifier: CC0-1.0

//! What SageMaker Pipelines REFUSES about a pipeline's parameters, a second stop and a
//! selective run — and what a selective run reports about the steps it did not re-run.
//!
//! The rules under test, each over a table of inputs rather than one recorded call:
//!
//! * a definition's `DefaultValue` is held to the `Type` its parameter declares, so a
//!   default that cannot be read as that type is refused and no pipeline is written;
//! * a start's `PipelineParameters` values are held to the same declarations, so a value
//!   that cannot be read as the parameter's type is refused and no run is created;
//! * a run already `Stopping` takes no second stop: the stop that was accepted is
//!   idempotent for its own `ClientRequestToken`, and any other token is refused;
//! * a selective run's source must have finished, and a selection naming no source must be
//!   closed under the definition's dependency edges;
//! * a selective run reports a row for EVERY step of its definition — the reused ones as the
//!   source performed them, tagged with the source they came from.
//!
//! The stop and selective-reuse rules reach ANOTHER service (Amazon SQS, and IAM for the
//! role), so those cases mount them beside SageMaker on ONE shared engine through the same
//! `MultiServiceRouter` the router uses, exactly as the callback suite does.

use serde_json::{json, Value};

use super::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};
use super::pipeline_callback_step::{callback_step, given_role, Emulator as CallbackEmulator};
use super::pipeline_lifecycle::{create_body, step, token, DEFINITION_VERSION};

/// One case of the assignment table: its name, the `PipelineParameters` the start assigned,
/// the `(name, value)` pairs the refusal must list as undeclared, and the
/// `(name, type, value)` triples it must quote as unreadable.
type AssignmentCase = (
    &'static str,
    Value,
    Vec<(&'static str, &'static str)>,
    Vec<(&'static str, &'static str, &'static str)>,
);

/// A definition declaring `parameters` and `steps`.
fn definition(parameters: Value, steps: Value) -> String {
    json!({
        "Version": DEFINITION_VERSION,
        "Metadata": {},
        "Parameters": parameters,
        "Steps": steps,
    })
    .to_string()
}

/// The one step every pipeline in the parameter cases declares.
fn one_step() -> Value {
    json!([step("Only", &[])])
}

/// RULE: every parameter a pipeline definition declares is type-checked against the
/// `DefaultValue` it carries, so a default that cannot be read as the declared `Type` is
/// refused with `ValidationException` naming that parameter, and nothing is written.
#[tokio::test]
async fn create_pipeline_type_checks_every_declared_default() {
    let emulator = Emulator::new();

    // Rows span the parameter types the SageMaker Python SDK serialises (String, Integer,
    // Float, Boolean), both forms a default arrives in (a JSON value of the type and text
    // spelling one), a declaration carrying no default, and a type outside that catalog.
    // `Some(name)` is the parameter the refusal must name.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "integerdefault",
            json!([{ "Name": "Rounds", "Type": "Integer", "DefaultValue": 2 }]),
            None,
        ),
        (
            "integerastext",
            json!([{ "Name": "Rounds", "Type": "Integer", "DefaultValue": "2" }]),
            None,
        ),
        (
            "integerasaword",
            json!([{ "Name": "ShardCount", "Type": "Integer", "DefaultValue": "three" }]),
            Some("ShardCount"),
        ),
        (
            "integerwithafraction",
            json!([{ "Name": "Rounds", "Type": "Integer", "DefaultValue": 2.5 }]),
            Some("Rounds"),
        ),
        (
            "floatdefault",
            json!([{ "Name": "Ratio", "Type": "Float", "DefaultValue": 0.5 }]),
            None,
        ),
        (
            "floatasaword",
            json!([{ "Name": "Ratio", "Type": "Float", "DefaultValue": "half" }]),
            Some("Ratio"),
        ),
        (
            "booleandefault",
            json!([{ "Name": "Enabled", "Type": "Boolean", "DefaultValue": true }]),
            None,
        ),
        (
            "booleanasanumber",
            json!([{ "Name": "Enabled", "Type": "Boolean", "DefaultValue": 1 }]),
            Some("Enabled"),
        ),
        (
            "stringdefault",
            json!([{ "Name": "Text", "Type": "String", "DefaultValue": "alpha" }]),
            None,
        ),
        (
            "stringasanumber",
            json!([{ "Name": "Text", "Type": "String", "DefaultValue": 7 }]),
            Some("Text"),
        ),
        (
            "nodefaultdeclared",
            json!([{ "Name": "Rounds", "Type": "Integer" }]),
            None,
        ),
        (
            "thesecondparameterisbad",
            json!([
                { "Name": "Rounds", "Type": "Integer", "DefaultValue": 2 },
                { "Name": "Ratio", "Type": "Float", "DefaultValue": "half" },
            ]),
            Some("Ratio"),
        ),
    ];

    for (name, parameters, expected) in cases {
        let body = create_body(
            name,
            &definition(parameters, one_step()),
            &token(name),
        );
        let (status, answered) = emulator.call("CreatePipeline", &body).await;
        let described = emulator
            .call("DescribePipeline", &json!({ "PipelineName": name }))
            .await;
        match expected {
            None => {
                assert_eq!(
                    status, 200,
                    "case {name}: a default of its declared type is accepted, got {status} \
                     with {answered}"
                );
                assert_eq!(
                    described.0, 200,
                    "case {name}: the accepted pipeline reads back, got {described:?}"
                );
            }
            Some(parameter) => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {name}: expected 400 ValidationException, got {status} with \
                     {answered}"
                );
                assert_eq!(
                    message(&answered),
                    format!(
                        "Parameter Default Value for Parameter Name [{parameter}] is invalid."
                    ),
                    "case {name}: the refusal names the parameter, got {answered}"
                );
                // Nothing was created: the name resolves to no pipeline at all.
                assert_eq!(
                    (described.0, error_code(&described.1).as_str()),
                    (400, "ResourceNotFound"),
                    "case {name}: a refused create writes nothing, got {described:?}"
                );
                assert!(
                    message(&described.1).contains("does not exist"),
                    "case {name}: the reader says the pipeline does not exist, got \
                     {described:?}"
                );
            }
        }
    }
}

/// RULE: every assignment a start makes is held to the definition's declarations — the
/// parameter it names and the `Type` that parameter's values are read as — so an assignment
/// naming nothing declared, or carrying a value that cannot be read as the declared type, is
/// refused with one `ValidationException` listing all of them, and no run is created.
#[tokio::test]
async fn a_start_holds_its_assignments_to_the_definition() {
    let emulator = Emulator::new();
    let declared = definition(
        json!([
            { "Name": "Rounds", "Type": "Integer", "DefaultValue": 2 },
            { "Name": "Ratio", "Type": "Float", "DefaultValue": 0.5 },
            { "Name": "Enabled", "Type": "Boolean", "DefaultValue": true },
            { "Name": "Text", "Type": "String", "DefaultValue": "alpha" },
        ]),
        one_step(),
    );
    emulator
        .ok(
            "CreatePipeline",
            &create_body("typedparams", &declared, &token("typedparams")),
        )
        .await;

    // Rows differ along the declared type, the value assigned, how many of the assignments
    // are wrong, whether the name is declared at all, and whether both defects are present.
    let cases: Vec<AssignmentCase> = vec![
        (
            "every-value-readable",
            json!([
                { "Name": "Rounds", "Value": "11" },
                { "Name": "Ratio", "Value": "0.25" },
                { "Name": "Enabled", "Value": "false" },
                { "Name": "Text", "Value": "beta" },
            ]),
            vec![],
            vec![],
        ),
        (
            "an-integer-given-a-word",
            json!([{ "Name": "Rounds", "Value": "three" }]),
            vec![],
            vec![("Rounds", "Integer", "three")],
        ),
        (
            "an-integer-given-a-fraction",
            json!([{ "Name": "Rounds", "Value": "1.5" }]),
            vec![],
            vec![("Rounds", "Integer", "1.5")],
        ),
        (
            "a-float-given-a-word",
            json!([{ "Name": "Ratio", "Value": "half" }]),
            vec![],
            vec![("Ratio", "Float", "half")],
        ),
        (
            "a-boolean-given-a-number",
            json!([{ "Name": "Enabled", "Value": "1" }]),
            vec![],
            vec![("Enabled", "Boolean", "1")],
        ),
        (
            "a-string-takes-any-text",
            json!([{ "Name": "Text", "Value": "17" }]),
            vec![],
            vec![],
        ),
        (
            "two-unreadable-values",
            json!([
                { "Name": "Rounds", "Value": "x" },
                { "Name": "Ratio", "Value": "y" },
            ]),
            vec![],
            vec![("Rounds", "Integer", "x"), ("Ratio", "Float", "y")],
        ),
        (
            "a-name-the-definition-does-not-declare",
            json!([{ "Name": "Epochs", "Value": "3" }]),
            vec![("Epochs", "3")],
            vec![],
        ),
        (
            "two-names-the-definition-does-not-declare",
            json!([
                { "Name": "Epochs", "Value": "3" },
                { "Name": "Knob", "Value": "on" },
            ]),
            vec![("Epochs", "3"), ("Knob", "on")],
            vec![],
        ),
        (
            "an-undeclared-name-and-an-unreadable-value",
            json!([
                { "Name": "Epochs", "Value": "3" },
                { "Name": "Rounds", "Value": "x" },
            ]),
            vec![("Epochs", "3")],
            vec![("Rounds", "Integer", "x")],
        ),
    ];

    let mut accepted = 0_usize;
    for (case, assigned, expected_undeclared, expected_mistyped) in cases {
        let (status, answered) = emulator
            .call(
                "StartPipelineExecution",
                &json!({
                    "PipelineName": "typedparams",
                    "ClientRequestToken": token(case),
                    "PipelineParameters": assigned,
                }),
            )
            .await;
        if expected_undeclared.is_empty() && expected_mistyped.is_empty() {
            assert_eq!(
                status, 200,
                "case {case}: assignments the definition admits start a run, got {status} \
                 with {answered}"
            );
            accepted += 1;
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case}: expected 400 ValidationException, got {status} with {answered}"
            );
            let mut rendered =
                "Encountered errors when validating the provided pipeline parameters. "
                    .to_string();
            if !expected_undeclared.is_empty() {
                let listed: Vec<String> = expected_undeclared
                    .iter()
                    .map(|(name, value)| format!("Parameter(name={name}, value={value})"))
                    .collect();
                rendered.push_str(&format!(
                    "The following provided parameters are not present in the pipeline \
                     definition: [{}]. ",
                    listed.join(", ")
                ));
            }
            for (name, parameter_type, value) in &expected_mistyped {
                rendered.push_str(&format!(
                    "Parameter '{name}' has type '{parameter_type}' but was provided with an \
                     incompatible value of '{value}'. "
                ));
            }
            assert_eq!(
                message(&answered),
                rendered,
                "case {case}: the refusal lists every assignment the definition does not \
                 admit, got {answered}"
            );
        }

        // Only the accepted starts created a run: a refused start leaves none behind.
        let listed = emulator
            .ok(
                "ListPipelineExecutions",
                &json!({ "PipelineName": "typedparams" }),
            )
            .await;
        let runs = listed
            .get("PipelineExecutionSummaries")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert_eq!(
            runs, accepted,
            "case {case}: a refused start creates no execution, expected {accepted} runs, \
             got {listed}"
        );
    }
}

/// RULE: a selective run whose selection names NO source must be closed under the
/// dependency edges the definition declares; otherwise it is refused with
/// `ValidationException` naming the selected steps and the upstream steps they depend on.
#[tokio::test]
async fn a_sourceless_selection_must_carry_its_dependencies() {
    let emulator = Emulator::new();
    let declared = definition(
        json!([]),
        json!([
            step("Collect", &[]),
            step("Clean", &["Collect"]),
            step("Publish", &["Clean"]),
        ]),
    );
    emulator
        .ok(
            "CreatePipeline",
            &create_body("dependentsteps", &declared, &token("dependentsteps")),
        )
        .await;

    // Rows differ along how much of the chain is selected and whether the gap is direct or
    // reached through another unselected step; `None` expects the start to be accepted.
    let cases: Vec<(&str, Vec<&str>, Option<&str>)> = vec![
        ("a-step-with-no-upstream", vec!["Collect"], None),
        (
            "a-direct-dependency-left-out",
            vec!["Clean"],
            Some("The selected steps [Clean] have dependencies on [Collect]."),
        ),
        (
            "a-transitive-dependency-left-out",
            vec!["Publish"],
            Some("The selected steps [Publish] have dependencies on [Collect, Clean]."),
        ),
        (
            "the-tail-of-the-chain-selected",
            vec!["Clean", "Publish"],
            Some("The selected steps [Clean, Publish] have dependencies on [Collect]."),
        ),
        (
            "the-whole-chain-selected",
            vec!["Collect", "Clean", "Publish"],
            None,
        ),
    ];

    for (case, selected, expected) in cases {
        let selected_steps: Vec<Value> = selected
            .iter()
            .map(|name| json!({ "StepName": name }))
            .collect();
        let (status, answered) = emulator
            .call(
                "StartPipelineExecution",
                &json!({
                    "PipelineName": "dependentsteps",
                    "ClientRequestToken": token(case),
                    "SelectiveExecutionConfig": { "SelectedSteps": selected_steps },
                }),
            )
            .await;
        match expected {
            None => assert_eq!(
                status, 200,
                "case {case}: a selection closed under its dependencies is accepted, got \
                 {status} with {answered}"
            ),
            Some(tail) => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {case}: expected 400 ValidationException, got {status} with \
                     {answered}"
                );
                assert_eq!(
                    message(&answered),
                    format!("Invalid SourcePipelineExecutionArn: null. {tail}"),
                    "case {case}: the refusal names the selection and what it depends on, \
                     got {answered}"
                );
            }
        }
    }
}

/// The two callback steps every selective case below runs: `Publish` waits on `Collect`.
fn two_callback_steps(queue_url: &str) -> Value {
    let mut publish = callback_step("Publish", queue_url, json!({ "ticket": "publish" }));
    publish["DependsOn"] = json!(["Collect"]);
    json!([
        callback_step("Collect", queue_url, json!({ "ticket": "collect" })),
        publish,
    ])
}

/// Register `name` around `role` with the two callback steps and start a run of it,
/// answering the run's ARN.
async fn given_two_step_run(
    emulator: &CallbackEmulator,
    name: &str,
    role: &str,
    queue_url: &str,
) -> String {
    emulator
        .sagemaker_ok(
            "CreatePipeline",
            &json!({
                "PipelineName": name,
                "ClientRequestToken": token(name),
                "RoleArn": role,
                "PipelineDefinition": json!({
                    "Version": DEFINITION_VERSION,
                    "Metadata": {},
                    "Steps": two_callback_steps(queue_url),
                })
                .to_string(),
            }),
        )
        .await;
    let started = emulator
        .sagemaker_ok(
            "StartPipelineExecution",
            &json!({ "PipelineName": name, "ClientRequestToken": token(&format!("run{name}")) }),
        )
        .await;
    str_field(&started, "PipelineExecutionArn")
}

/// Answer every callback the run `execution_arn` hands over — each with output parameters
/// naming the step that produced them — until nothing of it is waiting any more, and answer
/// what each step reported.
///
/// A definition's steps run in DEPENDENCY order, so a step is handed its work only once the
/// steps it waits for have succeeded: the loop looks again for whatever is waiting now rather
/// than assuming the whole run was dispatched at once, and it waits for that CONDITION rather
/// than for a span.
async fn answer_every_callback(
    emulator: &CallbackEmulator,
    case: &str,
    execution_arn: &str,
) -> Vec<(String, Value)> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut answered: Vec<(String, Value)> = Vec::new();
    loop {
        let waiting: Vec<(String, String)> = emulator
            .steps(execution_arn)
            .await
            .iter()
            .filter(|row| str_field(row, "StepStatus") == "Executing")
            .filter_map(|row| {
                let held = row
                    .pointer("/Metadata/Callback/CallbackToken")
                    .and_then(Value::as_str)?;
                Some((str_field(row, "StepName"), held.to_string()))
            })
            .collect();
        if waiting.is_empty() {
            return answered;
        }
        for (name, held) in waiting {
            let outputs = json!([{ "Name": "where", "Value": format!("s3://bucket/{name}") }]);
            emulator
                .sagemaker_ok(
                    "SendPipelineExecutionStepSuccess",
                    &json!({ "CallbackToken": held, "OutputParameters": outputs }),
                )
                .await;
            answered.push((name, outputs));
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: every step of the run must be handed its work and answered, \
             answered {answered:?} so far"
        );
    }
}

/// The callback token each message on `queue_url` carries, keyed by nothing: the run's
/// steps are told one message each.
async fn held_tokens(emulator: &CallbackEmulator, queue_url: &str) -> Vec<String> {
    emulator
        .messages(queue_url)
        .await
        .iter()
        .map(|body| {
            let parsed: Value = serde_json::from_str(body).expect("the callback message is JSON");
            str_field(&parsed, "token")
        })
        .collect()
}

/// RULE: once a run is `Stopping`, only a RETRY of the stop that was accepted — the same
/// `ClientRequestToken` — is answered again; a stop presenting any other token is refused
/// with `ValidationException` quoting the status the run is in, and the run stays
/// `Stopping`.
#[tokio::test]
async fn a_second_stop_of_a_stopping_run_is_refused() {
    let emulator = CallbackEmulator::new();
    let queue_url = emulator.given_queue("stopgate").await;
    let role = given_role(&emulator, "stopgate").await;
    let execution = given_two_step_run(&emulator, "stopgatepipe", &role, &queue_url).await;

    // The first stop is accepted and the run holds `Stopping` while its steps wait.
    let accepted = emulator
        .sagemaker_ok(
            "StopPipelineExecution",
            &json!({
                "PipelineExecutionArn": execution,
                "ClientRequestToken": token("stopfirst"),
            }),
        )
        .await;
    assert_eq!(
        str_field(&accepted, "PipelineExecutionArn"),
        execution,
        "case \"the accepted stop\": it answers the run it stopped, got {accepted}"
    );

    // Rows: the retry of the accepted call, then stops presenting tokens of their own.
    let cases: Vec<(&str, String, Option<u16>)> = vec![
        ("the-retry-of-the-accepted-stop", token("stopfirst"), None),
        ("a-stop-with-its-own-token", token("stopsecond"), Some(400)),
        ("another-stop-with-another-token", token("stopthird"), Some(400)),
    ];

    for (case, client_request_token, refused) in cases {
        let (status, answered) = emulator
            .sagemaker(
                "StopPipelineExecution",
                &json!({
                    "PipelineExecutionArn": execution,
                    "ClientRequestToken": client_request_token,
                }),
            )
            .await;
        match refused {
            None => {
                assert_eq!(
                    (status, str_field(&answered, "PipelineExecutionArn")),
                    (200, execution.clone()),
                    "case {case}: the retry answers the run again, got {status} with \
                     {answered}"
                );
            }
            Some(expected_status) => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (expected_status, "ValidationException"),
                    "case {case}: expected {expected_status} ValidationException, got \
                     {status} with {answered}"
                );
                assert_eq!(
                    message(&answered),
                    format!(
                        "Pipeline execution with ARN {execution} status 'Stopping'. Only \
                         pipelines with 'Executing' status can be stopped."
                    ),
                    "case {case}: the refusal quotes the status the run is in, got {answered}"
                );
            }
        }
        // The run is untouched by either answer.
        assert_eq!(
            str_field(
                &emulator.execution(&execution).await,
                "PipelineExecutionStatus"
            ),
            "Stopping",
            "case {case}: the run stays Stopping"
        );
    }
}

/// RULE: a selective run's `SourcePipelineExecutionArn` must name a run that has FINISHED —
/// the outputs it reuses are only what the source really produced — so the same request is
/// refused while the source is still executing and accepted once it has succeeded.
#[tokio::test]
async fn a_selective_run_needs_a_source_that_has_finished() {
    let emulator = CallbackEmulator::new();
    let queue_url = emulator.given_queue("sourcegate").await;
    let role = given_role(&emulator, "sourcegate").await;
    let source = given_two_step_run(&emulator, "sourcegatepipe", &role, &queue_url).await;
    let selective = json!({
        "SourcePipelineExecutionArn": source,
        "SelectedSteps": [{ "StepName": "Publish" }],
    });

    // While the source's steps still wait for their tokens, the source is executing and the
    // selective run is refused.
    let (status, answered) = emulator
        .sagemaker(
            "StartPipelineExecution",
            &json!({
                "PipelineName": "sourcegatepipe",
                "ClientRequestToken": token("selectearly"),
                "SelectiveExecutionConfig": selective,
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case \"a source still executing\": expected 400 ValidationException, got {status} \
         with {answered}"
    );
    assert_eq!(
        message(&answered),
        format!(
            "Source pipeline execution '{source}' with status Executing is not in a valid \
             state for selective execution."
        ),
        "case \"a source still executing\": the refusal names the source and its status, got \
         {answered}"
    );
    let listed = emulator
        .sagemaker_ok(
            "ListPipelineExecutions",
            &json!({ "PipelineName": "sourcegatepipe" }),
        )
        .await;
    assert_eq!(
        listed
            .get("PipelineExecutionSummaries")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        1,
        "case \"a source still executing\": no second run was started, got {listed}"
    );

    // The workers report back — step by step, in the order the definition's edges run them —
    // so the source finishes, and the IDENTICAL request is then accepted.
    answer_every_callback(&emulator, "a source that finished", &source).await;
    let settled = emulator
        .settled_execution("a source that finished", &source)
        .await;
    assert_eq!(
        str_field(&settled, "PipelineExecutionStatus"),
        "Succeeded",
        "case \"a source that finished\": the answered run succeeds, got {settled}"
    );
    let started = emulator
        .sagemaker_ok(
            "StartPipelineExecution",
            &json!({
                "PipelineName": "sourcegatepipe",
                "ClientRequestToken": token("selectlate"),
                "SelectiveExecutionConfig": {
                    "SourcePipelineExecutionArn": source,
                    "SelectedSteps": [{ "StepName": "Publish" }],
                },
            }),
        )
        .await;
    assert!(
        !str_field(&started, "PipelineExecutionArn").is_empty(),
        "case \"a source that finished\": the same selection is accepted, got {started}"
    );
}

/// RULE: a selective run reports a row for EVERY step of its definition — the steps it
/// selected, which it really performed, and the steps it reused from its source exactly as
/// that run performed them, each tagged with the source it was reused from.
#[tokio::test]
async fn a_selective_run_reports_the_steps_it_reused() {
    let emulator = CallbackEmulator::new();
    let queue_url = emulator.given_queue("reuse").await;
    let role = given_role(&emulator, "reuse").await;
    let source = given_two_step_run(&emulator, "reusepipe", &role, &queue_url).await;

    // The source run performs both steps, in the order its edges run them: each worker
    // reports its own outputs back.
    let source_outputs = answer_every_callback(&emulator, "the source run", &source).await;
    assert_eq!(
        source_outputs.len(),
        2,
        "case \"the source run\": both of its steps are performed, got {source_outputs:?}"
    );
    let settled = emulator.settled_execution("the source run", &source).await;
    assert_eq!(
        str_field(&settled, "PipelineExecutionStatus"),
        "Succeeded",
        "case \"the source run\": it succeeds once both steps report back, got {settled}"
    );

    // The messages the SOURCE run handed over are taken off the queue, so what is left on it
    // below is what the selective run itself handed over.
    let drained = held_tokens(&emulator, &queue_url).await;
    assert_eq!(
        drained.len(),
        2,
        "case \"the source run\": both of its steps handed work over, got {drained:?}"
    );

    // A selective run of the LAST step only, from that source.
    let selective = emulator
        .sagemaker_ok(
            "StartPipelineExecution",
            &json!({
                "PipelineName": "reusepipe",
                "ClientRequestToken": token("reuserun"),
                "SelectiveExecutionConfig": {
                    "SourcePipelineExecutionArn": source,
                    "SelectedSteps": [{ "StepName": "Publish" }],
                },
            }),
        )
        .await;
    let selective = str_field(&selective, "PipelineExecutionArn");

    let rows = emulator.steps(&selective).await;
    let mut names: Vec<String> = rows.iter().map(|row| str_field(row, "StepName")).collect();
    // The listing's default `SortOrder` decides the direction, not this rule: what matters
    // is WHICH steps are reported.
    names.sort();
    assert_eq!(
        names,
        vec!["Collect".to_string(), "Publish".to_string()],
        "case \"the selective run\": every step of the definition is reported, got {rows:?}"
    );

    // Rows differ along whether the step was REUSED or re-run: the reused one repeats the
    // source's status and outputs and names the source, the re-run one neither.
    let cases: Vec<(&str, &str, &str, Option<&str>)> = vec![
        ("the-reused-upstream-step", "Collect", "Succeeded", Some(source.as_str())),
        ("the-selected-step", "Publish", "Executing", None),
    ];
    for (case, step_name, expected_status, reused_from) in cases {
        let row = rows
            .iter()
            .find(|row| str_field(row, "StepName") == step_name)
            .unwrap_or_else(|| panic!("case {case}: the run reports {step_name}, got {rows:?}"));
        assert_eq!(
            str_field(row, "StepStatus"),
            expected_status,
            "case {case}: expected the step {expected_status}, got {row}"
        );
        assert_eq!(
            row.pointer("/SelectiveExecutionResult/SourcePipelineExecutionArn")
                .and_then(Value::as_str),
            reused_from,
            "case {case}: expected the reused source {reused_from:?}, got {row}"
        );
        let expected_outputs = reused_from.and_then(|_| {
            source_outputs
                .iter()
                .find(|(name, _)| name == step_name)
                .map(|(_, outputs)| outputs.clone())
        });
        if let Some(expected_outputs) = expected_outputs {
            assert_eq!(
                row.pointer("/Metadata/Callback/OutputParameters").cloned(),
                Some(expected_outputs.clone()),
                "case {case}: the reused row repeats the source's outputs \
                 {expected_outputs}, got {row}"
            );
        }
    }

    // The re-run step really runs: it was handed its own work, under a token of its own.
    let dispatched = held_tokens(&emulator, &queue_url).await;
    assert_eq!(
        dispatched.len(),
        1,
        "case \"the selective run\": only the selected step hands work over, got \
         {dispatched:?}"
    );
    assert_eq!(
        rows.iter()
            .find(|row| str_field(row, "StepName") == "Publish")
            .and_then(|row| row.pointer("/Metadata/Callback/CallbackToken"))
            .and_then(Value::as_str),
        Some(dispatched[0].as_str()),
        "case \"the selective run\": the re-run step waits for the token it was dispatched \
         with, got {rows:?}"
    );
}
