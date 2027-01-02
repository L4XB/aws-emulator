// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY an assessment is named by, the refusals that identity produces, and the detailed
//! result a settled assessment reports — end to end over this service's own `rpcv2Cbor` wire.
//!
//! The rules these cases pin:
//!
//! * an assessment is named by an all-digit identifier, unique within this service and the only
//!   form `GetAssessment` accepts;
//! * `GetAssessment` judges that form BEFORE any lookup: an identifier no assessment could carry is
//!   a bad request, while a well-formed one nothing holds is not found, and neither answer
//!   restates the identifier the request asked for;
//! * a settled assessment reports the detailed result its outcomes make, and one still running
//!   reports none.

use service_com_amazonaws_assurance_assurance::ops::types::StartAssessmentOutput;
use service_com_amazonaws_assurance_assurance::state;

use crate::assessment_runs::{
    assert_served, assessment_ok, finish_runs, get_assessment, governed_project, link_evidence,
    start_assessment, CONTROL_ID, OTHER_CONTROL_ID,
};
use crate::environment_and_project_lifecycle::{assert_failure, Assurance};

/// The error class a malformed request is answered with.
const VALIDATION: &str = "ValidationException";

/// The error class a request naming a record this service does not hold is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Start one assessment of `control_id` and answer the identifier it was named by.
async fn started_id(emulator: &Assurance, case: &str, environment: &str, control_id: &str) -> String {
    let answered = start_assessment(emulator, environment, Some(control_id)).await;
    assert_served(case, "the start", &answered);
    let started = answered.decode::<StartAssessmentOutput>(case);
    started.assessment_id.clone().unwrap_or_else(|| {
        panic!("case {case:?}: expected the start of one control to answer its identifier, got {started:?}")
    })
}

/// RULE: an assessment is named by an all-digit identifier — the form this service issues and the
/// only form it accepts — and no two assessments are named by the same one.
///
/// The rows span what the rule generalises over: which control the start names, and a repeat start
/// of a control already assessed.
#[tokio::test]
async fn an_assessment_is_named_by_an_all_digit_identifier() {
    let case = "assessment-identity";
    let emulator = Assurance::new();
    let environment = governed_project(
        &emulator,
        case,
        &[(CONTROL_ID, 2), (OTHER_CONTROL_ID, 1)],
    )
    .await;

    // (the case, the control the start names)
    let rows = [
        ("the first control", CONTROL_ID),
        ("the second control", OTHER_CONTROL_ID),
        ("the first control again", CONTROL_ID),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (row, control_id) in rows {
        let assessment_id = started_id(&emulator, row, &environment, control_id).await;
        // `AssessmentId`: `@length 1..128`, `@pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$` — and the form
        // an assessment carries within that pattern is all digits.
        assert!(
            (1..=128).contains(&assessment_id.chars().count())
                && assessment_id
                    .chars()
                    .all(|character| character.is_ascii_digit()),
            "case {row:?}: expected an all-digit assessment identifier, got {assessment_id:?}"
        );
        assert!(
            !minted.contains(&assessment_id),
            "case {row:?}: expected an identifier no other assessment carries, got \
             {assessment_id:?} among {minted:?}"
        );
        // The identifier addresses the assessment it was minted for.
        let record = assessment_ok(&emulator, row, &environment, control_id, &assessment_id).await;
        assert_eq!(
            (record.assessment_id.as_str(), record.control_id.as_str()),
            (assessment_id.as_str(), control_id),
            "case {row:?}: expected the identifier to address the assessment it named, got \
             {record:?}"
        );
        minted.push(assessment_id);
    }
}

/// RULE: `GetAssessment` judges the FORM of the identifier before it looks anything up — an
/// identifier no assessment of this service could carry is refused as a bad request, a well-formed
/// identifier nothing holds is reported as not found, and neither answer restates the identifier
/// the request asked for.
///
/// The rows span what the rule generalises over: identifiers the modelled pattern admits but the
/// service's own form does not (a UUID, a word, digits mixed with letters, digits carrying a
/// separator), and well-formed identifiers of different widths that name no assessment.
#[tokio::test]
async fn get_assessment_judges_the_form_of_the_identifier_before_it_looks_anything_up() {
    let case = "assessment-identity-refusals";
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, case, &[(CONTROL_ID, 1)]).await;
    let held = started_id(&emulator, case, &environment, CONTROL_ID).await;

    // (the case, the identifier asked for, the status, the error class, the message)
    let rows: Vec<(&str, String, u16, &str, String)> = vec![
        (
            "a UUID-shaped identifier",
            "039b61b7-0bad-4c5c-bc4e-a26e4a58b8db".to_string(),
            400,
            VALIDATION,
            state::assessments::invalid_assessment_id_message(),
        ),
        (
            "a word",
            "latest".to_string(),
            400,
            VALIDATION,
            state::assessments::invalid_assessment_id_message(),
        ),
        (
            "digits mixed with letters",
            "1700000000000a".to_string(),
            400,
            VALIDATION,
            state::assessments::invalid_assessment_id_message(),
        ),
        (
            "digits carrying a separator",
            "1700000-000000".to_string(),
            400,
            VALIDATION,
            state::assessments::invalid_assessment_id_message(),
        ),
        (
            "digits carrying an underscore",
            "1700000_000000".to_string(),
            400,
            VALIDATION,
            state::assessments::invalid_assessment_id_message(),
        ),
        (
            "one digit naming no assessment",
            "1".to_string(),
            404,
            NOT_FOUND,
            state::assessments::assessment_not_found_message(),
        ),
        (
            "a well-formed identifier naming no assessment",
            "1000000000000".to_string(),
            404,
            NOT_FOUND,
            state::assessments::assessment_not_found_message(),
        ),
        (
            "an identifier one digit past the one it holds",
            format!("{held}0"),
            404,
            NOT_FOUND,
            state::assessments::assessment_not_found_message(),
        ),
    ];

    for (row, asked, status, code, message) in rows {
        let answered = get_assessment(&emulator, &environment, CONTROL_ID, &asked).await;
        assert_failure(row, &answered, status, code, &message);
        assert!(
            !answered.mentions(&asked),
            "case {row:?}: expected the answer not to restate the identifier asked for, got {}",
            answered.render()
        );
    }

    // The identifier an assessment does carry is served.
    let record = assessment_ok(&emulator, case, &environment, CONTROL_ID, &held).await;
    assert_eq!(
        record.assessment_id, held,
        "case {case:?}: expected the assessment this project holds to be served, got {record:?}"
    );
}

/// RULE: a settled assessment reports the detailed result its outcomes make — how many of the
/// requirements it scored were met, how many only partly, and how many remediation tasks its gaps
/// leave open, as the model's own published example of that member words it — and an assessment
/// still running reports none.
///
/// The rows span what the rule generalises over: how many requirements the control has (none, one,
/// several) and whether the project holds evidence for it, which is what decides the outcomes the
/// result is made of.
#[tokio::test]
async fn a_settled_assessment_reports_the_detailed_result_of_its_outcomes() {
    /// One case: its name, how many requirements the control has, whether the project holds
    /// evidence for it, the state the assessment settles in, and the detailed result it reports.
    type Case = (&'static str, usize, bool, &'static str, &'static str);

    let rows: Vec<Case> = vec![
        (
            "two-requirements-no-evidence",
            2,
            false,
            "NEEDS_ATTENTION",
            "0 of 2 requirements met, 0 partially met; 2 open remediation tasks remain.",
        ),
        (
            "two-requirements-with-evidence",
            2,
            true,
            "FINISHED",
            "2 of 2 requirements met, 0 partially met; no open remediation tasks remain.",
        ),
        (
            "one-requirement-no-evidence",
            1,
            false,
            "NEEDS_ATTENTION",
            "0 of 1 requirements met, 0 partially met; one open remediation task remains.",
        ),
        (
            "one-requirement-with-evidence",
            1,
            true,
            "FINISHED",
            "1 of 1 requirements met, 0 partially met; no open remediation tasks remain.",
        ),
        (
            "no-requirements-at-all",
            0,
            false,
            "FINISHED",
            "0 of 0 requirements met, 0 partially met; no open remediation tasks remain.",
        ),
    ];

    for (row, requirements, supported, settled, expected) in rows {
        let emulator = Assurance::new();
        // Stopped BEFORE the start, so the assessment is read while it is still running.
        ::service_common::clock::stop(emulator.engine())
            .expect("the in-memory engine holds a clock store");
        let environment = governed_project(&emulator, row, &[(CONTROL_ID, requirements)]).await;
        if supported {
            link_evidence(&emulator, row, &environment, CONTROL_ID).await;
        }
        let assessment_id = started_id(&emulator, row, &environment, CONTROL_ID).await;

        let running = assessment_ok(&emulator, row, &environment, CONTROL_ID, &assessment_id).await;
        assert_eq!(
            (running.status.as_str(), running.result.as_deref()),
            ("IN_PROGRESS", None),
            "case {row:?}: expected a running assessment to report no detailed result, got \
             {running:?}"
        );

        finish_runs(&emulator);
        let finished = assessment_ok(&emulator, row, &environment, CONTROL_ID, &assessment_id).await;
        assert_eq!(
            (finished.status.as_str(), finished.result.as_deref()),
            (settled, Some(expected)),
            "case {row:?}: expected the settled assessment to report {expected:?}, got {finished:?}"
        );
    }
}
