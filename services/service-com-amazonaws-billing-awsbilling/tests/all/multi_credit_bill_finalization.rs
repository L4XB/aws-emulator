// SPDX-License-Identifier: CC0-1.0

//! One pass over a finalized bill finalizes EVERY credit that had applied to its
//! charges, read back over the awsJson1_0 wire.
//!
//! The RULE under test: the credit-application pass that sees a bill recorded as
//! finalized finalizes the application of every credit that had applied to that
//! bill while it was in flight — each such amount comes out of that credit's own
//! unused balance (`remainingAmount`) and its entry stops reporting an in-flight
//! bill — so the pass owes nothing to a later one, however many credits paid the
//! same charge between them; running it again over the same bills and credits
//! then records and consumes nothing.
//!
//! The rows span what the rule generalises over: how many credits hold an
//! application to one charge (two, three), how the charge is divided between
//! them (exactly spending each, leaving the last one partly spent, leaving a
//! credit nothing to pay), a charge the credits cannot cover between them, and
//! several credits spread over the charges of more than one service of the same
//! bill.
//!
//! The expected division is computed from the row's bill and balances by the
//! rule itself (`expected_split`), so a row states its world and not its answer,
//! and the applications and balances are read back through
//! `GetCreditAllocationHistory` and `GetCredits`. The bills are recorded in state
//! the way every other Support charge suite of this crate records them
//! (`record_support_eligible_spend`), since no operation of this service bills
//! usage.

use std::collections::BTreeMap;
use std::time::SystemTime;

use service_com_amazonaws_billing_awsbilling::state as billing_state;

use crate::billing_views::{standalone_emulator_with_engine, ACCOUNT_ID};
use crate::business_support_account_charges::{month_from_now, units};
use crate::credit_application::{
    after, applications, before, bill, candidate, record_bill, reported_credit, Application, EC2,
    LAMBDA, S3,
};
use crate::credits::seed;

/// One row: the case, the balances of the credits the ledger holds (in the order
/// the pass takes them), and the bill's per-service charges — everything in the
/// minor units the money arithmetic of this service works on.
type FinalizationCase = (&'static str, Vec<i64>, Vec<(&'static str, i64)>);

/// The `creditId` of the credit at `index` of a row's ledger.
///
/// The modeled `CreditId` is `^[0-9]+$` read as a number, and every credit a row
/// seeds is alike in each attribute that orders two credits, so these ids ARE
/// the order the pass applies them in.
fn credit_id(index: usize) -> String {
    (index + 1).to_string()
}

/// How the rule divides the bill's charges between the credits: the charges in
/// ascending service order, each paid by the credits in the order the pass takes
/// them, every credit up to the balance it has left.
///
/// Keyed by the credit's position in the ledger and the service it paid for, so
/// the map's own ascending order is the order the applications are stored in.
fn expected_split(
    lines: &[(&str, i64)],
    balances: &[i64],
) -> BTreeMap<(usize, String), i64> {
    let mut charges: BTreeMap<String, i64> = BTreeMap::new();
    for (service, charge_minor) in lines {
        *charges.entry((*service).to_string()).or_default() += *charge_minor;
    }
    let mut left = balances.to_vec();
    let mut split = BTreeMap::new();
    for (service, charge_minor) in charges {
        let mut uncovered = charge_minor;
        for (index, balance) in left.iter_mut().enumerate() {
            let payment = uncovered.min(*balance);
            if payment <= 0 {
                continue;
            }
            *balance -= payment;
            uncovered -= payment;
            split.insert((index, service.clone()), payment);
        }
    }
    split
}

/// That division as the entries `GetCreditAllocationHistory` reports: one
/// billing month's entries are walked in reverse key order, which is the reverse
/// of the (credit, service) order they are stored in.
fn expected_applications(
    billing_month: &str,
    split: &BTreeMap<(usize, String), i64>,
    in_flight: bool,
) -> Vec<Application> {
    split
        .iter()
        .rev()
        .map(|((index, service), applied_minor)| {
            (
                billing_month.to_string(),
                credit_id(*index),
                service.clone(),
                billing_state::amount(*applied_minor),
                in_flight,
            )
        })
        .collect()
}

/// What each credit of a row applied to the bill in total, across its services.
fn applied_totals(split: &BTreeMap<(usize, String), i64>, credits: usize) -> Vec<i64> {
    let mut applied = vec![0_i64; credits];
    for ((index, _), applied_minor) in split {
        applied[*index] += *applied_minor;
    }
    applied
}

/// Every credit that applied to an in-flight bill is finalized by the ONE pass
/// that sees that bill recorded as finalized: what the estimated balance had
/// taken comes out of each credit's unused balance, every entry stops reporting
/// an in-flight bill, and no amount applied changes. A further pass over the
/// same bills and credits then changes nothing at all.
#[tokio::test]
async fn one_pass_finalizes_every_credit_applied_to_the_bill() {
    let billing_month = month_from_now(-1);
    let rows: Vec<FinalizationCase> = vec![
        (
            "two credits that pay one charge between them, spending both",
            vec![units(60), units(40)],
            vec![(EC2, units(100))],
        ),
        (
            "three credits paying one charge, the last of them partly spent",
            vec![units(30), units(30), units(30)],
            vec![(EC2, units(70))],
        ),
        (
            "a third credit the charge left nothing for",
            vec![units(40), units(40), units(40)],
            vec![(EC2, units(80))],
        ),
        (
            "a charge the credits cannot cover between them",
            vec![units(10), units(10)],
            vec![(LAMBDA, units(100))],
        ),
        (
            "two credits spread over the charges of two services",
            vec![units(50), units(50)],
            vec![(EC2, units(30)), (S3, units(40))],
        ),
        (
            "two credits over two services, one charged on two lines",
            vec![units(25), units(25)],
            vec![(S3, units(10)), (EC2, units(20)), (S3, units(5))],
        ),
    ];
    for (case, balances, lines) in rows {
        let (router, engine) = standalone_emulator_with_engine();
        // One instant for every credit, so the credits of a row differ in their
        // id alone and the order the pass takes them in is the row's own.
        let now = SystemTime::now();
        seed(
            &engine,
            balances
                .iter()
                .enumerate()
                .map(|(index, balance)| {
                    candidate(
                        &credit_id(index),
                        *balance,
                        before(now, 400),
                        Some(after(now, 400)),
                        &[],
                    )
                })
                .collect(),
        );
        let split = expected_split(&lines, &balances);
        let applied = applied_totals(&split, balances.len());

        // The bill while it is still in flight: each credit's application
        // reduces its estimated balance only.
        record_bill(&engine, case, bill(ACCOUNT_ID, &billing_month, &lines, true));
        assert_eq!(
            applications(&router, case).await,
            expected_applications(&billing_month, &split, true),
            "case {case:?}: expected the in-flight bill's charges to be paid by the credits in \
             order"
        );
        for (index, balance) in balances.iter().enumerate() {
            let credit_id = credit_id(index);
            let reported = reported_credit(&router, case, &credit_id).await;
            assert_eq!(
                reported["remainingAmount"]["currencyAmount"].as_str(),
                Some(billing_state::amount(*balance).as_str()),
                "case {case:?}: credit {credit_id:?}: expected an application to an in-flight \
                 bill to leave the unused balance whole, got {reported}"
            );
            let expected_estimated =
                (applied[index] > 0).then(|| billing_state::amount(balance - applied[index]));
            assert_eq!(
                reported["estimatedAmount"]["currencyAmount"].as_str(),
                expected_estimated.as_deref(),
                "case {case:?}: credit {credit_id:?}: expected the estimated balance to carry \
                 what the in-flight bill took, got {reported}"
            );
            assert!(
                reported["exhaustDate"].is_null(),
                "case {case:?}: credit {credit_id:?}: expected no exhaustDate while the bill it \
                 went to is in flight, got {reported}"
            );
        }

        // The SAME bill, now finalized: one pass settles every credit that had
        // applied to it. Recorded a second time, the pass runs again over the
        // same bills and credits and so records and consumes nothing.
        for pass in [
            "the pass that sees the bill finalized",
            "the same pass run again",
        ] {
            record_bill(
                &engine,
                case,
                bill(ACCOUNT_ID, &billing_month, &lines, false),
            );
            let case = format!("{case} / {pass}");
            assert_eq!(
                applications(&router, &case).await,
                expected_applications(&billing_month, &split, false),
                "case {case:?}: expected every credit's application to the bill to be finalized, \
                 keeping the amount it applied"
            );
            for (index, balance) in balances.iter().enumerate() {
                let credit_id = credit_id(index);
                let reported = reported_credit(&router, &case, &credit_id).await;
                assert_eq!(
                    reported["remainingAmount"]["currencyAmount"].as_str(),
                    Some(billing_state::amount(balance - applied[index]).as_str()),
                    "case {case:?}: credit {credit_id:?}: expected the finalized application to \
                     come out of the unused balance, got {reported}"
                );
                assert!(
                    reported["estimatedAmount"].is_null(),
                    "case {case:?}: credit {credit_id:?}: expected no estimated balance once no \
                     bill it paid is in flight, got {reported}"
                );
                assert_eq!(
                    !reported["exhaustDate"].is_null(),
                    applied[index] > 0 && applied[index] == *balance,
                    "case {case:?}: credit {credit_id:?}: expected an exhaustDate exactly for a \
                     credit the finalized bill left nothing of, got {reported}"
                );
            }
        }
    }
}
