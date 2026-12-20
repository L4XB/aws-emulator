// SPDX-License-Identifier: CC0-1.0

//! The precondition a HIGH-RESOLUTION predefined metric puts on the resource it is tracked on.
//!
//! # The rule this module implements
//!
//! A predefined metric type is a series of the owning service's own, collected at a published
//! resolution ([`super::predefined_metric_series`]): most at the standard one-minute CloudWatch
//! granularity ([`STANDARD_RESOLUTION_SECONDS`]), and the high-resolution ones at twenty
//! seconds, which is the period their alarms are evaluated at. An alarm can only be evaluated
//! per twenty seconds where the series it watches is COLLECTED per twenty seconds, so a
//! target-tracking policy over such a metric is only supported on a resource whose owning
//! service is collecting that metric at that resolution; on one still collected at the standard
//! granularity it is refused, and no policy is attached.
//!
//! Where the owning service collects a resource's metrics is a fact only that service has, so
//! it is READ there. Amazon ECS states it per service: a service's optional monitoring
//! configuration "defines the resolution for the service-level `CPUUtilization` and
//! `MemoryUtilization` Amazon CloudWatch metrics. When not specified, Amazon ECS uses the
//! default resolution of `60` seconds", and the configuration a service has RELEASED is what it
//! is collected at. For a namespace whose owning service publishes no such configuration there
//! is nothing to be enabled and nothing to refuse.

use super::TargetKey;
use crate::ops::types::TargetTrackingScalingPolicyConfiguration;

use ::service_com_amazonaws_ecs_amazonec2containerservicev20141113 as ecs;

/// The standard CloudWatch granularity, in seconds: "standard resolution, with data having a
/// one-minute granularity" (`PutMetricData$MetricData`). A predefined metric collected finer
/// than this is a high-resolution one.
const STANDARD_RESOLUTION_SECONDS: i32 = 60;

/// The `ecs` namespace, the one whose owning service states per-resource metric resolutions.
const ECS_NAMESPACE: &str = "ecs";

/// How this service refuses a high-resolution policy on an ECS service that is not collecting
/// the metric at that resolution. Recorded behaviour, as one fixed sentence: the condition is
/// the service's collection resolution, which carries nothing of the request in it.
pub const HIGH_RESOLUTION_NOT_ENABLED: &str =
    "High-resolution metrics are not fully enabled on the ECS service.";

/// The resolutions the service that owns `target`'s resource is COLLECTING its metrics at, for
/// the one namespace that states them, and `None` for every other target.
///
/// Read through the owning service's own store, so this call takes that store's lock and
/// releases it before answering: it is made BEFORE this service's store is locked, so no
/// request holds two stores at once.
pub fn collected_resolutions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target: &TargetKey,
) -> Option<ecs::state::MetricResolutions> {
    if target.service_namespace != ECS_NAMESPACE {
        return None;
    }
    let (cluster, service_name) = super::split_ecs_resource_id(&target.resource_id)?;
    ecs::state::service_metric_resolutions(engine, cluster, service_name)
}

/// The refusal a target-tracking configuration earns when its predefined metric is collected
/// more finely than the resource's owning service is collecting it, and `None` when the policy's
/// metric can be evaluated as the policy asks.
///
/// `collected` is what [`collected_resolutions`] read for this target. A target whose owning
/// service states no resolutions (`None`) is not refused: there is no configuration standing
/// between the metric and the policy.
pub fn high_resolution_refusal(
    collected: Option<&ecs::state::MetricResolutions>,
    config: &TargetTrackingScalingPolicyConfiguration,
) -> Option<&'static str> {
    let predefined = config.predefined_metric_specification.as_ref()?;
    let (_, metric_name, resolution) =
        super::predefined_metric_series(&predefined.predefined_metric_type)?;
    if resolution >= STANDARD_RESOLUTION_SECONDS {
        return None;
    }
    let collected = collected?.of_metric(metric_name);
    (collected > resolution).then_some(HIGH_RESOLUTION_NOT_ENABLED)
}
