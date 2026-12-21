// SPDX-License-Identifier: CC0-1.0

//! @op CreateStudioLifecycleConfig
//! IMPLEMENTED: Manage immutable regional Studio lifecycle configurations.
//!
//! # Modeled contract for `CreateStudioLifecycleConfig`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")
//! ```
//!
//! Creates a new Amazon SageMaker AI Studio Lifecycle Configuration.
//!
//! ## Input
//!
//! * `StudioLifecycleConfigAppType` (StudioLifecycleConfigAppType, one of: CodeEditor |
//!   JupyterLab | JupyterServer | KernelGateway) **required** — The App type that the
//!   Lifecycle Configuration is attached to.
//! * `StudioLifecycleConfigContent` (StudioLifecycleConfigContent, len 1..16384, pattern
//!   ^[\S\s]+$) **required** — The content of your Amazon SageMaker AI Studio Lifecycle
//!   Configuration script. This content must be base64 encoded.
//! * `StudioLifecycleConfigName` (StudioLifecycleConfigName, len 0..63, pattern
//!   ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$) **required** — The name of the Amazon SageMaker AI
//!   Studio Lifecycle Configuration to create.
//! * `Tags` (TagList, len 0..50) — Tags to be associated with the Lifecycle Configuration.
//!   Each tag consists of a key and an optional value. Tag keys must be unique per resource.
//!   Tags are searchable using the Search API.
//!
//! ## Output
//!
//! * `StudioLifecycleConfigArn` (StudioLifecycleConfigArn, len 0..256, pattern
//!   ^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:studio-lifecycle-config/.*|None)$) —
//!   The ARN of your created Lifecycle Configuration.
//!
//! ## Errors
//!
//! * `ResourceInUse` (HTTP 400) — Resource being accessed is in use.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateStudioLifecycleConfigError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemaker-sagemaker.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateStudioLifecycleConfigError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.sagemaker#CreateStudioLifecycleConfig")]
#[derive(Debug)]
pub enum CreateStudioLifecycleConfigErrorModeled {
    ResourceInUse(ResourceInUse),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_studio_lifecycle_config::CreateStudioLifecycleConfigError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateStudioLifecycleConfigError =
    crate::scaffolded::Scaffolded<CreateStudioLifecycleConfigErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateStudioLifecycleConfigErrorModeled> for CreateStudioLifecycleConfigError {
    fn from(modeled: CreateStudioLifecycleConfigErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateStudioLifecycleConfig` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateStudioLifecycleConfig<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateStudioLifecycleConfig<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateStudioLifecycleConfig<Eng>
{
    type Input = CreateStudioLifecycleConfigInput;
    type Output = CreateStudioLifecycleConfigOutput;
    type Error = CreateStudioLifecycleConfigError;

    const NAME: &'static str = "CreateStudioLifecycleConfig";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_STUDIO_LIFECYCLE_CONFIG_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::CREATE_STUDIO_LIFECYCLE_CONFIG_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(|| crate::scaffolded::Scaffolded::validation(crate::state::NO_STATE))?;
        let region = crate::state::request_region(ctx);
        use crate::state::studio_lifecycle::{arn, StudioConfig, STORE_LIMIT};
        let name = input.studio_lifecycle_config_name;
        let app_type = input.studio_lifecycle_config_app_type;
        let content = input.studio_lifecycle_config_content;
        let tags = input.tags.unwrap_or_default();
        let unique: std::collections::BTreeSet<_> = tags.iter().map(|t| t.key.as_str()).collect();
        if name.is_empty() || !STUDIO_LIFECYCLE_CONFIG_APP_TYPE_VALUES.contains(&app_type.as_str())
        {
            return Err(crate::scaffolded::Scaffolded::validation(
                "Invalid Studio lifecycle configuration name or app type.",
            ));
        }
        if tags.len() > crate::state::TAGS_PER_RESOURCE_QUOTA || tags.len() != unique.len() {
            return Err(crate::scaffolded::Scaffolded::validation(
                "Invalid or duplicate tag keys.",
            ));
        }
        if ::base64::Engine::decode(&::base64::engine::general_purpose::STANDARD, &content).is_err()
        {
            return Err(crate::scaffolded::Scaffolded::validation(
                "StudioLifecycleConfigContent must be base64 encoded.",
            ));
        }
        let arn = arn(&region, &name);
        let mut store = state.lock();
        if store.studio_lifecycle_configs.contains_key(&arn) {
            return Err(
                CreateStudioLifecycleConfigErrorModeled::ResourceInUse(ResourceInUse {
                    message: Some(format!(
                        "Studio lifecycle configuration {arn} already exists."
                    )),
                })
                .into(),
            );
        }
        if store.studio_lifecycle_configs.len() >= STORE_LIMIT {
            return Err(crate::scaffolded::Scaffolded::validation(
                "Studio lifecycle configuration capacity reached.",
            ));
        }
        store.studio_lifecycle_configs.insert(
            arn.clone(),
            StudioConfig {
                arn: arn.clone(),
                region,
                name,
                content,
                app_type,
                tags,
                created: std::time::SystemTime::now(),
            },
        );
        drop(store);
        crate::state::record_state_change(Self::NAME, &arn, ctx);
        Ok(CreateStudioLifecycleConfigOutput {
            studio_lifecycle_config_arn: Some(arn),
        })
    }
}
