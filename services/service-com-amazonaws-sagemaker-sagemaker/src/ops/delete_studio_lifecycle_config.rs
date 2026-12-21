// SPDX-License-Identifier: CC0-1.0

//! @op DeleteStudioLifecycleConfig
//! IMPLEMENTED: Manage immutable regional Studio lifecycle configurations.
//!
//! # Modeled contract for `DeleteStudioLifecycleConfig`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")
//! ```
//!
//! Deletes the Amazon SageMaker AI Studio Lifecycle Configuration. In order to delete the
//! Lifecycle Configuration, there must be no running apps using the Lifecycle
//! Configuration. You must also remove the Lifecycle Configuration from UserSettings in all
//! Domains and UserProfiles.
//!
//! ## Input
//!
//! * `StudioLifecycleConfigName` (StudioLifecycleConfigName, len 0..63, pattern
//!   ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$) **required** — The name of the Amazon SageMaker AI
//!   Studio Lifecycle Configuration to delete.
//!
//! ## Errors
//!
//! * `ResourceInUse` (HTTP 400) — Resource being accessed is in use.
//! * `ResourceNotFound` (HTTP 400) — Resource being access is not found.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DeleteStudioLifecycleConfigError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemaker-sagemaker.json");

#[derive(Debug, Clone, Default)]
pub struct DeleteStudioLifecycleConfigOutput;

impl DeleteStudioLifecycleConfigOutput {
    // `with_http` carries this operation's modelled response status. Remove it and
    // the status falls back to the protocol default, so a modelled 204 answers 200.
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    );
}

pub static DELETE_STUDIO_LIFECYCLE_CONFIG_OUTPUT_SCHEMA: &::aws_smithy_schema::Schema =
    &DeleteStudioLifecycleConfigOutput::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for DeleteStudioLifecycleConfigOutput {
    fn serialize_members(
        &self,
        _s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> Result<(), ::aws_smithy_schema::serde::SerdeError> {
        Ok(())
    }
}

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteStudioLifecycleConfigError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.sagemaker#DeleteStudioLifecycleConfig")]
#[derive(Debug)]
pub enum DeleteStudioLifecycleConfigErrorModeled {
    ResourceInUse(ResourceInUse),
    ResourceNotFound(ResourceNotFound),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_studio_lifecycle_config::DeleteStudioLifecycleConfigError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteStudioLifecycleConfigError =
    crate::scaffolded::Scaffolded<DeleteStudioLifecycleConfigErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteStudioLifecycleConfigErrorModeled> for DeleteStudioLifecycleConfigError {
    fn from(modeled: DeleteStudioLifecycleConfigErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteStudioLifecycleConfig` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteStudioLifecycleConfig<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteStudioLifecycleConfig<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteStudioLifecycleConfig<Eng>
{
    type Input = DeleteStudioLifecycleConfigInput;
    type Output = DeleteStudioLifecycleConfigOutput;
    type Error = DeleteStudioLifecycleConfigError;

    const NAME: &'static str = "DeleteStudioLifecycleConfig";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DELETE_STUDIO_LIFECYCLE_CONFIG_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        DELETE_STUDIO_LIFECYCLE_CONFIG_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(|| crate::scaffolded::Scaffolded::validation(crate::state::NO_STATE))?;
        let region = crate::state::request_region(ctx);
        let arn = crate::state::studio_lifecycle::arn(&region, &input.studio_lifecycle_config_name);
        let mut store = state.lock();
        if !store.studio_lifecycle_configs.contains_key(&arn) {
            return Err(DeleteStudioLifecycleConfigErrorModeled::ResourceNotFound(
                ResourceNotFound {
                    message: Some(format!(
                        "Studio lifecycle configuration {arn} was not found."
                    )),
                },
            )
            .into());
        }
        if crate::state::studio_lifecycle::in_use(&mut store, &arn) {
            return Err(
                DeleteStudioLifecycleConfigErrorModeled::ResourceInUse(ResourceInUse {
                    message: Some(format!(
                        "Studio lifecycle configuration {arn} is still in use."
                    )),
                })
                .into(),
            );
        }
        store.studio_lifecycle_configs.remove(&arn);
        drop(store);
        crate::state::record_state_change(Self::NAME, &arn, ctx);
        Ok(DeleteStudioLifecycleConfigOutput)
    }
}
