// SPDX-License-Identifier: CC0-1.0

//! @op ModifyVpcEndpointConnectionNotification
//! Registers or updates PrivateLink connection event delivery.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ModifyVpcEndpointConnectionNotificationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ModifyVpcEndpointConnectionNotificationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.ec2#ModifyVpcEndpointConnectionNotification")]
#[derive(Debug)]
pub enum ModifyVpcEndpointConnectionNotificationErrorModeled {}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::modify_vpc_endpoint_connection_notification::ModifyVpcEndpointConnectionNotificationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ModifyVpcEndpointConnectionNotificationError =
    crate::scaffolded::Scaffolded<ModifyVpcEndpointConnectionNotificationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ModifyVpcEndpointConnectionNotificationErrorModeled>
    for ModifyVpcEndpointConnectionNotificationError
{
    fn from(modeled: ModifyVpcEndpointConnectionNotificationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ModifyVpcEndpointConnectionNotification` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ModifyVpcEndpointConnectionNotification<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ModifyVpcEndpointConnectionNotification<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ModifyVpcEndpointConnectionNotification<Eng>
{
    type Input = ModifyVpcEndpointConnectionNotificationInput;
    type Output = ModifyVpcEndpointConnectionNotificationOutput;
    type Error = ModifyVpcEndpointConnectionNotificationError;

    const NAME: &'static str = "ModifyVpcEndpointConnectionNotification";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::MODIFY_VPC_ENDPOINT_CONNECTION_NOTIFICATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::MODIFY_VPC_ENDPOINT_CONNECTION_NOTIFICATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state;
        let region = state::request_region(ctx.parts());
        if input.connection_notification_arn.is_none() && input.connection_events.is_none() {
            return Err(state::missing_parameter(
                "Specify a topic or connection events",
            ));
        }
        if input
            .connection_notification_arn
            .as_ref()
            .is_some_and(|arn| !state::notification_topic(arn, &region))
        {
            return Err(state::invalid_parameter_value(
                "Expected a standard regional SNS topic ARN",
            ));
        }
        if input.connection_events.as_ref().is_some_and(|events| {
            events.is_empty()
                || events
                    .iter()
                    .any(|e| !state::CONNECTION_EVENTS.contains(&e.as_str()))
        }) {
            return Err(state::invalid_parameter_value("Invalid connection events"));
        }
        if input.dry_run.unwrap_or(false) {
            return Err(state::dry_run_operation());
        }
        let handle = state::require_service_state(&*self.engine)?;
        let mut store = handle.lock();
        let id = input.connection_notification_id;
        state::require_known_connection_notification_id(&store, &id)?;
        let mut next = store.vpc_endpoint_connection_notifications[&id].clone();
        let old = state::connection_notification_payload_bytes(&next);
        if input.connection_notification_arn.is_some() {
            next.connection_notification_arn = input.connection_notification_arn;
        }
        if input.connection_events.is_some() {
            next.connection_events = input.connection_events;
        }
        let charge = state::connection_notification_payload_bytes(&next);
        if store.would_exceed_stored_bytes_after_refund(charge, old) {
            return Err(state::vpc_endpoint_service_limit_exceeded());
        }
        store.release_stored_bytes(old);
        store.add_stored_bytes(charge);
        store.vpc_endpoint_connection_notifications.insert(id, next);
        Ok(ModifyVpcEndpointConnectionNotificationOutput {
            return_value: Some(true),
        })
    }
}
