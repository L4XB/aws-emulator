// SPDX-License-Identifier: CC0-1.0

//! @op DescribeCachediSCSIVolumes
//! Uses the cached volume control plane, without a block data transport.
//!
//! # Modeled contract for `DescribeCachediSCSIVolumes`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json")
//! ```
//!
//! Returns a description of the gateway volumes specified in the request. This operation is
//! only supported in the cached volume gateway types. The list of gateway volumes in the
//! request must be from one gateway. In the response, Storage Gateway returns volume
//! information sorted by volume Amazon Resource Name (ARN).
//!
//! ## Input
//!
//! * `VolumeARNs` (VolumeARNs) **required** — An array of strings where each string
//!   represents the Amazon Resource Name (ARN) of a cached volume. All of the specified
//!   cached volumes must be from the same gateway. Use ListVolumes to get volume ARNs for a
//!   gateway.
//!
//! ## Output
//!
//! * `CachediSCSIVolumes` (CachediSCSIVolumes) — An array of objects where each object
//!   contains metadata about one cached volume.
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
// `DescribeCachediSCSIVolumesError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeCachediSCSIVolumesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.storagegateway#DescribeCachediSCSIVolumes")]
#[derive(Debug)]
pub enum DescribeCachediSCSIVolumesErrorModeled {
    InternalServerError(InternalServerError),
    InvalidGatewayRequestException(InvalidGatewayRequestException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_cachedi_scsi_volumes::DescribeCachediSCSIVolumesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeCachediSCSIVolumesError =
    crate::scaffolded::Scaffolded<DescribeCachediSCSIVolumesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeCachediSCSIVolumesErrorModeled> for DescribeCachediSCSIVolumesError {
    fn from(modeled: DescribeCachediSCSIVolumesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeCachediSCSIVolumes` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeCachediSCSIVolumes<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeCachediSCSIVolumes<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeCachediSCSIVolumes<Eng>
{
    type Input = DescribeCachediSCSIVolumesInput;
    type Output = DescribeCachediSCSIVolumesOutput;
    type Error = DescribeCachediSCSIVolumesError;

    const NAME: &'static str = "DescribeCachediSCSIVolumes";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_CACHEDI_SCSI_VOLUMES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_CACHEDI_SCSI_VOLUMES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        if let Some(denied) = crate::service::authorization::denied(
            &*self.engine,
            ctx,
            Self::NAME,
            &input.volume_ar_ns,
        ) {
            return Err(denied);
        }
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(DescribeCachediSCSIVolumesErrorModeled::InternalServerError(
                InternalServerError {
                    message: Some("the storage gateway store is unavailable".to_string()),
                    error: None,
                },
            )
            .into());
        };
        let store = state.lock();
        store.describe_cached(input).map_err(|error| {
            DescribeCachediSCSIVolumesErrorModeled::InvalidGatewayRequestException(error).into()
        })
    }
}
