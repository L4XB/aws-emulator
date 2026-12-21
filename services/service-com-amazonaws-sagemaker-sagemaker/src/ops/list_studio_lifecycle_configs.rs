// SPDX-License-Identifier: CC0-1.0

//! @op ListStudioLifecycleConfigs
//! IMPLEMENTED: Manage immutable regional Studio lifecycle configurations.
//!
//! # Modeled contract for `ListStudioLifecycleConfigs`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")
//! ```
//!
//! Lists the Amazon SageMaker AI Studio Lifecycle Configurations in your Amazon Web
//! Services Account.
//!
//! ## Input
//!
//! * `AppTypeEquals` (StudioLifecycleConfigAppType, one of: CodeEditor | JupyterLab |
//!   JupyterServer | KernelGateway) — A parameter to search for the App Type to which the
//!   Lifecycle Configuration is attached.
//! * `CreationTimeAfter` (Timestamp) — A filter that returns only Lifecycle Configurations
//!   created on or after the specified time.
//! * `CreationTimeBefore` (Timestamp) — A filter that returns only Lifecycle Configurations
//!   created on or before the specified time.
//! * `MaxResults` (MaxResults, range 1..100) — The total number of items to return in the
//!   response. If the total number of items available is more than the value specified, a
//!   NextToken is provided in the response. To resume pagination, provide the NextToken value
//!   in the as part of a subsequent call. The default value is 10.
//! * `ModifiedTimeAfter` (Timestamp) — A filter that returns only Lifecycle Configurations
//!   modified after the specified time.
//! * `ModifiedTimeBefore` (Timestamp) — A filter that returns only Lifecycle Configurations
//!   modified before the specified time.
//! * `NameContains` (StudioLifecycleConfigName, len 0..63, pattern
//!   ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$) — A string in the Lifecycle Configuration name. This
//!   filter returns only Lifecycle Configurations whose name contains the specified string.
//! * `NextToken` (NextToken, len 0..8192, pattern .*) — If the previous call to
//!   ListStudioLifecycleConfigs didn't return the full set of Lifecycle Configurations, the
//!   call returns a token for getting the next set of Lifecycle Configurations.
//! * `SortBy` (StudioLifecycleConfigSortKey, one of: CreationTime | LastModifiedTime | Name)
//!   — The property used to sort results. The default value is CreationTime.
//! * `SortOrder` (SortOrder, one of: Ascending | Descending) — The sort order. The default
//!   value is Descending.
//!
//! ## Output
//!
//! * `NextToken` (NextToken, len 0..8192, pattern .*) — If the previous response was
//!   truncated, you will receive this token. Use it in your next request to receive the next
//!   set of results.
//! * `StudioLifecycleConfigs` (StudioLifecycleConfigsList) — A list of Lifecycle
//!   Configurations and their properties.
//!
//! ## Errors
//!
//! * `ResourceInUse` (HTTP 400) — Resource being accessed is in use.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListStudioLifecycleConfigsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemaker-sagemaker.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListStudioLifecycleConfigsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.sagemaker#ListStudioLifecycleConfigs")]
#[derive(Debug)]
pub enum ListStudioLifecycleConfigsErrorModeled {
    ResourceInUse(ResourceInUse),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_studio_lifecycle_configs::ListStudioLifecycleConfigsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListStudioLifecycleConfigsError =
    crate::scaffolded::Scaffolded<ListStudioLifecycleConfigsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListStudioLifecycleConfigsErrorModeled> for ListStudioLifecycleConfigsError {
    fn from(modeled: ListStudioLifecycleConfigsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListStudioLifecycleConfigs` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListStudioLifecycleConfigs<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListStudioLifecycleConfigs<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListStudioLifecycleConfigs<Eng>
{
    type Input = ListStudioLifecycleConfigsInput;
    type Output = ListStudioLifecycleConfigsOutput;
    type Error = ListStudioLifecycleConfigsError;

    const NAME: &'static str = "ListStudioLifecycleConfigs";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_STUDIO_LIFECYCLE_CONFIGS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_STUDIO_LIFECYCLE_CONFIGS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(|| crate::scaffolded::Scaffolded::validation(crate::state::NO_STATE))?;
        let region = crate::state::request_region(ctx);
        use crate::state::{timestamp, timestamp_key};
        let sort = input.sort_by.as_deref().unwrap_or("CreationTime");
        let order = input.sort_order.as_deref().unwrap_or("Descending");
        if !STUDIO_LIFECYCLE_CONFIG_SORT_KEY_VALUES.contains(&sort)
            || !SORT_ORDER_VALUES.contains(&order)
            || input
                .app_type_equals
                .as_deref()
                .is_some_and(|app| !STUDIO_LIFECYCLE_CONFIG_APP_TYPE_VALUES.contains(&app))
        {
            return Err(crate::scaffolded::Scaffolded::validation(
                "Invalid Studio filter or sort order.",
            ));
        }
        // Studio configs have no update operation, so both timestamp fields are identical.
        let after = [input.creation_time_after, input.modified_time_after]
            .into_iter()
            .flatten()
            .map(timestamp_key)
            .max();
        let before = [input.creation_time_before, input.modified_time_before]
            .into_iter()
            .flatten()
            .map(timestamp_key)
            .min();
        let store = state.lock();
        let mut rows: Vec<_> = store
            .studio_lifecycle_configs
            .values()
            .filter(|c| {
                let at = timestamp_key(timestamp(c.created));
                c.region == region
                    && c.name
                        .contains(input.name_contains.as_deref().unwrap_or(""))
                    && input
                        .app_type_equals
                        .as_ref()
                        .is_none_or(|app| &c.app_type == app)
                    && after.is_none_or(|a| at >= a)
                    && before.is_none_or(|b| at <= b)
            })
            .collect();
        rows.sort_by(|a, b| {
            let cmp = if sort == "Name" {
                a.name.cmp(&b.name)
            } else {
                a.created.cmp(&b.created)
            };
            let ordered = if order == "Descending" {
                cmp.reverse()
            } else {
                cmp
            };
            ordered.then_with(|| a.name.cmp(&b.name))
        });
        let start = match input.next_token.as_deref() {
            None => 0,
            Some(token) => crate::state::decode_page_token(token)
                .and_then(|arn| rows.iter().position(|c| c.arn == arn))
                .map(|p| p + 1)
                .ok_or_else(|| {
                    crate::scaffolded::Scaffolded::validation(crate::state::STALE_PAGE_TOKEN)
                })?,
        };
        let limit = input.max_results.unwrap_or(10).clamp(1, 100) as usize;
        let end = (start + limit).min(rows.len());
        let next_token =
            (end < rows.len()).then(|| crate::state::encode_page_token(&rows[end - 1].arn));
        let summaries = rows[start..end]
            .iter()
            .map(|c| StudioLifecycleConfigDetails {
                studio_lifecycle_config_arn: Some(c.arn.clone()),
                studio_lifecycle_config_name: Some(c.name.clone()),
                studio_lifecycle_config_app_type: Some(c.app_type.clone()),
                creation_time: Some(timestamp(c.created)),
                last_modified_time: Some(timestamp(c.created)),
            })
            .collect();
        Ok(ListStudioLifecycleConfigsOutput {
            studio_lifecycle_configs: Some(summaries),
            next_token,
        })
    }
}
