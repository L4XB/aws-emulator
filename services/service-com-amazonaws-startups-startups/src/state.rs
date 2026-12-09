// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-startups-startups service.
//!
//! One store per emulator, keyed per account, holding the THREE facts a spend
//! summary is drawn from:
//!
//! * `daily_costs` — the one per-day, per-service cost ledger. Every cost and
//!   forecast number `GetSpendSummary` reports (`monthToDate`, `lastMonth`,
//!   `lastThirtyDayAverage`, `lastThirtyDayServiceBreakdown`, the four
//!   `weeklyBreakdown` entries, `currentMonth`, `nextMonth`) is an aggregation
//!   of THIS ledger over a window of the UTC civil calendar, so no two of them
//!   can disagree.
//! * `credit_grants` — the credits granted to the account, which the costs
//!   charged since the earliest active grant are drawn down from.
//! * `section_availability` — the per-section outages that make one section of
//!   a summary report the union's `error` arm while the others still report
//!   their `result`.
//!
//! Every derivation here is a pure function of the stored facts and the date
//! the summary is "as of", so a read computes and writes nothing: the
//! operation is `@readonly`, and two reads of an unchanged store answer
//! identically.
//!
//! The windows follow what `GetSpendSummaryOutput$asOfDate` documents —
//! "Month-relative values refer to the calendar month containing this date,
//! while day-relative values cover the days before this date" — so a
//! month-relative window ends ON the as-of date and a day-relative one ends the
//! day BEFORE it.

use std::collections::{BTreeMap, HashMap};
use std::time::SystemTime;

use ::bigdecimal::{BigDecimal, RoundingMode, Zero};
use ::chrono::{Datelike, Days, Months, NaiveDate};

/// `CurrencyUnit`'s only member: "United States dollar".
pub const CURRENCY_UNIT_USD: &str = "USD";

/// `SpendSummaryErrorCode#ACCESS_DENIED` — "The caller does not have sufficient
/// permission".
pub const ERROR_CODE_ACCESS_DENIED: &str = "ACCESS_DENIED";

/// `SpendSummaryErrorCode#DATA_UNAVAILABLE` — "The account's data is not
/// available at this time, opt-in may be required".
pub const ERROR_CODE_DATA_UNAVAILABLE: &str = "DATA_UNAVAILABLE";

/// `SpendSummaryErrorCode#INTERNAL_ERROR` — "An unexpected issue occurred".
pub const ERROR_CODE_INTERNAL_ERROR: &str = "INTERNAL_ERROR";

/// `SpendSummaryErrorCode#THROTTLED` — "The call was throttled by another
/// service".
pub const ERROR_CODE_THROTTLED: &str = "THROTTLED";

/// The name the tail of a capped per-service breakdown is reported under.
///
/// `SpendSummaryServiceName` documents itself as "The human-readable name of
/// the service, or \"Others\"", so the services a breakdown cannot name
/// individually are added up under this one rather than dropped — which keeps
/// each breakdown's entries adding up to the window's own total.
pub const OTHERS_SERVICE_NAME: &str = "Others";

/// The width of the day-relative window `lastThirtyDayAverage` ("Average daily
/// amount for the last 30 days") and `lastThirtyDayServiceBreakdown`
/// ("Breakdown of the last 30 days of cost by service") cover.
pub const LAST_THIRTY_DAYS: u64 = 30;

/// How many entries `weeklyBreakdown` carries — `@length(min: 4, max: 4)` on
/// `SpendSummaryCostResult$weeklyBreakdown`, "Breakdown of the last 4 weeks of
/// cost".
pub const BREAKDOWN_WEEKS: u64 = 4;

/// The days one breakdown week covers.
pub const DAYS_PER_WEEK: u64 = 7;

/// The most entries `lastThirtyDayServiceBreakdown` may carry —
/// `@length(min: 0, max: 51)`.
pub const THIRTY_DAY_BREAKDOWN_MAX_ENTRIES: usize = 51;

/// The most entries one `weeklyBreakdown` entry's `services` map may carry —
/// `@length(min: 1, max: 6)` on `SpendSummaryCostBreakdownEntry$services`.
pub const WEEKLY_BREAKDOWN_MAX_ENTRIES: usize = 6;

/// The fraction digits a reported amount is rounded to before its trailing
/// zeros are trimmed.
///
/// `CurrencyAmount` is a decimal string whose "precision of the value is
/// dependent on the associated currency unit" and whose pattern
/// (`^[0-9]+(\.[0-9]+)?$`) puts no limit on the fraction digits, so an average
/// or a projection — the only derivations that do not divide exactly — is
/// reported to this many places rather than rounded to the currency's minor
/// unit.
pub const AMOUNT_FRACTION_DIGITS: i64 = 8;

/// Why a forecast cannot be generated for an account whose ledger holds no cost
/// in the window the run rate is averaged over.
///
/// The sentence AWS states for that failure, carried by the `error` arm of
/// `SpendSummaryForecast` with code `DATA_UNAVAILABLE`.
pub const INSUFFICIENT_HISTORY_MESSAGE: &str =
    "Insufficient amount of historical data to generate forecast.";

/// Per-service state for com-amazonaws-startups-startups. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsStartupsStartupsState {
    /// The spend record of each account the emulator holds one for, keyed by
    /// account id. A read never adds one: an account nothing has been recorded
    /// for reports from [`SpendAccount::default`].
    pub accounts: HashMap<String, SpendAccount>,
}

impl ComAmazonawsStartupsStartupsState {
    /// The spend record of `account_id`, or `None` when nothing has been
    /// recorded for it.
    #[must_use]
    pub fn account(&self, account_id: &str) -> Option<&SpendAccount> {
        self.accounts.get(account_id)
    }

    /// The spend record of `account_id`, created empty if the store holds none.
    ///
    /// The one WRITE seam of this store: the ledger, the grants and the section
    /// outages are all recorded through it. `GetSpendSummary` is `@readonly`
    /// and never calls it.
    pub fn account_mut(&mut self, account_id: &str) -> &mut SpendAccount {
        self.accounts.entry(account_id.to_string()).or_default()
    }
}

/// One account's spend facts.
#[derive(Debug, Clone)]
pub struct SpendAccount {
    /// The unit every amount of this account is expressed in — `CurrencyUnit`,
    /// whose only member is [`CURRENCY_UNIT_USD`].
    pub currency_unit: String,
    /// The ONE ledger: the cost one service incurred on one UTC day. Every cost
    /// and forecast number reported is an aggregation of this map.
    pub daily_costs: BTreeMap<(NaiveDate, String), BigDecimal>,
    /// The credits granted to this account, in the order they were granted.
    pub credit_grants: Vec<CreditGrant>,
    /// How the daily run rate the forecast and the credit exhaustion date are
    /// projected at is derived from the ledger.
    pub forecast_model: ForecastModel,
    /// The sections whose data is unavailable, which report the union's `error`
    /// arm in place of their `result`.
    pub section_availability: SectionAvailability,
}

impl Default for SpendAccount {
    fn default() -> Self {
        Self {
            currency_unit: CURRENCY_UNIT_USD.to_string(),
            daily_costs: BTreeMap::new(),
            credit_grants: Vec::new(),
            forecast_model: ForecastModel::default(),
            section_availability: SectionAvailability::default(),
        }
    }
}

/// One grant of credits: how much, when it was granted, and when it expires.
#[derive(Debug, Clone)]
pub struct CreditGrant {
    /// The amount granted.
    pub amount: BigDecimal,
    /// The day the grant takes effect. Costs incurred on this day and after are
    /// charged against it.
    pub granted_on: NaiveDate,
    /// The day the grant stops counting towards the balance, exclusive; `None`
    /// for a grant that does not expire.
    pub expires_on: Option<NaiveDate>,
}

/// How the daily run rate is derived from the ledger.
///
/// The rate is never stored: it is the average daily cost over the trailing
/// `run_rate_window_days` days, so changing the ledger changes the forecast and
/// the projected credit exhaustion date with it.
#[derive(Debug, Clone)]
pub struct ForecastModel {
    /// The width of the trailing window the daily run rate is averaged over.
    pub run_rate_window_days: u64,
}

impl Default for ForecastModel {
    fn default() -> Self {
        // The same window `lastThirtyDayAverage` is the average of, so the rate
        // the forecast projects at is the daily average the same answer
        // reports.
        Self {
            run_rate_window_days: LAST_THIRTY_DAYS,
        }
    }
}

/// Which of a summary's three sections cannot be generated.
#[derive(Debug, Clone, Default)]
pub struct SectionAvailability {
    /// The outage of the `credits` section, if any.
    pub credits: Option<SectionOutage>,
    /// The outage of the `cost` section, if any.
    pub cost: Option<SectionOutage>,
    /// The outage of the `forecast` section, if any.
    pub forecast: Option<SectionOutage>,
}

/// Why one section of a summary cannot be generated: the `SpendSummaryError`
/// its union's `error` arm carries.
#[derive(Debug, Clone)]
pub struct SectionOutage {
    /// A `SpendSummaryErrorCode` member.
    pub code: String,
    /// The human-readable explanation, 1..=4096 characters
    /// (`SpendSummaryErrorMessage`).
    pub message: String,
}

impl SectionOutage {
    /// An outage with `code` and the explanation that code's own documentation
    /// states, so a section marked unavailable carries a message a caller can
    /// act on without one having to be supplied.
    #[must_use]
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_string(),
            message: default_outage_message(code).to_string(),
        }
    }

    /// An outage with `code` and a stated explanation — the service another
    /// call failed in words it, so it is recorded rather than re-derived.
    #[must_use]
    pub fn with_message(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

/// The explanation [`SectionOutage::new`] states for `code`: what the
/// `SpendSummaryErrorCode` member itself documents.
#[must_use]
pub fn default_outage_message(code: &str) -> &'static str {
    match code {
        ERROR_CODE_ACCESS_DENIED => "The caller does not have sufficient permission.",
        ERROR_CODE_THROTTLED => "The call was throttled by another service.",
        ERROR_CODE_INTERNAL_ERROR => "An unexpected issue occurred.",
        // `DATA_UNAVAILABLE` and any member added to the enum later: the
        // account's data could not be read for this section.
        _ => "The account's data is not available at this time, opt-in may be required.",
    }
}

/// One `weeklyBreakdown` entry: the week it covers and what each service cost
/// in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekCost {
    /// `SpendSummaryCostBreakdownEntry$start` — "The first day this entry
    /// represents, inclusive".
    pub start: NaiveDate,
    /// `SpendSummaryCostBreakdownEntry$end` — "The last day this entry
    /// represents, inclusive".
    pub end: NaiveDate,
    /// `SpendSummaryCostBreakdownEntry$services` — the per-service
    /// contribution, which always carries [`OTHERS_SERVICE_NAME`] so the entry
    /// has at least the one the `@length(1..6)` bound requires and its entries
    /// add up to the week's own total.
    pub services: BTreeMap<String, BigDecimal>,
}

impl SpendAccount {
    /// Record `amount` of cost incurred by `service` on `day`, adding to
    /// whatever that day and service already hold.
    ///
    /// Answers `false` and records nothing for a negative amount: the ledger
    /// holds costs incurred, and `CurrencyAmount`'s pattern
    /// (`^[0-9]+(\.[0-9]+)?$`) admits no sign, so no aggregation of it could be
    /// reported.
    pub fn record_cost(&mut self, day: NaiveDate, service: &str, amount: BigDecimal) -> bool {
        if amount < BigDecimal::zero() || service.is_empty() {
            return false;
        }
        let key = (day, service.to_string());
        *self.daily_costs.entry(key).or_default() += &amount;
        true
    }

    /// Record a grant of credits.
    ///
    /// Answers `false` and records nothing for a negative amount, for the same
    /// reason [`SpendAccount::record_cost`] does.
    pub fn grant_credit(&mut self, grant: CreditGrant) -> bool {
        if grant.amount < BigDecimal::zero() {
            return false;
        }
        self.credit_grants.push(grant);
        true
    }

    /// The total cost on the days `start..=end`, over every service.
    #[must_use]
    pub fn total_between(&self, start: NaiveDate, end: NaiveDate) -> BigDecimal {
        self.daily_costs
            .iter()
            .filter(|((day, _), _)| *day >= start && *day <= end)
            .fold(BigDecimal::zero(), |sum, (_, amount)| sum + amount)
    }

    /// What each service cost on the days `start..=end`, by service name.
    #[must_use]
    pub fn service_totals(&self, start: NaiveDate, end: NaiveDate) -> BTreeMap<String, BigDecimal> {
        let mut totals: BTreeMap<String, BigDecimal> = BTreeMap::new();
        for ((day, service), amount) in &self.daily_costs {
            if *day < start || *day > end {
                continue;
            }
            let running = totals.entry(service.clone()).or_default();
            *running += amount;
        }
        totals
    }

    /// Whether the ledger holds any cost in the window the run rate is averaged
    /// over — the history a forecast needs.
    #[must_use]
    pub fn has_run_rate_history(&self, as_of: NaiveDate) -> bool {
        let Some((start, end)) = trailing_days(as_of, self.forecast_model.run_rate_window_days)
        else {
            return false;
        };
        self.daily_costs
            .keys()
            .any(|(day, _)| *day >= start && *day <= end)
    }

    /// `monthToDate` — "The total amount spent so far this month": the cost of
    /// the calendar month containing `as_of`, up to and including `as_of`.
    #[must_use]
    pub fn month_to_date(&self, as_of: NaiveDate) -> BigDecimal {
        self.total_between(month_start(as_of), as_of)
    }

    /// `lastMonth` — "The total amount spent last month": the cost of the whole
    /// calendar month before the one containing `as_of`.
    #[must_use]
    pub fn last_month(&self, as_of: NaiveDate) -> BigDecimal {
        match previous_month(as_of) {
            Some((start, end)) => self.total_between(start, end),
            None => BigDecimal::zero(),
        }
    }

    /// The total cost of the [`LAST_THIRTY_DAYS`] days before `as_of`.
    #[must_use]
    pub fn last_thirty_day_total(&self, as_of: NaiveDate) -> BigDecimal {
        match trailing_days(as_of, LAST_THIRTY_DAYS) {
            Some((start, end)) => self.total_between(start, end),
            None => BigDecimal::zero(),
        }
    }

    /// `lastThirtyDayAverage` — "Average daily amount for the last 30 days":
    /// that window's total divided by its width.
    #[must_use]
    pub fn last_thirty_day_average(&self, as_of: NaiveDate) -> BigDecimal {
        average_per_day(&self.last_thirty_day_total(as_of), LAST_THIRTY_DAYS)
    }

    /// `lastThirtyDayServiceBreakdown` — "Breakdown of the last 30 days of cost
    /// by service".
    ///
    /// Every service that incurred cost in the window, capped at
    /// [`THIRTY_DAY_BREAKDOWN_MAX_ENTRIES`]: the largest are named
    /// individually and the rest add up under [`OTHERS_SERVICE_NAME`], so the
    /// entries still add up to the window's total.
    #[must_use]
    pub fn last_thirty_day_service_breakdown(&self, as_of: NaiveDate) -> BTreeMap<String, BigDecimal> {
        let Some((start, end)) = trailing_days(as_of, LAST_THIRTY_DAYS) else {
            return BTreeMap::new();
        };
        let totals = self.service_totals(start, end);
        if totals.len() <= THIRTY_DAY_BREAKDOWN_MAX_ENTRIES {
            return totals;
        }
        // One entry of the cap is spent on the tail bucket.
        let named = largest_services(&totals, THIRTY_DAY_BREAKDOWN_MAX_ENTRIES - 1);
        bucket_tail(&totals, &named)
    }

    /// `weeklyBreakdown` — "Breakdown of the last 4 weeks of cost": the
    /// [`BREAKDOWN_WEEKS`] whole weeks ending the day before `as_of`, oldest
    /// first.
    ///
    /// The services named individually are the largest over the whole four-week
    /// window, so one service occupies the same key in every entry and a
    /// service's four entries add up to its total over those weeks; each
    /// entry's remaining cost is reported under [`OTHERS_SERVICE_NAME`], which
    /// is always present (zero when there is no remainder), so an entry carries
    /// between 1 and [`WEEKLY_BREAKDOWN_MAX_ENTRIES`] services whatever the
    /// ledger holds.
    #[must_use]
    pub fn weekly_breakdown(&self, as_of: NaiveDate) -> Vec<WeekCost> {
        let named = match trailing_days(as_of, BREAKDOWN_WEEKS * DAYS_PER_WEEK) {
            Some((start, end)) => {
                largest_services(&self.service_totals(start, end), WEEKLY_BREAKDOWN_MAX_ENTRIES - 1)
            }
            None => Vec::new(),
        };
        (0..BREAKDOWN_WEEKS)
            .filter_map(|week| {
                let (start, end) = breakdown_week(as_of, week)?;
                let mut services = bucket_tail(&self.service_totals(start, end), &named);
                for service in &named {
                    // A service the four-week window names but this week has no
                    // cost for still carries its key, so every entry reports the
                    // same services.
                    services.entry(service.clone()).or_default();
                }
                services
                    .entry(OTHERS_SERVICE_NAME.to_string())
                    .or_default();
                Some(WeekCost {
                    start,
                    end,
                    services,
                })
            })
            .collect()
    }

    /// The daily run rate the forecast projects at: the average daily cost over
    /// the trailing [`ForecastModel::run_rate_window_days`] days.
    #[must_use]
    pub fn daily_run_rate(&self, as_of: NaiveDate) -> BigDecimal {
        let window = self.forecast_model.run_rate_window_days;
        let total = match trailing_days(as_of, window) {
            Some((start, end)) => self.total_between(start, end),
            None => BigDecimal::zero(),
        };
        average_per_day(&total, window)
    }

    /// `currentMonth` — "The total amount expected to be spent through the end
    /// of the current month": what the month has cost so far plus the run rate
    /// for each of its remaining days.
    #[must_use]
    pub fn forecast_current_month(&self, as_of: NaiveDate) -> BigDecimal {
        // Saturating, so no date can make the day count wrap: the as-of day is
        // never past the end of its own month, and a month whose width could
        // not be read answers zero.
        let remaining = u64::from(days_in_month(as_of)).saturating_sub(u64::from(as_of.day()));
        self.month_to_date(as_of) + days_at_rate(&self.daily_run_rate(as_of), remaining)
    }

    /// `nextMonth` — "The total amount expected to be spent next month": the
    /// run rate for each day of the month after the one containing `as_of`.
    #[must_use]
    pub fn forecast_next_month(&self, as_of: NaiveDate) -> BigDecimal {
        let days = next_month_start(as_of).map_or(0, |start| u64::from(days_in_month(start)));
        days_at_rate(&self.daily_run_rate(as_of), days)
    }

    /// `balance` — "Total credit balance": what the active grants granted, less
    /// the costs already charged against them.
    ///
    /// A grant is active once `granted_on` has arrived and until `expires_on`
    /// does. Costs are charged against the credits from the earliest active
    /// grant's day through `as_of`, and the balance never falls below zero —
    /// credits that have run out leave a balance of nothing, not a debt.
    #[must_use]
    pub fn credit_balance(&self, as_of: NaiveDate) -> BigDecimal {
        let active = || {
            self.credit_grants.iter().filter(move |grant| {
                grant.granted_on <= as_of && grant.expires_on.is_none_or(|expiry| expiry > as_of)
            })
        };
        let granted = active().fold(BigDecimal::zero(), |sum, grant| sum + &grant.amount);
        if granted.is_zero() {
            return granted;
        }
        let Some(charged_from) = active().map(|grant| grant.granted_on).min() else {
            return granted;
        };
        let charged = self.total_between(charged_from, as_of);
        if charged >= granted {
            BigDecimal::zero()
        } else {
            granted - charged
        }
    }

    /// `estimatedExhaustionDate` — "Projected exhaustion date based on current
    /// balance and forecasted costs": the day the balance runs out if the
    /// account keeps spending at its run rate.
    ///
    /// Absent when there is no balance left to project, and when the run rate
    /// is zero — nothing is being spent, so the balance is exhausted on no day
    /// at all.
    #[must_use]
    pub fn estimated_exhaustion_date(&self, as_of: NaiveDate) -> Option<NaiveDate> {
        let balance = self.credit_balance(as_of);
        let rate = self.daily_run_rate(as_of);
        if balance.is_zero() || rate.is_zero() {
            return None;
        }
        // The last day the balance still covers is the one it runs out on, so
        // the days it lasts round UP.
        let days = (balance / rate)
            .with_scale_round(0, RoundingMode::Ceiling)
            .to_plain_string()
            .parse::<u64>()
            .ok()?;
        as_of.checked_add_days(Days::new(days))
    }
}

/// The amount per day of `total` spread over `days`, rounded to
/// [`AMOUNT_FRACTION_DIGITS`] places.
#[must_use]
pub fn average_per_day(total: &BigDecimal, days: u64) -> BigDecimal {
    if days == 0 {
        return BigDecimal::zero();
    }
    (total / BigDecimal::from(days)).with_scale_round(AMOUNT_FRACTION_DIGITS, RoundingMode::HalfUp)
}

/// `days` days of spending at `rate`.
#[must_use]
pub fn days_at_rate(rate: &BigDecimal, days: u64) -> BigDecimal {
    rate * BigDecimal::from(days)
}

/// The `limit` largest services of `totals`, by amount and then by name so the
/// choice is deterministic.
///
/// [`OTHERS_SERVICE_NAME`] is never named individually: it is the key the tail
/// bucket is reported under, so a ledger entry recorded under that name belongs
/// to the bucket rather than competing with it.
#[must_use]
pub fn largest_services(totals: &BTreeMap<String, BigDecimal>, limit: usize) -> Vec<String> {
    let mut ranked: Vec<(&String, &BigDecimal)> = totals
        .iter()
        .filter(|(service, _)| service.as_str() != OTHERS_SERVICE_NAME)
        .collect();
    ranked.sort_by(|(left_name, left), (right_name, right)| {
        right.cmp(left).then_with(|| left_name.cmp(right_name))
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(service, _)| service.clone())
        .collect()
}

/// `totals` with every service outside `named` added up under
/// [`OTHERS_SERVICE_NAME`].
///
/// The bucket is only added when something falls into it, so a breakdown that
/// names every service of its window carries no tail entry.
#[must_use]
pub fn bucket_tail(
    totals: &BTreeMap<String, BigDecimal>,
    named: &[String],
) -> BTreeMap<String, BigDecimal> {
    let mut bucketed: BTreeMap<String, BigDecimal> = BTreeMap::new();
    for (service, amount) in totals {
        let key = if named.iter().any(|kept| kept == service) {
            service.clone()
        } else {
            OTHERS_SERVICE_NAME.to_string()
        };
        let running = bucketed.entry(key).or_default();
        *running += amount;
    }
    bucketed
}

/// The UTC civil date `at` falls on — the date a summary read at that instant
/// is "as of".
///
/// `None` for an instant the UTC civil calendar does not cover, which no
/// instant a host clock reads is.
#[must_use]
pub fn today(at: SystemTime) -> Option<NaiveDate> {
    let since_epoch = at.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let seconds = i64::try_from(since_epoch.as_secs()).ok()?;
    Some(::chrono::DateTime::from_timestamp(seconds, 0)?.date_naive())
}

/// A date as the modelled `Iso8601Date`: "A date value formatted `yyyy-MM-dd`",
/// `@length(10, 10)`, `^[0-9]{4}-[0-9]{2}-[0-9]{2}$`.
#[must_use]
pub fn format_date(date: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// An amount as the modelled `CurrencyAmount`: a decimal string matching
/// `^[0-9]+(\.[0-9]+)?$`.
///
/// Rounded to [`AMOUNT_FRACTION_DIGITS`] places with its trailing zeros
/// trimmed, so a whole amount reports as `100` and nothing at all as `0`. Every
/// amount reaching here is a sum of non-negative ledger entries or a balance
/// floored at zero, which is what the pattern's missing sign requires.
///
/// Written out in full rather than through `Display`, which states a value far
/// from one in exponent notation (`1E-8`) that the pattern does not admit.
#[must_use]
pub fn format_amount(amount: &BigDecimal) -> String {
    let rendered = amount
        .with_scale_round(AMOUNT_FRACTION_DIGITS, RoundingMode::HalfUp)
        .to_plain_string();
    let trimmed = match rendered.split_once('.') {
        Some((whole, fraction)) => {
            let fraction = fraction.trim_end_matches('0');
            if fraction.is_empty() {
                whole.to_string()
            } else {
                format!("{whole}.{fraction}")
            }
        }
        None => rendered,
    };
    // A rounded negative zero is the one signed value a non-negative amount can
    // render as, and the pattern admits no sign.
    if trimmed.starts_with('-') {
        return "0".to_string();
    }
    trimmed
}

/// The first day of the calendar month containing `date`.
#[must_use]
pub fn month_start(date: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap_or(date)
}

/// The first day of the calendar month after the one containing `date`.
#[must_use]
pub fn next_month_start(date: NaiveDate) -> Option<NaiveDate> {
    month_start(date).checked_add_months(Months::new(1))
}

/// The inclusive first and last day of the calendar month before the one
/// containing `date`.
#[must_use]
pub fn previous_month(date: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    let start_of_this_month = month_start(date);
    let start = start_of_this_month.checked_sub_months(Months::new(1))?;
    let end = start_of_this_month.checked_sub_days(Days::new(1))?;
    Some((start, end))
}

/// How many days the calendar month containing `date` has — the calendar's own
/// width, never a fixed number.
#[must_use]
pub fn days_in_month(date: NaiveDate) -> u32 {
    let start = month_start(date);
    next_month_start(date)
        .map(|next| u32::try_from(next.signed_duration_since(start).num_days()).unwrap_or(0))
        .unwrap_or(0)
}

/// The inclusive first and last day of the `days` days BEFORE `as_of`.
///
/// `asOfDate` documents that "day-relative values cover the days before this
/// date", so the window ends the day before `as_of` and the as-of day itself —
/// still accruing cost — is outside it.
#[must_use]
pub fn trailing_days(as_of: NaiveDate, days: u64) -> Option<(NaiveDate, NaiveDate)> {
    if days == 0 {
        return None;
    }
    let end = as_of.checked_sub_days(Days::new(1))?;
    let start = as_of.checked_sub_days(Days::new(days))?;
    Some((start, end))
}

/// The inclusive first and last day of breakdown week `week`, counted from the
/// oldest (`0`) of the [`BREAKDOWN_WEEKS`] weeks that tile the days before
/// `as_of`.
#[must_use]
pub fn breakdown_week(as_of: NaiveDate, week: u64) -> Option<(NaiveDate, NaiveDate)> {
    let (window_start, _) = trailing_days(as_of, BREAKDOWN_WEEKS * DAYS_PER_WEEK)?;
    let start = window_start.checked_add_days(Days::new(week.checked_mul(DAYS_PER_WEEK)?))?;
    let end = start.checked_add_days(Days::new(DAYS_PER_WEEK - 1))?;
    Some((start, end))
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsStartupsStartupsState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsStartupsStartupsState>)
}

#[cfg(test)]
mod tests;
