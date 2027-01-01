// SPDX-License-Identifier: CC0-1.0

//! Where each metering operation's backdating band ENDS, over the wire.
//!
//! Both operations hold a reported instant to a span of backdating, and each model words
//! the end of that span for itself: `MeterUsage` — "If you submit records more than six
//! hours after events occur, the records won't be accepted" — so a record exactly six
//! hours after its event is not yet more than six hours after it and is accepted, while
//! `BatchMeterUsage` — "Usage records aren't accepted 24 hours or more after an event" —
//! already counts a record exactly 24 hours after its event as 24 hours or more after it
//! and refuses it. The rows below drive both bands from an hour inside to an hour past,
//! through the second at each edge, so the one comparison the two operations share cannot
//! drift onto one wording for both.
//!
//! A `BatchMeterUsage` record carries a SECOND documented bound beside the band: usage
//! dated in a billing month that has ended is accepted only while that month's 6-hour
//! grace period runs (`UsageRecord$Timestamp` — "At the end of each billing cycle, you
//! have a 6-hour grace period to submit usage records for the previous billing month
//! before 06:00 UTC on the first day of the next month"). An instant inside the band can
//! therefore be refused for the cycle instead, whenever the call lands on the first day of
//! a month past that grace — so each row's expectation is read off BOTH bounds
//! ([`past_the_billing_grace`]) rather than off the band alone, which is what
//! makes these rows answer the same on every day of the calendar.

use serde_json::{json, Value};

use service_com_amazonaws_marketplacemetering_awsmpmeteringservice::state::BILLING_CYCLE_GRACE_SECS;

use super::*;

/// One row: the operation, how old the reported instant is, and whether the call must be
/// refused as out of range.
struct EdgeRow {
    case: &'static str,
    operation: &'static str,
    /// The reported instant's age in seconds, as of the second the handler reads.
    age_secs: i64,
    refused: bool,
}

/// What one call answered, together with the whole second the handler judged it in.
struct Answered {
    status: u16,
    body: Value,
    /// The epoch second the handler's own clock read, proven by reading the clock either
    /// side of the call and finding the same second.
    now: i64,
    engine: Arc<engine::InMemoryEngine>,
}

/// How many attempts a call gets at landing inside one whole second. The handler reads
/// its own clock, so a call that straddles a second boundary judges an age one second
/// larger than the row asked for; such an attempt is not judged at all, it is retried.
/// An attempt crossing a boundary is the exception, so this many is generous.
const ATTEMPTS: u32 = 64;

/// Call one operation with a body built against the handler's own second, retrying until
/// the clock read either side of the call agrees on that second.
///
/// Each attempt runs against a store of its own, so a retried call meets a ledger that
/// holds no usage and is judged on its instant alone.
async fn answered_at_an_age<F>(case: &str, operation: &str, body_for: F) -> Answered
where
    F: Fn(i64) -> Value,
{
    for _ in 0..ATTEMPTS {
        let (router, engine) = seeded();
        let before = now_secs();
        let body = body_for(before);
        let (status, answered) = call(&router, operation, &body).await;
        let after = now_secs();
        if before == after {
            return Answered {
                status,
                body: answered,
                now: before,
                engine,
            };
        }
    }
    panic!("case {case:?}: {operation} never ran inside a single whole second in {ATTEMPTS} attempts");
}

/// The rows differ along what the rule generalises over: the operation whose documented
/// wording decides the edge, and the distance from that edge (an hour inside, a second
/// inside, the edge second itself, a second past, an hour past).
fn edge_rows() -> Vec<EdgeRow> {
    vec![
        EdgeRow {
            case: "MeterUsage, an hour inside the band",
            operation: "MeterUsage",
            age_secs: METER_USAGE_BACKDATING_SECS - 3600,
            refused: false,
        },
        EdgeRow {
            case: "MeterUsage, one second inside the band",
            operation: "MeterUsage",
            age_secs: METER_USAGE_BACKDATING_SECS - 1,
            refused: false,
        },
        EdgeRow {
            // "more than six hours after events occur" — exactly six hours is not more.
            case: "MeterUsage, exactly at the band's edge",
            operation: "MeterUsage",
            age_secs: METER_USAGE_BACKDATING_SECS,
            refused: false,
        },
        EdgeRow {
            case: "MeterUsage, one second past the band",
            operation: "MeterUsage",
            age_secs: METER_USAGE_BACKDATING_SECS + 1,
            refused: true,
        },
        EdgeRow {
            case: "MeterUsage, an hour past the band",
            operation: "MeterUsage",
            age_secs: METER_USAGE_BACKDATING_SECS + 3600,
            refused: true,
        },
        EdgeRow {
            case: "BatchMeterUsage, an hour inside the band",
            operation: "BatchMeterUsage",
            age_secs: BATCH_METER_USAGE_BACKDATING_SECS - 3600,
            refused: false,
        },
        EdgeRow {
            case: "BatchMeterUsage, one second inside the band",
            operation: "BatchMeterUsage",
            age_secs: BATCH_METER_USAGE_BACKDATING_SECS - 1,
            refused: false,
        },
        EdgeRow {
            // "aren't accepted 24 hours or more after an event" — exactly 24 hours is
            // already 24 hours or more.
            case: "BatchMeterUsage, exactly at the band's edge",
            operation: "BatchMeterUsage",
            age_secs: BATCH_METER_USAGE_BACKDATING_SECS,
            refused: true,
        },
        EdgeRow {
            case: "BatchMeterUsage, one second past the band",
            operation: "BatchMeterUsage",
            age_secs: BATCH_METER_USAGE_BACKDATING_SECS + 1,
            refused: true,
        },
        EdgeRow {
            case: "BatchMeterUsage, an hour past the band",
            operation: "BatchMeterUsage",
            age_secs: BATCH_METER_USAGE_BACKDATING_SECS + 3600,
            refused: true,
        },
    ]
}

/// One request reporting usage at `timestamp`, in the form the named operation takes.
fn request_at(operation: &str, timestamp: i64) -> Value {
    match operation {
        "MeterUsage" => meter_usage_request(DIMENSIONS[2], timestamp, &json!({"UsageQuantity": 1})),
        "BatchMeterUsage" => json!({
            "ProductCode": PRODUCT,
            "UsageRecords": [
                record_naming(timestamp, None, Some(CUSTOMER_BY_ACCOUNT), DIMENSIONS[0]),
            ],
        }),
        other => panic!("{other} is not one of the two metering operations"),
    }
}

/// The instants every stored metering record reports.
fn ledger_instants(engine: &engine::InMemoryEngine) -> Vec<i64> {
    engine
        .state::<MeteringState>()
        .lock()
        .metering_records
        .iter()
        .map(|record| record.timestamp_secs)
        .collect()
}

/// Whether the BILLING CYCLE refuses `timestamp` as of `now`, whatever the backdating band
/// this row drives says.
///
/// `UsageRecord$Timestamp`: "At the end of each billing cycle, you have a 6-hour grace
/// period to submit usage records for the previous billing month before 06:00 UTC on the
/// first day of the next month" — a rule `BatchMeterUsage`'s window carries and
/// `MeterUsage`'s does not, asserted on its own in this crate's window tests. It is written
/// out from that sentence here, rather than asked of the code under test, so a row whose
/// instant happens to fall in the month before the one the suite runs in still states what
/// the documented rules TOGETHER give: for most of a month nothing here changes, and in the
/// hours after a month turns over an instant a day old belongs to a month that has closed.
fn past_the_billing_grace(operation: &str, timestamp: i64, now: i64) -> bool {
    use ::chrono::Datelike;

    if operation != "BatchMeterUsage" {
        return false;
    }
    let Some(month_start) = ::chrono::DateTime::from_timestamp(now, 0)
        .and_then(|at| at.date_naive().with_day(1))
        .map(|first| {
            first
                .and_time(::chrono::NaiveTime::MIN)
                .and_utc()
                .timestamp()
        })
    else {
        return false;
    };
    timestamp < month_start && now >= month_start + BILLING_CYCLE_GRACE_SECS
}

/// A reported instant is accepted up to the end of its OWN operation's band and refused
/// from there on, with the end of the band decided by how that operation's model words
/// it — so the edge second is metered by `MeterUsage` and answered
/// `TimestampOutOfBoundsException` by `BatchMeterUsage`.
#[tokio::test]
async fn each_band_ends_where_its_own_operation_documents_it() {
    for row in edge_rows() {
        let case = row.case;
        let answered = answered_at_an_age(case, row.operation, |now| {
            request_at(row.operation, now - row.age_secs)
        })
        .await;
        let timestamp = answered.now - row.age_secs;
        let body = &answered.body;
        // The band is what the row drives, and the billing cycle is a second rule over the
        // same instant: an instant inside the band still belongs to a month that may have
        // closed, which is a refusal whatever the band says.
        let refused = row.refused || past_the_billing_grace(row.operation, timestamp, answered.now);

        if refused {
            assert_eq!(
                answered.status, 400,
                "case {case:?}: expected HTTP 400, got {}: {body}",
                answered.status
            );
            assert!(
                error_code(body).contains("TimestampOutOfBoundsException"),
                "case {case:?}: expected TimestampOutOfBoundsException, got {}",
                error_code(body)
            );
            let expected = format!(
                "Timestamp {} is out of allowed range",
                utc_instant_text(timestamp)
            );
            assert_eq!(
                error_message(body),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(body)
            );
            let stored = ledger_instants(&answered.engine);
            assert!(
                stored.is_empty(),
                "case {case:?}: a refused call meters nothing, got {stored:?}"
            );
            continue;
        }

        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected HTTP 200, got {}: {body}",
            answered.status
        );
        let id = match row.operation {
            "MeterUsage" => metering_record_id(case, body),
            _ => {
                let result = &body["Results"][0];
                assert_eq!(
                    result.get("Status").and_then(Value::as_str),
                    Some("Success"),
                    "case {case:?}: a record inside the band is honored, got {body}"
                );
                metering_record_id_of(case, result)
            }
        };
        assert!(
            !id.is_empty(),
            "case {case:?}: a metered record carries an id, got {body}"
        );
        let stored = ledger_instants(&answered.engine);
        assert_eq!(
            stored,
            vec![timestamp],
            "case {case:?}: the ledger holds the instant that was metered, got {stored:?}"
        );
    }
}
