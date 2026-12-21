// SPDX-License-Identifier: CC0-1.0

//! @op DescribeStudioLifecycleConfig
//! IMPLEMENTED: Manage immutable regional Studio lifecycle configurations.
//!
//! # Modeled contract for `DescribeStudioLifecycleConfig`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")
//! ```
//!
//! Describes the Amazon SageMaker AI Studio Lifecycle Configuration.
//!
//! ## Input
//!
//! * `StudioLifecycleConfigName` (StudioLifecycleConfigName, len 0..63, pattern
//!   ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$) **required** — The name of the Amazon SageMaker AI
//!   Studio Lifecycle Configuration to describe.
//!
//! ## Output
//!
//! * `CreationTime` (Timestamp) — The creation time of the Amazon SageMaker AI Studio
//!   Lifecycle Configuration.
//! * `LastModifiedTime` (Timestamp) — This value is equivalent to CreationTime because Amazon
//!   SageMaker AI Studio Lifecycle Configurations are immutable.
//! * `StudioLifecycleConfigAppType` (StudioLifecycleConfigAppType, one of: CodeEditor |
//!   JupyterLab | JupyterServer | KernelGateway) — The App type that the Lifecycle
//!   Configuration is attached to.
//! * `StudioLifecycleConfigArn` (StudioLifecycleConfigArn, len 0..256, pattern
//!   ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:studio-lifecycle-config/.*|None)$) —
//!   The ARN of the Lifecycle Configuration to describe.
//! * `StudioLifecycleConfigContent` (StudioLifecycleConfigContent, len 1..16384, pattern
//!   ^[\S\s]+$) — The content of your Amazon SageMaker AI Studio Lifecycle Configuration
//!   script.
//! * `StudioLifecycleConfigName` (StudioLifecycleConfigName, len 0..63, pattern
//!   ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$) — The name of the Amazon SageMaker AI Studio
//!   Lifecycle Configuration that is described.
//!
//! ## Errors
//!
//! * `ResourceNotFound` (HTTP 400) — Resource being access is not found.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DescribeStudioLifecycleConfigError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemaker-sagemaker.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeStudioLifecycleConfigError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.sagemaker#DescribeStudioLifecycleConfig")]
#[derive(Debug)]
pub enum DescribeStudioLifecycleConfigErrorModeled {
    ResourceNotFound(ResourceNotFound),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_studio_lifecycle_config::DescribeStudioLifecycleConfigError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeStudioLifecycleConfigError =
    crate::scaffolded::Scaffolded<DescribeStudioLifecycleConfigErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeStudioLifecycleConfigErrorModeled> for DescribeStudioLifecycleConfigError {
    fn from(modeled: DescribeStudioLifecycleConfigErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeStudioLifecycleConfig` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeStudioLifecycleConfig<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeStudioLifecycleConfig<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeStudioLifecycleConfig<Eng>
{
    type Input = DescribeStudioLifecycleConfigInput;
    type Output = DescribeStudioLifecycleConfigOutput;
    type Error = DescribeStudioLifecycleConfigError;

    const NAME: &'static str = "DescribeStudioLifecycleConfig";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_STUDIO_LIFECYCLE_CONFIG_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_STUDIO_LIFECYCLE_CONFIG_OUTPUT_SCHEMA;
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
        let store = state.lock();
        let Some(config) = store.studio_lifecycle_configs.get(&arn) else {
            return Err(DescribeStudioLifecycleConfigErrorModeled::ResourceNotFound(
                ResourceNotFound {
                    message: Some(format!(
                        "Studio lifecycle configuration {arn} was not found."
                    )),
                },
            )
            .into());
        };
        Ok(DescribeStudioLifecycleConfigOutput {
            studio_lifecycle_config_arn: Some(arn),
            studio_lifecycle_config_name: Some(config.name.clone()),
            studio_lifecycle_config_content: Some(config.content.clone()),
            studio_lifecycle_config_app_type: Some(config.app_type.clone()),
            creation_time: Some(crate::state::timestamp(config.created)),
            last_modified_time: Some(crate::state::timestamp(config.created)),
        })
    }
}
