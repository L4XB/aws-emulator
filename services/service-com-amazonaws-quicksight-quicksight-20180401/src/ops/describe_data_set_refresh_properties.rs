// SPDX-License-Identifier: CC0-1.0

//! @op DescribeDataSetRefreshProperties
//! Read the refresh settings attached to one data set.
//!
//! ## Input
//!
//! * `AwsAccountId` (AwsAccountId, len 12..12, pattern ^[0-9]{12}$) **required** — The Amazon
//!   Web Services account ID.
//! * `DataSetId` (ResourceId) **required** — The ID of the dataset.
//!
//! ## Output
//!
//! * `DataSetRefreshProperties` (DataSetRefreshProperties) — The dataset refresh properties.
//! * `RequestId` (String) — The Amazon Web Services request ID for this operation.
//! * `Status` (StatusCode, default 0) **required** — The HTTP status of the request.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 401) — You don't have access to this item. The provided
//!   credentials couldn't be validated. You might not be authorized to carry out the request.
//!   Make sure that your account is authorized to use the Amazon Quick Sight service, that
//!   your policies have the correct permissions, and that you are using the correct
//!   credentials.
//! * `InternalFailureException` (HTTP 500) — An internal failure occurred.
//! * `InvalidParameterValueException` (HTTP 400) — One or more parameters has a value that
//!   isn't valid.
//! * `LimitExceededException` (HTTP 409) — A limit is exceeded.
//! * `PreconditionNotMetException` (HTTP 400) — One or more preconditions aren't met.
//! * `ResourceNotFoundException` (HTTP 404) — One or more resources can't be found.
//! * `ThrottlingException` (HTTP 429) — Access is throttled.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DescribeDataSetRefreshPropertiesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-quicksight-quicksight-20180401.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeDataSetRefreshPropertiesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.quicksight#DescribeDataSetRefreshProperties")]
#[derive(Debug)]
pub enum DescribeDataSetRefreshPropertiesErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalFailureException(InternalFailureException),
    InvalidParameterValueException(InvalidParameterValueException),
    LimitExceededException(LimitExceededException),
    PreconditionNotMetException(PreconditionNotMetException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_data_set_refresh_properties::DescribeDataSetRefreshPropertiesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeDataSetRefreshPropertiesError =
    crate::scaffolded::Scaffolded<DescribeDataSetRefreshPropertiesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeDataSetRefreshPropertiesErrorModeled> for DescribeDataSetRefreshPropertiesError {
    fn from(modeled: DescribeDataSetRefreshPropertiesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeDataSetRefreshProperties` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeDataSetRefreshProperties<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeDataSetRefreshProperties<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeDataSetRefreshProperties<Eng>
{
    type Input = DescribeDataSetRefreshPropertiesInput;
    type Output = DescribeDataSetRefreshPropertiesOutput;
    type Error = DescribeDataSetRefreshPropertiesError;

    const NAME: &'static str = "DescribeDataSetRefreshProperties";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_DATA_SET_REFRESH_PROPERTIES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_DATA_SET_REFRESH_PROPERTIES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        _ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let request_id = crate::state::next_request_id();
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            DescribeDataSetRefreshPropertiesErrorModeled::InternalFailureException(
                InternalFailureException {
                    message: Some("The QuickSight store is unavailable.".to_string()),
                    request_id: Some(request_id.clone()),
                },
            )
        })?;
        let key = (input.aws_account_id, input.data_set_id);
        let store = state.lock();
        let missing = || {
            DescribeDataSetRefreshPropertiesErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(format!(
                        "Data set {} or its refresh properties were not found.",
                        key.1
                    )),
                    resource_type: Some("DATA_SET".to_string()),
                    request_id: Some(request_id.clone()),
                },
            )
        };
        if !store.data_sets.contains_key(&key) {
            return Err(missing().into());
        }

        Ok(DescribeDataSetRefreshPropertiesOutput {
            data_set_refresh_properties: Some(
                store
                    .refresh_properties
                    .get(&key)
                    .cloned()
                    .ok_or_else(missing)?,
            ),
            request_id: Some(request_id),
            status: 200,
        })
    }
}
