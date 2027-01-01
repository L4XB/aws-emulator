// SPDX-License-Identifier: CC0-1.0

//! @op ListLocalDisks
//! Uses the cached volume control plane, without a block data transport.
//!
//! # Modeled contract for `ListLocalDisks`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json")
//! ```
//!
//! Returns a list of the gateway's local disks. To specify which gateway to describe, you
//! use the Amazon Resource Name (ARN) of the gateway in the body of the request. The
//! request returns a list of all disks, specifying which are configured as working storage,
//! cache storage, or stored volume or not configured at all. The response includes a
//! DiskStatus field. This field can have a value of present (the disk is available to use),
//! missing (the disk is no longer connected to the gateway), or mismatch (the disk node is
//! occupied by a disk that has incorrect metadata or the disk content is corrupted).
//!
//! ## Input
//!
//! * `GatewayARN` (GatewayARN, len 50..500) **required** — The Amazon Resource Name (ARN) of
//!   the gateway. Use the ListGateways operation to return a list of gateways for your
//!   account and Amazon Web Services Region.
//!
//! ## Output
//!
//! * `Disks` (Disks) — A JSON object containing the following fields:
//!   ListLocalDisksOutput$Disks
//! * `GatewayARN` (GatewayARN, len 50..500) — The Amazon Resource Name (ARN) of the gateway.
//!   Use the ListGateways operation to return a list of gateways for your account and Amazon
//!   Web Services Region.
//!
//! ## Errors
//!
//! * `InternalServerError` (HTTP 500) — An internal server error has occurred during the
//!   request. For more information, see the error and message fields.
//! * `InvalidGatewayRequestException` (HTTP 400) — An exception occurred because an invalid
//!   gateway request was issued to the service. For more information, see the error and
//!   message fields.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListLocalDisksError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListLocalDisksError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.storagegateway#ListLocalDisks")]
#[derive(Debug)]
pub enum ListLocalDisksErrorModeled {
    InternalServerError(InternalServerError),
    InvalidGatewayRequestException(InvalidGatewayRequestException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_local_disks::ListLocalDisksError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListLocalDisksError = crate::scaffolded::Scaffolded<ListLocalDisksErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListLocalDisksErrorModeled> for ListLocalDisksError {
    fn from(modeled: ListLocalDisksErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListLocalDisks` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListLocalDisks<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListLocalDisks<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListLocalDisks<Eng>
{
    type Input = ListLocalDisksInput;
    type Output = ListLocalDisksOutput;
    type Error = ListLocalDisksError;

    const NAME: &'static str = "ListLocalDisks";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_LOCAL_DISKS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_LOCAL_DISKS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        if let Some(denied) = crate::service::authorization::denied_on(
            &*self.engine,
            ctx,
            Self::NAME,
            &input.gateway_arn,
        ) {
            return Err(denied);
        }
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                ListLocalDisksErrorModeled::InternalServerError(InternalServerError {
                    message: Some("the storage gateway store is unavailable".to_string()),
                    error: None,
                })
                .into(),
            );
        };
        let store = state.lock();
        store.local_disks(input).map_err(|error| {
            ListLocalDisksErrorModeled::InvalidGatewayRequestException(error).into()
        })
    }
}
