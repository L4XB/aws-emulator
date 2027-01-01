// SPDX-License-Identifier: CC0-1.0

//! @op CreateEntityRecognizer
//!
//! Implemented for the regional, versioned entity-list training registry.

use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateEntityRecognizerError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-comprehend-comprehend-20171127.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateEntityRecognizerError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.comprehend#CreateEntityRecognizer")]
#[derive(Debug)]
pub enum CreateEntityRecognizerErrorModeled {
    InternalServerException(InternalServerException),
    InvalidRequestException(InvalidRequestException),
    KmsKeyValidationException(KmsKeyValidationException),
    ResourceInUseException(ResourceInUseException),
    ResourceLimitExceededException(ResourceLimitExceededException),
    TooManyRequestsException(TooManyRequestsException),
    TooManyTagsException(TooManyTagsException),
    UnsupportedLanguageException(UnsupportedLanguageException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_entity_recognizer::CreateEntityRecognizerError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateEntityRecognizerError =
    crate::scaffolded::Scaffolded<CreateEntityRecognizerErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateEntityRecognizerErrorModeled> for CreateEntityRecognizerError {
    fn from(modeled: CreateEntityRecognizerErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateEntityRecognizer` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateEntityRecognizer<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateEntityRecognizer<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateEntityRecognizer<Eng>
{
    type Input = CreateEntityRecognizerInput;
    type Output = CreateEntityRecognizerOutput;
    type Error = CreateEntityRecognizerError;

    const NAME: &'static str = "CreateEntityRecognizer";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_ENTITY_RECOGNIZER_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_ENTITY_RECOGNIZER_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use CreateEntityRecognizerErrorModeled as E;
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
        use crate::state::recognizers::{self, Conflict};
        let cfg = &input.input_data_config;
        recognizers::validate(cfg).map_err(invalid)?;
        if input.volume_kms_key_id.is_some()
            || input.model_kms_key_id.is_some()
            || input.vpc_config.is_some()
            || input.model_policy.is_some()
        {
            return Err(invalid(
                "The local entity-list model does not support KMS, VPC or model-policy options.",
            )
            .into());
        }
        let tags = input.tags.as_deref().unwrap_or_default();
        if let Some(message) = crate::state::too_many_tags_message(tags) {
            return Err(E::TooManyTagsException(TooManyTagsException {
                message: Some(message),
            })
            .into());
        }
        if let Some(message) = crate::state::system_tag_message(tags) {
            return Err(invalid(&message).into());
        }
        let arn = recognizers::create(ctx, &state, &region, input)
            .await
            .map_err(|reason| match reason {
                Conflict::InUse => E::ResourceInUseException(ResourceInUseException {
                    message: Some("This entity recognizer version already exists.".into()),
                }),
                Conflict::Token => {
                    invalid("ClientRequestToken was used with a different recognizer request.")
                }
                Conflict::Limit => {
                    E::ResourceLimitExceededException(ResourceLimitExceededException {
                        message: Some("Local entity recognizer capacity exceeded.".into()),
                    })
                }
            })?;
        Ok(Self::Output {
            entity_recognizer_arn: Some(arn),
        })
    }
}
