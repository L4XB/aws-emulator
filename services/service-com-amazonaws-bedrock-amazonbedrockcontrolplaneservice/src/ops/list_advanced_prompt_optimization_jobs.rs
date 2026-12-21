// SPDX-License-Identifier: CC0-1.0

//! @op ListAdvancedPromptOptimizationJobs
//! Lists the advanced prompt optimization jobs this account holds in the Region the request
//! addresses, out of the very records `CreateAdvancedPromptOptimizationJob` stored and
//! `GetAdvancedPromptOptimizationJob` reads back. This is the ONLY file to touch for this
//! operation.
//!
//! What this handler decides, beyond projecting those records:
//!
//! * a job's ARN carries the Region it was submitted in, so a job of ANOTHER Region is
//!   another account-Region's resource and is not listed here;
//! * the status each summary reports is the status that job holds NOW, so the transitions
//!   the clock has already made due are materialised first — the same write a read of that
//!   one job makes ([`crate::state::AdvancedPromptOptimizationJobRecord::settle`]), and the
//!   only one a reporting operation on this resource makes;
//! * `sortBy` admits only `CreationTime`, so the order is by the instant each job was
//!   created, oldest first unless `sortOrder` asks for the reverse; a tie is broken by ARN,
//!   so the order is total;
//! * the page is `maxResults` rows, and `nextToken` is the cursor of the first row the page
//!   did not carry — the [`crate::state::listing_cursor`] every creation-time listing of this
//!   service pages with, so the pages partition the listing with neither a gap nor a repeat.
//!   A token that cursor does not render ([`crate::state::cursor_belongs`]) is refused with
//!   the modelled `ValidationException`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListAdvancedPromptOptimizationJobs`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Lists the advanced prompt optimization jobs in your account.
//!
//! ## Input
//!
//! * `maxResults` (MaxResults, range 1..1000) — The maximum number of results to return in
//!   the response.
//! * `nextToken` (PaginationToken, len 1..2048, pattern ^\S*$) — If the total number of
//!   results is greater than the maxResults value provided in the request, use this token in
//!   a subsequent request to get the next set of results.
//! * `sortBy` (SortJobsBy, one of: CreationTime) — The field to sort the results by.
//! * `sortOrder` (SortOrder, one of: Ascending | Descending) — The sort order for the
//!   results.
//!
//! ## Output
//!
//! * `jobSummaries` (AdvancedPromptOptimizationJobSummaries) — A list of advanced prompt
//!   optimization job summaries.
//! * `nextToken` (PaginationToken, len 1..2048, pattern ^\S*$) — If the total number of
//!   results is greater than the maxResults value provided in the request, use this token in
//!   a subsequent request to get the next set of results.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListAdvancedPromptOptimizationJobsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListAdvancedPromptOptimizationJobsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#ListAdvancedPromptOptimizationJobs")]
#[derive(Debug)]
pub enum ListAdvancedPromptOptimizationJobsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_advanced_prompt_optimization_jobs::ListAdvancedPromptOptimizationJobsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListAdvancedPromptOptimizationJobsError = crate::scaffolded::Scaffolded<ListAdvancedPromptOptimizationJobsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListAdvancedPromptOptimizationJobsErrorModeled> for ListAdvancedPromptOptimizationJobsError {
    fn from(modeled: ListAdvancedPromptOptimizationJobsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListAdvancedPromptOptimizationJobs` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListAdvancedPromptOptimizationJobs<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListAdvancedPromptOptimizationJobs<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// The largest page this listing answers with, and the page size an absent `maxResults`
/// takes: `maxResults` is modelled `range 1..1000`, so 1000 is the whole span it admits.
const MAX_PAGE_SIZE: usize = 1000;

/// `SortOrder` — oldest first, which is the order an absent `sortOrder` takes.
const SORT_ASCENDING: &str = "Ascending";

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListAdvancedPromptOptimizationJobs<Eng>
{
    type Input = ListAdvancedPromptOptimizationJobsInput;
    type Output = ListAdvancedPromptOptimizationJobsOutput;
    type Error = ListAdvancedPromptOptimizationJobsError;

    const NAME: &'static str = "ListAdvancedPromptOptimizationJobs";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_ADVANCED_PROMPT_OPTIMIZATION_JOBS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_ADVANCED_PROMPT_OPTIMIZATION_JOBS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                ListAdvancedPromptOptimizationJobsErrorModeled::InternalServerException(
                    InternalServerException {
                        message: Some(
                            "advanced prompt optimization job state is not available on this \
                             engine"
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
        let region = crate::state::request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();

        let mut store = state.lock();
        // The status each job holds NOW is what a listing reports, so the transitions the
        // clock has already made due are materialised before the summaries are built — each
        // was owed at its due instant even if nobody had called.
        store.settle_advanced_prompt_optimization_jobs(now);

        let descending = input
            .sort_order
            .as_deref()
            .is_some_and(|order| order != SORT_ASCENDING);
        let mut rows: Vec<(String, AdvancedPromptOptimizationJobSummary)> = store
            .advanced_prompt_optimization_jobs
            .values()
            // The ARN carries the Region, so a job submitted in another Region is another
            // account-Region's resource and is not listed here.
            .filter(|record| record.region == region)
            .map(|record| {
                (
                    crate::state::listing_cursor(record.created_at, &record.arn),
                    crate::state::advanced_prompt_optimization_job_summary(record),
                )
            })
            .collect();
        // `sortBy` admits only `CreationTime`, which the cursor's leading half IS — the
        // instant the job was created; its trailing half breaks a tie by ARN, so the order is
        // total either way round.
        rows.sort_by(|(left, _), (right, _)| left.cmp(right));
        if descending {
            rows.reverse();
        }

        if let Some(token) = input.next_token.as_deref() {
            if !crate::state::cursor_belongs(token) {
                return Err(
                    ListAdvancedPromptOptimizationJobsErrorModeled::ValidationException(
                        ValidationException {
                            message: Some(
                                crate::state::invalid_pagination_token_message(Self::NAME)
                                    .to_string(),
                            ),
                        },
                    )
                    .into(),
                );
            }
            rows.retain(|(cursor, _)| {
                if descending {
                    cursor.as_str() <= token
                } else {
                    cursor.as_str() >= token
                }
            });
        }

        let page_size = input
            .max_results
            .and_then(|max| usize::try_from(max).ok())
            .unwrap_or(MAX_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        // The row the next page starts on IS the next page's cursor, so the pages partition
        // the listing with neither a gap nor a repeat.
        let next_token = rows.get(page_size).map(|(cursor, _)| cursor.clone());
        rows.truncate(page_size);

        Ok(ListAdvancedPromptOptimizationJobsOutput {
            job_summaries: Some(rows.into_iter().map(|(_, summary)| summary).collect()),
            next_token,
        })
    }
}
