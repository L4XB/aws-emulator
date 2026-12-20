// SPDX-License-Identifier: CC0-1.0

//! The BLUE/GREEN half of [`super::enum_refusal_precedence`]: what a deployment
//! group's create and update answer for an original-environment action outside its
//! value set.
//!
//! `InvalidBlueGreenDeploymentConfigurationException` words that refusal by naming
//! the two actions a successful blue/green deployment can take, the action the
//! request stated, and THE COMPUTE PLATFORM THE DEPLOYMENT GROUP RUNS ON
//! ([`crate::state::enum_member_refusals::blue_instance_termination_action_message`]).
//! That platform is the application's, held in this service's store, and carried by
//! no member of the request — which is why this refusal is worded in a layer holding
//! the engine rather than in the refusal seam, which is handed the violation alone.
//!
//! The reading lives here, beside the layer that serves it, so the one member this
//! file is about — which violation it answers, and which resource the sentence is
//! read from — stays in one place.

use smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::{
    InvalidBlueGreenDeploymentConfigurationException,
    SCHEMA_INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION_EXCEPTION,
};
use crate::service::precedence::Answer;
use crate::state::enum_member_refusals::{
    blue_instance_termination_action_message, INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION,
};

/// The walk's path to the action taken on the original environment after a
/// successful blue/green deployment
/// (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")` ->
/// `BlueInstanceTerminationOption.action`), the one option whose sentence names the
/// deployment group's compute platform.
const TERMINATION_ACTION_PATH: &str =
    "blueGreenDeploymentConfiguration.terminateBlueInstancesOnDeploymentSuccess.action";

/// The action `violation` reports for the original environment, or `None` when it is
/// about another member or another constraint.
pub fn termination_action(violation: &Violation) -> Option<String> {
    if violation.path != TERMINATION_ACTION_PATH {
        return None;
    }
    match violation.kind {
        ViolationKind::EnumValue(_) => violation.value.clone(),
        _ => None,
    }
}

/// The answer a request stating `action` for the group of `application_name` earns,
/// or `None` when the platform the sentence names cannot be resolved — an
/// application the account does not hold, or a store this engine cannot answer for.
/// The request then falls through to the modelled operation, which answers for that
/// application.
pub fn answer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    action: &str,
    application_name: &str,
) -> Option<Answer> {
    let compute_platform = compute_platform_of(engine, application_name)?;
    let message = blue_instance_termination_action_message(action, &compute_platform);
    Some(Answer::new(
        InvalidBlueGreenDeploymentConfigurationException {
            message: Some(message.clone()),
        },
        &SCHEMA_INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION_EXCEPTION,
        INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION,
        message,
    ))
}

/// The compute platform of the application `name`, read through
/// [`crate::state::with_state`] — the one way this service reads its store, so this
/// layer resolves exactly what a handler would. Nothing here writes.
fn compute_platform_of<Eng: Send + Sync + 'static>(engine: &Eng, name: &str) -> Option<String> {
    crate::state::with_state(engine, |state| {
        state
            .applications
            .get(name)
            .map(|application| application.compute_platform.clone())
    })
    .flatten()
}
