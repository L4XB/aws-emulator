// SPDX-License-Identifier: CC0-1.0

//! The assessment RUNS a project starts against the controls of a framework version, end to end
//! over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: what a run found is read back through
//! `GetControlStatus`, never from what the start answered.
//!
//! The rules these cases pin:
//!
//! * a run scores every requirement of a control that still applies to the project — met where the
//!   project holds assessable evidence linked to that control, not met otherwise — and the share
//!   of them that is met is the control's outcome percentage, which decides between COMPLIANT and
//!   NEEDS_ATTENTION;
//! * every gap opens one remediation task, addressed by the requirement it is about, and a later
//!   run that finds the same gap leaves that task alone;
//! * a run that has not reached its due instant is in progress and has produced no outcome, so the
//!   control is still NOT_ASSESSED;
//! * a start that names no control covers every leaf control of the framework version, as one
//!   assessment of each carrying an identifier of its own;
//! * an environment, a framework version, a project or a control nothing created is reported as
//!   not found, and a framework version the project does not enable is refused.

use service_com_amazonaws_assurance_assurance::ops::types::{
    ControlReference, CreateControlGroupInput, CreateControlInput, CreateFrameworkInput,
    CreateProjectInput, EnableFrameworkInput, GetAssessmentInput, GetAssessmentOutput,
    GetControlStatusInput, GetControlStatusOutput, PublishFrameworkInput,
    PutControlStatusOverrideInput, PutEvidenceInput, Requirement, RequirementStatus,
    StartAssessmentInput, StartAssessmentOutput, CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_CONTROL_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA, CREATE_PROJECT_INPUT_SCHEMA,
    ENABLE_FRAMEWORK_INPUT_SCHEMA, GET_ASSESSMENT_INPUT_SCHEMA, GET_CONTROL_STATUS_INPUT_SCHEMA,
    PUBLISH_FRAMEWORK_INPUT_SCHEMA, PUT_CONTROL_STATUS_OVERRIDE_INPUT_SCHEMA,
    PUT_EVIDENCE_INPUT_SCHEMA, START_ASSESSMENT_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The project every case assesses.
pub(crate) const PROJECT: &str = "payments-prod";

/// The framework every case assesses against.
pub(crate) const FRAMEWORK: &str = "payments-controls";

/// That framework's version.
pub(crate) const VERSION: &str = "2024.1";

/// The control group the controls hang off.
const GROUP_ID: &str = "PAY-1";

/// The control every single-control case assesses.
pub(crate) const CONTROL_ID: &str = "PAY-1.1";

/// A second leaf control of the same version, for the cases about a run that names none.
pub(crate) const OTHER_CONTROL_ID: &str = "PAY-1.2";

/// The error class a refused request is answered with.
const VALIDATION: &str = "ValidationException";

/// The error class a request naming a record this service does not hold is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Assert one call was served, so a later read is about what it stored.
pub(crate) fn assert_served(case: &str, what: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected {what} to be served with HTTP 200, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert_envelope(case, answer);
}

/// The identifier this service issues for requirement `number` of `control_id`
/// (`state::issued_requirement_id`).
fn requirement_id(control_id: &str, number: usize) -> String {
    format!("{control_id}-R{number}")
}

/// One control with `requirements` requirements, each described by what it checks.
fn requirements_of(control_id: &str, requirements: usize) -> Option<Vec<Requirement>> {
    (requirements > 0).then(|| {
        (1..=requirements)
            .map(|number| Requirement {
                id: requirement_id(control_id, number),
                description: format!("what {} checks", requirement_id(control_id, number)),
            })
            .collect()
    })
}

/// One environment with [`PROJECT`] under it and [`FRAMEWORK`] at [`VERSION`] published and
/// enabled for that project, holding one leaf control per entry of `controls` — each `(controlId,
/// how many requirements it has)`. Answers the environment's ARN.
pub(crate) async fn governed_project(
    emulator: &Assurance,
    case: &str,
    controls: &[(&str, usize)],
) -> String {
    let environment_arn = emulator.environment(&format!("assurance-{case}")).await;
    let created = emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                resource_filters: None,
            },
        )
        .await;
    assert_served(case, "the project", &created);

    let framework = emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                title: None,
                description: None,
            },
        )
        .await;
    assert_served(case, "the framework", &framework);

    let group = emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: GROUP_ID.to_string(),
                title: "Payments".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await;
    assert_served(case, "the control group", &group);

    for (control_id, requirements) in controls {
        let control = emulator
            .call(
                "CreateControl",
                CREATE_CONTROL_INPUT_SCHEMA,
                &CreateControlInput {
                    environment_arn: environment_arn.clone(),
                    framework: FRAMEWORK.to_string(),
                    framework_version: VERSION.to_string(),
                    control_id: (*control_id).to_string(),
                    parent_control_id: GROUP_ID.to_string(),
                    title: format!("what {control_id} governs"),
                    description: None,
                    requirements: requirements_of(control_id, *requirements),
                    display_order: None,
                    control_intents: None,
                    workflow_type: None,
                },
            )
            .await;
        assert_served(case, "the control", &control);
    }

    let published = emulator
        .call(
            "PublishFramework",
            PUBLISH_FRAMEWORK_INPUT_SCHEMA,
            &PublishFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
            },
        )
        .await;
    assert_served(case, "the publish", &published);

    let enabled = emulator
        .call(
            "EnableFramework",
            ENABLE_FRAMEWORK_INPUT_SCHEMA,
            &EnableFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                project: PROJECT.to_string(),
                framework_version: Some(VERSION.to_string()),
                assessment_mode: None,
            },
        )
        .await;
    assert_served(case, "the enable", &enabled);

    environment_arn
}

/// Add one evidence document to [`PROJECT`], linked to `control_id` of the framework version.
pub(crate) async fn link_evidence(emulator: &Assurance, case: &str, environment: &str, control_id: &str) {
    let added = emulator
        .call(
            "PutEvidence",
            PUT_EVIDENCE_INPUT_SCHEMA,
            &PutEvidenceInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                title: Some(format!("{control_id} policy")),
                content: Some(b"the encryption standard, as signed off".to_vec()),
                content_mime_type: Some("text/plain".to_string()),
                control_references: Some(vec![ControlReference {
                    framework: FRAMEWORK.to_string(),
                    framework_version: VERSION.to_string(),
                    control_id: control_id.to_string(),
                }]),
                ..Default::default()
            },
        )
        .await;
    assert_served(case, "the evidence", &added);
}

/// Declare `requirement_id` of [`CONTROL_ID`] not applicable to [`PROJECT`].
async fn exclude_requirement(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    requirement_id: &str,
) {
    let declared = emulator
        .call(
            "PutControlStatusOverride",
            PUT_CONTROL_STATUS_OVERRIDE_INPUT_SCHEMA,
            &PutControlStatusOverrideInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: CONTROL_ID.to_string(),
                requirement_id: Some(requirement_id.to_string()),
                r#type: "NOT_APPLICABLE".to_string(),
                justification: Some("card data is handled by the processor".to_string()),
            },
        )
        .await;
    assert_served(case, "the decision", &declared);
}

/// Start one run, as a case addresses it: of `control_id`, or of the whole framework version when
/// it is `None`.
pub(crate) async fn start_assessment(
    emulator: &Assurance,
    environment: &str,
    control_id: Option<&str>,
) -> Answer {
    emulator
        .call(
            "StartAssessment",
            START_ASSESSMENT_INPUT_SCHEMA,
            &StartAssessmentInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.map(str::to_string),
                project: PROJECT.to_string(),
                context: None,
            },
        )
        .await
}

/// That start, served, as the assessment identifier it answered.
async fn start_ok(emulator: &Assurance, case: &str, environment: &str, control_id: Option<&str>) -> String {
    let answered = start_assessment(emulator, environment, control_id).await;
    assert_served(case, "the start", &answered);
    let started = answered.decode::<StartAssessmentOutput>(case);
    let assessment_id = started.assessment_id.clone().unwrap_or_else(|| {
        panic!("case {case:?}: expected the start to answer an assessment id, got {started:?}")
    });
    // `AssessmentId`: `@length 1..128`, `@pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$`.
    assert!(
        (1..=128).contains(&assessment_id.chars().count())
            && assessment_id
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphanumeric())
            && assessment_id
                .chars()
                .all(|character| character.is_ascii_alphanumeric()
                    || character == '-'
                    || character == '_'),
        "case {case:?}: expected an assessment id of the modelled form, got {assessment_id:?}"
    );
    assessment_id
}

/// Cross the span a run takes, by moving this emulator's own clock rather than by waiting for it.
pub(crate) fn finish_runs(emulator: &Assurance) {
    ::service_common::clock::advance(
        emulator.engine(),
        state::assessments::ASSESSMENT_RUN_SPAN,
    )
    .expect("the in-memory engine holds a clock store");
}

/// Read one assessment record of [`PROJECT`] back.
pub(crate) async fn get_assessment(
    emulator: &Assurance,
    environment: &str,
    control_id: &str,
    assessment_id: &str,
) -> Answer {
    emulator
        .call(
            "GetAssessment",
            GET_ASSESSMENT_INPUT_SCHEMA,
            &GetAssessmentInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
                assessment_id: assessment_id.to_string(),
            },
        )
        .await
}

/// That read, served, as the record it reports.
pub(crate) async fn assessment_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    control_id: &str,
    assessment_id: &str,
) -> GetAssessmentOutput {
    let answered = get_assessment(emulator, environment, control_id, assessment_id).await;
    assert_served(case, "the assessment read", &answered);
    answered.decode::<GetAssessmentOutput>(case)
}

/// Read a control's effective status in [`PROJECT`] back.
async fn get_control_status(emulator: &Assurance, environment: &str, control_id: &str) -> Answer {
    emulator
        .call(
            "GetControlStatus",
            GET_CONTROL_STATUS_INPUT_SCHEMA,
            &GetControlStatusInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
            },
        )
        .await
}

/// That read, served, as the status it reports.
async fn status_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    control_id: &str,
) -> GetControlStatusOutput {
    let answered = get_control_status(emulator, environment, control_id).await;
    assert_served(case, "the status read", &answered);
    answered.decode::<GetControlStatusOutput>(case)
}

/// The reported status of one requirement of a control, by id.
fn requirement_status<'a>(
    case: &str,
    status: &'a GetControlStatusOutput,
    requirement_id: &str,
) -> &'a RequirementStatus {
    status
        .requirement_statuses
        .iter()
        .find(|reported| reported.requirement_id == requirement_id)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a status for {requirement_id}, got {:?}",
                status.requirement_statuses
            )
        })
}

/// RULE: a run scores every requirement of a control that still applies to the project — met where
/// the project holds assessable evidence linked to that control, not met otherwise — and the share
/// of them that is met is the control's outcome percentage, which decides its effective status;
/// every gap it finds opens one remediation task for the requirement it is about.
///
/// The rows span what the rule generalises over: how many requirements the control has (none, one,
/// several), how many of them a decision excludes from the outcome, and whether the project holds
/// evidence for the control.
#[tokio::test]
async fn a_run_scores_the_requirements_of_a_control_that_still_apply() {
    /// One case: its name, how many requirements the control has, whether the project holds
    /// evidence for it, which requirements are excluded, the effective status the read reports,
    /// and the outcome percentage it reports.
    type Case = (
        &'static str,
        usize,
        bool,
        Vec<usize>,
        &'static str,
        Option<f64>,
    );

    let rows: Vec<Case> = vec![
        (
            "two-requirements-no-evidence",
            2,
            false,
            Vec::new(),
            "NEEDS_ATTENTION",
            Some(0.0),
        ),
        (
            "two-requirements-with-evidence",
            2,
            true,
            Vec::new(),
            "COMPLIANT",
            Some(100.0),
        ),
        (
            "one-requirement-with-evidence",
            1,
            true,
            Vec::new(),
            "COMPLIANT",
            Some(100.0),
        ),
        (
            "four-requirements-no-evidence",
            4,
            false,
            Vec::new(),
            "NEEDS_ATTENTION",
            Some(0.0),
        ),
        (
            "three-requirements-one-excluded-no-evidence",
            3,
            false,
            vec![2],
            "NEEDS_ATTENTION",
            Some(0.0),
        ),
        (
            "two-requirements-one-excluded-with-evidence",
            2,
            true,
            vec![1],
            "COMPLIANT",
            Some(100.0),
        ),
        (
            "every-requirement-excluded",
            1,
            true,
            vec![1],
            "NOT_APPLICABLE",
            None,
        ),
        (
            "no-requirements-at-all",
            0,
            false,
            Vec::new(),
            "NOT_ASSESSED",
            None,
        ),
    ];

    for (case, requirements, supported, excluded, expected_status, expected_score) in rows {
        let emulator = Assurance::new();
        let environment = governed_project(&emulator, case, &[(CONTROL_ID, requirements)]).await;
        if supported {
            link_evidence(&emulator, case, &environment, CONTROL_ID).await;
        }
        for number in &excluded {
            exclude_requirement(
                &emulator,
                case,
                &environment,
                &requirement_id(CONTROL_ID, *number),
            )
            .await;
        }

        let assessment_id = start_ok(&emulator, case, &environment, Some(CONTROL_ID)).await;
        finish_runs(&emulator);
        let status = status_ok(&emulator, case, &environment, CONTROL_ID).await;

        assert_eq!(
            status.status, expected_status,
            "case {case:?}: expected the control to report {expected_status}, got {:?} ({status:?})",
            status.status
        );
        assert_eq!(
            status.outcome_percentage, expected_score,
            "case {case:?}: expected the score {expected_score:?}, got {:?}",
            status.outcome_percentage
        );
        assert_eq!(
            status.last_assessment_id.as_deref(),
            Some(assessment_id.as_str()),
            "case {case:?}: expected the read to report the run that was started, got {:?}",
            status.last_assessment_id
        );
        assert!(
            status.last_assessed_at.is_some(),
            "case {case:?}: expected the read to report when the run was last updated, got {:?}",
            status.last_assessed_at
        );

        for number in 1..=requirements {
            let requirement = requirement_id(CONTROL_ID, number);
            let reported = requirement_status(case, &status, &requirement);
            let (expected_outcome, expects_task) = if excluded.contains(&number) {
                ("not_applicable", false)
            } else if supported {
                ("met", false)
            } else {
                ("not_met", true)
            };
            assert_eq!(
                reported.status, expected_outcome,
                "case {case:?}: expected {requirement} to report {expected_outcome}, got {reported:?}"
            );
            assert_eq!(
                reported.task_id.as_deref(),
                expects_task.then_some(requirement.as_str()),
                "case {case:?}: expected the remediation task of {requirement} to be \
                 {expects_task:?}, got {:?}",
                reported.task_id
            );
            assert_eq!(
                reported.rationale.is_some(),
                !excluded.contains(&number),
                "case {case:?}: expected an explanation exactly for a requirement the run scored, \
                 got {reported:?}"
            );
        }
    }
}

/// RULE: a run that has not reached its due instant is in progress and has produced no outcome, so
/// the control it covers is still not assessed and no remediation task exists for it; the outcome
/// appears once the clock reaches that instant, and not before.
#[tokio::test]
async fn a_run_produces_its_outcome_only_once_it_is_due() {
    let case = "in-progress-then-finished";
    let emulator = Assurance::new();
    // Stopped BEFORE the run starts, so the span it is owed after cannot pass by itself.
    ::service_common::clock::stop(emulator.engine())
        .expect("the in-memory engine holds a clock store");
    let environment = governed_project(&emulator, case, &[(CONTROL_ID, 2)]).await;
    let assessment_id = start_ok(&emulator, case, &environment, Some(CONTROL_ID)).await;

    let running = status_ok(&emulator, case, &environment, CONTROL_ID).await;
    assert_eq!(
        (
            running.status.as_str(),
            running.last_assessment_status.as_deref(),
            running.outcome_percentage
        ),
        ("NOT_ASSESSED", Some("IN_PROGRESS"), None),
        "case {case:?}: expected a running assessment to have produced no outcome, got {running:?}"
    );
    assert_eq!(
        running.last_assessment_id.as_deref(),
        Some(assessment_id.as_str()),
        "case {case:?}: expected the running assessment to be reported, got {:?}",
        running.last_assessment_id
    );
    for number in 1..=2 {
        let requirement = requirement_id(CONTROL_ID, number);
        let reported = requirement_status(case, &running, &requirement);
        assert_eq!(
            (reported.status.as_str(), reported.task_id.as_deref()),
            ("unable_to_assess", None),
            "case {case:?}: expected {requirement} to have no outcome and no task while the run \
             is in progress, got {reported:?}"
        );
    }

    finish_runs(&emulator);
    let finished = status_ok(&emulator, case, &environment, CONTROL_ID).await;
    assert_eq!(
        (
            finished.status.as_str(),
            finished.last_assessment_status.as_deref(),
            finished.outcome_percentage
        ),
        ("NEEDS_ATTENTION", Some("NEEDS_ATTENTION"), Some(0.0)),
        "case {case:?}: expected the finished run to report its outcome, got {finished:?}"
    );
    assert_eq!(
        finished.last_assessment_id.as_deref(),
        Some(assessment_id.as_str()),
        "case {case:?}: expected the same run to be reported once it finished, got {:?}",
        finished.last_assessment_id
    );
}

/// RULE: a start that names no control covers every leaf control of the framework version — one
/// assessment of each, carrying an identifier of its own — so it has no single assessment
/// identifier to answer and reports none.
#[tokio::test]
async fn a_start_that_names_no_control_covers_the_whole_framework_version() {
    let case = "frameworkwide";
    let emulator = Assurance::new();
    let environment = governed_project(
        &emulator,
        case,
        &[(CONTROL_ID, 2), (OTHER_CONTROL_ID, 1)],
    )
    .await;
    // Evidence for one of the two controls only, so the two controls cannot be telling one story.
    link_evidence(&emulator, case, &environment, OTHER_CONTROL_ID).await;

    let answered = start_assessment(&emulator, &environment, None).await;
    assert_served(case, "the start", &answered);
    let started = answered.decode::<StartAssessmentOutput>(case);
    assert_eq!(
        started.assessment_id, None,
        "case {case:?}: expected a frameworkwide dispatch to answer no assessment identifier, got \
         {started:?}"
    );
    finish_runs(&emulator);

    // (the control, the status it reports, the score it reports)
    let expected = [
        (CONTROL_ID, "NEEDS_ATTENTION", Some(0.0)),
        (OTHER_CONTROL_ID, "COMPLIANT", Some(100.0)),
    ];
    let mut identifiers: Vec<String> = Vec::new();
    for (control_id, expected_status, expected_score) in expected {
        let status = status_ok(&emulator, case, &environment, control_id).await;
        assert_eq!(
            (status.status.as_str(), status.outcome_percentage),
            (expected_status, expected_score),
            "case {case:?}: expected {control_id} to be covered by the dispatch, got {status:?}"
        );
        let assessment_id = status.last_assessment_id.clone().unwrap_or_else(|| {
            panic!("case {case:?}: expected {control_id} to report the assessment of it, got {status:?}")
        });
        // The assessment the dispatch started for this control is a record of its own, readable by
        // the identifier it carries.
        let record = assessment_ok(&emulator, case, &environment, control_id, &assessment_id).await;
        assert_eq!(
            (record.control_id.as_str(), record.assessment_id.as_str()),
            (control_id, assessment_id.as_str()),
            "case {case:?}: expected the record of {control_id} to be read back by its own \
             identifier, got {record:?}"
        );
        identifiers.push(assessment_id);
    }
    assert!(
        identifiers.iter().collect::<std::collections::BTreeSet<_>>().len() == identifiers.len(),
        "case {case:?}: expected every control of the dispatch to carry an identifier of its own, \
         got {identifiers:?}"
    );
}

/// RULE: a later run that finds the same gap leaves the remediation task the project already holds
/// alone, and the control reports the most recent run.
#[tokio::test]
async fn a_second_run_reuses_the_task_the_first_one_opened() {
    let case = "repeated-run";
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, case, &[(CONTROL_ID, 1)]).await;
    let requirement = requirement_id(CONTROL_ID, 1);

    let first = start_ok(&emulator, case, &environment, Some(CONTROL_ID)).await;
    finish_runs(&emulator);
    let after_first = status_ok(&emulator, case, &environment, CONTROL_ID).await;
    let opened = requirement_status(case, &after_first, &requirement)
        .task_id
        .clone();

    let second = start_ok(&emulator, case, &environment, Some(CONTROL_ID)).await;
    assert_ne!(
        second, first,
        "case {case:?}: expected the second run to be a new assessment, got {second:?} twice"
    );
    finish_runs(&emulator);
    let after_second = status_ok(&emulator, case, &environment, CONTROL_ID).await;

    assert_eq!(
        requirement_status(case, &after_second, &requirement)
            .task_id
            .clone(),
        opened,
        "case {case:?}: expected the gap to keep the task the first run opened, got {:?} after \
         {opened:?}",
        requirement_status(case, &after_second, &requirement).task_id
    );
    assert_eq!(
        after_second.last_assessment_id.as_deref(),
        Some(second.as_str()),
        "case {case:?}: expected the most recent run to be reported, got {:?}",
        after_second.last_assessment_id
    );
}

/// RULE: the record a start minted is read back by the identifier it answered, under the identity
/// the start addressed — in progress until its outcome falls due, and carrying the context the
/// start supplied and the trigger a call is.
#[tokio::test]
async fn the_record_a_start_minted_is_read_back() {
    let case = "read-back";
    /// The guidance the start supplies for the evaluation
    /// (`StartAssessmentInput$context`).
    const CONTEXT: &str = "the quarterly review of the card data environment";

    let emulator = Assurance::new();
    // Stopped BEFORE the run starts, so the record is read while it is still running.
    ::service_common::clock::stop(emulator.engine())
        .expect("the in-memory engine holds a clock store");
    let environment = governed_project(&emulator, case, &[(CONTROL_ID, 2)]).await;

    let answered = emulator
        .call(
            "StartAssessment",
            START_ASSESSMENT_INPUT_SCHEMA,
            &StartAssessmentInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: Some(CONTROL_ID.to_string()),
                project: PROJECT.to_string(),
                context: Some(CONTEXT.to_string()),
            },
        )
        .await;
    assert_served(case, "the start", &answered);
    let assessment_id = answered
        .decode::<StartAssessmentOutput>(case)
        .assessment_id
        .unwrap_or_else(|| panic!("case {case:?}: expected the start to answer an assessment id"));

    let running = assessment_ok(&emulator, case, &environment, CONTROL_ID, &assessment_id).await;
    assert_eq!(
        (
            running.assessment_id.as_str(),
            running.environment.as_str(),
            running.project.as_str(),
            running.framework.as_str(),
            running.framework_version.as_str(),
            running.control_id.as_str(),
        ),
        (
            assessment_id.as_str(),
            state::environment_id_of(&environment),
            PROJECT,
            FRAMEWORK,
            VERSION,
            CONTROL_ID,
        ),
        "case {case:?}: expected the record to carry the identity the start addressed, got \
         {running:?}"
    );
    assert_eq!(
        (
            running.status.as_str(),
            running.outcome_percentage,
            running.context.as_deref(),
            running.trigger.as_deref(),
        ),
        ("IN_PROGRESS", None, Some(CONTEXT), Some("USER_ACTION")),
        "case {case:?}: expected a running record with no outcome yet, got {running:?}"
    );
    assert_eq!(
        running.created_at, running.updated_at,
        "case {case:?}: expected a record nothing has rewritten to report one instant, got \
         {running:?}"
    );

    finish_runs(&emulator);
    let finished = assessment_ok(&emulator, case, &environment, CONTROL_ID, &assessment_id).await;
    assert_eq!(
        (
            finished.status.as_str(),
            finished.outcome_percentage,
            finished.context.as_deref(),
        ),
        ("NEEDS_ATTENTION", Some(0.0), Some(CONTEXT)),
        "case {case:?}: expected the finished record to report what the run found, got {finished:?}"
    );
    assert_eq!(
        finished.created_at, running.created_at,
        "case {case:?}: expected the start instant to be the one the start recorded, got \
         {finished:?}"
    );
    assert!(
        finished.updated_at >= finished.created_at,
        "case {case:?}: expected the outcome to be recorded no earlier than the start, got \
         {finished:?}"
    );

    // A well-formed identifier no start minted names no record of this project.
    let missing = "1000000000000";
    let answered = get_assessment(&emulator, &environment, CONTROL_ID, missing).await;
    assert_failure(
        "unknown-assessment",
        &answered,
        404,
        NOT_FOUND,
        &state::assessments::assessment_not_found_message(),
    );
}

/// RULE: a run exists to produce an outcome about a control, so a start against a framework version
/// that holds no leaf control to score is refused rather than answered with an identifier that
/// covers nothing.
#[tokio::test]
async fn a_start_against_a_version_with_no_leaf_control_is_refused() {
    let case = "no-leaf-control";
    let emulator = Assurance::new();
    // A published, enabled version holding a control group and no leaf control under it.
    let environment = governed_project(&emulator, case, &[]).await;

    let answered = start_assessment(&emulator, &environment, None).await;
    assert_failure(
        case,
        &answered,
        400,
        VALIDATION,
        &state::assessments::no_assessable_controls_message(FRAMEWORK, VERSION),
    );
}

/// RULE: a start names a record of this service — an environment, a framework version, a project
/// and, when it names one, a control — and one it does not hold is reported as not found, while a
/// framework version the project does not enable is refused as a bad request.
#[tokio::test]
async fn a_start_that_names_no_assessable_control_is_refused() {
    let case = "refusals";
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, case, &[(CONTROL_ID, 1)]).await;
    // A second project, with no framework enabled for it at all.
    let unenabled = "payments-dev";
    let created = emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment.clone(),
                project: unenabled.to_string(),
                resource_filters: None,
            },
        )
        .await;
    assert_served(case, "the second project", &created);

    // One refusal: its name, the start that draws it, the status, the error class and the
    // sentence it states.
    let rows: Vec<(&str, StartAssessmentInput, u16, &str, String)> = vec![
        (
            "unknown-environment",
            StartAssessmentInput {
                environment_arn: "a0000099-0000-4000-8000-000000000099".to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: Some(CONTROL_ID.to_string()),
                project: PROJECT.to_string(),
                context: None,
            },
            404,
            NOT_FOUND,
            state::environment_not_found_message("a0000099-0000-4000-8000-000000000099"),
        ),
        (
            "unknown-framework-version",
            StartAssessmentInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: "2099.9".to_string(),
                control_id: Some(CONTROL_ID.to_string()),
                project: PROJECT.to_string(),
                context: None,
            },
            404,
            NOT_FOUND,
            state::framework_version_not_found_message(FRAMEWORK, "2099.9"),
        ),
        (
            "unknown-control",
            StartAssessmentInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: Some("PAY-9.9".to_string()),
                project: PROJECT.to_string(),
                context: None,
            },
            404,
            NOT_FOUND,
            state::control_not_found_message(FRAMEWORK, "PAY-9.9"),
        ),
        (
            "unknown-project",
            StartAssessmentInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: Some(CONTROL_ID.to_string()),
                project: "no-such-project".to_string(),
                context: None,
            },
            404,
            NOT_FOUND,
            state::project_not_found_message("no-such-project"),
        ),
        (
            "framework-not-enabled",
            StartAssessmentInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: Some(CONTROL_ID.to_string()),
                project: unenabled.to_string(),
                context: None,
            },
            400,
            VALIDATION,
            state::assessments::framework_not_enabled_message(FRAMEWORK, VERSION, unenabled),
        ),
    ];

    for (refusal, input, status, code, message) in rows {
        let answered = emulator
            .call("StartAssessment", START_ASSESSMENT_INPUT_SCHEMA, &input)
            .await;
        assert_failure(refusal, &answered, status, code, &message);
    }

    // Nothing was assessed: the control the served start would have covered is still unassessed.
    let untouched = status_ok(&emulator, case, &environment, CONTROL_ID).await;
    assert_eq!(
        (
            untouched.status.as_str(),
            untouched.last_assessment_id.as_deref()
        ),
        ("NOT_ASSESSED", None),
        "case {case:?}: expected a refused start to have assessed nothing, got {untouched:?}"
    );
}
