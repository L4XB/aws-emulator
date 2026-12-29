// SPDX-License-Identifier: CC0-1.0

//! @op ListIngestions
//! Read this data set's ingestion history, newest first.
//!
//! ## Input
//!
//! * `AwsAccountId` (AwsAccountId, len 12..12, pattern ^[0-9]{12}$) **required** — The Amazon
//!   Web Services account ID.
//! * `DataSetId` (String) **required** — The ID of the dataset used in the ingestion.
//! * `MaxResults` (IngestionMaxResults, range 1..100) — The maximum number of results to be
//!   returned per request.
//! * `NextToken` (String) — The token for the next set of results, or null if there are no
//!   more results.
//!
//! ## Output
//!
//! * `Ingestions` (Ingestions) — A list of the ingestions.
//! * `NextToken` (String) — The token for the next set of results, or null if there are no
//!   more results.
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
//! * `InvalidNextTokenException` (HTTP 400) — The NextToken value isn't valid.
//! * `InvalidParameterValueException` (HTTP 400) — One or more parameters has a value that
//!   isn't valid.
//! * `ResourceExistsException` (HTTP 409) — The resource specified already exists.
//! * `ResourceNotFoundException` (HTTP 404) — One or more resources can't be found.
//! * `ThrottlingException` (HTTP 429) — Access is throttled.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListIngestionsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-quicksight-quicksight-20180401.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListIngestionsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.quicksight#ListIngestions")]
#[derive(Debug)]
pub enum ListIngestionsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalFailureException(InternalFailureException),
    InvalidNextTokenException(InvalidNextTokenException),
    InvalidParameterValueException(InvalidParameterValueException),
    ResourceExistsException(ResourceExistsException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_ingestions::ListIngestionsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListIngestionsError = crate::scaffolded::Scaffolded<ListIngestionsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListIngestionsErrorModeled> for ListIngestionsError {
    fn from(modeled: ListIngestionsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListIngestions` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListIngestions<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListIngestions<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListIngestions<Eng>
{
    type Input = ListIngestionsInput;
    type Output = ListIngestionsOutput;
    type Error = ListIngestionsError;

    const NAME: &'static str = "ListIngestions";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_INGESTIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_INGESTIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        _ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let request_id = crate::state::next_request_id();
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListIngestionsErrorModeled::InternalFailureException(InternalFailureException {
                message: Some("The QuickSight store is unavailable.".to_string()),
                request_id: Some(request_id.clone()),
            })
        })?;
        let key = (input.aws_account_id, input.data_set_id);
        let mut store = state.lock();
        let missing = || {
            ListIngestionsErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                message: Some(crate::state::prepared_data_source_not_found_message(&key.1)),
                resource_type: None,
                request_id: Some(request_id.clone()),
            })
        };
        if !store.data_sets.contains_key(&key) {
            return Err(missing().into());
        }

        let now = store.ingestion_now();
        store.materialize_refreshes(now).map_err(|why| {
            ListIngestionsErrorModeled::InternalFailureException(InternalFailureException {
                message: Some(why.to_string()),
                request_id: Some(request_id.clone()),
            })
        })?;
        let size = input.max_results.unwrap_or(100);
        if !(1..=100).contains(&size) {
            return Err(ListIngestionsErrorModeled::InvalidParameterValueException(
                InvalidParameterValueException {
                    message: Some("MaxResults must be between 1 and 100.".into()),
                    request_id: Some(request_id),
                },
            )
            .into());
        }
        let mut rows: Vec<_> = store
            .ingestions
            .iter()
            .filter(|((account, dataset, _), _)| account == &key.0 && dataset == &key.1)
            .map(|(_, record)| record)
            .collect();
        rows.sort_unstable_by(|a, b| {
            b.created_time
                .cmp(&a.created_time)
                .then_with(|| a.ingestion_id.cmp(&b.ingestion_id))
        });
        // A cursor points to a specific record, so new arrivals at the head
        // cannot silently shift the next page back one position.
        let prefix = format!("v1.{}.{}.{}.", key.0, key.1.len(), key.1);
        let offset = match input.next_token {
            None => 0,
            Some(token) => token
                .strip_prefix(&prefix)
                .and_then(|id| rows.iter().position(|row| row.ingestion_id == id))
                .map(|i| i + 1)
                .ok_or_else(|| {
                    ListIngestionsErrorModeled::InvalidNextTokenException(
                        InvalidNextTokenException {
                            message: Some("Invalid ingestion cursor for this data set.".into()),
                            request_id: Some(request_id.clone()),
                        },
                    )
                })?,
        };
        let end = (offset + size as usize).min(rows.len());
        let next_token =
            (end < rows.len()).then(|| format!("{prefix}{}", rows[end - 1].ingestion_id));
        let ingestions = rows[offset..end]
            .iter()
            .map(|row| row.to_ingestion(now))
            .collect();
        Ok(ListIngestionsOutput {
            ingestions: Some(ingestions),
            next_token,
            request_id: Some(request_id),
            status: 200,
        })
    }
}
