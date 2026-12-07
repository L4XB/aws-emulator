// SPDX-License-Identifier: CC0-1.0

//! Which billing months a credit's validity period covers, in the
//! credit-application pass, end to end over the awsJson1_0 wire.
//!
//! The RULE under test: both periods are HALF-OPEN, so a credit is applied to a
//! billing month's charges only where the two OVERLAP. A billing month's charges
//! accrue from its first instant to the first instant of the month after it
//! (`state::month_period`), and a credit's validity period runs from its
//! `startDate`, "the date the credit becomes valid", up to but not including its
//! `endDate`, "the date the credit expires"
//! (`smithy_query(query="doc",shape="CreditData",member="endDate")`) — the
//! reading `Credit::has_ended` and both writers of the ledger act on: once that
//! instant has been reached the period is closed and the credit can pay for
//! nothing. So a credit covers a month when it becomes valid before the month
//! ends AND (where it expires at all) expires after the month begins; a credit
//! whose period closes exactly at the month's first instant, or opens exactly at
//! the first instant of the month after it, covered no instant of that month and
//! is applied to none of its charges.
//!
//! The rows span what the rule generalises over: which side of the period is
//! placed against the month, and where on the month it falls — a second before
//! each boundary, exactly on it, a second after it, and well outside the month on
//! either side — plus the credit that never expires.
//!
//! The bills, the credit builder and the wire reads are the ones
//! `credit_application.rs`, `credits.rs` and `billing_views.rs` own, so the
//! applications are read back through `GetCreditAllocationHistory` exactly as
//! that suite reads them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use service_com_amazonaws_billing_awsbilling::state as billing_state;

use crate::billing_views::{call, error_code, standalone_emulator_with_engine, ACCOUNT_ID};
use crate::business_support_account_charges::{month_from_now, units};
use crate::credit_application::{
    applications, bill, candidate, record_bill, stored_balance, Application, EC2,
};
use crate::credits::seed;
use crate::rejection_fidelity::message;

/// One second, the finest step a modeled `Timestamp` travels on the wire with,
/// so a row placed one step off a month boundary is a row a client can state.
const SECOND: Duration = Duration::from_secs(1);

/// A day, for placing a period well outside the billing month.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The credit the ledger holds in every row below.
const CREDIT_ID: &str = "1";

/// One row: the case, the instant the credit becomes valid, the instant its
/// period closes (`None` for a credit that does not expire), and whether that
/// period covers the billing month.
type PeriodCase = (&'static str, SystemTime, Option<SystemTime>, bool);

/// The half-open period of `billing_month` as two instants: its first instant,
/// and the first instant of the month after it (`state::month_period`).
fn month_bounds(billing_month: &str) -> (SystemTime, SystemTime) {
    let (start, end) = billing_state::month_period(billing_month).expect("a calendar month");
    (instant(&start), instant(&end))
}

/// A modeled timestamp as the instant it names.
fn instant(at: &::aws_smithy_types::DateTime) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(billing_state::date_time_secs(at) as u64)
}

#[tokio::test]
async fn a_credit_covers_a_billing_month_only_where_the_two_periods_overlap() {
    // A finalized month, so an application comes out of the unused balance and
    // the whole decision is visible in one read.
    let billing_month = month_from_now(-1);
    let (month_start, month_end) = month_bounds(&billing_month);
    let balance_minor = units(50);
    let charge_minor = units(20);
    // The end side, against a credit that became valid well before the month...
    let valid_from = month_start - 10 * DAY;
    let rows: Vec<PeriodCase> = vec![
        (
            "a period that closed well before the month began",
            valid_from,
            Some(month_start - 10 * DAY),
            false,
        ),
        (
            "a period that closed a second before the month began",
            valid_from,
            Some(month_start - SECOND),
            false,
        ),
        (
            "a period that closed at the month's first instant",
            valid_from,
            Some(month_start),
            false,
        ),
        (
            "a period that closed a second into the month",
            valid_from,
            Some(month_start + SECOND),
            true,
        ),
        (
            "a period that closed a second before the month ended",
            valid_from,
            Some(month_end - SECOND),
            true,
        ),
        (
            "a period that closed at the first instant of the next month",
            valid_from,
            Some(month_end),
            true,
        ),
        (
            "a period that closed well after the month ended",
            valid_from,
            Some(month_end + 10 * DAY),
            true,
        ),
        ("a period that never closes", valid_from, None, true),
        // ...and the start side, against a credit that does not expire.
        (
            "a period that opens at the month's first instant",
            month_start,
            None,
            true,
        ),
        (
            "a period that opens a second before the month ended",
            month_end - SECOND,
            None,
            true,
        ),
        (
            "a period that opens at the first instant of the next month",
            month_end,
            None,
            false,
        ),
        (
            "a period that opens well after the month ended",
            month_end + 10 * DAY,
            None,
            false,
        ),
    ];
    for (case, valid_from, closes, covers) in rows {
        let (router, engine) = standalone_emulator_with_engine();
        seed(
            &engine,
            vec![candidate(CREDIT_ID, balance_minor, valid_from, closes, &[])],
        );
        record_bill(
            &engine,
            case,
            bill(ACCOUNT_ID, &billing_month, &[(EC2, charge_minor)], false),
        );

        let expected: Vec<Application> = if covers {
            vec![(
                billing_month.clone(),
                CREDIT_ID.to_string(),
                EC2.to_string(),
                billing_state::amount(charge_minor),
                false,
            )]
        } else {
            Vec::new()
        };
        let reported = applications(&router, case).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the applications {expected:?} for a period that \
             {} the month, got {reported:?}",
            if covers { "covers" } else { "covers none of" }
        );

        let left_minor = if covers {
            balance_minor - charge_minor
        } else {
            balance_minor
        };
        let balance = stored_balance(&engine, CREDIT_ID);
        assert_eq!(
            balance,
            (billing_state::amount(left_minor), None, false),
            "case {case:?}: expected the credit to be left with {left_minor:?} minor units and \
             no exhaustDate, got {balance:?}"
        );
    }
}

#[tokio::test]
async fn the_application_pass_reads_a_closed_period_the_way_the_ledger_writers_do() {
    // One `endDate`, two readers: the pass that would spend the balance on the
    // month that begins where the period closed, and the writer that refuses to
    // move the balance of a credit whose period has closed. They must agree.
    let case = "a period that closed at the billing month's first instant";
    let billing_month = month_from_now(-1);
    let (month_start, _) = month_bounds(&billing_month);
    let balance_minor = units(50);
    let (router, engine) = standalone_emulator_with_engine();
    seed(
        &engine,
        vec![candidate(
            CREDIT_ID,
            balance_minor,
            month_start - 30 * DAY,
            Some(month_start),
            &[],
        )],
    );
    record_bill(
        &engine,
        case,
        bill(ACCOUNT_ID, &billing_month, &[(EC2, units(20))], false),
    );

    let reported = applications(&router, case).await;
    assert_eq!(
        reported,
        Vec::new(),
        "case {case:?}: expected a credit whose period closed where the month began to be \
         applied to nothing, got {reported:?}"
    );

    let (status, body) = call(
        &router,
        "SplitCredit",
        &json!({
            "creditId": CREDIT_ID,
            "portions": [{ "amount": "25.00" }, { "amount": "25.00" }],
        }),
    )
    .await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected HTTP 409 for a credit that has ended, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "case {case:?}: expected ConflictException, got {body:?}"
    );
    assert_eq!(
        message(&body),
        "You can't split a credit that has ended.",
        "case {case:?}: expected the sentence for this state, got {body:?}"
    );

    let balance = stored_balance(&engine, CREDIT_ID);
    assert_eq!(
        balance,
        (billing_state::amount(balance_minor), None, false),
        "case {case:?}: expected the whole balance to be left where it was, got {balance:?}"
    );
}
