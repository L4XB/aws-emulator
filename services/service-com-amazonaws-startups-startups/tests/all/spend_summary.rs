// SPDX-License-Identifier: CC0-1.0

//! `GetSpendSummary` end to end over the `rpcv2Cbor` wire.
//!
//! Every case drives a real request through the router, so what is asserted is
//! the wire behaviour a `startups` SDK client sees. The rule under test: the
//! summary is an aggregation of the account's ONE stored per-day, per-service
//! cost ledger and its credit grants over windows of the UTC civil calendar
//! ending at the as-of date, so each number is the sum of the seeded days the
//! window covers — and nothing is canned, echoed or random.
//!
//! The expectations are computed from the seeded rows and the as-of date the
//! answer reports, with the calendar crate directly rather than through the
//! code under test, so a case fails if the emulator's own arithmetic drifts.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::ShapeSerializer;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use bigdecimal::BigDecimal;
use chrono::{Datelike, Days, Months, NaiveDate};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_startups_startups as startups;
use startups::ops::types::{
    GetSpendSummaryInput, GetSpendSummaryOutput, SpendSummaryCost, SpendSummaryCostResult,
    SpendSummaryCredits, SpendSummaryCreditsResult, SpendSummaryError, SpendSummaryForecast,
    SpendSummaryForecastResult, GET_SPEND_SUMMARY_INPUT_SCHEMA,
};
use startups::state::{
    ComAmazonawsStartupsStartupsState, CreditGrant, SectionOutage, SpendAccount,
};

/// The region every call below is signed for.
const REGION: &str = "us-west-2";

/// The first path segment of this service's rpcv2Cbor surface, built from the
/// service shape's LOCAL name (`smithy_query(query="service_info")` reports
/// `Startups`).
const RPC_SERVICE: &str = "Startups";

/// The one operation this service binds.
const OPERATION: &str = "GetSpendSummary";

/// What each seeded day costs, per service, in cents.
///
/// Two services, so a breakdown has more than one entry, and a daily total that
/// divides evenly by the 30-day window's width so the average is exact.
const SEEDED_SERVICES: [(&str, i64); 2] = [
    ("Amazon Elastic Compute Cloud - Compute", 200),
    ("Amazon Simple Storage Service", 50),
];

/// What all the seeded services together cost on one seeded day, in cents.
const SEEDED_DAY_CENTS: i64 = 250;

/// How many days of ledger a seeded account holds, ending on the day it is
/// seeded: wide enough to cover every window a summary reports (the calendar
/// month before the as-of date can start 62 days before it).
const SEEDED_DAYS: i64 = 70;

/// The credits a seeded account is granted, in cents.
const SEEDED_GRANT_CENTS: i64 = 50_000;

/// How many days before the seed anchor the credits were granted.
const GRANT_DAYS_AGO: u64 = 10;

/// `SpendSummaryErrorCode#DATA_UNAVAILABLE`.
const DATA_UNAVAILABLE: &str = "DATA_UNAVAILABLE";

/// The bounds `SpendSummaryErrorMessage` puts on a section error's message.
const MESSAGE_LENGTH: std::ops::RangeInclusive<usize> = 1..=4096;

/// The bounds `SpendSummaryCostBreakdownEntry$services` puts on one weekly
/// entry's per-service map.
const WEEK_SERVICES_LENGTH: std::ops::RangeInclusive<usize> = 1..=6;

/// One emulator: one shared engine behind the router every call below goes
/// through, which is also the store a case seeds.
struct Wire {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Wire {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(startups::EmulatedService::new(Arc::clone(&engine)));
        Self { engine, router }
    }

    /// Change the account's stored spend record — the one write seam, which no
    /// request can reach.
    fn with_account(&self, change: impl FnOnce(&mut SpendAccount)) {
        let state = self.engine.state::<ComAmazonawsStartupsStartupsState>();
        let mut store = state.lock();
        change(store.account_mut(engine::emulator_account_id()));
    }

    /// Dispatch one rpcv2Cbor `GetSpendSummary` request the way the emulator
    /// does, and return its status and body bytes.
    async fn call(&self) -> (u16, bytes::Bytes) {
        let codec = CborCodec::default();
        let mut serializer = codec.create_serializer();
        serializer
            .write_struct(GET_SPEND_SUMMARY_INPUT_SCHEMA, &GetSpendSummaryInput)
            .expect("the Unit input serializes");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/{RPC_SERVICE}/operation/{OPERATION}"))
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/startups/\
                     aws4_request, SignedHeaders=host, Signature=emulator"
                ),
            )
            .body(bytes::Bytes::from(serializer.finish()))
            .expect("a well-formed rpcv2Cbor request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().clone())
    }

    /// The summary the operation answers, which must be served with 200.
    async fn summary(&self, case: &str) -> GetSpendSummaryOutput {
        let (status, body) = self.call().await;
        assert_eq!(
            status,
            200,
            "case {case}: expected {OPERATION} to answer 200, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
        let codec = CborCodec::default();
        let mut deserializer = codec.create_deserializer(&body);
        GetSpendSummaryOutput::deserialize(&mut deserializer)
            .unwrap_or_else(|error| panic!("case {case}: the summary must decode: {error}"))
    }
}

/// The days a seeded ledger covers, so a case can count the seeded days a
/// window takes in without re-deriving the emulator's own windows.
#[derive(Debug, Clone, Copy)]
struct Seed {
    first: NaiveDate,
    last: NaiveDate,
}

impl Seed {
    /// How many seeded days fall in `start..=end`.
    fn days_in(&self, start: NaiveDate, end: NaiveDate) -> i64 {
        let from = start.max(self.first);
        let to = end.min(self.last);
        if to < from {
            0
        } else {
            (to - from).num_days() + 1
        }
    }

    /// What the seeded days of `start..=end` cost in total, in cents.
    fn cents_in(&self, start: NaiveDate, end: NaiveDate) -> i64 {
        self.days_in(start, end) * SEEDED_DAY_CENTS
    }
}

/// Seed `SEEDED_DAYS` days of ledger ending today, plus one credit grant, and
/// answer the days it covers.
fn seed_ledger_and_grant(wire: &Wire) -> Seed {
    let anchor = utc_today();
    let first = anchor
        .checked_sub_days(Days::new(u64::try_from(SEEDED_DAYS - 1).expect("the span fits")))
        .expect("the seeded span starts at a date");
    wire.with_account(|account| {
        let mut day = first;
        while day <= anchor {
            for (service, cents) in SEEDED_SERVICES {
                assert!(
                    account.record_cost(day, service, cents_amount(cents)),
                    "setup: {cents} cents of {service} on {day} must be recorded"
                );
            }
            day = day.checked_add_days(Days::new(1)).expect("a day after");
        }
        assert!(
            account.grant_credit(CreditGrant {
                amount: cents_amount(SEEDED_GRANT_CENTS),
                granted_on: anchor
                    .checked_sub_days(Days::new(GRANT_DAYS_AGO))
                    .expect("the grant day"),
                expires_on: None,
            }),
            "setup: the credit grant must be recorded"
        );
    });
    Seed {
        first,
        last: anchor,
    }
}

/// The UTC civil date the host clock reads, with the calendar crate directly.
fn utc_today() -> NaiveDate {
    let seconds = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock is past the epoch")
        .as_secs();
    chrono::DateTime::from_timestamp(i64::try_from(seconds).expect("the instant fits"), 0)
        .expect("the instant is a UTC date")
        .date_naive()
}

/// A cents value as the exact decimal amount the ledger holds.
fn cents_amount(cents: i64) -> BigDecimal {
    BigDecimal::new(cents.into(), 2)
}

/// A cents value as the `CurrencyAmount` string the summary reports it as: the
/// exact decimal with its trailing zeros trimmed.
fn amount_string(cents: i64) -> String {
    let whole = cents / 100;
    match cents % 100 {
        0 => whole.to_string(),
        fraction if fraction % 10 == 0 => format!("{whole}.{}", fraction / 10),
        fraction => format!("{whole}.{fraction:02}"),
    }
}

/// A stated `yyyy-MM-dd` date.
fn date(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap_or_else(|_| panic!("{text:?} is a date"))
}

/// The first day of the calendar month containing `day`.
fn month_start(day: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(day.year(), day.month(), 1).expect("a month starts at a date")
}

/// The first day of the calendar month after the one containing `day`.
fn next_month_start(day: NaiveDate) -> NaiveDate {
    month_start(day)
        .checked_add_months(Months::new(1))
        .expect("the month after starts at a date")
}

/// How many days the calendar month containing `day` has.
fn days_in_month(day: NaiveDate) -> i64 {
    (next_month_start(day) - month_start(day)).num_days()
}

/// `n` days before `day`.
fn days_before(day: NaiveDate, n: u64) -> NaiveDate {
    day.checked_sub_days(Days::new(n))
        .expect("the day is inside the calendar")
}

/// The `cost` result of a summary, which must be the union's result arm.
fn cost_result(case: &str, summary: &GetSpendSummaryOutput) -> SpendSummaryCostResult {
    match &summary.cost {
        SpendSummaryCost::Result(result) => result.clone(),
        SpendSummaryCost::Error(error) => {
            panic!("case {case}: expected the cost result, got the error arm {error:?}")
        }
    }
}

/// The `credits` result of a summary, which must be the union's result arm.
fn credits_result(case: &str, summary: &GetSpendSummaryOutput) -> SpendSummaryCreditsResult {
    match &summary.credits {
        SpendSummaryCredits::Result(result) => result.clone(),
        SpendSummaryCredits::Error(error) => {
            panic!("case {case}: expected the credits result, got the error arm {error:?}")
        }
    }
}

/// The `forecast` result of a summary, which must be the union's result arm.
fn forecast_result(case: &str, summary: &GetSpendSummaryOutput) -> SpendSummaryForecastResult {
    match &summary.forecast {
        SpendSummaryForecast::Result(result) => result.clone(),
        SpendSummaryForecast::Error(error) => {
            panic!("case {case}: expected the forecast result, got the error arm {error:?}")
        }
    }
}

/// The as-of date a summary reports, checked against the form `Iso8601Date`
/// admits and against the UTC date the clock reads.
fn as_of(case: &str, summary: &GetSpendSummaryOutput, before: NaiveDate) -> NaiveDate {
    let reported = &summary.as_of_date;
    assert_eq!(
        reported.len(),
        10,
        "case {case}: asOfDate is @length(10, 10), got {reported:?}"
    );
    assert!(
        reported
            .chars()
            .enumerate()
            .all(|(position, character)| if position == 4 || position == 7 {
                character == '-'
            } else {
                character.is_ascii_digit()
            }),
        "case {case}: asOfDate must match ^[0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}}$, got {reported:?}"
    );
    let reported = date(reported);
    // The UTC date the clock read when the request was made — which is the day
    // the call was made on, or the next one if the call crossed midnight UTC.
    let after = utc_today();
    assert!(
        reported == before || reported == after,
        "case {case}: asOfDate must be the UTC date the clock reads ({before} or {after}), \
         got {reported}"
    );
    reported
}

/// The whole cost, credits and forecast of a seeded ledger: every number is the
/// sum of the seeded days its own window covers.
#[tokio::test]
async fn the_summary_is_the_seeded_ledger_aggregated_over_its_windows() {
    let case = "a seeded ledger of two services";
    let wire = Wire::new();
    let before = utc_today();
    let seed = seed_ledger_and_grant(&wire);

    let summary = wire.summary(case).await;
    let as_of = as_of(case, &summary, before);

    assert_eq!(
        summary.currency_unit, "USD",
        "case {case}: CurrencyUnit's only member"
    );

    let cost = cost_result(case, &summary);
    let thirty_day_start = days_before(as_of, 30);
    let yesterday = days_before(as_of, 1);
    let expected = [
        (
            "monthToDate is the calendar month containing the as-of date, that date included",
            cost.month_to_date.clone(),
            amount_string(seed.cents_in(month_start(as_of), as_of)),
        ),
        (
            "lastMonth is the whole calendar month before it",
            cost.last_month.clone(),
            amount_string(seed.cents_in(
                month_start(days_before(month_start(as_of), 1)),
                days_before(month_start(as_of), 1),
            )),
        ),
        (
            "lastThirtyDayAverage is the 30 days before the as-of date over their width",
            cost.last_thirty_day_average.clone(),
            amount_string(seed.cents_in(thirty_day_start, yesterday) / 30),
        ),
    ];
    for (rule, actual, wanted) in expected {
        assert_eq!(actual, wanted, "case {case}: {rule}, got {actual:?}");
    }

    // The 30-day breakdown is that same window, by service.
    let thirty_days = seed.days_in(thirty_day_start, yesterday);
    for (service, cents) in SEEDED_SERVICES {
        let reported = cost
            .last_thirty_day_service_breakdown
            .get(service)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: {service} must be in the 30-day breakdown, got {:?}",
                    cost.last_thirty_day_service_breakdown
                )
            });
        assert_eq!(
            *reported,
            amount_string(cents * thirty_days),
            "case {case}: the 30-day breakdown is the window's cost by service"
        );
    }

    // The four weekly entries tile the 28 days before the as-of date, and each
    // service's four amounts add up into its 30-day total.
    assert_eq!(
        cost.weekly_breakdown.len(),
        4,
        "case {case}: weeklyBreakdown is @length(4, 4), got {:?}",
        cost.weekly_breakdown
    );
    for (week, entry) in cost.weekly_breakdown.iter().enumerate() {
        let start = days_before(as_of, 28 - 7 * u64::try_from(week).expect("the week fits"));
        let end = days_before(start, 0)
            .checked_add_days(Days::new(6))
            .expect("the week ends at a date");
        assert_eq!(
            (entry.start.as_str(), entry.end.as_str()),
            (
                start.format("%Y-%m-%d").to_string().as_str(),
                end.format("%Y-%m-%d").to_string().as_str()
            ),
            "case {case}: week {week} covers the whole week it reports"
        );
        assert!(
            WEEK_SERVICES_LENGTH.contains(&entry.services.len()),
            "case {case}: week {week}'s services map is @length(1, 6), got {:?}",
            entry.services
        );
        for (service, cents) in SEEDED_SERVICES {
            assert_eq!(
                entry.services.get(service).map(String::as_str),
                Some(amount_string(cents * seed.days_in(start, end)).as_str()),
                "case {case}: week {week} reports what {service} cost in it"
            );
        }
    }

    // The forecast projects the same daily average over the days this month has
    // left and over the whole month after it.
    let rate = seed.cents_in(thirty_day_start, yesterday) / 30;
    let forecast = forecast_result(case, &summary);
    assert_eq!(
        forecast.current_month,
        amount_string(
            seed.cents_in(month_start(as_of), as_of)
                + rate * (days_in_month(as_of) - i64::from(as_of.day()))
        ),
        "case {case}: currentMonth is the month so far plus the run rate for its remaining days"
    );
    assert_eq!(
        forecast.next_month,
        amount_string(rate * days_in_month(next_month_start(as_of))),
        "case {case}: nextMonth is the run rate for each day of the month after"
    );

    // The credit balance is the grant less what has been charged against it,
    // and the exhaustion date is where that balance runs out at the run rate.
    let credits = credits_result(case, &summary);
    let granted_on = days_before(seed.last, GRANT_DAYS_AGO);
    let balance = SEEDED_GRANT_CENTS - seed.cents_in(granted_on, as_of);
    assert_eq!(
        credits.balance,
        amount_string(balance),
        "case {case}: balance is the grant less the costs charged against it"
    );
    let days_left = u64::try_from((balance + rate - 1) / rate).expect("the days fit");
    assert_eq!(
        credits.estimated_exhaustion_date,
        Some(
            as_of
                .checked_add_days(Days::new(days_left))
                .expect("the exhaustion day")
                .format("%Y-%m-%d")
                .to_string()
        ),
        "case {case}: the balance runs out at the run rate"
    );
}

/// The read is `@readonly`: two calls with nothing changed in between answer
/// the same bytes, and neither moves any state the next caller sees.
#[tokio::test]
async fn two_reads_of_an_unchanged_store_answer_the_same_bytes() {
    let wire = Wire::new();
    seed_ledger_and_grant(&wire);

    let (first_status, first) = wire.call().await;
    let (second_status, second) = wire.call().await;
    assert_eq!(
        (first_status, second_status),
        (200, 200),
        "case two reads of a seeded store: both must be served"
    );
    assert_eq!(
        first,
        second,
        "case two reads of a seeded store: the body is derived from state, so it must not \
         change between reads, got {:?} then {:?}",
        String::from_utf8_lossy(&first),
        String::from_utf8_lossy(&second)
    );
}

/// Recording more cost moves every number that window covers — the summary is
/// an aggregation of the ledger rather than a value held beside it.
#[tokio::test]
async fn recording_cost_moves_the_numbers_its_windows_cover() {
    let case = "a day of extra cost in the ledger";
    let wire = Wire::new();
    let before = utc_today();
    let seed = seed_ledger_and_grant(&wire);
    let first = wire.summary(case).await;
    let as_of = as_of(case, &first, before);

    // One more day of cost, on the newest day the day-relative windows cover.
    // A multiple of the 30-day window's width, so the new average is exact in
    // the currency's minor unit and the expectation needs no rounding of its
    // own.
    let extra_cents = 9_000;
    let yesterday = days_before(as_of, 1);
    wire.with_account(|account| {
        assert!(account.record_cost(
            yesterday,
            SEEDED_SERVICES[0].0,
            cents_amount(extra_cents)
        ));
    });

    let second = wire.summary(case).await;
    assert_eq!(
        second.as_of_date, first.as_of_date,
        "case {case}: the clock has not moved, so the as-of date must not either"
    );

    let before_cost = cost_result(case, &first);
    let after_cost = cost_result(case, &second);
    let thirty_day_start = days_before(as_of, 30);
    let rate = (seed.cents_in(thirty_day_start, yesterday) + extra_cents) / 30;
    // The day the cost was recorded on is in the calendar month containing the
    // as-of date unless that date is the first of a month, in which case it is
    // the last day of the month before it.
    let extra_this_month = if yesterday >= month_start(as_of) {
        extra_cents
    } else {
        0
    };
    assert_eq!(
        after_cost.last_thirty_day_average,
        amount_string(rate),
        "case {case}: the average covers the day the cost was recorded on"
    );
    assert_eq!(
        after_cost.month_to_date,
        amount_string(seed.cents_in(month_start(as_of), as_of) + extra_this_month),
        "case {case}: monthToDate covers that day when the month it is in does"
    );
    assert_eq!(
        after_cost.last_month,
        amount_string(
            seed.cents_in(
                month_start(days_before(month_start(as_of), 1)),
                days_before(month_start(as_of), 1),
            ) + extra_cents
                - extra_this_month
        ),
        "case {case}: last month's total moves only if the cost fell in it"
    );
    assert_eq!(
        before_cost.weekly_breakdown.len(),
        after_cost.weekly_breakdown.len(),
        "case {case}: the four weeks are reported either way"
    );
    let newest_week = after_cost
        .weekly_breakdown
        .last()
        .expect("the weekly breakdown has four entries");
    assert_eq!(
        newest_week.services.get(SEEDED_SERVICES[0].0).cloned(),
        Some(amount_string(SEEDED_SERVICES[0].1 * 7 + extra_cents)),
        "case {case}: the newest week is the one the cost fell in"
    );

    // The forecast and the projected exhaustion date move with the run rate.
    let forecast = forecast_result(case, &second);
    assert_eq!(
        forecast.next_month,
        amount_string(rate * days_in_month(next_month_start(as_of))),
        "case {case}: next month is projected at the new run rate"
    );
    let earlier = credits_result(case, &second).estimated_exhaustion_date;
    let later = credits_result(case, &first).estimated_exhaustion_date;
    assert!(
        earlier < later,
        "case {case}: spending faster exhausts the credits sooner, got {earlier:?} against \
         {later:?}"
    );
}

/// A section whose data is recorded as unavailable reports the union's `error`
/// arm — with 200, and with the other sections still reporting their results.
#[tokio::test]
async fn a_section_marked_unavailable_reports_its_error_arm() {
    let case = "the credits section marked unavailable";
    let wire = Wire::new();
    let before = utc_today();
    seed_ledger_and_grant(&wire);
    wire.with_account(|account| {
        account.section_availability.credits = Some(SectionOutage::new(DATA_UNAVAILABLE));
    });

    let summary = wire.summary(case).await;
    let _ = as_of(case, &summary, before);
    match &summary.credits {
        SpendSummaryCredits::Error(SpendSummaryError { code, message }) => {
            assert_eq!(
                code, DATA_UNAVAILABLE,
                "case {case}: the recorded SpendSummaryErrorCode"
            );
            assert!(
                MESSAGE_LENGTH.contains(&message.chars().count()),
                "case {case}: the message is @length(1, 4096), got {message:?}"
            );
        }
        SpendSummaryCredits::Result(result) => {
            panic!("case {case}: expected the error arm, got the result {result:?}")
        }
    }
    // Each section is resolved independently, so the other two still succeed.
    let cost = cost_result(case, &summary);
    assert_eq!(
        cost.weekly_breakdown.len(),
        4,
        "case {case}: the cost section is unaffected"
    );
    let forecast = forecast_result(case, &summary);
    assert!(
        !forecast.current_month.is_empty(),
        "case {case}: the forecast section is unaffected"
    );
}

/// An account nothing has been recorded for has spent nothing: the summary
/// reports zeros, no credits, and no forecast — a ledger with no history in the
/// window the run rate is averaged over cannot be projected from.
#[tokio::test]
async fn an_account_with_no_ledger_reports_zeros_and_no_forecast() {
    let case = "an account with nothing recorded";
    let wire = Wire::new();
    let before = utc_today();

    let summary = wire.summary(case).await;
    let as_of = as_of(case, &summary, before);

    let cost = cost_result(case, &summary);
    assert_eq!(
        [
            cost.month_to_date.as_str(),
            cost.last_month.as_str(),
            cost.last_thirty_day_average.as_str()
        ],
        ["0", "0", "0"],
        "case {case}: an empty ledger adds up to nothing"
    );
    assert!(
        cost.last_thirty_day_service_breakdown.is_empty(),
        "case {case}: no service incurred cost, and the map's @length is 0..51, got {:?}",
        cost.last_thirty_day_service_breakdown
    );
    assert_eq!(
        cost.weekly_breakdown.len(),
        4,
        "case {case}: the four weeks are reported whatever the ledger holds"
    );
    for (week, entry) in cost.weekly_breakdown.iter().enumerate() {
        assert_eq!(
            entry.services.iter().collect::<Vec<_>>(),
            vec![(&"Others".to_string(), &"0".to_string())],
            "case {case}: week {week} still carries the one entry its @length(1, 6) requires"
        );
    }

    let credits = credits_result(case, &summary);
    assert_eq!(
        (credits.balance.as_str(), credits.estimated_exhaustion_date),
        ("0", None),
        "case {case}: no grant leaves no balance and nothing to project"
    );

    match &summary.forecast {
        SpendSummaryForecast::Error(SpendSummaryError { code, message }) => {
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    DATA_UNAVAILABLE,
                    "Insufficient amount of historical data to generate forecast."
                ),
                "case {case}: the forecast cannot be generated without history"
            );
        }
        SpendSummaryForecast::Result(result) => {
            panic!("case {case}: expected the error arm, got the result {result:?}")
        }
    }

    // The read recorded nothing: the next caller still sees an account with no
    // ledger, which is what a `@readonly` operation leaves behind.
    let _ = wire.summary(case).await;
    let state = wire.engine.state::<ComAmazonawsStartupsStartupsState>();
    let recorded = state.lock().account(engine::emulator_account_id()).is_some();
    assert!(
        !recorded,
        "case {case}: reading a summary must not record an account, as of {as_of}"
    );
}
