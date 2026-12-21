// SPDX-License-Identifier: CC0-1.0

//! @op DeleteEntityRecognizer
//!
//! Implemented for the regional, versioned entity-list training registry.

use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DeleteEntityRecognizerError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-comprehend-comprehend-20171127.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteEntityRecognizerError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.comprehend#DeleteEntityRecognizer")]
#[derive(Debug)]
pub enum DeleteEntityRecognizerErrorModeled {
    InternalServerException(InternalServerException),
    InvalidRequestException(InvalidRequestException),
    ResourceInUseException(ResourceInUseException),
    ResourceNotFoundException(ResourceNotFoundException),
    ResourceUnavailableException(ResourceUnavailableException),
    TooManyRequestsException(TooManyRequestsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_entity_recognizer::DeleteEntityRecognizerError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteEntityRecognizerError =
    crate::scaffolded::Scaffolded<DeleteEntityRecognizerErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteEntityRecognizerErrorModeled> for DeleteEntityRecognizerError {
    fn from(modeled: DeleteEntityRecognizerErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteEntityRecognizer` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteEntityRecognizer<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteEntityRecognizer<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteEntityRecognizer<Eng>
{
    type Input = DeleteEntityRecognizerInput;
    type Output = DeleteEntityRecognizerOutput;
    type Error = DeleteEntityRecognizerError;

    const NAME: &'static str = "DeleteEntityRecognizer";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_ENTITY_RECOGNIZER_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_ENTITY_RECOGNIZER_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use DeleteEntityRecognizerErrorModeled as E;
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
        let arn = &input.entity_recognizer_arn;
        if let Some(reason) = crate::state::invalid_arn_region_message(arn, &region) {
            return Err(invalid(&reason).into());
        }
        let missing = || {
            E::ResourceNotFoundException(ResourceNotFoundException {
                message: Some(crate::state::RESOURCE_NOT_FOUND_MESSAGE.to_owned()),
            })
        };
        if !store.recognizers.models.contains_key(arn) {
            return Err(missing().into());
        }
        store.settle_analysis_jobs(crate::state::JobFamily::EntitiesDetection, now);
        store.settle_endpoints(now);
        if store
            .analysis_jobs
            .values()
            .any(|job| !job.is_terminal() && job.entity_recognizer_arn.as_ref() == Some(arn))
            || store
                .endpoints
                .values()
                .any(|endpoint| endpoint.model_arn.as_ref() == Some(arn))
        {
            return Err(E::ResourceInUseException(ResourceInUseException {
                message: Some("The recognizer is in use.".into()),
            })
            .into());
        }
        let model = store.recognizers.models.get_mut(arn).ok_or_else(missing)?;
        if !model.delete(now) {
            return Err(invalid("Only a terminal recognizer can be deleted.").into());
        }
        Ok(Self::Output::default())
    }
}
