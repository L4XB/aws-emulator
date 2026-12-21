// SPDX-License-Identifier: CC0-1.0

//! The label files `StartImportLabelsTaskRun` will not import from.
//!
//! RULE: an import reads ONE object and folds its labels into the transform, so an object the
//! store serves that holds no byte at all is no label file: the request named a file there is
//! nothing to import from, which is refused with the operation's modelled
//! `InvalidInputException`, states the size the object was found to have, and records no task
//! run. WHETHER a file that does hold bytes can be read as labels is a condition on the RUN
//! instead — that start is served and the run comes to rest failed — so the refusal is about
//! the SIZE of the object and nothing else.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and the label
//! files are staged through Amazon S3's own `PutObject`, so what is asserted is HTTP behaviour
//! over state the data plane really holds.
//!
//! The rows differ along what the rule generalises over: where the empty object lives (at the
//! top of the bucket and under a prefix) and whether the import asks to replace the labels
//! already held — against the files that do hold bytes: a header row alone, which names columns
//! and so IS a label file, and a line break alone, which is not, and fails the RUN.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, ML_TASK_RUN_STATUS_FAILED, ML_TASK_TYPE_IMPORT_LABELS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::column_statistics_computation::emulator_with_s3;
use crate::job_runs::already_past;
use crate::ml_task_runs::set_due_instant;
use crate::ml_transforms::given_transform;
use crate::wire::{call, error_code, error_message, ok, s3_client};

/// The bucket the label files below are staged in.
const BUCKET: &str = "glue-ml-import-refusals";

/// Stage one label file holding `body` and answer the `s3://` path it lives at.
async fn given_label_file(router: &MultiServiceRouter, key: &str, body: &str) -> String {
    s3_client(router)
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(aws_sdk_s3::primitives::ByteStream::from(
            body.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the label file {key} must be stored, got {error:?}"));
    format!("s3://{BUCKET}/{key}")
}

/// The task runs `GetMLTaskRuns` reports for `transform`.
async fn task_runs(router: &MultiServiceRouter, transform: &str) -> Vec<Value> {
    let history = ok(
        router,
        "GetMLTaskRuns",
        &json!({ "TransformId": transform }),
    )
    .await;
    history
        .get("TaskRuns")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("GetMLTaskRuns must report a TaskRuns list, got {history}"))
        .clone()
}

/// An import of an object holding no byte is refused and records nothing; an object that does
/// hold bytes is imported from, and what its bytes are decides the RUN.
#[tokio::test]
async fn an_import_of_an_empty_object_is_refused() {
    let (router, engine) = emulator_with_s3();
    s3_client(&router)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the bucket {BUCKET} must be created, got {error:?}"));
    let transform = given_transform(&router, "import-refusals", Value::Null).await;

    // (case, the key the empty object is staged under, whether the import replaces the labels
    // already held)
    let empty: &[(&str, &str, bool)] = &[
        ("an empty object at the top of the bucket", "empty.csv", false),
        (
            "an empty object under a prefix",
            "teaching/labels.csv",
            false,
        ),
        (
            "an empty object, replacing the labels held",
            "teaching/replacement.csv",
            true,
        ),
    ];
    for (case, key, replace) in empty {
        let path = given_label_file(&router, key, "").await;
        let (status, answer) = call(
            &router,
            "StartImportLabelsTaskRun",
            &json!({
                "TransformId": &transform,
                "InputS3Path": &path,
                "ReplaceAllLabels": replace,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the start must be refused with 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {}",
            error_code(&answer)
        );
        assert_eq!(
            error_message(&answer),
            messages::invalid_label_file(0),
            "case {case:?}: expected the service's own wording, got {:?}",
            error_message(&answer)
        );
    }

    // Every refusal recorded nothing: the transform's run history is still empty.
    let history = task_runs(&router, &transform).await;
    assert!(
        history.is_empty(),
        "a refused start must record no task run, got {history:?}"
    );

    // An object holding a header row names the columns labels are given under, so the start is
    // served even though the file carries no label yet.
    let path = given_label_file(&router, "header-only.csv", "labeling_set_id,label,name\n").await;
    let started = ok(
        &router,
        "StartImportLabelsTaskRun",
        &json!({ "TransformId": &transform, "InputS3Path": path }),
    )
    .await;
    assert!(
        started.get("TaskRunId").and_then(Value::as_str).is_some(),
        "case {:?}: the start must answer a TaskRunId, got {started}",
        "an object holding a header row"
    );

    // And an object that holds bytes the service cannot read a label file out of is served
    // too: what its bytes are is a condition on the RUN, which comes to rest failed.
    let path = given_label_file(&router, "line-break-only.csv", "\n").await;
    let started = ok(
        &router,
        "StartImportLabelsTaskRun",
        &json!({ "TransformId": &transform, "InputS3Path": path }),
    )
    .await;
    let run_id = started
        .get("TaskRunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start must answer a TaskRunId, got {started}"))
        .to_string();
    // The end the clock owes the run is made due through the store, so the read below reports
    // the run that came to rest without anything waiting for a span to pass.
    set_due_instant(&engine, already_past());
    let recorded = task_runs(&router, &transform).await;
    let run = recorded
        .iter()
        .find(|run| run.get("TaskRunId").and_then(Value::as_str) == Some(run_id.as_str()))
        .unwrap_or_else(|| panic!("the run {run_id} must be recorded, got {recorded:?}"));
    assert_eq!(
        run.pointer("/Properties/TaskType").and_then(Value::as_str),
        Some(ML_TASK_TYPE_IMPORT_LABELS),
        "case {:?}: the recorded run is an import, got {run}",
        "an object holding a line break alone"
    );
    assert_eq!(
        run.get("Status").and_then(Value::as_str),
        Some(ML_TASK_RUN_STATUS_FAILED),
        "case {:?}: the run must come to rest failed, got {run}",
        "an object holding a line break alone"
    );
}
