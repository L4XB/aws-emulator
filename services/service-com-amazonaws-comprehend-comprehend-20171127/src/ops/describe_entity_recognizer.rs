// SPDX-License-Identifier: CC0-1.0

//! @op DescribeEntityRecognizer
//!
//! Implemented for the regional, versioned entity-list training registry.

use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DescribeEntityRecognizerError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-comprehend-comprehend-20171127.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeEntityRecognizerError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.comprehend#DescribeEntityRecognizer")]
#[derive(Debug)]
pub enum DescribeEntityRecognizerErrorModeled {
    InternalServerException(InternalServerException),
    InvalidRequestException(InvalidRequestException),
    ResourceNotFoundException(ResourceNotFoundException),
    TooManyRequestsException(TooManyRequestsException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_entity_recognizer::DescribeEntityRecognizerError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeEntityRecognizerError =
    crate::scaffolded::Scaffolded<DescribeEntityRecognizerErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeEntityRecognizerErrorModeled> for DescribeEntityRecognizerError {
    fn from(modeled: DescribeEntityRecognizerErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeEntityRecognizer` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeEntityRecognizer<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeEntityRecognizer<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeEntityRecognizer<Eng>
{
    type Input = DescribeEntityRecognizerInput;
    type Output = DescribeEntityRecognizerOutput;
    type Error = DescribeEntityRecognizerError;

    const NAME: &'static str = "DescribeEntityRecognizer";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_ENTITY_RECOGNIZER_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_ENTITY_RECOGNIZER_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use DescribeEntityRecognizerErrorModeled as E;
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
        let model = store.recognizers.models.get(arn).ok_or_else(missing)?;
        Ok(Self::Output {
            entity_recognizer_properties: Some(model.properties.clone()),
        })
    }
}
