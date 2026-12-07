// SPDX-License-Identifier: CC0-1.0

//! What `DescribeScheduledInstances` REPORTS for a monthly schedule whose term started on a day
//! of the month some months do not have, driven over the wire the service speaks (`ec2Query`,
//! through the crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: A MONTHLY SCHEDULE THAT NAMES NO OCCURRENCE DAY COMES ROUND IN EVERY
//! MONTH OF ITS INTERVAL, on the day of the month its term started and — in a month that has no
//! such day — on that month's last day, at the time of day the term started at and never past
//! the end of the term. The day is the SERVICE's, not a caller's: a month may not drop out of
//! the schedule, because the hours the term is sold as
//! (`ScheduledInstance$TotalScheduledInstanceHours`, "the total number of hours for a single
//! instance for the entire term") count one slot for every month of the interval.
//!
//! The crate's other scheduled-instance suites pin that rule on the derivation the state
//! module computes it with; this one is the END-TO-END cover of the two members it is reported
//! in, `nextSlotStartTime` and `previousSlotEndTime`:
//!
//! 1. Terms that have RUN OUT, each starting at a fixed instant years in the past, so the end of
//!    the term's last slot is one value the calendar fixes and no row depends on the day the
//!    suite runs on (a term runs 365 days, so every one of them ended before this suite could
//!    run): the rows span the days a short month cannot hold (29, 30, 31), both kinds of short
//!    month (a 30-day month and a 28-day February), six intervals, and an interval whose last
//!    slot lands in a month that DOES have the day.
//! 2. A term that is RUNNING, at each of three intervals: the two members are compared against
//!    the slots the calendar itself puts in the term — a month at a time, each addition clamped
//!    to the month's last day, as `chrono::NaiveDateTime::checked_add_months` documents — and
//!    the next slot is asserted to be no further out than the interval's own months, which is
//!    what "no month is left out" means for a caller waiting on one.
//!
//! Reporting is a read: the store is compared before and after every call.

use std::collections::BTreeMap;

use ::aws_smithy_types::DateTime;
use ::aws_smithy_types::date_time::Format;
use ::chrono::{Datelike, Months, NaiveDateTime, TimeDelta};

use service_com_amazonaws_ec2_amazonec2 as ec2;

use ec2::ops::types::ScheduledInstanceRecurrence;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ScheduledInstanceSpec};

use super::ec2_query::{call, emulator};
use super::wire::{child_text, document, set_items};

/// The operation every row reads the timeline through.
const ACTION: &str = "DescribeScheduledInstances";

/// The envelope member the purchases are reported in.
const INSTANCE_SET: &str = "scheduledInstanceSet";

/// The Region every row is signed for, and a zone of it — the zone is what puts a purchase in a
/// Region.
const REGION: &str = "us-west-2";
const ZONE: &str = "us-west-2a";

/// The frequency under test: "the frequency (`Daily`, `Weekly`, or `Monthly`)"
/// (`ScheduledInstanceRecurrence$Frequency`).
const MONTHLY: &str = "Monthly";

/// The term a Scheduled Instance is bought for, in days: "The minimum term. The only possible
/// value is 365 days" (`ScheduledInstanceAvailability$MinTermDurationInDays`).
const TERM_DURATION_IN_DAYS: i64 = 365;

/// The months one term covers, which is how far a monthly schedule's slots reach.
const MONTHS_PER_TERM: u32 = 12;

/// The hours one slot of every purchase below runs for, so a slot ends that long after it
/// starts.
const SLOT_DURATION_IN_HOURS: i32 = 6;

/// The longest month there is, in days — what the next slot of a schedule of `interval` months
/// is bounded by, one interval of the longest months a caller could wait.
const LONGEST_MONTH_IN_DAYS: i64 = 31;

/// How far back the running term may start, in months: its next slot then still falls inside
/// the 365 days the term runs for.
const OLDEST_TERM_IN_MONTHS: u32 = 8;

const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// One form field of a request.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// Now, in seconds since the Unix epoch, read the way the service reads the clock.
fn now_secs() -> i64 {
    let since = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .expect("a clock at or after the Unix epoch");
    i64::try_from(since.as_secs()).expect("an instant inside the representable range")
}

/// The instant `secs` as the UTC calendar instant the slots are counted in.
fn utc(secs: i64) -> NaiveDateTime {
    ::chrono::DateTime::from_timestamp(secs, 0)
        .expect("an instant inside the representable range")
        .naive_utc()
}

/// `at` as the ISO 8601 UTC instant a `DateTime` member is written in.
fn iso8601(at: NaiveDateTime) -> String {
    DateTime::from_secs(at.and_utc().timestamp())
        .fmt(Format::DateTime)
        .expect("an instant inside the representable range")
}

/// An ISO 8601 member as the instant it names, or `None` when it is absent or unreadable.
fn instant(value: Option<&String>) -> Option<i64> {
    let value = value.filter(|text| !text.is_empty())?;
    DateTime::from_str(value, Format::DateTime)
        .ok()
        .map(|at| at.secs())
}

/// The ISO 8601 instant written in `text`, as the calendar instant it names.
fn parsed(text: &str) -> NaiveDateTime {
    utc(
        DateTime::from_str(text, Format::DateTime)
            .expect("a well-formed ISO 8601 instant")
            .secs(),
    )
}

/// A monthly recurrence of `interval` months that names no occurrence day, so the day of the
/// month is the term's own.
fn monthly(interval: i32) -> ScheduledInstanceRecurrence {
    ScheduledInstanceRecurrence {
        frequency: Some(MONTHLY.to_string()),
        interval: Some(interval),
        occurrence_day_set: None,
        occurrence_relative_to_end: Some(false),
        occurrence_unit: None,
    }
}

/// One purchase to store: the monthly schedule `interval` on a term starting at `term_start`.
fn purchase(term_start: NaiveDateTime, interval: i32) -> ScheduledInstanceSpec {
    let term_start_secs = term_start.and_utc().timestamp();
    ScheduledInstanceSpec {
        availability_zone: ZONE.to_string(),
        instance_type: "c4.large".to_string(),
        platform: "Linux/UNIX".to_string(),
        network_platform: "EC2-VPC".to_string(),
        instance_count: 1,
        hourly_price: "0.095".to_string(),
        slot_duration_in_hours: SLOT_DURATION_IN_HOURS,
        recurrence: monthly(interval),
        term_start_secs,
        purchased_at_secs: term_start_secs - SECONDS_PER_DAY,
    }
}

/// The instant a term starting `months_back` months before `now` begins: the `day`th of that
/// month at `time_of_day`, or `None` where the month has no such day and so starts no term on
/// one.
fn term_start_before(
    now: NaiveDateTime,
    months_back: u32,
    day: u32,
    time_of_day: ::chrono::NaiveTime,
) -> Option<NaiveDateTime> {
    now.date()
        .with_day(1)
        .and_then(|first| first.checked_sub_months(Months::new(months_back)))
        .and_then(|month| month.with_day(day))
        .map(|date| date.and_time(time_of_day))
}

/// Store `specs`, answering the `ScheduledInstanceId`s they were minted.
///
/// `PurchaseScheduledInstances` is the operation that buys one; it is still a scaffold under its
/// own issue, so a suite that needs an inventory writes one through the store's own writer, the
/// way the describe suite beside this one does.
fn seed(engine: &engine::InMemoryEngine, specs: Vec<ScheduledInstanceSpec>) -> Vec<String> {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    specs
        .into_iter()
        .map(|spec| {
            guard
                .insert_scheduled_instance(spec)
                .expect("the store holds far fewer purchases than its ceiling")
        })
        .collect()
}

/// The terms the store holds, keyed by id: compared before and after a read, so a report that
/// moved a stored purchase is visible.
fn stored(engine: &engine::InMemoryEngine) -> BTreeMap<String, String> {
    let store = engine.state::<Ec2State>();
    let guard = store.lock();
    guard
        .scheduled_instances
        .iter()
        .map(|(id, record)| {
            (
                id.clone(),
                format!(
                    "{term_start}..{term_end} {slot}h {interval:?} {days:?} {hours}h",
                    term_start = record.spec.term_start_secs,
                    term_end = record.term_end_secs,
                    slot = record.spec.slot_duration_in_hours,
                    interval = record.spec.recurrence.interval,
                    days = record.spec.recurrence.occurrence_day_set,
                    hours = record.total_scheduled_instance_hours,
                ),
            )
        })
        .collect()
}

/// The two timeline members of one purchase: `(nextSlotStartTime, previousSlotEndTime)`, each
/// `None` where the response carries none.
type Timeline = (Option<String>, Option<String>);

/// The [`Timeline`] of every purchase a response reports, keyed by the `ScheduledInstanceId` it
/// reported it for.
fn timelines(case: &str, body: &str) -> BTreeMap<String, Timeline> {
    let parsed = document(case, body);
    set_items(parsed.root_element(), INSTANCE_SET)
        .into_iter()
        .map(|item| {
            (
                child_text(item, "scheduledInstanceId").unwrap_or_default(),
                (
                    child_text(item, "nextSlotStartTime"),
                    child_text(item, "previousSlotEndTime"),
                ),
            )
        })
        .collect()
}

/// Call the operation for the signed Region, asserting it was served, and answer the body.
async fn served(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, ACTION, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    body
}

/// The timeline the response reported for the purchase `id`, or a panic naming the case: a
/// request that named a purchase and was served reports it.
fn timeline_of(case: &str, body: &str, id: &str) -> Timeline {
    timelines(case, body)
        .get(id)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the purchase {id} reported: {body}"))
}

/// The slots the calendar puts in the term that started at `term_start` for a monthly schedule
/// of `interval` months: the term's start, then its start advanced a month at a time, each
/// addition clamped to the last day of a month too short for the day it lands on (as
/// `chrono::NaiveDateTime::checked_add_months` documents), for the months one term covers and
/// never past the end of the term.
fn calendar_slots(term_start: NaiveDateTime, interval: u32) -> Vec<NaiveDateTime> {
    let term_end = term_start + TimeDelta::days(TERM_DURATION_IN_DAYS);
    let step = usize::try_from(interval.max(1)).expect("an interval of a few months");
    (0..=MONTHS_PER_TERM)
        .step_by(step)
        .filter_map(|months| term_start.checked_add_months(Months::new(months)))
        .filter(|slot| *slot <= term_end)
        .collect()
}

/// The two timeline members the schedule `interval` on a term starting at `term_start` has
/// reached at `now`: the first slot the calendar puts ahead of `now`, and the end of the latest
/// one at or before it.
fn calendar_timeline(term_start: NaiveDateTime, interval: u32, now: NaiveDateTime) -> Timeline {
    let slots = calendar_slots(term_start, interval);
    let next = slots.iter().find(|slot| **slot > now).copied();
    let previous = slots
        .iter()
        .rev()
        .find(|slot| **slot <= now)
        .copied()
        .map(|slot| slot + TimeDelta::hours(i64::from(SLOT_DURATION_IN_HOURS)));
    (next.map(iso8601), previous.map(iso8601))
}

/// A term that has RUN OUT reports the end of the LAST slot the calendar put inside it — and a
/// month too short for the day the term started on holds that slot on its own last day rather
/// than holding none, so the slot the term ends on is the one the calendar names.
///
/// Every row starts at a fixed past instant, so each expected value is the calendar's and not
/// the clock's: the suite answers the same whichever day it runs on. The rows span the days of
/// the month a short month cannot hold (29, 30, 31), both kinds of short month (a 30-day month
/// and a 28-day February), and an interval whose last slot lands in a month that DOES have the
/// day, which the rule leaves alone.
#[tokio::test]
async fn a_reported_monthly_slot_falls_on_the_last_day_of_a_month_too_short_for_the_term() {
    let (router, engine) = emulator();

    // (case, the term's start, the interval in months, the end of the term's last slot)
    //
    // Each expected value is the walk of the term written out: the start, a step of `interval`
    // months at a time with the day held inside the month, stopping at the last slot still
    // inside the 365 days the term runs for, plus the six hours one slot runs.
    let rows: Vec<(&str, &str, i32, &str)> = vec![
        (
            // 2024-01-31, +2 months at a time: Mar 31, May 31, Jul 31, Sep 30, Nov 30; Jan 31
            // 2025 is past the term, which ends 2025-01-30.
            "the 31st every second month, ending in a 30-day November",
            "2024-01-31T01:23:45Z",
            2,
            "2024-11-30T07:23:45Z",
        ),
        (
            // 2024-01-31, +4 months at a time: May 31, Sep 30; Jan 31 2025 is past the term.
            "the 31st every fourth month, ending in a 30-day September",
            "2024-01-31T01:23:45Z",
            4,
            "2024-09-30T07:23:45Z",
        ),
        (
            // 2023-05-31, +6 months at a time: Nov 30; May 31 2024 is past the term, which
            // ends 2024-05-30.
            "the 31st every sixth month, ending in a 30-day November",
            "2023-05-31T12:00:00Z",
            6,
            "2023-11-30T18:00:00Z",
        ),
        (
            // 2022-03-29, +11 months: Feb 28 2023, the last slot the term has room for.
            "the 29th every eleventh month, ending in a 28-day February",
            "2022-03-29T22:45:00Z",
            11,
            "2023-03-01T04:45:00Z",
        ),
        (
            // 2021-04-30, +10 months: Feb 28 2022, the last slot the term has room for.
            "the 30th every tenth month, ending in a 28-day February",
            "2021-04-30T06:30:00Z",
            10,
            "2022-02-28T12:30:00Z",
        ),
        (
            // 2023-03-31, +3 months at a time: Jun 30, Sep 30, Dec 31; Mar 31 2024 is past the
            // term, which ends 2024-03-30. The last slot's month HAS a 31st, so the day the
            // term started on is the day it falls on.
            "the 31st every third month, ending in a month that has the day",
            "2023-03-31T00:00:00Z",
            3,
            "2023-12-31T06:00:00Z",
        ),
    ];

    let ids = seed(
        &engine,
        rows.iter()
            .map(|(_, term_start, interval, _)| purchase(parsed(term_start), *interval))
            .collect(),
    );
    let baseline = stored(&engine);

    let body = served(&router, "the terms that ran out", &Vec::new()).await;

    for ((case, term_start, interval, last_slot_end), id) in rows.into_iter().zip(ids) {
        let (next, previous) = timeline_of(case, &body, &id);
        assert_eq!(
            next, None,
            "case {case:?}: a term that has run out starts no further slot, got {next:?}"
        );
        assert_eq!(
            previous.as_deref(),
            Some(last_slot_end),
            "case {case:?}: expected the end of the last slot the term held for a schedule of \
             {interval} month(s) from {term_start}, got {previous:?}"
        );
    }
    assert_eq!(
        stored(&engine),
        baseline,
        "a report writes nothing: expected the store to end where it started at {baseline:?}, \
         got {:?}",
        stored(&engine)
    );
}

/// A RUNNING term reports the slot the clock has reached: the next slot is the first one the
/// calendar puts ahead of now — no month of the interval is left out, so a caller waits no
/// longer than the interval's own months for it — and the previous slot's end is the end of the
/// latest one that has started.
///
/// The term starts on a 31st, a day seven months of the year are too short for, read off the
/// calendar so the row exists in every month the suite can run in; the rows are the interval
/// between the months that hold slots. The term starts half a day away from the current time of
/// day, the time of day every one of its slots falls at, so no slot boundary can fall between
/// this read of the clock and the service's own: nothing here sleeps or waits on the clock.
#[tokio::test]
async fn the_reported_next_monthly_slot_is_the_interval_month_the_clock_has_reached() {
    let (router, engine) = emulator();
    let now = utc(now_secs());
    let now_secs = now.and_utc().timestamp();
    let time_of_day = (now + TimeDelta::hours(12)).time();
    // The newest term the calendar can start on a 31st: within the eight months before now,
    // whichever month the suite runs in, at least four have one.
    let term_start = (1..=OLDEST_TERM_IN_MONTHS)
        .find_map(|months_back| term_start_before(now, months_back, 31, time_of_day))
        .expect("one of the months before now has a 31st");

    let intervals = [1_u32, 2, 3];
    let ids = seed(
        &engine,
        intervals
            .iter()
            .map(|interval| purchase(term_start, i32::try_from(*interval).expect("an interval of a few months")))
            .collect(),
    );
    let baseline = stored(&engine);

    let whole = served(&router, "the running terms", &Vec::new()).await;

    for (interval, id) in intervals.into_iter().zip(ids) {
        let case = format!(
            "the 31st every {interval} month(s), a term starting at {}",
            iso8601(term_start)
        );
        let (next, previous) = timeline_of(&case, &whole, &id);
        assert_eq!(
            (next.clone(), previous.clone()),
            calendar_timeline(term_start, interval, now),
            "case {case:?}: expected the slots the calendar puts in the term, got {next:?} and \
             {previous:?}"
        );

        let start = instant(next.as_ref())
            .unwrap_or_else(|| panic!("case {case:?}: expected a next slot start, got {next:?}"));
        let waited = i64::from(interval) * LONGEST_MONTH_IN_DAYS * SECONDS_PER_DAY;
        assert!(
            start > now_secs && start <= now_secs + waited,
            "case {case:?}: no month of the interval is left out, so the next slot is inside \
             {waited} seconds of {now_secs}, got {start}"
        );

        // The same purchase read by id answers the same timeline as the whole inventory did.
        let one = served(&router, &case, &[p("ScheduledInstanceId.1", id.clone())]).await;
        assert_eq!(
            timeline_of(&case, &one, &id),
            (next, previous),
            "case {case:?}: expected the timeline of the whole report, got {one}"
        );
    }
    assert_eq!(
        stored(&engine),
        baseline,
        "a report writes nothing: expected the store to end where it started at {baseline:?}, \
         got {:?}",
        stored(&engine)
    );
}
