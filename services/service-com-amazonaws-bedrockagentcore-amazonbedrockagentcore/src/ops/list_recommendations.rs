// SPDX-License-Identifier: CC0-1.0

//! @op ListRecommendations
//!
//! REPORTS the recommendation jobs this service holds: `GET /recommendations -> 200`.
//!
//! The jobs are the ones `StartRecommendation` persisted
//! ([`crate::state::RecommendationRecord`]), so this read computes its page from what was
//! stored and writes nothing:
//!
//! 1. The LIST is every job the recommendation plane holds, in the ONE total order that
//!    plane states ([`crate::state::RecommendationRecord::order_key`], newest first), so
//!    one state always pages the same way and following the token chain reports each held
//!    job exactly once.
//! 2. The FILTER, when a request carries one, keeps the jobs whose status at this instant is
//!    the one asked for — read off the clock like every other report of a job's status, so a
//!    filtered listing agrees with what a read of the same job says.
//! 3. The PAGE is at most `maxResults` summaries from the offset the `nextToken` resumes at,
//!    with a token of its own only while jobs remain after it, so a walk terminates on a
//!    page carrying none.
//!
//! ## Input
//!
//! * `maxResults` (Integer, range 1..100) — the most summaries one page carries.
//! * `nextToken` (NextToken) — where to resume; a token this operation did not issue is the
//!   modelled 400.
//! * `statusFilter` (RecommendationStatus) — report only the jobs of that status.
//!
//! ## Output
//!
//! * `recommendationSummaries` **required** — this page's summaries.
//! * `nextToken` — present only while jobs remain after this page.
//!
//! ## Errors
//!
//! * `ValidationException` (HTTP 400) — `nextToken` is not a token this listing issued.
//! * `InternalServerException` (HTTP 500) — the shared engine does not carry this service's
//!   state.
//! * `AccessDeniedException` (HTTP 403), `ThrottlingException` (HTTP 429).
//!
//! ---
//!
//! # Modeled contract for `ListRecommendations`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")
//! ```
//!
//! Lists all recommendations in the account, with optional filtering by status.
//!
//! ## Input
//!
//! * `maxResults` (Integer) — The maximum number of results to return in the response. If the
//!   total number of results is greater than this value, use the token returned in the
//!   response in the nextToken field when making another request to return the next batch of
//!   results.
//! * `nextToken` (NextToken, len 1..2048, pattern ^\S*$) — If the total number of results is
//!   greater than the maxResults value provided in the request, enter the token returned in
//!   the nextToken field in the response in this field to return the next batch of results.
//! * `statusFilter` (RecommendationStatus, one of: COMPLETED | DELETING | FAILED |
//!   IN_PROGRESS | PENDING) — Optional filter to return only recommendations with the
//!   specified status.
//!
//! ## Output
//!
//! * `nextToken` (NextToken, len 1..2048, pattern ^\S*$) — If the total number of results is
//!   greater than the maxResults value provided in the request, use this token when making
//!   another request in the nextToken field to return the next batch of results.
//! * `recommendationSummaries` (RecommendationSummaryList) **required** — The list of
//!   recommendation summaries.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The exception that occurs when you do not have
//!   sufficient permissions to perform an action. Verify that your IAM policy includes the
//!   necessary permissions for the operation you are trying to perform.
//! * `InternalServerException` (HTTP 500) — The exception that occurs when the service
//!   encounters an unexpected internal error. This is a temporary condition that will resolve
//!   itself with retries. We recommend implementing exponential backoff retry logic in your
//!   application.
//! * `ThrottlingException` (HTTP 429) — The exception that occurs when the request was denied
//!   due to request throttling. This happens when you exceed the allowed request rate for an
//!   operation. Reduce the frequency of requests or implement exponential backoff retry logic
//!   in your application.
//! * `ValidationException` (HTTP 400) — The exception that occurs when the input fails to
//!   satisfy the constraints specified by the service. Check the error message for details
//!   about which input parameter is invalid and correct your request.

#[allow(unused_imports)]
use super::types::*;

/// The list this operation's `nextToken` belongs to, so a token minted by another
/// paginated operation does not silently resume this one.
const PAGE_KIND: &str = "recommendations";

/// The page size a request that names no `maxResults` takes.
///
/// The model publishes no default for it, only the range it admits (`maxResults` range
/// 1..100, source: smithy_query query="operation" operation="ListRecommendations"), so a
/// caller that asks for no particular page size is served as much of the list as one page
/// can carry.
const DEFAULT_MAX_RESULTS: i32 = 100;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListRecommendationsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListRecommendationsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrockagentcore#ListRecommendations")]
#[derive(Debug)]
pub enum ListRecommendationsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_recommendations::ListRecommendationsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListRecommendationsError = crate::scaffolded::Scaffolded<ListRecommendationsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListRecommendationsErrorModeled> for ListRecommendationsError {
    fn from(modeled: ListRecommendationsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListRecommendations` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListRecommendations<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListRecommendations<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListRecommendations<Eng>
{
    type Input = ListRecommendationsInput;
    type Output = ListRecommendationsOutput;
    type Error = ListRecommendationsError;

    const NAME: &'static str = "ListRecommendations";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_RECOMMENDATIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_RECOMMENDATIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Request metadata is not read by this operation: every member it needs is bound
        // into `input` by the centralized request walk.
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListRecommendationsErrorModeled::InternalServerException(InternalServerException {
                message: Some("the shared engine does not carry this service's state".to_string()),
            })
        })?;

        let offset = match input.next_token.as_deref() {
            None => 0,
            Some(token) => crate::state::decode_next_token(PAGE_KIND, token).ok_or_else(|| {
                ListRecommendationsErrorModeled::ValidationException(ValidationException {
                    message: "nextToken is not a token this operation issued".to_string(),
                    reason: "CannotParse".to_string(),
                    field_list: None,
                })
            })?,
        };
        // `@range(1..100)` is refused at the boundary; the clamp keeps this arithmetic total
        // rather than restating that refusal.
        let max_results = input
            .max_results
            .unwrap_or(DEFAULT_MAX_RESULTS)
            .clamp(1, 100) as usize;
        // One reading of the clock for the whole page, so two summaries cannot report two
        // readings of the same transition — and so the filter below and the summaries it
        // keeps agree about where each job's lifecycle has got to.
        let now = ::std::time::SystemTime::now();

        let store = state.lock();
        let jobs: Vec<&crate::state::RecommendationRecord> = store
            .recommendations_newest_first()
            .into_iter()
            .filter(|job| {
                input
                    .status_filter
                    .as_deref()
                    .is_none_or(|wanted| job.status_as_of(now) == wanted)
            })
            .collect();
        // Rendered page-first: only the summaries of this page are built, however many jobs
        // the store holds.
        let (recommendation_summaries, next_token) =
            crate::state::paginate_with(&jobs, PAGE_KIND, offset, max_results, |job| {
                job.summary(now)
            });

        Ok(ListRecommendationsOutput {
            recommendation_summaries,
            next_token,
        })
    }
}
