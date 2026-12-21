// SPDX-License-Identifier: CC0-1.0

//! The named shadow a Greengrass V2 core device is handed its next DEPLOYMENT through.
//!
//! A deployment to a single core device carries no IoT job: the Greengrass V2 control
//! plane publishes the deployment as the DESIRED STATE of that device's reserved
//! `AWSManagedGreengrassV2Deployment` named shadow, and the nucleus running on the device
//! reads it from there (the IoT Greengrass V2 developer guide's local shadow
//! documentation names that shadow as the one the deployment arrives in). Nothing a CLIENT
//! calls writes it; the shadow does not exist until the first deployment, so a read before
//! then is the data plane's own "no shadow exists" refusal.
//!
//! The write lives in THIS crate because this is the crate that owns the shadow store —
//! the same store `UpdateThingShadow` writes and `GetThingShadow` reads — so the
//! deployment the control plane published and the document the device reads back are one
//! record, merged and announced by the one sequence every shadow write the service
//! performs goes through ([`super::shadow_writes::write_as_service`]). What the deployment
//! IS stays with the service that owns deployments: this module takes the desired status
//! and the fleet configuration already rendered and states only where they are written.

use ::serde_json::{Map, Value};

/// The reserved named shadow a core device's next deployment is written to.
pub const MANAGED_DEPLOYMENT_SHADOW_NAME: &str = "AWSManagedGreengrassV2Deployment";

/// The member of `state.desired` carrying the status the deployment is to reach on the
/// device.
pub const DESIRED_STATUS_MEMBER: &str = "desiredStatus";

/// The member of `state.desired` carrying the deployment itself, as a serialized JSON
/// document.
pub const FLEET_CONFIG_MEMBER: &str = "fleetConfig";

/// Publish `fleet_config` as the deployment `thing_name`'s core device is to apply, with
/// `desired_status` as the status it is to reach.
///
/// The two members are the WHOLE of the desired state this write states, so a device
/// reading the shadow back finds exactly them. Answers whether the write was stored: a
/// refusal is logged where it is decided and is invisible to the device either way, since
/// this call answers no client.
pub fn publish_deployment<Eng: Send + Sync + 'static>(
    engine: &Eng,
    thing_name: &str,
    desired_status: &str,
    fleet_config: &str,
) -> bool {
    let desired = Value::Object(Map::from_iter([
        (
            DESIRED_STATUS_MEMBER.to_string(),
            Value::from(desired_status),
        ),
        (FLEET_CONFIG_MEMBER.to_string(), Value::from(fleet_config)),
    ]));
    super::shadow_writes::write_as_service(
        engine,
        thing_name,
        MANAGED_DEPLOYMENT_SHADOW_NAME,
        Some(&desired),
        None,
        "the Greengrass V2 deployment",
    )
}
