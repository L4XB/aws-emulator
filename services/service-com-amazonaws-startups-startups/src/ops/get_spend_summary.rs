// SPDX-License-Identifier: CC0-1.0

//! @op GetSpendSummary
//! IMPLEMENTED: aggregates the account's stored cost ledger and credit grants
//! into the spend summary, as of the UTC date the clock reads.
//!
//! HAND-AUTHORED, not scaffolded: the op-stub generator declined this operation
//! because its input is the Smithy `Unit` shape (`src/ops/SKIPPED_STUBS.md`), so
//! until now it was modeled-but-unwired and the framework's
//! unroutable-operation path answered it. This is the ONLY file to touch for
//! this operation; its shapes live in
//! `super::types::get_spend_summary_types`.
//!
//! ## What it does
//!
//! Every number below is an aggregation of the ONE per-day, per-service cost
//! ledger and the credit grants in [`crate::state`], over a window of the UTC
//! civil calendar ending at the as-of date, so no two of them can disagree:
//! the four weekly entries' services add up into the thirty-day breakdown, the
//! thirty-day average is that window's total over its width, the forecast
//! projects the same average over the days left in this month and all of next,
//! and the credit balance is what was granted less what has been charged
//! against it. A read computes and writes nothing (`@readonly`), so two reads
//! of an unchanged store with the clock on the same day answer identically.
//!
//! One emulator serves one account (`engine::emulator_account_id`), which is
//! the account the summary is of; nothing has to be recorded for it first — an
//! account with no ledger has spent nothing, which is a summary of zeros rather
//! than an absent answer.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request.
//! Reach the store through [`crate::state::service_state`] and read it through
//! the guard it hands back; a request served without this service's store
//! answers the modelled `InternalServerException`.
//!
//! ---
//!
//! # Modeled contract for `GetSpendSummary`
//!
//! What AWS documents for this operation, from this service's Smithy model. For
//! the FULL text of any one item, ask the model rather than reading the raw
//! JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-startups-startups/smithy-model/com-amazonaws-startups-startups.json")
//! ```
//!
//! A startup-centric summary of the key spend metrics for your account.
//!
//! ## Input
//!
//! (no members — the input is `smithy.api#Unit`)
//!
//! ## Output
//!
//! * `currencyUnit` (CurrencyUnit, one of: USD) **required** — The unit that all
//!   currency values are expressed in.
//! * `asOfDate` (Iso8601Date, len 10..10, pattern `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`)
//!   **required** — "The UTC date all relative periods in this summary are
//!   calculated from. Month-relative values refer to the calendar month
//!   containing this date, while day-relative values cover the days before this
//!   date."
//! * `credits` (SpendSummaryCredits) **required** — "Either the summary of
//!   credits for your account or the error that prevented its generation":
//!   `result` carries `balance` **required** and `estimatedExhaustionDate`
//!   ("Projected exhaustion date based on current balance and forecasted
//!   costs").
//! * `cost` (SpendSummaryCost) **required** — `result` carries `monthToDate`,
//!   `lastMonth`, `lastThirtyDayAverage` ("Average daily amount for the last 30
//!   days"), `lastThirtyDayServiceBreakdown` (map, size 0..51) and
//!   `weeklyBreakdown` (list, size 4..4, each entry `start`, `end` and a
//!   `services` map of size 1..6), all **required**.
//! * `forecast` (SpendSummaryForecast) **required** — `result` carries
//!   `currentMonth` and `nextMonth`, both **required**.
//!
//! Each section is resolved independently, so a failure in one is reported in
//! place of its result — the union's `error` arm, a `SpendSummaryError` whose
//! `code` is one of ACCESS_DENIED | DATA_UNAVAILABLE | INTERNAL_ERROR |
//! THROTTLED — while the others still succeed, and the answer is still 200.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The calling identity has insufficient
//!   permission to perform this action.
//! * `InternalServerException` (HTTP 500, retryable) — An internal service error
//!   occurred.
//! * `ThrottlingException` (HTTP 429, throttling) — The request was throttled and
//!   should be retried.

#[allow(unused_imports)]
use super::types::*;

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::state::{
    format_amount, format_date, SectionOutage, SpendAccount, BREAKDOWN_WEEKS,
    ERROR_CODE_DATA_UNAVAILABLE, INSUFFICIENT_HISTORY_MESSAGE,
};

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetSpendSummaryError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-startups-startups.json");

// The operation's MODELED errors. This operation declares none of its own: the
// three below are the errors the SERVICE declares, which apply to every
// operation it binds, so they are widened in with `extra_errors`.
#[smithy_macros::operation_error(
    "com.amazonaws.startups#GetSpendSummary",
    extra_errors = [
        "AccessDeniedException",
        "InternalServerException",
        "ThrottlingException"
    ]
)]
#[derive(Debug)]
pub enum GetSpendSummaryErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_spend_summary::GetSpendSummaryError`).
pub type GetSpendSummaryError = crate::scaffolded::Scaffolded<GetSpendSummaryErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so the
/// handler writes `Err(SomeModeledError.into())` rather than naming the wrapper
/// variant.
impl From<GetSpendSummaryErrorModeled> for GetSpendSummaryError {
    fn from(modeled: GetSpendSummaryErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetSpendSummary` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so
/// this crate names no concrete engine type.
pub struct GetSpendSummary<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetSpendSummary<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine
    /// is a construction-time dependency, so engine access is guaranteed by the
    /// time any request runs. Called by the generated `EmulatedService::new`.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetSpendSummary<Eng>
{
    type Input = GetSpendSummaryInput;
    type Output = GetSpendSummaryOutput;
    type Error = GetSpendSummaryError;

    const NAME: &'static str = "GetSpendSummary";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_SPEND_SUMMARY_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_SPEND_SUMMARY_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The input is `Unit`, so the request carries nothing that could select
        // what is summarised: the answer is the account's own stored spend.
        let _ = (&input, ctx);
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(unavailable("the startups spend store is unavailable"));
        };

        let Some(as_of) = crate::state::today(SystemTime::now()) else {
            return Err(unavailable(
                "the clock reads an instant outside the UTC calendar",
            ));
        };

        let store = state.lock();
        // A read never records an account: one nothing has been recorded for
        // reports from the empty record, which has spent nothing and holds no
        // credits.
        let empty = SpendAccount::default();
        let account = store
            .account(::engine::emulator_account_id())
            .unwrap_or(&empty);

        Ok(GetSpendSummaryOutput {
            currency_unit: account.currency_unit.clone(),
            as_of_date: format_date(as_of),
            credits: credits_section(account, as_of),
            cost: cost_section(account, as_of),
            forecast: forecast_section(account, as_of),
        })
    }
}

/// The `credits` section: the stored grants' balance, or the recorded outage
/// that prevented its generation.
fn credits_section(account: &SpendAccount, as_of: ::chrono::NaiveDate) -> SpendSummaryCredits {
    if let Some(outage) = &account.section_availability.credits {
        return SpendSummaryCredits::Error(section_error(outage));
    }
    SpendSummaryCredits::Result(SpendSummaryCreditsResult {
        balance: format_amount(&account.credit_balance(as_of)),
        estimated_exhaustion_date: account
            .estimated_exhaustion_date(as_of)
            .map(format_date),
    })
}

/// The `cost` section: the ledger aggregated over this month, last month, the
/// last thirty days and the last four weeks — or the recorded outage that
/// prevented its generation.
fn cost_section(account: &SpendAccount, as_of: ::chrono::NaiveDate) -> SpendSummaryCost {
    if let Some(outage) = &account.section_availability.cost {
        return SpendSummaryCost::Error(section_error(outage));
    }
    let weeks = account.weekly_breakdown(as_of);
    if usize::try_from(BREAKDOWN_WEEKS).is_ok_and(|due| weeks.len() != due) {
        // The four weeks `weeklyBreakdown` is `@length(4, 4)` of could not be
        // cut from the calendar, which only an as-of date at its very start
        // leaves too little room for. A section that cannot be expressed reports
        // its error arm rather than a result the model does not admit.
        return SpendSummaryCost::Error(section_error(&SectionOutage::new(
            ERROR_CODE_DATA_UNAVAILABLE,
        )));
    }
    SpendSummaryCost::Result(SpendSummaryCostResult {
        month_to_date: format_amount(&account.month_to_date(as_of)),
        last_month: format_amount(&account.last_month(as_of)),
        last_thirty_day_average: format_amount(&account.last_thirty_day_average(as_of)),
        last_thirty_day_service_breakdown: reported_services(
            &account.last_thirty_day_service_breakdown(as_of),
        ),
        weekly_breakdown: weeks
            .iter()
            .map(|week| SpendSummaryCostBreakdownEntry {
                start: format_date(week.start),
                end: format_date(week.end),
                services: reported_services(&week.services),
            })
            .collect(),
    })
}

/// The `forecast` section: this month's and next month's spend projected at the
/// ledger's own daily run rate.
///
/// A ledger with no cost in the window that rate is averaged over has no
/// history to project from, which is the `DATA_UNAVAILABLE` that failure is
/// reported as — the forecast is the one section whose data can be missing
/// without anything being recorded as unavailable.
fn forecast_section(account: &SpendAccount, as_of: ::chrono::NaiveDate) -> SpendSummaryForecast {
    if let Some(outage) = &account.section_availability.forecast {
        return SpendSummaryForecast::Error(section_error(outage));
    }
    if !account.has_run_rate_history(as_of) {
        return SpendSummaryForecast::Error(section_error(&SectionOutage::with_message(
            ERROR_CODE_DATA_UNAVAILABLE,
            INSUFFICIENT_HISTORY_MESSAGE,
        )));
    }
    SpendSummaryForecast::Result(SpendSummaryForecastResult {
        current_month: format_amount(&account.forecast_current_month(as_of)),
        next_month: format_amount(&account.forecast_next_month(as_of)),
    })
}

/// A recorded section outage as the `SpendSummaryError` its union's `error` arm
/// carries.
fn section_error(outage: &SectionOutage) -> SpendSummaryError {
    SpendSummaryError {
        code: outage.code.clone(),
        message: outage.message.clone(),
    }
}

/// A per-service aggregation as the modelled `SpendSummaryCostBreakdownServices`
/// map: each amount as a `CurrencyAmount`, in one order.
fn reported_services(
    services: &BTreeMap<String, ::bigdecimal::BigDecimal>,
) -> BTreeMap<String, String> {
    services
        .iter()
        .map(|(service, amount)| (service.clone(), format_amount(amount)))
        .collect()
}

/// The modelled server error for a summary this emulator cannot read its own
/// state for.
fn unavailable(message: &str) -> GetSpendSummaryError {
    GetSpendSummaryErrorModeled::InternalServerException(InternalServerException {
        message: message.to_string(),
        retry_after_seconds: None,
    })
    .into()
}
