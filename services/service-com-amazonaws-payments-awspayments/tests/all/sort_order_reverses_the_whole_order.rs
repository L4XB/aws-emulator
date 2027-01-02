// SPDX-License-Identifier: CC0-1.0

//! What `ListFinancialRecords`' `sortOrder` orders, when several records share one
//! issue instant.
//!
//! `ListFinancialRecordsRequest$sortOrder` documents `DESCENDING` as "returns the
//! newest records first" and `ASCENDING` as "returns the oldest records first", and
//! nothing in the model makes `FinancialRecord$issuedAt` unique, so the order each
//! one answers in has to be one total order read in the two directions: the listing
//! under one order is the listing under the other read backwards, ties included.
//! These cases install inventories whose records tie in different shapes — no tie, a
//! pair, a triple, every record at one instant, several tied groups, a tie across the
//! two record types — and check both answers against the order the rule states.

use serde_json::{json, Value};

use crate::payments_harness::{credit_memo, ids, invoice, Emulator};

use service_com_amazonaws_payments_awspayments::state::{DueStatus, FinancialRecordStatus};

const LIST: &str = "ListFinancialRecords";

/// Both record types, as a request's required `types` names them.
const BOTH_TYPES: [&str; 2] = ["INVOICE", "CREDIT_MEMO"];

/// The merchant of record every record a case installs is issued by: these cases
/// reason about order, not about who issued what.
const MERCHANT: &str = "Amazon Web Services, Inc.";

/// One record a case holds: the ID Amazon Web Services issued for it (matching
/// `FinancialRecordId`'s modelled pattern), the instant it was issued at, and whether
/// it is a credit memo rather than an invoice.
struct Seeded {
    id: &'static str,
    issued_secs: i64,
    is_credit_memo: bool,
}

/// An invoice in this inventory.
const fn inv(id: &'static str, issued_secs: i64) -> Seeded {
    Seeded {
        id,
        issued_secs,
        is_credit_memo: false,
    }
}

/// A credit memo in this inventory.
const fn memo(id: &'static str, issued_secs: i64) -> Seeded {
    Seeded {
        id,
        issued_secs,
        is_credit_memo: true,
    }
}

/// One case: the inventory it holds, and the tie shape that inventory spans.
struct Case {
    name: &'static str,
    records: &'static [Seeded],
}

/// An arbitrary instant the cases hang their inventories off; the rule is about the
/// order of instants, not about any particular one.
const ANCHOR: i64 = 1_700_000_000;

/// Inventories along what the rule generalises over: how many records share an
/// instant, how many groups of them there are, whether the ID order agrees with the
/// order the records were installed in, and which types the tied records are.
const CASES: &[Case] = &[
    Case {
        name: "no tie: every record at its own instant",
        records: &[
            inv("INV-2001-0000-0000-0001", ANCHOR),
            inv("INV-2001-0000-0000-0002", ANCHOR + 86_400),
            memo("CM-2001-0000-0003", ANCHOR + 172_800),
        ],
    },
    Case {
        name: "one tied pair, installed in ID order",
        records: &[
            inv("INV-2002-0000-0000-0001", ANCHOR),
            inv("INV-2002-0000-0000-0002", ANCHOR),
            inv("INV-2002-0000-0000-0003", ANCHOR + 86_400),
        ],
    },
    Case {
        name: "one tied pair, installed against ID order",
        records: &[
            inv("INV-2003-0000-0000-0009", ANCHOR),
            inv("INV-2003-0000-0000-0002", ANCHOR),
            inv("INV-2003-0000-0000-0005", ANCHOR - 86_400),
        ],
    },
    Case {
        name: "a tied triple",
        records: &[
            inv("INV-2004-0000-0000-0003", ANCHOR),
            inv("INV-2004-0000-0000-0001", ANCHOR),
            inv("INV-2004-0000-0000-0002", ANCHOR),
            inv("INV-2004-0000-0000-0004", ANCHOR + 1),
        ],
    },
    Case {
        name: "every record at one instant",
        records: &[
            inv("INV-2005-0000-0000-0004", ANCHOR),
            inv("INV-2005-0000-0000-0001", ANCHOR),
            memo("CM-2005-0000-0003", ANCHOR),
            inv("INV-2005-0000-0000-0002", ANCHOR),
        ],
    },
    Case {
        name: "two tied groups at two instants",
        records: &[
            inv("INV-2006-0000-0000-0002", ANCHOR),
            inv("INV-2006-0000-0000-0001", ANCHOR),
            inv("INV-2006-0000-0000-0004", ANCHOR + 3_600),
            inv("INV-2006-0000-0000-0003", ANCHOR + 3_600),
        ],
    },
    Case {
        name: "a tie across the two record types",
        records: &[
            memo("CM-2007-0000-0002", ANCHOR),
            inv("INV-2007-0000-0000-0001", ANCHOR),
            memo("CM-2007-0000-0001", ANCHOR + 86_400),
        ],
    },
];

/// An emulator holding exactly `records` and nothing else.
fn emulator_holding(records: &[Seeded]) -> Emulator {
    let emulator = Emulator::empty();
    emulator.seed_records(
        records
            .iter()
            .map(|seeded| {
                if seeded.is_credit_memo {
                    credit_memo(
                        seeded.id,
                        &format!("AWSCM-{}", seeded.id),
                        MERCHANT,
                        "USD",
                        (10_000, 0, 0, 0),
                        FinancialRecordStatus::Outstanding,
                        seeded.issued_secs,
                    )
                } else {
                    invoice(
                        seeded.id,
                        &format!("AWSINV-{}", seeded.id),
                        MERCHANT,
                        "USD",
                        (10_000, 0, 0, 0),
                        FinancialRecordStatus::Outstanding,
                        Some(DueStatus::Due),
                        seeded.issued_secs,
                    )
                }
            })
            .collect(),
    );
    emulator
}

/// The IDs a listing returns for `body`, paging to the end with `page_size` records a
/// page.
async fn listed_ids(emulator: &Emulator, body: &Value, page_size: usize) -> Vec<String> {
    let held = emulator.held_records().len();
    let mut seen = Vec::new();
    let mut next_token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut request = body.clone();
        request["maxResults"] = json!(page_size);
        if let Some(token) = &next_token {
            request["nextToken"] = json!(token);
        }
        let payload = emulator.ok(LIST, &request).await;
        seen.extend(ids(&payload, "financialRecordSummaries"));
        pages += 1;
        assert!(
            pages <= held + 1,
            "case {body} at page size {page_size}: paging did not terminate after {pages} pages"
        );
        next_token = payload
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }
    seen
}

/// The order `ASCENDING` states for `records`: oldest first, and — since the instant
/// alone does not order two records issued at one instant — by ID within one instant.
fn oldest_first(records: &[Seeded]) -> Vec<String> {
    let mut ordered: Vec<&Seeded> = records.iter().collect();
    ordered.sort_by(|left, right| {
        left.issued_secs
            .cmp(&right.issued_secs)
            .then_with(|| left.id.cmp(right.id))
    });
    ordered.iter().map(|record| record.id.to_string()).collect()
}

#[tokio::test]
async fn one_sort_order_is_the_other_read_backwards_even_over_tied_issue_instants() {
    for case in CASES {
        let emulator = emulator_holding(case.records);
        let ascending_expected = oldest_first(case.records);
        let mut descending_expected = ascending_expected.clone();
        descending_expected.reverse();
        // Page sizes along what the listing spans: one record a page, a boundary
        // inside a tied group, and the whole listing in one page.
        for page_size in [1usize, 2, case.records.len(), 100] {
            let ascending = listed_ids(
                &emulator,
                &json!({ "types": BOTH_TYPES, "sortOrder": "ASCENDING" }),
                page_size,
            )
            .await;
            let descending = listed_ids(
                &emulator,
                &json!({ "types": BOTH_TYPES, "sortOrder": "DESCENDING" }),
                page_size,
            )
            .await;
            assert_eq!(
                ascending, ascending_expected,
                "case {} at page size {page_size}: ASCENDING returns the oldest records first, expected {ascending_expected:?}, got {ascending:?}",
                case.name
            );
            assert_eq!(
                descending, descending_expected,
                "case {} at page size {page_size}: DESCENDING returns the newest records first, expected {descending_expected:?}, got {descending:?}",
                case.name
            );
            let mut reversed = descending.clone();
            reversed.reverse();
            assert_eq!(
                ascending, reversed,
                "case {} at page size {page_size}: one order is the reverse of the other, got {ascending:?} and {descending:?}",
                case.name
            );
        }
    }
}

#[tokio::test]
async fn the_default_order_is_descending_over_tied_issue_instants_too() {
    // "The default is DESCENDING, which returns the newest records first."
    let case = &CASES[4];
    let emulator = emulator_holding(case.records);
    let defaulted = listed_ids(&emulator, &json!({ "types": BOTH_TYPES }), 100).await;
    let descending = listed_ids(
        &emulator,
        &json!({ "types": BOTH_TYPES, "sortOrder": "DESCENDING" }),
        100,
    )
    .await;
    let mut expected = oldest_first(case.records);
    expected.reverse();
    assert_eq!(
        defaulted, descending,
        "case {}: an omitted sortOrder is DESCENDING, got {defaulted:?} against {descending:?}",
        case.name
    );
    assert_eq!(
        defaulted, expected,
        "case {}: the default order is newest first, ties by ID descending, expected {expected:?}, got {defaulted:?}",
        case.name
    );
}
