// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateTrainingPlan`, the operation this crate's model
//! refresh added to the service's surface.
//!
//! The rule under test, over a TABLE of requests rather than one call: an operation the
//! model declares is CLAIMED and routed by this service, and its request is held to the
//! model's own constraints BEFORE any handler runs — a value outside one is refused HTTP
//! 400 `ValidationException` naming the member it was stated at and the requirement it
//! failed. A request that satisfies every constraint reaches the handler, which for an
//! operation this crate has not written yet is the scaffold's HTTP 501 `NotImplemented` —
//! never a 200 for an update that stored nothing, and never a routing refusal for an
//! operation the model declares.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `tests/all/inference_deployment_lifecycle.rs` owns.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};
use crate::rejection_fidelity::length_at_least;

/// The operation the model refresh added, as `X-Amz-Target` names it.
const TARGET: &str = "UpdateTrainingPlan";

/// A `TrainingPlanArn` inside both of the member's modelled constraints — `len 50..2048`
/// and `^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:training-plan/`
/// (`smithy_query(query="operation",operation="UpdateTrainingPlan")`).
fn plan_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:training-plan/{name}")
}

/// RULE: a request outside one of the operation's modelled constraints is refused 400
/// `ValidationException` stating the member and the requirement, and one inside every
/// constraint reaches the handler — the scaffold's 501 while the operation is unwritten.
#[tokio::test]
async fn update_training_plan_is_claimed_and_held_to_its_modelled_constraints() {
    // Rows differ along what the rule generalises over: which member carries the bad value
    // (the ARN, the target-resource list), which constraint it is outside of (a `@length`
    // minimum on a string and on a list, a `@pattern`, an enum's value set), and the
    // request that is inside all of them. The target-resource values are the catalogue the
    // model declares (`smithy_query(query="shape",shape="SageMakerResourceName")`:
    // `training-job` | `hyperpod-cluster` | `endpoint` | `studio-apps`).
    // (case, request, status, error code, what the refusal must state)
    let rows: Vec<(&str, Value, u16, &str, Vec<String>)> = vec![
        (
            "a plan ARN shorter than the modelled minimum length",
            json!({
                // 47 characters: inside the pattern (the region run admits none), under
                // the member's `len 50..2048` minimum.
                "TrainingPlanArn": format!("arn:aws:sagemaker::{ACCOUNT}:training-plan/a"),
                "TargetResources": ["training-job"],
            }),
            400,
            "ValidationException",
            vec!["trainingPlanArn".to_string(), length_at_least(50)],
        ),
        (
            "a plan ARN outside the modelled pattern",
            json!({
                // Long enough for the length constraint, but the resource segment is not
                // the one the pattern requires.
                "TrainingPlanArn":
                    format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:training-plans/reserved"),
                "TargetResources": ["endpoint"],
            }),
            400,
            "ValidationException",
            vec![
                "trainingPlanArn".to_string(),
                "regular expression pattern".to_string(),
            ],
        ),
        (
            "an empty target-resource list",
            json!({
                "TrainingPlanArn": plan_arn("empty-target-list"),
                "TargetResources": [],
            }),
            400,
            "ValidationException",
            vec!["targetResources".to_string(), length_at_least(1)],
        ),
        (
            "a target resource outside the modelled catalogue",
            json!({
                "TrainingPlanArn": plan_arn("off-catalogue-target"),
                "TargetResources": ["training-cluster"],
            }),
            400,
            "ValidationException",
            vec!["targetResources".to_string()],
        ),
        (
            "every constraint satisfied, for a plan nothing holds",
            json!({
                "TrainingPlanArn": plan_arn("satisfies-every-constraint"),
                "TargetResources": ["hyperpod-cluster", "studio-apps"],
            }),
            501,
            "NotImplemented",
            Vec::new(),
        ),
    ];

    for (case, request, status, code, stated) in rows {
        let emulator = Emulator::new();
        let (answered, body) = emulator.call(TARGET, &request).await;
        assert_eq!(
            answered, status,
            "case {case:?}: expected HTTP {status}, got {answered} and {body}"
        );
        assert_eq!(
            error_code(&body),
            code,
            "case {case:?}: expected the error code {code}, got {body}"
        );
        let reported = message(&body);
        for fragment in stated {
            assert!(
                reported.contains(&fragment),
                "case {case:?}: the refusal must state {fragment:?}, got {reported:?}"
            );
        }
    }
}
