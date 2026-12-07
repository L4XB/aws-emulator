// SPDX-License-Identifier: CC0-1.0

//! Wire and type tests for this service's HAND-AUTHORED type module — the structures a
//! SageMaker READ answers with that the on-disk model does not declare
//! (`src/ops/types/recorded_read_members.rs`).
//!
//! The rules under test, each over a TABLE of cases rather than one call:
//!
//! 1. the hand-authored module is DECLARED exactly once, so each structure it declares is
//!    ONE type whichever path reaches it — `ops::types`, which the rendered `types/mod.rs`
//!    re-exports the module through, and `state::types_local`, where the `mod` line that
//!    declares it lives. Declared a second time, the file is COMPILED twice and every
//!    structure in it becomes two unrelated types under one name, which is what a handler
//!    reaching both paths cannot resolve;
//! 2. every read whose answer WRAPS one of those structures serves that structure's members
//!    over the wire, beside the modelled ones it delegates to.
//!
//! The wire cases go over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `tests/all/inference_deployment_lifecycle.rs` owns, so what they exercise is
//! what a real SDK client gets.

use std::any::TypeId;

use serde_json::{json, Value};

use service_com_amazonaws_sagemaker_sagemaker::{ops::types, state::types_local};

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::recorded_read_members::{domain_body, feature_group_body};
use crate::training_job_admission::{image_specification, training_body};

/// The output location every training-job case below is created with.
const OUTPUT: &str = "s3://demo/output/";

/// RULE: the hand-authored type module is declared exactly once, so a structure it declares
/// is ONE type whichever of the two paths that reach the module names it.
#[test]
fn every_hand_authored_structure_is_one_type_through_both_paths() {
    // One row per structure `src/ops/types/recorded_read_members.rs` declares — its whole
    // `pub struct` set, the wrappers a read answers with and the member structures they
    // wrap — each named through `ops::types` and through `state::types_local`.
    let rows: Vec<(&str, TypeId, TypeId)> = vec![
        (
            "DescribeDomainRecordedOutput",
            TypeId::of::<types::DescribeDomainRecordedOutput>(),
            TypeId::of::<types_local::DescribeDomainRecordedOutput>(),
        ),
        (
            "DescribeFeatureGroupRecordedOutput",
            TypeId::of::<types::DescribeFeatureGroupRecordedOutput>(),
            TypeId::of::<types_local::DescribeFeatureGroupRecordedOutput>(),
        ),
        (
            "DescribeTrainingJobRecordedOutput",
            TypeId::of::<types::DescribeTrainingJobRecordedOutput>(),
            TypeId::of::<types_local::DescribeTrainingJobRecordedOutput>(),
        ),
        (
            "RecordedChannel",
            TypeId::of::<types::RecordedChannel>(),
            TypeId::of::<types_local::RecordedChannel>(),
        ),
        (
            "RecordedImageMetadata",
            TypeId::of::<types::RecordedImageMetadata>(),
            TypeId::of::<types_local::RecordedImageMetadata>(),
        ),
        (
            "RecordedOutputDataConfig",
            TypeId::of::<types::RecordedOutputDataConfig>(),
            TypeId::of::<types_local::RecordedOutputDataConfig>(),
        ),
        (
            "RecordedResourceConfig",
            TypeId::of::<types::RecordedResourceConfig>(),
            TypeId::of::<types_local::RecordedResourceConfig>(),
        ),
        (
            "RecordedTrainingJobOutput",
            TypeId::of::<types::RecordedTrainingJobOutput>(),
            TypeId::of::<types_local::RecordedTrainingJobOutput>(),
        ),
    ];

    for (structure, through_types, through_state) in rows {
        assert_eq!(
            through_types, through_state,
            "case {structure}: the hand-authored module must be declared once, so the \
             structure reached through `ops::types` is the one reached through \
             `state::types_local`, got {through_types:?} and {through_state:?}"
        );
    }
}

/// The object a job's run writes under the one prefix its output location and its name
/// give (`<S3OutputPath>/<TrainingJobName>/output/<object>`), as
/// `tests/all/training_job_output_location.rs` states the documented layout.
fn output_object(job: &str, object: &str) -> String {
    let base = OUTPUT.trim_end_matches('/');
    format!("{base}/{job}/output/{object}")
}

/// RULE: a read whose answer wraps a hand-authored structure serves that structure's
/// members over the wire — every read that carries one, and every member of it — so a
/// client reads them exactly as it reads the modelled members beside them.
#[tokio::test]
async fn every_read_that_wraps_a_hand_authored_structure_serves_its_members() {
    let emulator = Emulator::new();

    // One resource per read that answers with a hand-authored structure, all three in ONE
    // emulator: a Studio domain, a feature group that keeps an online store, and a training
    // job.
    let created = emulator
        .ok("CreateDomain", &domain_body("hand-authored", json!({})))
        .await;
    let domain_id = str_field(&created, "DomainId");
    let described_domain = emulator
        .ok("DescribeDomain", &json!({ "DomainId": domain_id }))
        .await;

    emulator
        .ok(
            "CreateFeatureGroup",
            &feature_group_body("hand-authored", json!({})),
        )
        .await;
    let described_group = emulator
        .ok(
            "DescribeFeatureGroup",
            &json!({ "FeatureGroupName": "hand-authored" }),
        )
        .await;

    let specification = image_specification();
    let image = str_field(&specification, "TrainingImage");
    let job = "hand-authored";
    emulator
        .ok(
            "CreateTrainingJob",
            &training_body(job, specification.clone(), OUTPUT),
        )
        .await;
    let described_job = emulator
        .ok("DescribeTrainingJob", &json!({ "TrainingJobName": job }))
        .await;

    // One row per member the hand-authored structures declare: the structure it belongs to,
    // the read that answers with it, the JSON pointer it lands on, and the value the
    // resource above gives it.
    let rows: Vec<(&str, &Value, &str, Value)> = vec![
        (
            "DescribeDomainRecordedOutput",
            &described_domain,
            "/AppNetworkAccess",
            // The domain stated no access type, so it is routed the way the member's own
            // documented default routes it.
            json!("DirectInternetOnly"),
        ),
        (
            "DescribeFeatureGroupRecordedOutput",
            &described_group,
            "/OnlineStoreReadWriteType",
            json!("ReadWrite"),
        ),
        (
            "DescribeFeatureGroupRecordedOutput",
            &described_group,
            "/OnlineStoreReplicas",
            json!([]),
        ),
        (
            "DescribeFeatureGroupRecordedOutput",
            &described_group,
            "/OnlineStoreTotalItemCount",
            json!(0),
        ),
        (
            "DescribeTrainingJobRecordedOutput",
            &described_job,
            "/DisableEFA",
            json!(false),
        ),
        (
            "RecordedTrainingJobOutput",
            &described_job,
            "/TrainingJobOutput/S3TrainingJobOutput",
            json!(output_object(job, "output.tar.gz")),
        ),
        (
            "RecordedImageMetadata",
            &described_job,
            "/ImageMetadata/SpecifiedImage",
            json!(image),
        ),
        (
            "RecordedOutputDataConfig",
            &described_job,
            "/OutputDataConfig/DisableModelUpload",
            json!(false),
        ),
        (
            "RecordedOutputDataConfig",
            &described_job,
            "/OutputDataConfig/RemoveJobNameFromS3OutputPath",
            json!(false),
        ),
        (
            "RecordedResourceConfig",
            &described_job,
            // The job's resource configuration names no training plan, so it runs on
            // on-demand compute rather than on capacity reserved ahead of it.
            "/ResourceConfig/UseReservedCapacity",
            json!(false),
        ),
        (
            "RecordedChannel",
            &described_job,
            // The channel states no input mode and the specification reads in `File` mode,
            // so the channel does not stream in fast file mode.
            "/InputDataConfig/0/EnableFFM",
            json!(false),
        ),
    ];

    for (structure, described, pointer, expected) in rows {
        assert_eq!(
            described.pointer(pointer),
            Some(&expected),
            "case {structure} {pointer}: the hand-authored member must reach the wire as \
             {expected}, got {described}"
        );
    }
}
