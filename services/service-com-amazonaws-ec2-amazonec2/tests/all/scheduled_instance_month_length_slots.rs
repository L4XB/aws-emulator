// SPDX-License-Identifier: CC0-1.0

//! Where a MONTHLY Scheduled Instance's schedule has got to, across months of unequal length.
//!
//! RULE pinned here: **a monthly recurrence that names no day of the month is anchored on the
//! TERM — every `Interval`th month on the day of the month the term started — so a month too
//! short to have that day holds the slot on its LAST day, and the schedule keeps its cadence:
//! the next slot of such a schedule is never further off than the interval's longest span.**
//! A recurrence that NAMES a day asks for that day of the month and nothing else ("For a
//! monthly schedule, this is one or more days of the month (1-31)" —
//! `smithy_query(query="shape", shape="ScheduledInstanceRecurrenceRequest")`, member
//! `OccurrenceDays`), so a month that does not have it holds no slot at all; the rows below
//! carry both cases, because what tells them apart is whether the request named the day.
//!
//! The rows are read off the store's own projection of a purchase
//! (`scheduled_instance_slot_boundaries`), which is what `DescribeScheduledInstances` reports
//! its two timeline members from (`scheduled_instance_view`), at instants this suite NAMES:
//! the rule is about the calendar, so a row picks the month boundary it crosses rather than
//! waiting for the host's clock to reach one — on a host whose today never crosses a short
//! month the rule would otherwise go untested. `tests/all/scheduled_instances` owns the same
//! two members end to end, over the wire, at the instant of the read.
//!
//! The rows span what the rule generalises over: the length of the month the slot falls in (a
//! 28-day February, a 29-day leap February, a 30-day month and a 31-day month), the day of the
//! month the term is anchored on (the 29th, the 30th, the 31st), an interval of one month and
//! of three, and whether the recurrence names its day (anchored, named, and named from the end
//! of the month).

use ::chrono::{Datelike, NaiveDateTime};

use service_com_amazonaws_ec2_amazonec2 as ec2;

use ec2::ops::types::ScheduledInstanceRecurrence;
use ec2::state::{
    scheduled_instance_slot_boundaries, ComAmazonawsEc2Amazonec2State as Ec2State,
    ScheduledInstanceSpec, SCHEDULED_INSTANCE_FREQUENCY_MONTHLY,
};

/// The zone the purchases are made in, which is what says which Region holds them.
const ZONE: &str = "us-west-2a";

/// The platform and network platform every row buys on; no row varies either.
const PLATFORM: &str = "Linux/UNIX";
const NETWORK_PLATFORM: &str = "EC2-VPC";

/// The instance type every row buys: "You can specify one of the C3, C4, M4, or R3 instance
/// types" (`ScheduledInstanceAvailability$InstanceType`).
const INSTANCE_TYPE: &str = "c4.large";

/// The form an instant is written in here, which is the one `NaiveDateTime` reads.
const INSTANT_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// The longest a month is, which is the longest a monthly period can be.
const LONGEST_MONTH_IN_DAYS: i64 = 31;

/// One row: what it is called, when the term started, the recurrence, when the schedule is
/// read, and the slot the read must report next.
struct Row {
    case: &'static str,
    term_start: &'static str,
    recurrence: ScheduledInstanceRecurrence,
    read_at: &'static str,
    next_slot: &'static str,
    /// The interval in months, or `None` for a row whose recurrence names its day — the
    /// cadence bound belongs to the anchored case, which is what it is a rule about.
    interval_months: Option<i64>,
}

/// The instant `text` names, in seconds since the Unix epoch.
fn at(text: &str) -> i64 {
    NaiveDateTime::parse_from_str(text, INSTANT_FORMAT)
        .unwrap_or_else(|error| panic!("{text:?} names an instant: {error}"))
        .and_utc()
        .timestamp()
}

/// The recurrence a purchase repeats on, as the search that offered it reported it.
fn monthly(interval: i32, days: &[i32], relative_to_end: bool) -> ScheduledInstanceRecurrence {
    ScheduledInstanceRecurrence {
        frequency: Some(SCHEDULED_INSTANCE_FREQUENCY_MONTHLY.to_string()),
        interval: Some(interval),
        occurrence_day_set: (!days.is_empty()).then(|| days.to_vec()),
        occurrence_relative_to_end: Some(relative_to_end),
        occurrence_unit: (!days.is_empty()).then(|| "DayOfMonth".to_string()),
    }
}

/// Store one purchase on `row`'s terms and answer the slot boundaries the store reports for it
/// at `row`'s reading instant: `(the next slot's start, the previous slot's end)`.
fn boundaries(row: &Row) -> (Option<i64>, Option<i64>) {
    let engine = engine::InMemoryEngine::new();
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let term_start = at(row.term_start);
    let id = guard
        .insert_scheduled_instance(ScheduledInstanceSpec {
            availability_zone: ZONE.to_string(),
            instance_type: INSTANCE_TYPE.to_string(),
            platform: PLATFORM.to_string(),
            network_platform: NETWORK_PLATFORM.to_string(),
            instance_count: 1,
            hourly_price: "0.095".to_string(),
            slot_duration_in_hours: 6,
            recurrence: row.recurrence.clone(),
            term_start_secs: term_start,
            purchased_at_secs: term_start - SECONDS_PER_DAY,
        })
        .expect("the store holds far fewer purchases than its ceiling");
    let record = guard
        .scheduled_instances
        .get(&id)
        .expect("the purchase just stored is in the store");
    scheduled_instance_slot_boundaries(record, at(row.read_at))
}

#[test]
fn a_monthly_schedule_reaches_a_slot_in_every_month_the_interval_selects() {
    let rows = vec![
        Row {
            // The term's 29th; February 2027 is 28 days long, so the quarter's slot is its
            // last day rather than no slot at all.
            case: "every third month from a 29th, into a 28-day February",
            term_start: "2026-08-29T09:00:00",
            recurrence: monthly(3, &[], false),
            read_at: "2026-12-07T00:00:00",
            next_slot: "2027-02-28T09:00:00",
            interval_months: Some(3),
        },
        Row {
            // February 2028 is a leap February, so the 29th IS there and is the slot.
            case: "every third month from a 29th, into a 29-day February",
            term_start: "2027-11-29T07:15:00",
            recurrence: monthly(3, &[], false),
            read_at: "2028-01-10T00:00:00",
            next_slot: "2028-02-29T07:15:00",
            interval_months: Some(3),
        },
        Row {
            // The term's 31st into a 30-day month.
            case: "every month from a 31st, into a 30-day month",
            term_start: "2026-03-31T18:30:00",
            recurrence: monthly(1, &[], false),
            read_at: "2026-04-15T00:00:00",
            next_slot: "2026-04-30T18:30:00",
            interval_months: Some(1),
        },
        Row {
            // ... and on into the next 31-day month, which keeps the 31st itself.
            case: "every month from a 31st, into a 31-day month",
            term_start: "2026-03-31T18:30:00",
            recurrence: monthly(1, &[], false),
            read_at: "2026-05-01T00:00:00",
            next_slot: "2026-05-31T18:30:00",
            interval_months: Some(1),
        },
        Row {
            // The term's 30th into February, which has no 30th in any year.
            case: "every month from a 30th, into February",
            term_start: "2027-12-30T23:45:00",
            recurrence: monthly(1, &[], false),
            read_at: "2028-02-01T00:00:00",
            next_slot: "2028-02-29T23:45:00",
            interval_months: Some(1),
        },
        Row {
            // A NAMED 31st: April has none, so the next slot is May's.
            case: "every month on a named 31st, which April does not have",
            term_start: "2026-03-01T12:00:00",
            recurrence: monthly(1, &[31], false),
            read_at: "2026-04-02T00:00:00",
            next_slot: "2026-05-31T12:00:00",
            interval_months: None,
        },
        Row {
            // A day counted from the end of the month is the day that far back from its last,
            // so the first from the end is whatever last day the month has.
            case: "every month on the last day, counted from the end",
            term_start: "2026-03-01T12:00:00",
            recurrence: monthly(1, &[1], true),
            read_at: "2026-04-02T00:00:00",
            next_slot: "2026-04-30T12:00:00",
            interval_months: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let (next, previous) = boundaries(row);
        let expected = at(row.next_slot);
        assert_eq!(
            next,
            Some(expected),
            "case {case:?}: expected the next slot at {} ({expected}), got {next:?}",
            row.next_slot
        );
        let next = next.unwrap_or_default();
        let read_at = at(row.read_at);
        assert!(
            next > read_at,
            "case {case:?}: the next slot has not started yet, expected later than {read_at}, \
             got {next}"
        );
        // Every slot starts at the time of day the term started at, whatever day of the month
        // it falls on.
        let term_start = at(row.term_start);
        assert_eq!(
            (next - term_start).rem_euclid(SECONDS_PER_DAY),
            0,
            "case {case:?}: expected a slot at the term's own time of day, got {next} against a \
             term starting at {term_start}"
        );
        // An anchored schedule holds a slot in every period its interval selects, so the wait
        // for the next one is never longer than that many months of the longest length.
        if let Some(months) = row.interval_months {
            let longest = months * LONGEST_MONTH_IN_DAYS * SECONDS_PER_DAY;
            assert!(
                next - read_at <= longest,
                "case {case:?}: expected the next slot inside {longest} seconds of {read_at}, \
                 got {next}"
            );
        }
        // The slot before the next one has started, so its end is reported too: a read that
        // found the next slot cannot be before the term's first.
        assert!(
            previous.is_some_and(|previous| previous <= next),
            "case {case:?}: expected the previous slot to end no later than the next one starts \
             ({next}), got {previous:?}"
        );
    }

    // The anchored rows above are about the day of the month; the day the slot lands on is the
    // term's own day, or the month's last day when the month is too short to have it.
    for row in rows.iter().filter(|row| row.interval_months.is_some()) {
        let case = row.case;
        let slot = NaiveDateTime::parse_from_str(row.next_slot, INSTANT_FORMAT)
            .expect("the row's slot names an instant");
        let term = NaiveDateTime::parse_from_str(row.term_start, INSTANT_FORMAT)
            .expect("the row's term start names an instant");
        let last_day_of_slot_month = slot
            .date()
            .with_day(1)
            .and_then(|first| first.checked_add_months(::chrono::Months::new(1)))
            .and_then(|next| next.checked_sub_days(::chrono::Days::new(1)))
            .map(|last| last.day())
            .expect("a month has a last day");
        let expected_day = term.day().min(last_day_of_slot_month);
        assert_eq!(
            slot.day(),
            expected_day,
            "case {case:?}: expected the slot on day {expected_day} of its month, got {}",
            slot.day()
        );
    }
}
