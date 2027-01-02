// SPDX-License-Identifier: CC0-1.0

//! A PROBE of this service's own shipped Smithy model: the published examples of the assessment
//! operations, read as the contract the assessment identifier and the detailed result are taken
//! from.
//!
//! `smithy.api#examples` is part of the model this crate serves, so the form it publishes for a
//! value the model otherwise only constrains — `AssessmentId` admits far more than AWS issues, and
//! `AssessmentResult` is an unconstrained `@sensitive` string — is the only statement of that form
//! there is. These cases hold this service's own minter and result wording against it, so a model
//! update that changes either is a failure here rather than a silent divergence.

use service_com_amazonaws_assurance_assurance::state;
use service_com_amazonaws_assurance_assurance::state::assessments;

/// The published examples of one operation of this service, by shape id.
fn published_examples(operation: &str) -> serde_json::Value {
    let model = std::fs::read_to_string("smithy-model/com-amazonaws-assurance-assurance.json")
        .expect("this crate ships the model it serves");
    let model: serde_json::Value =
        serde_json::from_str(&model).expect("the shipped model is JSON");
    model["shapes"][format!("com.amazonaws.assurance#{operation}")]["traits"]
        ["smithy.api#examples"]
        .clone()
}

/// One member of the first published example's output.
fn published_output(operation: &str, member: &str) -> String {
    let examples = published_examples(operation);
    examples[0]["output"][member]
        .as_str()
        .unwrap_or_else(|| {
            panic!("expected {operation}'s published example to answer {member}, got {examples}")
        })
        .to_string()
}

/// RULE: an assessment is named by the all-digit identifier the model's own examples publish, and
/// this service accepts exactly that form.
///
/// The rows are every operation of this service whose published example carries an assessment
/// identifier, so none of them can drift from the form alone.
#[test]
fn the_published_examples_name_an_assessment_by_an_all_digit_identifier() {
    for operation in ["StartAssessment", "GetAssessment"] {
        let published = published_output(operation, "assessmentId");
        assert!(
            published.chars().all(|character| character.is_ascii_digit()),
            "case {operation:?}: expected the published identifier to be all digits, got \
             {published:?}"
        );
        assert!(
            assessments::names_an_assessment(&published),
            "case {operation:?}: expected this service to accept the published identifier \
             {published:?} as naming an assessment"
        );
    }

    // The identifier this service mints is of that same form, whatever instant it is minted at.
    let mut store = state::ComAmazonawsAssuranceAssuranceState::default();
    // (the case, the instant the start was served at, in epoch milliseconds)
    let rows = [
        ("an instant before this service existed", 0),
        ("the instant the published example was minted", 1_773_480_600_000),
        ("an instant far later", 4_102_444_800_000),
    ];
    for (case, at) in rows {
        let (sequence, minted) = store.next_assessment_identity(at);
        assert!(
            assessments::names_an_assessment(&minted) && sequence > 0,
            "case {case:?}: expected a minted identifier of the published form, got {minted:?} at \
             sequence {sequence}"
        );
    }
}

/// RULE: the detailed result of an assessment is the one-line summary of what the run counted, as
/// the model's published example words it.
#[test]
fn the_detailed_result_is_the_one_line_summary_the_example_publishes() {
    let published = published_output("GetAssessment", "result");
    assert!(
        !published.contains('\n') && published.ends_with('.'),
        "expected the published result to be one sentence on one line, got {published:?}"
    );
    assert!(
        published.contains("requirements met"),
        "expected the published result to count the requirements that were met, got {published:?}"
    );

    // What this service words for a run of its own is of that same form.
    // (the case, the outcomes the run produced)
    let rows = [
        (
            "a control whose requirements were all met",
            vec![("PAY-1.1-R1", true), ("PAY-1.1-R2", true)],
        ),
        (
            "a control with a gap",
            vec![("PAY-1.1-R1", true), ("PAY-1.1-R2", false)],
        ),
        ("a control nothing applied to", Vec::new()),
    ];
    for (case, outcomes) in rows {
        let scored = assessments::ScoredControl {
            status: assessments::STATUS_FINISHED.to_string(),
            outcome_percentage: None,
            requirement_outcomes: outcomes
                .iter()
                .map(|(requirement_id, met)| assessments::RequirementOutcome {
                    requirement_id: (*requirement_id).to_string(),
                    met: *met,
                    rationale: assessments::unmet_rationale("PAY-1.1"),
                    task_id: (!met).then(|| assessments::remediation_task_id(requirement_id)),
                })
                .collect(),
        };
        let worded = assessments::assessment_result(&scored);
        assert!(
            !worded.contains('\n') && worded.ends_with('.'),
            "case {case:?}: expected one sentence on one line, got {worded:?}"
        );
    }
}
