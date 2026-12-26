// SPDX-License-Identifier: CC0-1.0

//! WHICH of an endpoint's deployed models serves one real-time invocation, and WHAT that
//! model answers.
//!
//! # The rule this module implements
//!
//! An endpoint's work is to answer what the model DEPLOYED behind it computes for the
//! payload, and that work does not depend on how the answer is delivered: `InvokeEndpoint`
//! carries it as the one body of its response and
//! `InvokeEndpointWithResponseStream` frames the same bytes as the events of its response
//! stream. Both routes bind the same addressing members (`InferenceComponentName`,
//! `TargetVariant`) and the same payload members (`Body`, `ContentType`, `Accept`), so the
//! step between them — which deployed model the request routes to, and what that model
//! answers for the payload — is taken HERE once and neither route can disagree about it.
//!
//! Each route keeps only what is its own: the modelled error shapes it refuses with, the
//! outcome it logs, and the shape of the answer it delivers.
//!
//! # What answers the inference
//!
//! Nothing is synthesised here. The model behind the variant is read out of this emulator's
//! own Amazon S3 and applied to the caller's own payload by the SageMaker control plane's
//! own serving path (`sagemaker::state::load_served_artifact` and
//! `sagemaker::state::serve_inference_off_worker`), which is the same reading of a deployed
//! artifact every surface that applies a deployed model takes. Where there is nothing to
//! compute from — a variant whose model names no artifact, an artifact that cannot be read
//! or holds no model, a payload holding no record the model applies to, or a payload offered
//! under a media type the model's container does not accept — NOTHING computed an answer and
//! this module says so ([`NoInference`]), never a body nothing produced.
//!
//! # What it writes
//!
//! Two writes, both of them a by-product of serving rather than of being asked:
//!
//! * the `Creating` -> `InService` transition the clock already owed an inference component,
//!   materialised by the control plane's own read of it and recorded as a state change of
//!   that component;
//! * the capture record the deployment's `DataCaptureConfig` asks for
//!   (`sagemaker::state::capture_invocation`), which is best effort — a destination that
//!   cannot be written leaves the invocation answered exactly as it is.

use ::std::time::SystemTime;

/// The SageMaker CONTROL PLANE, whose store owns every endpoint, component and model this
/// data plane serves from.
use ::service_com_amazonaws_sagemaker_sagemaker as sagemaker;

/// Resolve the caller's relative TargetModel against the selected deployment's MultiModel
/// container. Only the request-local copy of the variant changes. The shared store must
/// keep the original prefix when consecutive requests address different model archives.
///
/// See https://docs.aws.amazon.com/sagemaker/latest/dg/invoke-multi-model-endpoint.html
pub(crate) fn resolve_target_model<Eng: Send + Sync + 'static>(
    engine: &Eng,
    serving: Option<&mut sagemaker::state::ServingVariant>,
    target: Option<&str>,
) -> Result<(), &'static str> {
    const NOT_MULTI: &str = "TargetModel requires a MultiModel container.";
    let Some(variant) = serving else {
        return if target.is_some() {
            Err(NOT_MULTI)
        } else {
            Ok(())
        };
    };
    let Some(plane) = sagemaker::state::service_state(engine) else {
        return if target.is_some() {
            Err(NOT_MULTI)
        } else {
            Ok(())
        };
    };
    let store = plane.lock();
    let container = store.models.get(&variant.model_name).and_then(|model| {
        model
            .primary_container
            .iter()
            .chain(model.containers.iter().flatten())
            .find(|c| c.mode.as_deref() == Some("MultiModel"))
    });
    let Some(container) = container else {
        return if target.is_some() {
            Err(NOT_MULTI)
        } else {
            Ok(())
        };
    };
    let target = target.ok_or("A MultiModel container requires TargetModel.")?;
    if target.starts_with('/')
        || target.contains("://")
        || target.trim().is_empty()
        || target
            .split('/')
            .any(|part| matches!(part, "." | ".." | ""))
    {
        return Err("TargetModel must be a relative model path.");
    }
    let Some(prefix) = container
        .model_data_url
        .as_deref()
        .filter(|s| s.starts_with("s3://"))
    else {
        return Err("The MultiModel container requires an S3 ModelDataUrl.");
    };
    let Some(data) = variant.model_data.as_mut().filter(|d| d.uri == prefix) else {
        return Err("The selected variant does not serve this MultiModel container.");
    };
    if !data.uri.ends_with('/') {
        data.uri.push('/');
    }
    data.uri.push_str(target);
    Ok(())
}

/// What a request says about WHICH of the endpoint's deployed models serves it.
#[derive(Debug, Clone, Copy)]
pub struct Addressed<'r> {
    /// The endpoint the request addressed (`@httpLabel`).
    pub endpoint_name: &'r str,
    /// `InferenceComponentName`: "the name of inference component to invoke", when the
    /// request named one.
    pub inference_component_name: Option<&'r str>,
    /// `TargetVariant`, when the request named one.
    pub target_variant: Option<&'r str>,
}

/// Which deployed model an invocation routes to.
#[derive(Debug)]
pub enum Routed {
    /// The variant the invocation routes to, and `None` where the endpoint hosts no variant
    /// with a model behind it at all — which has nothing deployed to route to.
    Variant(Option<sagemaker::state::ServingVariant>),
    /// The request named an inference component the endpoint does not host, with the
    /// sentence that says so.
    ComponentNotHosted(String),
    /// The component the request named is not serving yet, with the sentence that says so.
    /// Waiting and trying again is what helps.
    ComponentNotReady(String),
    /// The routing could not be decided at all — a fault of this process rather than an
    /// answer about the request — with the reason.
    Fault(&'static str),
}

/// The payload one invocation hands the model, and what it asks for back.
#[derive(Debug, Clone, Copy)]
pub struct Payload<'r> {
    /// `Body`: the records the model is applied to.
    pub body: &'r [u8],
    /// `ContentType`: "the MIME type of the input data in the request body", the media type
    /// the payload is OFFERED under.
    pub content_type: Option<&'r str>,
    /// `Accept`: "the desired MIME type of the inference response from the model container".
    pub accept: Option<&'r str>,
    /// `InferenceId`, which a capture record carries when the request named one.
    pub inference_id: Option<&'r str>,
}

/// What the endpoint answered one invocation.
#[derive(Debug, Clone)]
pub struct Answered {
    /// The production variant that served the request, which the answer attributes it to.
    pub variant_name: String,
    /// The bytes the model answered and the content type it rendered them in.
    pub answer: sagemaker::state::ServedInference,
}

/// Why an invocation was answered NO inference.
#[derive(Debug)]
pub enum NoInference {
    /// The model behind the endpoint did not serve the invocation, and the condition that
    /// stopped it — which the modelled failure for such an invocation reports.
    Refused(sagemaker::state::ServingRefusal),
    /// The work could not be PERFORMED at all: a fault of this process rather than an answer
    /// about the request, with the reason.
    Fault(&'static str),
}

/// How a request naming an inference component the endpoint hosts but has not placed yet is
/// refused: the component, the endpoint, the status it is in, and that trying again helps.
///
/// Stated once, so the two real-time routes refuse the same condition in the same words even
/// though their models give them different error shapes for it.
#[must_use]
pub fn component_not_ready(endpoint_name: &str, component_name: &str, status: &str) -> String {
    format!(
        "Inference component {component_name} of endpoint {endpoint_name} is not ready: its \
         status is {status}. Wait and try your request again."
    )
}

/// Which deployed model the invocation `addressed` routes to.
///
/// `InferenceComponentName` is ADDRESSING: it names which of the hosting objects on the
/// endpoint serves the request, so a request that names one is served from the model THAT
/// COMPONENT deploys and the invocation is attributed to the production variant the component
/// is hosted on; the endpoint configuration's own variant names no model on such an endpoint,
/// so reading the deployment off the variant would find nothing to serve. Without a component,
/// the request routes to the variant `TargetVariant` selected, and otherwise to the first
/// variant the endpoint's configuration listed — so one request routes to one deployed model
/// deterministically.
///
/// `operation` is the name the state change of a component this read settles is recorded
/// under.
pub fn route<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    addressed: &Addressed<'_>,
    now: SystemTime,
) -> Routed {
    let Some(component) = addressed.inference_component_name else {
        let variants = super::serving_variants(engine, addressed.endpoint_name);
        return Routed::Variant(match addressed.target_variant {
            Some(target) => variants
                .into_iter()
                .find(|variant| variant.variant_name == target),
            None => variants.into_iter().next(),
        });
    };
    match super::resolve_inference_component(engine, addressed.endpoint_name, component, now) {
        super::ComponentLookup::NoControlPlane => Routed::Fault(super::NO_CONTROL_PLANE_STATE),
        super::ComponentLookup::NoHostingVariant => Routed::Fault(super::NO_HOSTING_VARIANT),
        super::ComponentLookup::NotHosted { hosted } => Routed::ComponentNotHosted(
            super::component_not_found(addressed.endpoint_name, component, &hosted),
        ),
        super::ComponentLookup::Found(deployment) => {
            if deployment.settled {
                // The transition is a state change of the control plane's own resource, so it
                // leaves the same record there as the call that created the component.
                sagemaker::state::record_state_change(operation, &deployment.arn, ctx);
            }
            // A component serves once its copies are placed: until then nothing of it is
            // loaded to hand the payload to.
            if deployment.status != sagemaker::state::STATUS_IN_SERVICE {
                return Routed::ComponentNotReady(component_not_ready(
                    addressed.endpoint_name,
                    component,
                    &deployment.status,
                ));
            }
            Routed::Variant(Some(deployment.variant))
        }
    }
}

/// What the model behind `serving` answers for `payload`, and the capture record the
/// deployment asks for.
///
/// `serving` is what [`route`] resolved: the variant the invocation routes to, or `None` for
/// an endpoint hosting no variant with a model behind it, which has no artifact to compute
/// from.
pub async fn serve<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    endpoint_name: &str,
    serving: Option<&sagemaker::state::ServingVariant>,
    payload: &Payload<'_>,
    now: SystemTime,
) -> Result<Answered, NoInference> {
    // The endpoint hosts no variant with a model behind it, so there is nothing deployed to
    // route to at all.
    let Some(variant) = serving else {
        return Err(NoInference::Refused(
            sagemaker::state::ServingRefusal::NoModelArtifact {
                model_name: endpoint_name.to_string(),
            },
        ));
    };
    // A load or an inference that could not be PERFORMED at all is a fault of this process
    // rather than an answer about the artifact, so it is reported as one.
    let target = super::warm_models::Target::resolved(engine, region, endpoint_name, variant);
    let warm = target.and_then(|key| super::service_state(engine).map(|state| (state, key)));
    let resident = warm
        .as_ref()
        .and_then(|(state, key)| state.lock().warm_models.get(key));
    let model = match resident {
        Some(found) => found,
        None => {
            let loaded = sagemaker::state::load_served_artifact(ctx, region, variant)
                .await
                .ok_or(NoInference::Fault(
                    sagemaker::state::INTERNAL_FAILURE_REASON,
                ))?;
            let artifact = std::sync::Arc::new(loaded.map_err(NoInference::Refused)?);
            match warm {
                Some((state, key)) => state.lock().warm_models.publish(key, artifact),
                None => artifact,
            }
        }
    };
    // Applying the model to the payload's records is CPU-bound work bounded by the model's
    // own ceilings, so it runs off this worker too.
    let answered = sagemaker::state::serve_inference_off_worker(
        &model,
        payload.body,
        payload.content_type,
        payload.accept,
    )
    .await
    .ok_or(NoInference::Fault(
        sagemaker::state::INTERNAL_FAILURE_REASON,
    ))?;
    let answer = answered.map_err(NoInference::Refused)?;
    // The deployment's `DataCaptureConfig` records what the endpoint was asked and what it
    // answered into the caller's own bucket. It is a BY-PRODUCT of serving and best effort: a
    // destination that cannot be written leaves the invocation answered exactly as it is, so
    // nothing here is awaited for its outcome's sake and nothing it reports reaches the
    // caller.
    if let Some(settings) = super::endpoint_capture(engine, endpoint_name, &variant.variant_name) {
        sagemaker::state::capture_invocation(
            ctx,
            region,
            &settings,
            &sagemaker::state::CapturedInvocation {
                endpoint_name,
                variant_name: &variant.variant_name,
                inference_id: payload.inference_id,
                input: sagemaker::state::CapturedPayload {
                    data: payload.body,
                    content_type: payload.content_type,
                },
                output: sagemaker::state::CapturedPayload {
                    data: &answer.body,
                    content_type: Some(answer.content_type.as_str()),
                },
                at: now,
            },
        )
        .await;
    }
    Ok(Answered {
        variant_name: variant.variant_name.clone(),
        answer,
    })
}
