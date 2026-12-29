// SPDX-License-Identifier: CC0-1.0

//! @op PutDataSetRefreshProperties
//! Install SPICE refresh settings after checking the lookback column.
//!
//! ## Input
//!
//! * `AwsAccountId` (AwsAccountId, len 12..12, pattern ^[0-9]{12}$) **required** — The Amazon
//!   Web Services account ID.
//! * `DataSetId` (ResourceId) **required** — The ID of the dataset.
//! * `DataSetRefreshProperties` (DataSetRefreshProperties) **required** — The dataset refresh
//!   properties.
//!
//! ## Output
//!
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
//! * `ConflictException` (HTTP 409) — Updating or deleting a resource can cause an
//!   inconsistent state.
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
// `PutDataSetRefreshPropertiesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-quicksight-quicksight-20180401.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `PutDataSetRefreshPropertiesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.quicksight#PutDataSetRefreshProperties")]
#[derive(Debug)]
pub enum PutDataSetRefreshPropertiesErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalFailureException(InternalFailureException),
    InvalidParameterValueException(InvalidParameterValueException),
    LimitExceededException(LimitExceededException),
    PreconditionNotMetException(PreconditionNotMetException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::put_data_set_refresh_properties::PutDataSetRefreshPropertiesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type PutDataSetRefreshPropertiesError =
    crate::scaffolded::Scaffolded<PutDataSetRefreshPropertiesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<PutDataSetRefreshPropertiesErrorModeled> for PutDataSetRefreshPropertiesError {
    fn from(modeled: PutDataSetRefreshPropertiesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `PutDataSetRefreshProperties` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct PutDataSetRefreshProperties<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> PutDataSetRefreshProperties<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for PutDataSetRefreshProperties<Eng>
{
    type Input = PutDataSetRefreshPropertiesInput;
    type Output = PutDataSetRefreshPropertiesOutput;
    type Error = PutDataSetRefreshPropertiesError;

    const NAME: &'static str = "PutDataSetRefreshProperties";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::PUT_DATA_SET_REFRESH_PROPERTIES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::PUT_DATA_SET_REFRESH_PROPERTIES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        _ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let request_id = crate::state::next_request_id();
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            PutDataSetRefreshPropertiesErrorModeled::InternalFailureException(
                InternalFailureException {
                    message: Some("The QuickSight store is unavailable.".to_string()),
                    request_id: Some(request_id.clone()),
                },
            )
        })?;
        let key = (input.aws_account_id, input.data_set_id);
        let mut store = state.lock();
        let missing = || {
            PutDataSetRefreshPropertiesErrorModeled::ResourceNotFoundException(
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
        let data = store.data_sets.get(&key).ok_or_else(missing)?;
        let props = input.data_set_refresh_properties;
        let invalid = || {
            PutDataSetRefreshPropertiesErrorModeled::InvalidParameterValueException(
                InvalidParameterValueException {
                    message: Some(
                        "Expected SPICE settings with a positive lookback on a date column.".into(),
                    ),
                    request_id: Some(request_id.clone()),
                },
            )
        };
        if data.import_mode != "SPICE"
            || (props.refresh_configuration.is_none() && props.failure_configuration.is_none())
        {
            return Err(invalid().into());
        }
        if let Some(config) = &props.refresh_configuration {
            let window = &config.incremental_refresh.lookback_window;
            if window.size < 1
                || !matches!(window.size_unit.as_str(), "HOUR" | "DAY" | "WEEK")
                || window.column_name.is_empty()
                || !data.output_columns.iter().any(|c| {
                    c.name.as_ref() == Some(&window.column_name)
                        && c.r#type.as_deref() == Some("DATETIME")
                })
            {
                return Err(invalid().into());
            }
        }
        let now = store.ingestion_now();
        store.materialize_refreshes(now).map_err(|why| {
            PutDataSetRefreshPropertiesErrorModeled::InternalFailureException(
                InternalFailureException {
                    message: Some(why.to_string()),
                    request_id: Some(request_id.clone()),
                },
            )
        })?;
        store.refresh_properties.insert(key, props);
        Ok(PutDataSetRefreshPropertiesOutput {
            request_id: Some(request_id),
            status: 200,
        })
    }
}
