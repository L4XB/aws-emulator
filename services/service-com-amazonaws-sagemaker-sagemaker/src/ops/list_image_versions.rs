// SPDX-License-Identifier: CC0-1.0

//! @op ListImageVersions
//! Page the settled versions of a single custom image.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListImageVersionsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemaker-sagemaker.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListImageVersionsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.sagemaker#ListImageVersions")]
#[derive(Debug)]
pub enum ListImageVersionsErrorModeled {
    ResourceNotFound(ResourceNotFound),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_image_versions::ListImageVersionsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListImageVersionsError = crate::scaffolded::Scaffolded<ListImageVersionsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListImageVersionsErrorModeled> for ListImageVersionsError {
    fn from(modeled: ListImageVersionsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListImageVersions` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListImageVersions<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListImageVersions<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListImageVersions<Eng>
{
    type Input = ListImageVersionsInput;
    type Output = ListImageVersionsOutput;
    type Error = ListImageVersionsError;

    const NAME: &'static str = "ListImageVersions";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_IMAGE_VERSIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_IMAGE_VERSIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        use crate::scaffolded::Scaffolded;
        use crate::state::{self, timestamp, timestamp_key};

        let sort = input.sort_by.as_deref().unwrap_or("CREATION_TIME");
        let order = input.sort_order.as_deref().unwrap_or("DESCENDING");
        if !IMAGE_VERSION_SORT_BY_VALUES.contains(&sort) {
            return Err(Scaffolded::validation("Invalid image version SortBy"));
        }
        if !IMAGE_VERSION_SORT_ORDER_VALUES.contains(&order) {
            return Err(Scaffolded::validation("Invalid image version SortOrder"));
        }

        let state = state::service_state(&*self.engine)
            .ok_or_else(|| Scaffolded::validation(state::NO_STATE))?;
        let mut store = state.lock();
        let name = input.image_name;
        if !store.images.contains_key(&name) {
            let arn =
                state::resource_arn(&state::request_region(ctx), state::IMAGE_ARN_KIND, &name);
            return Err(
                ListImageVersionsErrorModeled::ResourceNotFound(ResourceNotFound {
                    message: Some(state::image_does_not_exist(&arn)),
                })
                .into(),
            );
        }

        // Settle at one instant before testing either inclusive timestamp interval.
        let now = std::time::SystemTime::now();
        let settled: Vec<_> = store
            .image_versions
            .range_mut((name.clone(), i32::MIN)..=(name.clone(), i32::MAX))
            .filter_map(|(_, v)| v.settle_status(now).then(|| v.arn.clone()))
            .collect();
        let created_after = input.creation_time_after.map(timestamp_key);
        let created_before = input.creation_time_before.map(timestamp_key);
        let modified_after = input.last_modified_time_after.map(timestamp_key);
        let modified_before = input.last_modified_time_before.map(timestamp_key);
        let mut matches: Vec<_> = store
            .versions_of(&name)
            .filter(|v| {
                let created = timestamp_key(timestamp(v.creation_time));
                let modified = timestamp_key(timestamp(v.last_modified_time));
                created_after.is_none_or(|t| created >= t)
                    && created_before.is_none_or(|t| created <= t)
                    && modified_after.is_none_or(|t| modified >= t)
                    && modified_before.is_none_or(|t| modified <= t)
            })
            .collect();

        // Resolve equal instants by numeric version, including across page boundaries.
        matches.sort_by(|a, b| {
            let key = match sort {
                "VERSION" => a.version.cmp(&b.version),
                "LAST_MODIFIED_TIME" => a.last_modified_time.cmp(&b.last_modified_time),
                _ => a.creation_time.cmp(&b.creation_time),
            };
            let cmp = key.then_with(|| a.version.cmp(&b.version));
            if order == "DESCENDING" {
                cmp.reverse()
            } else {
                cmp
            }
        });
        // Use the full version ARN as the boundary. A bare number can match another parent.
        let arns: Vec<_> = matches.iter().map(|v| v.arn.as_str()).collect();
        let page = state::name_page(&arns, input.max_results, input.next_token.as_deref(), 10);
        let output = page.map(|(ids, next_token)| {
            let versions = matches
                .iter()
                .skip_while(|v| ids.first() != Some(&v.arn))
                .take(ids.len())
                .map(|v| ImageVersion {
                    creation_time: timestamp(v.creation_time),
                    failure_reason: v.failure_reason.clone(),
                    image_arn: v.image_arn.clone(),
                    image_version_arn: v.arn.clone(),
                    image_version_status: v.status.clone(),
                    last_modified_time: timestamp(v.last_modified_time),
                    version: v.version,
                })
                .collect();
            ListImageVersionsOutput {
                image_versions: Some(versions),
                next_token,
            }
        });
        drop(store);
        for arn in settled {
            state::record_state_change(Self::NAME, &arn, ctx);
        }
        output.ok_or_else(|| Scaffolded::validation(state::STALE_PAGE_TOKEN))
    }
}
