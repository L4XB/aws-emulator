// SPDX-License-Identifier: CC0-1.0

//! A standalone image-based Training step uses the existing job API. Only an
//! admitted job gets a metadata ARN. The pipeline waits for artifact publication.

use super::{service_state, PipelineStepDeclaration, PipelineStepDispatch};
use crate::ops::types::{PipelineExecutionStepMetadata, TrainingJobStepMetadata};
use smithy_server_runtime::{EmbeddedEmulator, OperationContext, PreDispatchProtocol};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub(crate) struct TrainingLaunch {
    arguments: serde_json::Value,
    step: String,
    job: String,
}

impl TrainingLaunch {
    /// Claim only a single dependency-free step under the pipeline's own role.
    /// This path supports the built-in trainer. It cannot run arbitrary images.
    pub(crate) fn prepare(
        declarations: &[PipelineStepDeclaration],
        execution: &str,
        role: &str,
        dispatch: &mut PipelineStepDispatch,
        now: SystemTime,
    ) -> Option<Self> {
        let [step] = declarations else { return None };
        if step.step_type != "Training"
            || step.branch.is_some()
            || !step.depends_on.is_empty()
            || dispatch.undispatched != 1
            || !dispatch.runs.is_empty()
        {
            return None;
        }
        let mut arguments = step.arguments.clone()?;
        let body = arguments.as_object_mut()?;
        let algorithm = body.get("AlgorithmSpecification")?.as_object()?;
        if body.get("RoleArn")?.as_str()? != role
            || !algorithm.get("TrainingImage")?.is_string()
            || algorithm.contains_key("ContainerEntrypoint")
            || algorithm.contains_key("ContainerArguments")
            || body.contains_key("TrainingJobName")
        {
            return None;
        }
        let job = format!("pipelines-{}", execution.rsplit('/').next()?);
        body.insert("TrainingJobName".into(), job.clone().into());
        dispatch.undispatched = 0;
        dispatch
            .runs
            .push(super::pipeline_run::performed_step(step, now));
        Some(Self {
            arguments,
            step: step.name.clone(),
            job,
        })
    }

    /// Reuse the Smithy decoder, validation, admission checks and job lifecycle.
    /// The caller has already released the pipeline store guard.
    pub(crate) async fn submit<Eng: Send + Sync + 'static>(
        self,
        engine: Arc<Eng>,
        ctx: &OperationContext<'_>,
        execution: String,
        region: String,
    ) {
        use crate::ops::create_training_job::CreateTrainingJob;
        let mut request = aws_smithy_runtime_api::http::Request::new(
            aws_smithy_types::body::SdkBody::from(self.arguments.to_string()),
        );
        request.set_uri("/").expect("static path");
        request.set_method("POST").expect("static method");
        let content_type = "application/x-amz-json-1.1";
        request.headers_mut().insert("content-type", content_type);
        request
            .headers_mut()
            .insert("x-amz-target", "SageMaker.CreateTrainingJob");
        let operation = CreateTrainingJob::new(engine.clone());
        let service = crate::EmulatedService::with_engine(engine.clone());
        let response = smithy_server_runtime::run_operation_http(
            &operation,
            &service,
            &request,
            ctx,
            PreDispatchProtocol::Json {
                content_type,
                errortype_header: false,
            },
        )
        .await;
        let Some(state) = service_state(&*engine) else {
            return;
        };
        let expected = super::resource_arn(&region, "training-job", &self.job);
        let accepted = response.status().as_u16() == 200
            && response
                .body()
                .bytes()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok())
                .is_some_and(|v| v["TrainingJobArn"] == expected);
        {
            let mut store = state.lock();
            let Some(run) = store.pipeline_executions.get_mut(&execution) else {
                return;
            };
            let Some(row) = run.steps.iter_mut().find(|row| row.name == self.step) else {
                return;
            };
            if !accepted {
                row.settle(
                    SystemTime::now(),
                    super::STEP_STATUS_FAILED,
                    Some("Training job was not admitted.".into()),
                    None,
                );
                return;
            }
            row.metadata = Some(PipelineExecutionStepMetadata {
                training_job: Some(TrainingJobStepMetadata {
                    arn: Some(expected.clone()),
                }),
                ..Default::default()
            });
        }
        let callback = ctx.callback().clone();
        tokio::spawn(async move {
            self.finish(engine, callback, execution, region, expected)
                .await;
        });
    }

    async fn finish<Eng: Send + Sync + 'static>(
        self,
        engine: Arc<Eng>,
        callback: EmbeddedEmulator,
        execution: String,
        region: String,
        expected: String,
    ) {
        let Some(state) = service_state(&*engine) else {
            return;
        };
        loop {
            let now = SystemTime::now();
            super::publish_due_artifact(&*engine, &callback, &region, now, &self.job).await;
            let wait = {
                let mut store = state.lock();
                let Some(run) = store.pipeline_executions.get(&execution) else {
                    return;
                };
                let stopping = run.status == super::PIPELINE_EXECUTION_STATUS_STOPPING;
                let job = store
                    .training_jobs
                    .get_mut(&self.job)
                    .filter(|j| j.arn == expected);
                let mut delay = None;
                let outcome = match job {
                    Some(job) => {
                        job.settle_status(now);
                        if !job.is_terminal() {
                            if stopping && !job.is_stopping() {
                                job.request_stop(now);
                            }
                            delay = Some(
                                job.ends_at
                                    .duration_since(now)
                                    .unwrap_or_default()
                                    .clamp(Duration::from_millis(10), Duration::from_millis(150)),
                            );
                            None
                        } else if job.status == super::TRAINING_STATUS_COMPLETED {
                            Some((super::STEP_STATUS_SUCCEEDED, None))
                        } else {
                            Some((
                                super::STEP_STATUS_FAILED,
                                Some(
                                    job.failure_reason
                                        .clone()
                                        .unwrap_or_else(|| job.status.clone()),
                                ),
                            ))
                        }
                    }
                    None => Some((
                        super::STEP_STATUS_FAILED,
                        Some("Training job unavailable.".to_string()),
                    )),
                };
                if let Some((status, reason)) = outcome {
                    let Some(run) = store.pipeline_executions.get_mut(&execution) else {
                        return;
                    };
                    let Some(row) = run.steps.iter_mut().find(|row| row.name == self.step) else {
                        return;
                    };
                    if !row.awaits_reported_outcome() {
                        return;
                    }
                    row.settle(now, status, reason, None);
                    run.ends_at = run.ends_at.max(now);
                    run.settle_status(now);
                    return;
                }
                delay
            };
            if let Some(duration) = wait {
                tokio::time::sleep(duration).await;
            }
        }
    }
}
