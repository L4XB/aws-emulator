// SPDX-License-Identifier: CC0-1.0

//! The Application Auto Scaling calls this service makes ON THE CALLER'S BEHALF, as the
//! account's event history records them.
//!
//! A table's auto scaling settings are not this service's own state: they are a scalable target
//! per capacity dimension plus the target-tracking policy that steers it, in Application Auto
//! Scaling ([`crate::state::publish_auto_scaling`] writes them). Those calls are made for the
//! CALLER — which is why the caller must itself hold the permissions they need
//! ([`crate::state::auto_scaling_authorization`]) — and CloudTrail records such a call like any
//! other management call of the account: under the CALLED service's `eventSource` and
//! operation, attributed to the client whose call needed it, with `invokedBy` naming the
//! service that made it. That is the one fact an auditor tells them apart by, and the record is
//! built in the one shared place every service of this tree builds it
//! ([`::service_common::on_behalf_of_calls`]).
//!
//! What is recorded is what the write PERFORMED
//! ([`application_auto_scaling::state::ManagedTargetWrites`]) and nothing else: a capacity
//! turned on is a `RegisterScalableTarget` and the `PutScalingPolicy` that steers it, a
//! capacity turned off the `DeregisterScalableTarget` that retires it, and a write that changed
//! nothing — a dimension that carried no target to retire — is no call and so no record.
//!
//! Recording is best effort, like every recorder in this tree: an engine carrying no event
//! history records nothing and the call it was made for is served exactly as it would be
//! otherwise.

use ::service_com_amazonaws_applicationautoscaling_anyscalefrontendservice as application_auto_scaling;
use ::service_common::on_behalf_of_calls::{record_on_behalf_of, OnBehalfOfCall};
use serde_json::{json, Value};

/// The `eventSource` every record of an Application Auto Scaling call carries: that service's
/// endpoint prefix in CloudTrail's `<prefix>.amazonaws.com` form.
const AUTO_SCALING_EVENT_SOURCE: &str = "application-autoscaling.amazonaws.com";

/// The one policy type a target-tracking policy is written under, as Application Auto Scaling
/// names it — the type this service manages for a table's capacity.
const TARGET_TRACKING_POLICY_TYPE: &str = application_auto_scaling::state::TARGET_TRACKING_POLICY_TYPE;

/// The service principal Amazon Keyspaces makes these calls as, in the Region the table lives
/// in — the record's `userIdentity.invokedBy`, and what tells a call this service made for a
/// caller from one the caller made itself.
fn invoked_by(region: &str) -> String {
    format!("{}.{region}.amazonaws.com", crate::state::ARN_NAMESPACE)
}

/// The three members that address one scalable target, as a record of a call about it carries
/// them.
fn addressed(key: &application_auto_scaling::state::TargetKey) -> Value {
    json!({
        "serviceNamespace": key.service_namespace,
        "resourceId": key.resource_id,
        "scalableDimension": key.scalable_dimension,
    })
}

/// Add `members` to the document `addressed` built.
fn with_members(mut document: Value, members: Vec<(&str, Value)>) -> Value {
    if let Some(object) = document.as_object_mut() {
        for (name, value) in members {
            object.insert(name.to_string(), value);
        }
    }
    document
}

/// The target-tracking configuration a `PutScalingPolicy` record carries, from the settings
/// this service asked for.
fn target_tracking(
    wanted: &application_auto_scaling::state::ManagedTarget,
) -> Value {
    let configuration = &wanted.target_tracking;
    let mut document = json!({ "targetValue": configuration.target_value });
    if let Some(object) = document.as_object_mut() {
        if let Some(metric) = configuration.predefined_metric_specification.as_ref() {
            object.insert(
                "predefinedMetricSpecification".to_string(),
                json!({ "predefinedMetricType": metric.predefined_metric_type }),
            );
        }
        if let Some(cooldown) = configuration.scale_out_cooldown {
            object.insert("scaleOutCooldown".to_string(), json!(cooldown));
        }
        if let Some(cooldown) = configuration.scale_in_cooldown {
            object.insert("scaleInCooldown".to_string(), json!(cooldown));
        }
        if let Some(disabled) = configuration.disable_scale_in {
            object.insert("disableScaleIn".to_string(), json!(disabled));
        }
    }
    document
}

/// Record, in the account's event history, the Application Auto Scaling calls one write of a
/// table's capacity dimension amounted to.
///
/// `parts` is the request of the call the CLIENT made, because that is whose identity the
/// records name; `key` is the dimension that was written, `wanted` the settings it was written
/// to (`None` for one turned off) and `performed` what the write actually did.
pub fn record_performed<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
    key: &application_auto_scaling::state::TargetKey,
    wanted: Option<&application_auto_scaling::state::ManagedTarget>,
    performed: application_auto_scaling::state::ManagedTargetWrites,
) {
    let mut calls: Vec<(&str, Value)> = Vec::new();
    if performed.deregistered {
        calls.push(("DeregisterScalableTarget", addressed(key)));
    }
    if let Some(wanted) = wanted {
        if performed.registered {
            calls.push((
                "RegisterScalableTarget",
                with_members(
                    addressed(key),
                    vec![
                        ("minCapacity", json!(wanted.min_capacity)),
                        ("maxCapacity", json!(wanted.max_capacity)),
                    ],
                ),
            ));
        }
        if performed.policy_written {
            calls.push((
                "PutScalingPolicy",
                with_members(
                    addressed(key),
                    vec![
                        ("policyName", json!(wanted.policy_name)),
                        ("policyType", json!(TARGET_TRACKING_POLICY_TYPE)),
                        (
                            "targetTrackingScalingPolicyConfiguration",
                            target_tracking(wanted),
                        ),
                    ],
                ),
            ));
        }
    }
    let invoked_by = invoked_by(&key.region);
    for (event_name, request_parameters) in calls {
        record_on_behalf_of(
            engine,
            parts,
            OnBehalfOfCall {
                event_name: event_name.to_string(),
                event_source: AUTO_SCALING_EVENT_SOURCE.to_string(),
                invoked_by: invoked_by.clone(),
                aws_region: key.region.clone(),
                // Each of the three CHANGES what Application Auto Scaling holds.
                read_only: false,
                request_parameters,
                // What these calls answer is the target or the policy they just wrote, which
                // states nothing a reader cannot read off the parameters.
                response_elements: None,
                // The pairs a lookup selects on are not invented here: a scalable target's ARN
                // carries an identifier Application Auto Scaling mints, which this service does
                // not resolve before it makes the call.
                resources: Vec::new(),
                // The call was made and served; a refusal would be relayed to this service's
                // own caller and recorded by the service that refused it.
                answered_as: None,
            },
            ::std::time::SystemTime::now(),
        );
    }
}

#[cfg(test)]
mod tests;
