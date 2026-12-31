// SPDX-License-Identifier: CC0-1.0

//! @op DeleteVpcEndpointConnectionNotifications
//! Removes subscriptions, refunds their storage and reports unknown identifiers.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DeleteVpcEndpointConnectionNotificationsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteVpcEndpointConnectionNotificationsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.ec2#DeleteVpcEndpointConnectionNotifications")]
#[derive(Debug)]
pub enum DeleteVpcEndpointConnectionNotificationsErrorModeled {}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_vpc_endpoint_connection_notifications::DeleteVpcEndpointConnectionNotificationsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteVpcEndpointConnectionNotificationsError =
    crate::scaffolded::Scaffolded<DeleteVpcEndpointConnectionNotificationsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteVpcEndpointConnectionNotificationsErrorModeled>
    for DeleteVpcEndpointConnectionNotificationsError
{
    fn from(modeled: DeleteVpcEndpointConnectionNotificationsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteVpcEndpointConnectionNotifications` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteVpcEndpointConnectionNotifications<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteVpcEndpointConnectionNotifications<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteVpcEndpointConnectionNotifications<Eng>
{
    type Input = DeleteVpcEndpointConnectionNotificationsInput;
    type Output = DeleteVpcEndpointConnectionNotificationsOutput;
    type Error = DeleteVpcEndpointConnectionNotificationsError;

    const NAME: &'static str = "DeleteVpcEndpointConnectionNotifications";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_VPC_ENDPOINT_CONNECTION_NOTIFICATIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_VPC_ENDPOINT_CONNECTION_NOTIFICATIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state;
        let _ = ctx;
        if input.connection_notification_ids.is_empty() {
            return Err(state::missing_parameter(
                "Specify at least one connection notification id",
            ));
        }
        if input.dry_run.unwrap_or(false) {
            return Err(state::dry_run_operation());
        }
        let handle = state::require_service_state(&*self.engine)?;
        let mut store = handle.lock();
        let mut unsuccessful = Vec::new();
        let mut deleted = std::collections::BTreeSet::new();
        for id in input
            .connection_notification_ids
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
        {
            if let Some(notification) = store.vpc_endpoint_connection_notifications.remove(&id) {
                store.release_stored_bytes(state::connection_notification_payload_bytes(
                    &notification,
                ));
                deleted.insert(id);
            } else {
                unsuccessful.push(UnsuccessfulItem {
                    error: Some(UnsuccessfulItemError {
                        code: Some(state::INVALID_CONNECTION_NOTIFICATION_ID_NOT_FOUND.into()),
                        message: Some(format!("Connection notification '{id}' does not exist")),
                    }),
                    resource_id: Some(id),
                });
            }
        }
        let mut refund = 0;
        store.connection_notification_tokens.retain(|key, (_, id)| {
            if deleted.contains(id) {
                refund += state::notification_token_bytes(key);
                false
            } else {
                true
            }
        });
        store.release_stored_bytes(refund);
        Ok(DeleteVpcEndpointConnectionNotificationsOutput {
            unsuccessful: Some(unsuccessful),
        })
    }
}
