// SPDX-License-Identifier: CC0-1.0

//! @op CreateVpcEndpointConnectionNotification
//! Registers or updates PrivateLink connection event delivery.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateVpcEndpointConnectionNotificationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-ec2-amazonec2.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateVpcEndpointConnectionNotificationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.ec2#CreateVpcEndpointConnectionNotification")]
#[derive(Debug)]
pub enum CreateVpcEndpointConnectionNotificationErrorModeled {}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_vpc_endpoint_connection_notification::CreateVpcEndpointConnectionNotificationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateVpcEndpointConnectionNotificationError =
    crate::scaffolded::Scaffolded<CreateVpcEndpointConnectionNotificationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateVpcEndpointConnectionNotificationErrorModeled>
    for CreateVpcEndpointConnectionNotificationError
{
    fn from(modeled: CreateVpcEndpointConnectionNotificationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateVpcEndpointConnectionNotification` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateVpcEndpointConnectionNotification<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateVpcEndpointConnectionNotification<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateVpcEndpointConnectionNotification<Eng>
{
    type Input = CreateVpcEndpointConnectionNotificationInput;
    type Output = CreateVpcEndpointConnectionNotificationOutput;
    type Error = CreateVpcEndpointConnectionNotificationError;

    const NAME: &'static str = "CreateVpcEndpointConnectionNotification";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_VPC_ENDPOINT_CONNECTION_NOTIFICATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_VPC_ENDPOINT_CONNECTION_NOTIFICATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::state;

        // Both `@required` members are modelled `clientOptional`, so a request that left one
        // out reaches this handler as an empty value rather than being refused at the
        // boundary. A parameter the request did not carry is EC2's `MissingParameter`.
        if input.connection_notification_arn.is_empty() {
            return Err(state::missing_parameter(
                "The request must contain the parameter connectionNotificationArn",
            ));
        }
        if input.connection_events.is_empty() {
            return Err(state::missing_parameter(
                "The request must contain the parameter connectionEvents",
            ));
        }

        // "The ID of the endpoint service" or "the ID of the endpoint"
        // (`ServiceId` / `VpcEndpointId`): a notification watches ONE of the two — the
        // service's connections or the endpoint's — so a request naming both names two
        // subjects and one naming neither names none. Both are refused with the codes EC2
        // answers a member it cannot accept with: the pair that cannot hold together is an
        // `InvalidParameterCombination`, and a request that names neither leaves the
        // operation without a subject, which is `InvalidParameter`.
        match (
            input.service_id.as_deref(),
            input.vpc_endpoint_id.as_deref(),
        ) {
            (Some(_), Some(_)) => {
                return Err(
                    crate::scaffolded::Scaffolded::invalid_parameter_combination(
                        "You must specify either serviceId or vpcEndpointId, but not both",
                    ),
                );
            }
            (None, None) => {
                return Err(invalid_parameter(
                    "Either serviceId or vpcEndpointId must be specified",
                ));
            }
            _ => {}
        }

        // "One or more endpoint events for which to receive notifications"
        // (`ConnectionEvents`): the events EC2 notifies on are the ones
        // `ConnectionNotification$ConnectionEvents` reports, so an event outside that set is
        // one nothing can notify about.
        if let Some(unknown) = input
            .connection_events
            .iter()
            .find(|event| !state::CONNECTION_EVENTS.contains(&event.as_str()))
        {
            return Err(state::invalid_parameter_value(format!(
                "Invalid value '{unknown}' for connectionEvents. Valid values are \
                 '{allowed}'",
                allowed = state::CONNECTION_EVENTS.join("', '"),
            )));
        }

        // "The ARN of the SNS topic for the notifications"
        // (`ConnectionNotificationArn`): a value that is not an ARN at all names no topic,
        // which is a member this operation cannot accept.
        if !input.connection_notification_arn.starts_with(ARN_PREFIX) {
            return Err(invalid_parameter(format!(
                "Invalid value '{arn}' for connectionNotificationArn. An SNS topic is named \
                 by its Amazon Resource Name",
                arn = input.connection_notification_arn,
            )));
        }

        // "Checks whether you have the required permissions for the action, WITHOUT
        // ACTUALLY MAKING THE REQUEST, and provides an error response. If you have the
        // required permissions, the error response is DryRunOperation. Otherwise, it is
        // UnauthorizedOperation" (`DryRun`): a question about the CALLER, answered once the
        // request's own form has been read and before anything is resolved or written.
        if input.dry_run.unwrap_or(false) {
            return Err(state::dry_run_operation());
        }

        let handle = state::require_service_state(&*self.engine)?;
        let mut store = handle.lock();
        // A move the clock already owes a record of this store fell due whether or not
        // anybody called, so those moves are applied before this call reads it.
        store.materialize_due_transitions();

        // Whichever subject the request named has to be a resource this account holds: a
        // notification about an endpoint service or an endpoint that is not there would
        // watch nothing.
        if let Some(service_id) = input.service_id.as_deref() {
            if !store.vpc_endpoint_services.contains_key(service_id) {
                return Err(state::invalid_vpc_endpoint_service_id_not_found(service_id));
            }
        }
        if let Some(vpc_endpoint_id) = input.vpc_endpoint_id.as_deref() {
            if !store.vpc_endpoints.contains_key(vpc_endpoint_id) {
                return Err(state::invalid_vpc_endpoint_id_not_found(vpc_endpoint_id));
            }
        }

        let region = state::request_region(ctx.parts());
        if !state::notification_topic(&input.connection_notification_arn, &region) {
            return Err(invalid_parameter(
                "Expected a standard regional SNS topic ARN",
            ));
        }
        let digest = state::idempotent_request_digest(&input);
        let key = input
            .client_token
            .as_ref()
            .map(|token| (region.clone(), token.clone()));
        if let Some((previous, id)) = key
            .as_ref()
            .and_then(|k| store.connection_notification_tokens.get(k))
        {
            if *previous != digest {
                return Err(state::idempotent_parameter_mismatch());
            }
            return Ok(CreateVpcEndpointConnectionNotificationOutput {
                connection_notification: store
                    .vpc_endpoint_connection_notifications
                    .get(id)
                    .cloned(),
                client_token: input.client_token,
            });
        }
        let token_bytes = key.as_ref().map_or(0, state::notification_token_bytes);
        let spec = state::ConnectionNotificationSpec {
            service_id: input.service_id,
            vpc_endpoint_id: input.vpc_endpoint_id,
            connection_notification_type: "Topic".into(),
            connection_notification_arn: input.connection_notification_arn,
            connection_events: input.connection_events,
            connection_notification_state: "Enabled".into(),
            service_region: region,
        };
        // Include headroom for the generated id. The store charges the actual payload.
        let bound = state::STORED_RECORD_OVERHEAD_BYTES
            + 64
            + token_bytes
            + spec.service_id.as_ref().map_or(0, String::len)
            + spec.vpc_endpoint_id.as_ref().map_or(0, String::len)
            + spec.connection_notification_arn.len()
            + spec.service_region.len()
            + spec
                .connection_events
                .iter()
                .map(String::len)
                .sum::<usize>();
        if store.would_exceed_stored_bytes(bound) {
            return Err(state::vpc_endpoint_service_limit_exceeded());
        }
        let id = store
            .insert_vpc_endpoint_connection_notification(spec)
            .ok_or_else(state::vpc_endpoint_service_limit_exceeded)?;
        if let Some(key) = key {
            store
                .connection_notification_tokens
                .insert(key, (digest, id.clone()));
            store.add_stored_bytes(token_bytes);
        }
        Ok(CreateVpcEndpointConnectionNotificationOutput {
            connection_notification: store
                .vpc_endpoint_connection_notifications
                .get(&id)
                .cloned(),
            client_token: input.client_token,
        })
    }
}

/// The prefix every Amazon Resource Name carries, which is how a value that is not an ARN at
/// all is told from one that is.
const ARN_PREFIX: &str = "arn:";

/// `InvalidParameter` (HTTP 400): a member of the request is one this operation cannot
/// accept.
///
/// EC2's own code for a parameter that is wrong in a way `InvalidParameterValue` does not
/// cover — the request names no subject to notify about, or a value that is not an ARN — and
/// the code this operation is recorded answering such a request with.
fn invalid_parameter(message: impl Into<String>) -> CreateVpcEndpointConnectionNotificationError {
    crate::scaffolded::Scaffolded::service_error("InvalidParameter", 400, message)
}
