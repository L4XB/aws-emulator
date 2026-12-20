// SPDX-License-Identifier: CC0-1.0

//! What the record of a call that submitted a pipeline DECLARATION carries, end to end over
//! the wire the service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! RULE: a call this service refuses because the DECLARATION it submitted is not in a form
//! the API takes is recorded with neither `requestParameters` nor `responseElements` — the
//! parameters report what a call that was admitted and dispatched carried, and such a call
//! submitted nothing for change. Every refusal the operation reached over the account's own
//! STATE — a pipeline nothing holds, a name already in use — IS such a dispatched call, so
//! its record carries the declaration it carried, exactly as a call that was served does.
//!
//! That contrast is what an audit consumer separates an applied edit from a rejected one by:
//! a record carrying the submitted structure means the structure was taken in, and one
//! carrying only the fault means it was turned away.
//!
//! The tables span what the rule generalises over rather than the one call a recording made:
//! every fault shape of the declaration family
//! ([`DECLARATION_REFUSALS`] — the set the service states, so a shape added to it cannot go
//! untested), both operations that submit a declaration, and, on the other side of the
//! contrast, two state refusals and a served update.
//!
//! The records are read back out of the SHARED log in the engine the service was built from —
//! the one store CloudTrail's `LookupEvents` reads. The harness is
//! `tests/all/pipeline_lifecycle.rs`'s, so every call goes through the router the production
//! emulator builds.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_codepipeline_codepipeline_20150709::service::management_events::{
    DECLARATION_REFUSALS, DECLARATION_SUBMITTING_OPERATIONS,
};
use service_com_amazonaws_codepipeline_codepipeline_20150709::state::{
    artifact_count_message, duplicate_blocker_name_message, duplicate_stage_name_message,
    too_few_stages_message,
};

use crate::pipeline_lifecycle::{
    build_stage, recorded_events_of, source_stage, Emulator, ROLE_ARN,
};

/// The pipeline every `UpdatePipeline` row re-declares: an update replaces the structure of
/// a pipeline that already exists, so the fixture is created first and must survive each
/// refusal.
const FIXTURE: &str = "audit-declaration";

/// A declaration of `name` over `stages`, with the artifact store every declaration must
/// name.
fn pipeline(name: &str, stages: Value) -> Value {
    json!({
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": {"type": "S3", "location": "my-bucket"},
        "stages": stages,
    })
}

/// The smallest declaration this service takes: a source stage and one stage that acts on
/// what it fetched.
fn admissible_stages() -> Value {
    json!([source_stage("Source"), build_stage("Build", 1)])
}

/// A stage holding one manual-approval action named `action`, which declares `inputs` input
/// artifacts — the action type takes none
/// (`smithy_query(query="shape", shape="ActionTypeId")` names the identity; the built-in
/// `Approval/AWS/Manual/1` publishes an input-artifact maximum of 0).
fn approval_stage(action: &str, inputs: &[&str]) -> Value {
    json!({
        "name": "Review",
        "actions": [{
            "name": action,
            "actionTypeId": {
                "category": "Approval",
                "owner": "AWS",
                "provider": "Manual",
                "version": "1",
            },
            "inputArtifacts": inputs.iter().map(|name| json!({"name": name})).collect::<Vec<Value>>(),
        }],
    })
}

/// A stage carrying `blockers` by name, all of the one modelled blocker type.
fn stage_with_blockers(name: &str, blockers: &[&str]) -> Value {
    json!({
        "name": name,
        "actions": build_stage(name, 1)["actions"],
        "blockers": blockers
            .iter()
            .map(|blocker| json!({"name": blocker, "type": "Schedule"}))
            .collect::<Vec<Value>>(),
    })
}

/// The records of the calls to `event_name`, oldest first, read through the shared
/// harness's reader ([`crate::pipeline_lifecycle::recorded_events_of`]).
fn records_of(emulator: &Emulator, event_name: &str) -> Vec<Value> {
    recorded_events_of(emulator.engine(), event_name)
}

/// The ONE record of the call to `event_name` this row just made, with the rows before it
/// already counted.
fn newest_record(emulator: &Emulator, case: &str, event_name: &str, before: usize) -> Value {
    let recorded = records_of(emulator, event_name);
    assert_eq!(
        recorded.len(),
        before + 1,
        "case {case:?}: expected exactly one new {event_name} record, got {recorded:?}"
    );
    recorded.into_iter().next_back().expect("checked just above")
}

/// An emulator holding the fixture pipeline.
async fn emulator_with_fixture() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreatePipeline",
            &json!({"pipeline": pipeline(FIXTURE, admissible_stages())}),
        )
        .await;
    emulator
}

/// The version the fixture's stored declaration carries, which a refused update may not
/// consume.
async fn stored_version(emulator: &Emulator) -> Value {
    emulator.ok("GetPipeline", &json!({"name": FIXTURE})).await["pipeline"]["version"].clone()
}

/// One declaration the service will not take: the stages at fault, and the refusal the
/// caller is answered with.
struct Refused {
    case: &'static str,
    stages: Value,
    /// The fault shape's name, one of [`DECLARATION_REFUSALS`].
    code: &'static str,
    message: String,
}

/// RULE: a call refused because the declaration it submitted is not in a form this API takes
/// is recorded with the fault alone — no `requestParameters` and no `responseElements` —
/// because nothing of that declaration was admitted.
///
/// The rows differ along what the rule generalises over: WHICH fault shape of the
/// declaration family the refusal carries (all four of them), what part of the declaration
/// is at fault (the pipeline as a whole, one stage, one action, one stage's blockers), and
/// which of the two operations that submit a declaration made the call.
#[tokio::test]
async fn a_refused_declaration_is_recorded_without_the_request_it_submitted() {
    let rows: Vec<Refused> = vec![
        Refused {
            case: "an action declaring more input artifacts than its type takes",
            stages: json!([source_stage("Source"), approval_stage("Hold", &["SourceOut"])]),
            code: "InvalidActionDeclarationException",
            message: artifact_count_message("Hold", "input", 1, 0),
        },
        Refused {
            case: "two stages declared under one name",
            stages: json!([
                source_stage("Source"),
                build_stage("Build", 1),
                build_stage("Build", 1),
            ]),
            code: "InvalidStageDeclarationException",
            message: duplicate_stage_name_message("Build"),
        },
        Refused {
            case: "a pipeline below the stage floor",
            stages: json!([source_stage("Source")]),
            code: "InvalidStructureException",
            message: too_few_stages_message(1),
        },
        Refused {
            case: "one stage declaring two blockers under one name",
            stages: json!([
                source_stage("Source"),
                stage_with_blockers("Build", &["nightly", "nightly"]),
            ]),
            code: "InvalidBlockerDeclarationException",
            message: duplicate_blocker_name_message("nightly", "Build"),
        },
    ];

    // The set is the service's own, so a fault shape added to the family without a row here
    // fails this test rather than going unaudited.
    let covered: BTreeSet<&str> = rows.iter().map(|row| row.code).collect();
    let stated: BTreeSet<&str> = DECLARATION_REFUSALS.iter().copied().collect();
    assert_eq!(
        covered, stated,
        "the table must cover every declaration refusal the service states, got {covered:?}"
    );

    for operation in DECLARATION_SUBMITTING_OPERATIONS.iter().copied() {
        let emulator = emulator_with_fixture().await;
        for (index, row) in rows.iter().enumerate() {
            let case = row.case;
            // A create declares a name nothing holds, so the refusal is the declaration's
            // and not the name's; an update re-declares the fixture, which exists.
            let name = match operation {
                "UpdatePipeline" => FIXTURE.to_string(),
                _ => format!("{FIXTURE}-fresh-{index}"),
            };
            let version_before = stored_version(&emulator).await;
            let before = records_of(&emulator, operation).len();
            let (status, code, message) = emulator
                .refusal(
                    operation,
                    &json!({"pipeline": pipeline(&name, row.stages.clone())}),
                )
                .await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, row.code, row.message.as_str()),
                "case {case:?} on {operation}: expected the declaration's own refusal, got \
                 {status} {code} {message:?}"
            );

            let event = newest_record(&emulator, case, operation, before);
            assert_eq!(
                event.get("errorCode"),
                Some(&json!(row.code)),
                "case {case:?} on {operation}: the record repeats the code the caller saw, \
                 got {event}"
            );
            assert_eq!(
                event.get("errorMessage"),
                Some(&json!(row.message)),
                "case {case:?} on {operation}: the record repeats the message the caller saw, \
                 got {event}"
            );
            assert_eq!(
                event.get("requestParameters"),
                Some(&Value::Null),
                "case {case:?} on {operation}: a refused declaration is recorded without the \
                 request it submitted, got {event}"
            );
            assert_eq!(
                event.get("responseElements"),
                Some(&Value::Null),
                "case {case:?} on {operation}: a refused call answered nothing, got {event}"
            );
            assert_eq!(
                event.get("readOnly"),
                Some(&json!(false)),
                "case {case:?} on {operation}: a declaration submission is a write, got {event}"
            );
            // The record says the edit was refused, and the stored pipeline agrees: nothing
            // of the submitted declaration was taken in.
            assert_eq!(
                stored_version(&emulator).await,
                version_before,
                "case {case:?} on {operation}: a refused declaration consumes no version"
            );
        }
    }
}

/// RULE: a call these operations DISPATCHED — one the operation refused over the account's
/// own state, and one it served — is recorded with the declaration it carried.
///
/// The rows differ along the outcome (two refusals and a success), along which fault shape
/// the refusal carries, and along which operation made the call, which is the other side of
/// the contrast the rule above states.
#[tokio::test]
async fn a_dispatched_call_is_recorded_with_the_declaration_it_carried() {
    let emulator = emulator_with_fixture().await;

    // (case, operation, the name the declaration carries, the fault shape, if any)
    let rows: Vec<(&str, &str, String, Option<&str>)> = vec![
        (
            "an update of a pipeline nothing holds",
            "UpdatePipeline",
            "no-such-pipeline".to_string(),
            Some("PipelineNotFoundException"),
        ),
        (
            "a create of a name the account already holds",
            "CreatePipeline",
            FIXTURE.to_string(),
            Some("PipelineNameInUseException"),
        ),
        (
            "an update the service serves",
            "UpdatePipeline",
            FIXTURE.to_string(),
            None,
        ),
    ];

    for (case, operation, name, expected_code) in rows {
        let before = records_of(&emulator, operation).len();
        let (status, answered) = emulator
            .call(
                operation,
                &json!({"pipeline": pipeline(&name, admissible_stages())}),
            )
            .await;
        let expected_status = if expected_code.is_some() { 400 } else { 200 };
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {answered}"
        );

        let event = newest_record(&emulator, case, operation, before);
        assert_eq!(
            event.get("errorCode"),
            expected_code.map(|code| json!(code)).as_ref(),
            "case {case:?}: expected errorCode {expected_code:?}, got {event}"
        );
        assert_eq!(
            event.pointer("/requestParameters/pipeline/name"),
            Some(&json!(name)),
            "case {case:?}: a dispatched call records the declaration it carried, got {event}"
        );
        // What the call ANSWERED is recorded only where there was an answer: the served
        // update reports the version it allocated, and a refusal answers nothing.
        match expected_code {
            None => assert_eq!(
                event.pointer("/responseElements/pipeline/version"),
                answered.pointer("/pipeline/version"),
                "case {case:?}: a served update records the version it answered, got {event}"
            ),
            Some(_) => assert_eq!(
                event.get("responseElements"),
                Some(&Value::Null),
                "case {case:?}: a refused call answered nothing, got {event}"
            ),
        }
    }
}
