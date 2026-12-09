// SPDX-License-Identifier: CC0-1.0

//! The spend-summary arithmetic, case by case.
//!
//! Every number `GetSpendSummary` reports is an aggregation of the ONE stored
//! ledger over a window of the UTC civil calendar, so these cases pin the
//! windows and the aggregations directly — the dates are stated, not taken off
//! a clock, so each expectation is an exact value rather than a shape.
//!
//! The rows span what the rules generalise over: where a cost falls relative to
//! each window's ends, which month of the calendar the as-of date is in
//! (including a leap February, a 31-day month, a month end and a year
//! boundary), how many services the ledger holds against each breakdown's cap,
//! and which grants are active.

use std::str::FromStr;

use super::*;

/// A stated `yyyy-MM-dd` date.
fn date(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap_or_else(|_| panic!("{text:?} is a date"))
}

/// A stated decimal amount.
fn amount(text: &str) -> BigDecimal {
    BigDecimal::from_str(text).unwrap_or_else(|_| panic!("{text:?} is an amount"))
}

/// The day after `day`.
fn next_day(day: NaiveDate) -> NaiveDate {
    day.checked_add_days(Days::new(1))
        .unwrap_or_else(|| panic!("{day} has a day after it"))
}

/// An account whose ledger holds `per_day` of `service` on every day of
/// `first..=last`.
fn uniform_ledger(first: &str, last: &str, service: &str, per_day: &str) -> SpendAccount {
    let mut account = SpendAccount::default();
    let last = date(last);
    let mut day = date(first);
    while day <= last {
        assert!(
            account.record_cost(day, service, amount(per_day)),
            "setup: {per_day} of {service} on {day} must be recorded"
        );
        day = next_day(day);
    }
    account
}

/// The one service name the single-service cases spend under.
const COMPUTE: &str = "Amazon Elastic Compute Cloud - Compute";

/// A ledger of a flat 2.00 a day for one service, read as of 2026-01-15 — the
/// whole cost half of a summary, number for number.
///
/// The windows under test: the calendar month containing the as-of date
/// (`monthToDate`, which INCLUDES that date), the calendar month before it
/// (`lastMonth`), the 30 days BEFORE it, and the four whole weeks before it.
#[test]
fn the_cost_sections_numbers_are_aggregations_of_one_ledger() {
    let as_of = date("2026-01-15");
    let mut account = uniform_ledger("2025-11-16", "2026-01-15", COMPUTE, "2.00");
    // A day inside last month but one day older than the 30-day window
    // (2026-01-15 less 31 days), so the two windows cannot be confused.
    assert!(account.record_cost(date("2025-12-15"), COMPUTE, amount("5.00")));

    let cases: [(&str, String, &str); 5] = [
        (
            "monthToDate covers 2026-01-01..=2026-01-15, the as-of day included",
            format_amount(&account.month_to_date(as_of)),
            "30",
        ),
        (
            "lastMonth covers all 31 days of 2025-12, the extra 5.00 included",
            format_amount(&account.last_month(as_of)),
            "67",
        ),
        (
            "the last 30 days are 2025-12-16..=2026-01-14, so neither the as-of \
             day nor 2025-12-15 is in them",
            format_amount(&account.last_thirty_day_total(as_of)),
            "60",
        ),
        (
            "lastThirtyDayAverage is that window's total over its 30 days",
            format_amount(&account.last_thirty_day_average(as_of)),
            "2",
        ),
        (
            "the run rate the forecast projects at is the same daily average",
            format_amount(&account.daily_run_rate(as_of)),
            "2",
        ),
    ];
    for (case, actual, expected) in cases {
        assert_eq!(actual, expected, "case {case}: got {actual:?}");
    }

    let breakdown = account.last_thirty_day_service_breakdown(as_of);
    assert_eq!(
        breakdown
            .iter()
            .map(|(service, total)| (service.clone(), format_amount(total)))
            .collect::<Vec<_>>(),
        vec![(COMPUTE.to_string(), "60".to_string())],
        "case the 30-day breakdown is that window's cost by service: got {breakdown:?}"
    );

    // The forecast: the month so far plus the run rate for each of its 16
    // remaining days, and the run rate for each of February 2026's 28.
    assert_eq!(
        format_amount(&account.forecast_current_month(as_of)),
        "62",
        "case currentMonth is monthToDate plus the run rate for the rest of the month"
    );
    assert_eq!(
        format_amount(&account.forecast_next_month(as_of)),
        "56",
        "case nextMonth is the run rate for each day of 2026-02"
    );
}

/// The four `weeklyBreakdown` entries tile the 28 days before the as-of date,
/// oldest first, and their per-service amounts add up into the 30-day
/// breakdown's.
#[test]
fn the_weekly_breakdown_tiles_the_four_weeks_before_the_as_of_date() {
    let as_of = date("2026-01-15");
    let account = uniform_ledger("2025-11-16", "2026-01-15", COMPUTE, "2.00");
    let weeks = account.weekly_breakdown(as_of);

    assert_eq!(
        weeks.len(),
        usize::try_from(BREAKDOWN_WEEKS).expect("the week count fits"),
        "case the modelled @length(4, 4): got {weeks:?}"
    );
    let expected_windows = [
        ("2025-12-18", "2025-12-24"),
        ("2025-12-25", "2025-12-31"),
        ("2026-01-01", "2026-01-07"),
        ("2026-01-08", "2026-01-14"),
    ];
    for (week, (start, end)) in weeks.iter().zip(expected_windows) {
        assert_eq!(
            (format_date(week.start), format_date(week.end)),
            (start.to_string(), end.to_string()),
            "case the weeks are contiguous and end the day before the as-of date: got {week:?}"
        );
        assert_eq!(
            format_amount(week.services.get(COMPUTE).expect("the service is reported")),
            "14",
            "case one week of a flat 2.00 a day: got {week:?}"
        );
        assert_eq!(
            format_amount(
                week.services
                    .get(OTHERS_SERVICE_NAME)
                    .expect("the tail bucket is always reported")
            ),
            "0",
            "case a ledger of one service leaves nothing in the tail bucket: got {week:?}"
        );
    }

    // The four weeks' per-service amounts add up into the 30-day breakdown's,
    // which is the same ledger over a window two days wider.
    let weekly_total = weeks.iter().fold(BigDecimal::zero(), |sum, week| {
        sum + week.services.get(COMPUTE).expect("the service is reported")
    });
    let thirty_day = account.last_thirty_day_service_breakdown(as_of);
    assert_eq!(
        format_amount(&weekly_total),
        "56",
        "case four weeks of a flat 2.00 a day"
    );
    assert!(
        weekly_total <= *thirty_day.get(COMPUTE).expect("the service is reported"),
        "case the weeks are inside the 30-day window: got {weekly_total} against {thirty_day:?}"
    );
}

/// The month-relative windows follow the CALENDAR: a month is as wide as the
/// calendar makes it, whichever month the as-of date is in.
///
/// With a flat 1.00 a day the expectations are day counts, so each row states
/// the width of the month it asks about.
#[test]
fn the_month_windows_are_as_wide_as_the_calendar() {
    // (as-of date, monthToDate, lastMonth, currentMonth, nextMonth)
    let cases = [
        ("2026-01-15", "15", "31", "31", "28"),
        ("2026-03-01", "1", "28", "31", "30"),
        // 2024 is a leap year, so the February before this date has 29 days.
        ("2024-03-15", "15", "29", "31", "30"),
        // The last day of a year: next month is January of the year after.
        ("2026-12-31", "31", "30", "31", "31"),
        // A leap day: the month it is in is 29 days wide.
        ("2024-02-29", "29", "31", "29", "31"),
        ("2026-04-30", "30", "31", "30", "31"),
    ];
    for (as_of, month_to_date, last_month, current_month, next_month) in cases {
        let as_of_date = date(as_of);
        // A span wide enough to cover both calendar months around the as-of
        // date and the whole 30-day window.
        let first = as_of_date
            .checked_sub_days(Days::new(70))
            .expect("the span starts at a date");
        let account = uniform_ledger(&format_date(first), as_of, COMPUTE, "1.00");
        assert_eq!(
            [
                format_amount(&account.month_to_date(as_of_date)),
                format_amount(&account.last_month(as_of_date)),
                format_amount(&account.forecast_current_month(as_of_date)),
                format_amount(&account.forecast_next_month(as_of_date)),
            ],
            [month_to_date, last_month, current_month, next_month],
            "case as of {as_of} with a flat 1.00 a day: the four month-relative \
             numbers are the widths of their months"
        );
    }
}

/// A breakdown names the services it has room for and adds the rest up under
/// `Others`, so its entries still total the window's own cost and it never
/// breaks the modelled size.
#[test]
fn a_breakdown_buckets_the_services_it_cannot_name() {
    let as_of = date("2026-01-15");
    // Eight services, each a distinct daily amount, over the whole four-week
    // window: more than one weekly entry can name (6, one of which is the
    // bucket).
    let mut account = SpendAccount::default();
    let mut day = date("2025-12-18");
    while day <= date("2026-01-14") {
        for rank in 1..=8u32 {
            assert!(account.record_cost(
                day,
                &format!("service-{rank:02}"),
                amount(&rank.to_string())
            ));
        }
        day = next_day(day);
    }

    for week in account.weekly_breakdown(as_of) {
        assert_eq!(
            week.services.len(),
            WEEKLY_BREAKDOWN_MAX_ENTRIES,
            "case a window of eight services fills the modelled @length(1, 6): got {week:?}"
        );
        // The five largest are named; `service-01`, `-02` and `-03` are the
        // three smallest, so their 7 days at 1 + 2 + 3 fall in the bucket.
        let named: Vec<&String> = week.services.keys().collect();
        assert_eq!(
            named,
            vec![
                "Others",
                "service-04",
                "service-05",
                "service-06",
                "service-07",
                "service-08"
            ],
            "case the five largest services are named individually: got {week:?}"
        );
        assert_eq!(
            format_amount(week.services.get(OTHERS_SERVICE_NAME).expect("the bucket")),
            "42",
            "case the bucket carries the week's remaining cost: got {week:?}"
        );
        let entries_total = week
            .services
            .values()
            .fold(BigDecimal::zero(), |sum, amount| sum + amount);
        assert_eq!(
            format_amount(&entries_total),
            "252",
            "case the entries add up to the week's whole cost: got {week:?}"
        );
    }

    // The 30-day breakdown has room for 51 entries, so eight services are all
    // named and no bucket is reported.
    let breakdown = account.last_thirty_day_service_breakdown(as_of);
    assert_eq!(
        breakdown.len(),
        8,
        "case a window of eight services is inside the 30-day cap: got {breakdown:?}"
    );
    assert!(
        !breakdown.contains_key(OTHERS_SERVICE_NAME),
        "case nothing is left over, so no bucket is reported: got {breakdown:?}"
    );
}

/// The 30-day breakdown's own cap: 51 entries, the 50 largest services named
/// and the rest bucketed.
#[test]
fn the_thirty_day_breakdown_keeps_the_modelled_entry_cap() {
    let as_of = date("2026-01-15");
    let mut account = SpendAccount::default();
    for rank in 1..=60u32 {
        assert!(account.record_cost(
            date("2026-01-10"),
            &format!("service-{rank:03}"),
            amount(&rank.to_string())
        ));
    }
    let breakdown = account.last_thirty_day_service_breakdown(as_of);
    assert_eq!(
        breakdown.len(),
        THIRTY_DAY_BREAKDOWN_MAX_ENTRIES,
        "case sixty services over the modelled @length(0, 51): got {} entries",
        breakdown.len()
    );
    // 1..=10 are the ten smallest, so they are what the bucket carries.
    assert_eq!(
        format_amount(breakdown.get(OTHERS_SERVICE_NAME).expect("the bucket")),
        "55",
        "case the bucket carries the services the cap left no room for"
    );
    let total = breakdown
        .values()
        .fold(BigDecimal::zero(), |sum, amount| sum + amount);
    assert_eq!(
        format_amount(&total),
        "1830",
        "case the entries still add up to the window's whole cost"
    );
}

/// The credit balance is what the ACTIVE grants granted, less what the ledger
/// has charged against them since the earliest of them, floored at nothing.
#[test]
fn the_credit_balance_is_the_active_grants_less_what_was_charged() {
    let as_of = date("2026-01-15");
    // 2.00 a day, so January 1st through the as-of day charges 30.00.
    let base = uniform_ledger("2025-11-16", "2026-01-15", COMPUTE, "2.00");

    let cases: [(&str, Vec<CreditGrant>, &str); 6] = [
        ("no grants at all leaves no balance", Vec::new(), "0"),
        (
            "one grant on the first of the month, less the 30.00 charged since",
            vec![CreditGrant {
                amount: amount("100.00"),
                granted_on: date("2026-01-01"),
                expires_on: None,
            }],
            "70",
        ),
        (
            "two grants add up, charged from the earlier one's day",
            vec![
                CreditGrant {
                    amount: amount("100.00"),
                    granted_on: date("2026-01-01"),
                    expires_on: None,
                },
                CreditGrant {
                    amount: amount("50.00"),
                    granted_on: date("2026-01-10"),
                    expires_on: None,
                },
            ],
            "120",
        ),
        (
            "a grant that has not been made yet is not active",
            vec![CreditGrant {
                amount: amount("100.00"),
                granted_on: date("2026-02-01"),
                expires_on: None,
            }],
            "0",
        ),
        (
            "a grant whose expiry has arrived is not active",
            vec![CreditGrant {
                amount: amount("100.00"),
                granted_on: date("2026-01-01"),
                expires_on: Some(date("2026-01-15")),
            }],
            "0",
        ),
        (
            "costs past the grant leave no balance rather than a debt",
            vec![CreditGrant {
                amount: amount("10.00"),
                granted_on: date("2026-01-01"),
                expires_on: None,
            }],
            "0",
        ),
    ];
    for (case, grants, expected) in cases {
        let mut account = base.clone();
        for grant in grants {
            assert!(account.grant_credit(grant), "setup: {case}");
        }
        let balance = format_amount(&account.credit_balance(as_of));
        assert_eq!(balance, expected, "case {case}: got {balance:?}");
    }
}

/// The projected exhaustion date is where the balance runs out at the run rate,
/// and there is none to project when either of the two is nothing.
#[test]
fn the_exhaustion_date_is_the_balance_at_the_run_rate() {
    let as_of = date("2026-01-15");
    let spending = uniform_ledger("2025-11-16", "2026-01-15", COMPUTE, "2.00");

    let mut running_out = spending.clone();
    assert!(running_out.grant_credit(CreditGrant {
        amount: amount("100.00"),
        granted_on: date("2026-01-01"),
        expires_on: None,
    }));
    // 70.00 left at 2.00 a day lasts 35 more days: 2026-01-15 plus 35.
    assert_eq!(
        running_out.estimated_exhaustion_date(as_of).map(format_date),
        Some("2026-02-19".to_string()),
        "case a balance running out at the run rate"
    );

    // A balance that does not divide evenly runs out on the day it is still
    // partly covered by, so the days it lasts round up.
    let mut uneven = spending.clone();
    assert!(uneven.grant_credit(CreditGrant {
        amount: amount("35.00"),
        granted_on: date("2026-01-15"),
        expires_on: None,
    }));
    // 33.00 left at 2.00 a day lasts 16.5 days, so the 17th.
    assert_eq!(
        uneven.estimated_exhaustion_date(as_of).map(format_date),
        Some("2026-02-01".to_string()),
        "case a balance that outlasts a whole number of days"
    );

    assert_eq!(
        spending.estimated_exhaustion_date(as_of),
        None,
        "case nothing is left to project an exhaustion date for"
    );

    let mut granted_but_idle = SpendAccount::default();
    assert!(granted_but_idle.grant_credit(CreditGrant {
        amount: amount("100.00"),
        granted_on: date("2026-01-01"),
        expires_on: None,
    }));
    assert_eq!(
        granted_but_idle.estimated_exhaustion_date(as_of),
        None,
        "case a balance nothing is being spent against runs out on no day"
    );
}

/// An account whose ledger holds no cost in the run-rate window has no history
/// to forecast from, whatever it holds outside that window.
#[test]
fn a_forecast_needs_history_in_the_run_rate_window() {
    let as_of = date("2026-01-15");
    let cases = [
        ("an empty ledger", SpendAccount::default(), false),
        (
            "cost only older than the window",
            uniform_ledger("2025-10-01", "2025-12-15", COMPUTE, "2.00"),
            false,
        ),
        (
            "cost only on the as-of day, which the window ends before",
            uniform_ledger("2026-01-15", "2026-01-15", COMPUTE, "2.00"),
            false,
        ),
        (
            "cost on the oldest day of the window",
            uniform_ledger("2025-12-16", "2025-12-16", COMPUTE, "2.00"),
            true,
        ),
        (
            "cost on the newest day of the window",
            uniform_ledger("2026-01-14", "2026-01-14", COMPUTE, "2.00"),
            true,
        ),
    ];
    for (case, account, expected) in cases {
        let actual = account.has_run_rate_history(as_of);
        assert_eq!(actual, expected, "case {case}: got {actual}");
    }
}

/// A date the four whole weeks before it do not fit behind cuts no breakdown, so
/// the four entries the model requires are either all reported or none are — which
/// is what the cost section's error arm answers for.
#[test]
fn a_date_at_the_start_of_the_calendar_cuts_no_weeks() {
    let account = uniform_ledger("2026-01-01", "2026-01-15", COMPUTE, "1.00");
    let weeks = account.weekly_breakdown(NaiveDate::MIN);
    assert!(
        weeks.is_empty(),
        "case the first date of the calendar: no week before it can be cut, got {weeks:?}"
    );
    let full = account.weekly_breakdown(date("2026-01-15"));
    assert_eq!(
        full.len(),
        usize::try_from(BREAKDOWN_WEEKS).expect("the week count fits"),
        "case a date with room behind it: all four weeks are cut, got {full:?}"
    );
}

/// A reported amount is the exact decimal the ledger holds, with the trailing
/// zeros of its fixed scale trimmed — the form `CurrencyAmount`'s pattern
/// (`^[0-9]+(\.[0-9]+)?$`) admits.
#[test]
fn an_amount_is_reported_as_an_unsigned_decimal_string() {
    let cases = [
        ("nothing at all", amount("0"), "0"),
        ("a whole amount keeps no fraction", amount("100.00"), "100"),
        ("a minor-unit amount keeps its places", amount("2.50"), "2.5"),
        (
            "an average that does not divide evenly rounds to eight places",
            average_per_day(&amount("100"), 30),
            "3.33333333",
        ),
        (
            "a value below the last place rounds half up into it",
            amount("0.000000005"),
            "0.00000001",
        ),
        (
            "an amount far wider than a currency's minor unit keeps its digits",
            amount("12345678901.12345678"),
            "12345678901.12345678",
        ),
    ];
    for (case, value, expected) in cases {
        let rendered = format_amount(&value);
        assert_eq!(rendered, expected, "case {case}: got {rendered:?}");
        assert!(
            !rendered.is_empty()
                && rendered
                    .chars()
                    .all(|character| character.is_ascii_digit() || character == '.'),
            "case {case}: {rendered:?} must match the modelled pattern"
        );
    }
}

/// The ledger holds costs incurred, and a negative amount is one no modelled
/// `CurrencyAmount` could report, so it is refused rather than recorded.
#[test]
fn a_negative_amount_is_never_recorded() {
    let mut account = SpendAccount::default();
    let cases: [(&str, bool, BigDecimal); 3] = [
        ("a negative cost", false, amount("-1.00")),
        ("nothing at all", true, amount("0")),
        ("a cost", true, amount("1.00")),
    ];
    for (case, expected, value) in cases {
        let recorded = account.record_cost(date("2026-01-10"), COMPUTE, value);
        assert_eq!(recorded, expected, "case {case}: got {recorded}");
    }
    assert!(
        !account.grant_credit(CreditGrant {
            amount: amount("-5.00"),
            granted_on: date("2026-01-01"),
            expires_on: None,
        }),
        "case a negative grant: it must not be recorded"
    );
    assert_eq!(
        format_amount(&account.total_between(date("2026-01-10"), date("2026-01-10"))),
        "1",
        "case only the two non-negative amounts reached the ledger"
    );
}

/// A date is reported in the one form `Iso8601Date` admits: ten characters,
/// `yyyy-MM-dd`, zero-padded.
#[test]
fn a_date_is_reported_as_a_ten_character_iso_date() {
    let cases = [
        ("a padded month and day", "2026-01-05"),
        ("a two-digit month and day", "2026-12-31"),
        ("a leap day", "2024-02-29"),
    ];
    for (case, text) in cases {
        let rendered = format_date(date(text));
        assert_eq!(rendered, text, "case {case}: got {rendered:?}");
        assert_eq!(
            rendered.len(),
            10,
            "case {case}: the modelled @length(10, 10)"
        );
    }
}
