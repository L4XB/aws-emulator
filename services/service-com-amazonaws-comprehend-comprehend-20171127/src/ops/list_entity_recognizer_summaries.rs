// SPDX-License-Identifier: CC0-1.0

//! @op ListEntityRecognizerSummaries
//!
//! Implemented for the regional, versioned entity-list training registry.

use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListEntityRecognizerSummariesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-comprehend-comprehend-20171127.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListEntityRecognizerSummariesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.comprehend#ListEntityRecognizerSummaries")]
#[derive(Debug)]
pub enum ListEntityRecognizerSummariesErrorModeled {
    InternalServerException(InternalServerException),
    InvalidRequestException(InvalidRequestException),
    TooManyRequestsException(TooManyRequestsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_entity_recognizer_summaries::ListEntityRecognizerSummariesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListEntityRecognizerSummariesError =
    crate::scaffolded::Scaffolded<ListEntityRecognizerSummariesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListEntityRecognizerSummariesErrorModeled> for ListEntityRecognizerSummariesError {
    fn from(modeled: ListEntityRecognizerSummariesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListEntityRecognizerSummaries` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListEntityRecognizerSummaries<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListEntityRecognizerSummaries<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListEntityRecognizerSummaries<Eng>
{
    type Input = ListEntityRecognizerSummariesInput;
    type Output = ListEntityRecognizerSummariesOutput;
    type Error = ListEntityRecognizerSummariesError;

    const NAME: &'static str = "ListEntityRecognizerSummaries";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_ENTITY_RECOGNIZER_SUMMARIES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_ENTITY_RECOGNIZER_SUMMARIES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use ListEntityRecognizerSummariesErrorModeled as E;
        let invalid = |message: &str| {
            E::InvalidRequestException(InvalidRequestException {
                message: Some(message.to_owned()),
                reason: None,
                detail: None,
            })
        };
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            E::InternalServerException(InternalServerException {
                message: Some("The service store is unavailable.".to_owned()),
            })
        })?;
        let region = crate::state::request_region(ctx.parts());
        let now = std::time::SystemTime::now();
        let mut store = state.lock();
        store.recognizers.settle(now);
        let rows = store.recognizers.summaries(&region);
        let (list, next_token) = crate::state::recognizers::page(
            rows,
            input.next_token.as_deref(),
            input.max_results,
            false,
        )
        .map_err(invalid)?;
        Ok(Self::Output {
            entity_recognizer_summaries_list: Some(list),
            next_token,
        })
    }
}
