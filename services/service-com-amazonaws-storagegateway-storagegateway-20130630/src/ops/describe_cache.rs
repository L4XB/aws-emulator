// SPDX-License-Identifier: CC0-1.0

//! @op DescribeCache
//! Uses the cached volume control plane, without a block data transport.
//!
//! # Modeled contract for `DescribeCache`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json")
//! ```
//!
//! Returns information about the cache of a gateway. This operation is only supported in
//! the cached volume, tape, and file gateway types. The response includes disk IDs that are
//! configured as cache, and it includes the amount of cache allocated and used.
//!
//! ## Input
//!
//! * `GatewayARN` (GatewayARN, len 50..500) **required** — The Amazon Resource Name (ARN) of
//!   the gateway. Use the ListGateways operation to return a list of gateways for your
//!   account and Amazon Web Services Region.
//!
//! ## Output
//!
//! * `CacheAllocatedInBytes` (long, default 0) **required** — The amount of cache in bytes
//!   allocated to a gateway.
//! * `CacheDirtyPercentage` (double, default 0) **required** — The file share's contribution
//!   to the overall percentage of the gateway's cache that has not been persisted to Amazon
//!   Web Services. The sample is taken at the end of the reporting period.
//! * `CacheHitPercentage` (double, default 0) **required** — Percent of application read
//!   operations from the file shares that are served from cache. The sample is taken at the
//!   end of the reporting period.
//! * `CacheMissPercentage` (double, default 0) **required** — Percent of application read
//!   operations from the file shares that are not served from cache. The sample is taken at
//!   the end of the reporting period.
//! * `CacheUsedPercentage` (double, default 0) **required** — Percent use of the gateway's
//!   cache storage. This metric applies only to the gateway-cached volume setup. The sample
//!   is taken at the end of the reporting period.
//! * `DiskIds` (DiskIds) — An array of strings that identify disks that are to be configured
//!   as working storage. Each string has a minimum length of 1 and maximum length of 300. You
//!   can get the disk IDs from the ListLocalDisks API.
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
// `DescribeCacheError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-storagegateway-storagegateway-20130630.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeCacheError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.storagegateway#DescribeCache")]
#[derive(Debug)]
pub enum DescribeCacheErrorModeled {
    InternalServerError(InternalServerError),
    InvalidGatewayRequestException(InvalidGatewayRequestException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_cache::DescribeCacheError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeCacheError = crate::scaffolded::Scaffolded<DescribeCacheErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeCacheErrorModeled> for DescribeCacheError {
    fn from(modeled: DescribeCacheErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeCache` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeCache<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeCache<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeCache<Eng>
{
    type Input = DescribeCacheInput;
    type Output = DescribeCacheOutput;
    type Error = DescribeCacheError;

    const NAME: &'static str = "DescribeCache";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_CACHE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_CACHE_OUTPUT_SCHEMA;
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
                DescribeCacheErrorModeled::InternalServerError(InternalServerError {
                    message: Some("the storage gateway store is unavailable".to_string()),
                    error: None,
                })
                .into(),
            );
        };
        let store = state.lock();
        store.cache_status(input).map_err(|error| {
            DescribeCacheErrorModeled::InvalidGatewayRequestException(error).into()
        })
    }
}
