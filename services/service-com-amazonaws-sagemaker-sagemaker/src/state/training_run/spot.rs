// SPDX-License-Identifier: CC0-1.0

//! One explicitly requested interruption of the emulator's own linear trainer.
//! No request parameter can install this hook. The observer sees the S3 URI
//! only after upload and must acknowledge before the trainer downloads it.
use super::*;
use tokio::sync::oneshot;

/// An opt-in, engine-local barrier for the next eligible managed Spot fit.
#[derive(Debug)]
pub struct SpotInterruption(oneshot::Sender<(String, oneshot::Sender<()>)>);

impl SpotInterruption {
    /// The receiver gets the checkpoint URI and a single-use resume handle.
    pub fn arm() -> (Self, oneshot::Receiver<(String, oneshot::Sender<()>)>) {
        let (sender, receiver) = oneshot::channel();
        (Self(sender), receiver)
    }

    pub(super) async fn resume(
        self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        region: &str,
        request: &CreateTrainingJobInput,
        data: Vec<Record>,
        algorithm: crate::state::TrainingAlgorithm,
        epochs: usize,
    ) -> Result<LinearModel, String> {
        let job = &request.training_job_name;
        let width = data.first().map_or(0, |row| row.features.len());
        let at = epochs / 2;
        if at == 0 || data.is_empty() {
            return Err("The interrupted trainer requires data and at least two epochs.".into());
        }
        let model = tokio::task::spawn_blocking(move || fit_under(&data, at, algorithm.link))
            .await
            .map_err(|_| "Could not train the checkpoint.")?;
        let location = checkpoint_objects(request, &model, &algorithm, None)?
            .pop()
            .ok_or("The interrupted trainer requires a checkpoint location.")?
            .location;
        let bytes = serde_json::to_vec(&serde_json::json!({
            "trainingJobName":job,
            "model":{"type":"linear","link":model.link.label(),"intercept":model.intercept,
                "epochs":model.epochs,"weights":model.weights}
        }))
        .map_err(|_| "Could not encode training state.")?;
        drop(model);

        let client = s3_client(ctx, region);
        let role = &request.role_arn;
        let partition = arn_partition(role);
        if object_write_is_unauthorized(ctx, &client, region, role, &partition, &location).await {
            return Err(checkpoint_upload_failed(
                &location.uri(),
                &access_denied_detail(),
            ));
        }
        write_object(&client, &location, bytes, None)
            .await
            .map_err(|reason| checkpoint_upload_failed(&location.uri(), &reason))?;
        let (release, wait) = oneshot::channel();
        self.0
            .send((location.uri(), release))
            .map_err(|_| "Interruption observer dropped.")?;
        tokio::time::timeout(std::time::Duration::from_secs(30), wait)
            .await
            .map_err(|_| "Training resume timed out.")?
            .map_err(|_| "Training resume cancelled.")?;

        if crate::state::object_read_is_unauthorized(
            ctx, &client, region, role, &partition, &location,
        )
        .await
        {
            return Err("The execution role cannot read the training checkpoint.".into());
        }
        let saved = read_object(&client, &location, MAX_OBJECT_BYTES)
            .await
            .map_err(|_| "Unable to restore the training checkpoint.")?;
        let bad = "Invalid training checkpoint for this job.";
        let doc: serde_json::Value = serde_json::from_slice(&saved).map_err(|_| bad)?;
        if doc["trainingJobName"] != *job
            || doc["model"]["type"] != "linear"
            || doc["model"]["link"] != algorithm.link.label()
        {
            return Err(bad.into());
        }
        let state = fitted_model_in(doc).ok_or(bad)?;
        if state.epochs != at
            || state.weights.len() != width
            || state.link != algorithm.link
            || !state.intercept.is_finite()
            || state.weights.iter().any(|w| !w.is_finite())
        {
            return Err(bad.into());
        }
        Ok(state)
    }
}
