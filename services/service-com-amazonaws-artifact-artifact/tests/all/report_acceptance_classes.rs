// SPDX-License-Identifier: CC0-1.0

//! WHICH acceptance classes the published report catalog HOLDS, and that the click-through
//! class is reachable end to end over HTTP.
//!
//! RULE: a catalog entry's `acceptanceType` tells a client whether the term governing that
//! report has to be put in front of a person before the document is asked for —
//! `AcceptanceType` is the enum `PASSTHROUGH` ("Do not require explicit click-through
//! acceptance of the Term associated with this Report") / `EXPLICIT` ("Require explicit
//! click-through acceptance of the Term associated with this Report.",
//! `smithy_query(query="shape",shape="AcceptanceType")`) — so a service-owned inventory that
//! publishes reports of one value only leaves the other class with nothing to list, no term
//! to accept and no download to gate: that class of behaviour cannot be reached at all,
//! however correctly the operations implement it. The published inventory this emulator
//! serves therefore holds reports of BOTH values, and the click-through class holds several
//! reports governed by DISTINCT term documents, because a term grant is the receipt for ONE
//! term document and nothing else ([`GetTermForReport`] mints it, `GetReport` requires it).
//!
//! The suite asserts that over a SET of inputs, from the LISTING rather than from the stored
//! catalog, which is the path a client takes: the enumeration is walked at several page
//! sizes (the unpaged call, both published bounds of `MaxResultsAttribute`'s
//! `@range(min: 1, max: 300)` and a size that cuts the catalog mid-page), the candidates are
//! the entries it reports, and each candidate is then driven through the acceptance and the
//! download. The pairs differ along what the rule generalises over: which report mints the
//! receipt, which report it is presented on, how many versions each publishes, and the
//! acceptance class of the report the receipt was minted for.
//!
//! What a `termToken` is REQUIRED of (every download, whatever the class) is the receipt rule
//! and lives in `report_download_receipt_rule.rs`; which reports the catalog may publish at
//! all is the membership rule and lives in `catalog_published_identity.rs`. This suite is
//! about the acceptance CLASSES the inventory covers.
//!
//! [`GetTermForReport`]: https://docs.aws.amazon.com/artifact/latest/APIReference/API_GetTermForReport.html

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    emulator, follow_announced_url, get_report, get_term_for_report, page_size_case, walk_reports,
    Answer, ACCEPTANCE_EXPLICIT, ACCEPTANCE_PASSTHROUGH, CATALOG,
};

/// Every value `AcceptanceType` declares. Source:
/// `smithy_query(query="shape",shape="AcceptanceType")`, whose `values` are exactly
/// `PASSTHROUGH` and `EXPLICIT`. Spelled out through the harness's constants so a class
/// renamed in one place fails here instead of being skipped.
const ACCEPTANCE_TYPES: &[&str] = &[ACCEPTANCE_PASSTHROUGH, ACCEPTANCE_EXPLICIT];

/// `PublishedState$PUBLISHED` — the state of an entry a client may accept a term for and
/// download. Source: `smithy_query(query="shape",shape="PublishedState")`.
const PUBLISHED: &str = "PUBLISHED";

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog
/// mid-page, and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(3), Some(300)];

/// How many reports of the click-through class the inventory has to publish for the class to
/// be exercisable: a receipt minted under one term must be presentable on ANOTHER report of
/// the same class, so one row would leave the cross-term pairing unreachable.
const EXPLICIT_CLASS_FLOOR: usize = 2;

/// The refusal a term grant that does not cover the requested report is answered with: the
/// status, the wire code, the fixed message and the reason. Spelled out here rather than
/// imported from the crate so a changed constant fails this suite instead of redefining what
/// it asserts.
const INVALID_TOKEN: (u16, &str, &str, &str) = (
    400,
    "ValidationException",
    "The provided token is invalid.",
    "invalidToken",
);

/// One candidate of the listing: the report an entry names, the class it is published in and
/// how many versions it reports.
#[derive(Debug, Clone)]
struct Candidate {
    id: String,
    acceptance_type: String,
    version: i64,
}

/// Every entry of one whole walk of the enumeration, as candidates — the entries a client
/// filters to decide what to accept a term for.
async fn candidates(router: &MultiServiceRouter, case: &str, size: Option<i32>) -> Vec<Candidate> {
    walk_reports(router, case, size)
        .await
        .into_iter()
        .map(|(page, summary)| {
            let id = summary["id"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: page {page} reported an entry with no id: {summary:?}")
                })
                .to_string();
            let acceptance_type = summary["acceptanceType"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {id} reports no acceptanceType: {summary:?}")
                })
                .to_string();
            assert_eq!(
                summary["state"].as_str(),
                Some(PUBLISHED),
                "case {case:?}: the catalog enumerates published reports, got {summary:?}"
            );
            Candidate {
                id,
                acceptance_type,
                version: summary["version"].as_i64().unwrap_or_default(),
            }
        })
        .collect()
}

/// The acceptance of one report's term: the receipt it mints and the PATH of the term
/// document it announces, which is what identifies the term document a client was shown.
async fn accept(router: &MultiServiceRouter, case: &str, id: &str) -> (String, String) {
    let term = get_term_for_report(router, &format!("?reportId={id}")).await;
    assert_eq!(
        term.status, 200,
        "case {case:?}: the term of a published report must be served, got {} with {:?}",
        term.status, term.body
    );
    let token = term.body["termToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the acceptance mints a token, got {:?}", term.body))
        .to_string();
    let url = term.body["documentPresignedUrl"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the acceptance announces its term document, got {:?}",
                term.body
            )
        })
        .to_string();
    (token, document_path(case, &url))
}

/// The PATH part of an announced document URL — the document it names, without the receipt
/// its query string carries.
fn document_path(case: &str, url: &str) -> String {
    let rest = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or_else(|| panic!("case {case:?}: an announced URL is absolute, got {url:?}"));
    let (_, path) = rest
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: an announced URL carries a path, got {url:?}"));
    path.split('?')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Assert `answer` is the refusal of a receipt that does not cover the report asked for.
fn assert_invalid_token(case: &str, answer: &Answer) {
    let (status, code, message, reason) = INVALID_TOKEN;
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the modelled {code}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(message),
        "case {case:?}: expected the fixed message {message:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["reason"].as_str(),
        Some(reason),
        "case {case:?}: expected reason {reason:?}, got {:?}",
        answer.body
    );
    assert!(
        answer.body["documentPresignedUrl"].is_null(),
        "case {case:?}: a refused download must announce no document, got {:?}",
        answer.body
    );
}

/// RULE, first half: the enumeration publishes a report of EVERY acceptance class the model
/// declares, on whichever page and at whichever page size, and the click-through class holds
/// enough reports for a receipt of one of them to be presentable on another.
#[tokio::test]
async fn the_enumeration_publishes_a_report_of_every_acceptance_class() {
    let router = emulator();

    for size in PAGE_SIZES {
        let case = page_size_case(*size);
        let entries = candidates(&router, &case, *size).await;
        assert!(
            !entries.is_empty(),
            "case {case:?}: the enumeration must report entries for this rule to say anything"
        );

        let mut by_class: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for found in &entries {
            assert!(
                ACCEPTANCE_TYPES.contains(&found.acceptance_type.as_str()),
                "case {case:?}: {} reports an unmodelled acceptanceType, got {:?}",
                found.id,
                found.acceptance_type
            );
            let class = ACCEPTANCE_TYPES
                .iter()
                .find(|value| **value == found.acceptance_type)
                .copied()
                .unwrap_or_default();
            by_class.entry(class).or_default().push(found.id.clone());
        }

        for class in ACCEPTANCE_TYPES {
            let published = by_class.get(class).map(Vec::as_slice).unwrap_or_default();
            assert!(
                !published.is_empty(),
                "case {case:?}: the catalog must publish a report of the {class} acceptance \
                 class, got {by_class:?}"
            );
        }
        let explicit = by_class
            .get(ACCEPTANCE_EXPLICIT)
            .map(Vec::as_slice)
            .unwrap_or_default();
        assert!(
            explicit.len() >= EXPLICIT_CLASS_FLOOR,
            "case {case:?}: the click-through class must publish at least \
             {EXPLICIT_CLASS_FLOOR} reports, so a receipt minted under one term can be \
             presented on another, got {explicit:?}"
        );
    }

    // The table the other suites assert the catalog's members against reports the same two
    // classes, so no suite can hold a catalog with one of them missing.
    for class in ACCEPTANCE_TYPES {
        assert!(
            CATALOG.iter().any(|row| row.acceptance_type == *class),
            "the catalog table must name a report of the {class} acceptance class, got {:?}",
            CATALOG
                .iter()
                .map(|row| (row.id, row.acceptance_type))
                .collect::<Vec<_>>()
        );
    }
}

/// RULE, second half: each report of the click-through class is governed by its OWN term
/// document, so the receipt that report's acceptance minted serves it — and the receipt
/// another term's acceptance minted does not, whichever class that other report is in.
#[tokio::test]
async fn a_click_through_report_is_served_only_under_the_receipt_for_its_own_term() {
    let router = emulator();

    // The candidates a client filters out of the listing: published reports whose term has
    // to be accepted by a click-through.
    let listed = candidates(&router, "acceptance walk", Some(100)).await;
    let explicit: Vec<Candidate> = listed
        .iter()
        .filter(|found| found.acceptance_type == ACCEPTANCE_EXPLICIT)
        .cloned()
        .collect();
    assert!(
        explicit.len() >= EXPLICIT_CLASS_FLOOR,
        "the listing must offer at least {EXPLICIT_CLASS_FLOOR} click-through candidates, got \
         {explicit:?}"
    );
    let passthrough = listed
        .iter()
        .find(|found| found.acceptance_type == ACCEPTANCE_PASSTHROUGH)
        .unwrap_or_else(|| {
            panic!("the listing must offer a report of the other class too, got {listed:?}")
        });

    // One acceptance per candidate, plus one of the other class: the receipts and the term
    // documents they were minted under.
    let mut receipts: Vec<(Candidate, String, String)> = Vec::new();
    for found in explicit.iter().chain(std::iter::once(passthrough)) {
        let case = format!("{} {}", found.id, found.acceptance_type);
        let (token, path) = accept(&router, &case, &found.id).await;
        receipts.push((found.clone(), token, path));
    }

    // Each report publishes its own term document, which is what makes one receipt a
    // cross-term one for another report.
    for (left_index, (left, _, left_path)) in receipts.iter().enumerate() {
        for (right, _, right_path) in receipts.iter().skip(left_index + 1) {
            assert_ne!(
                left_path, right_path,
                "case {:?}: {} and {} must be governed by distinct term documents",
                left.id, left.id, right.id
            );
        }
    }

    let mut positives = 0usize;
    let mut refusals = 0usize;
    for (candidate, token, _) in receipts
        .iter()
        .filter(|(found, _, _)| found.acceptance_type == ACCEPTANCE_EXPLICIT)
    {
        // The positive control: the receipt this report's own acceptance minted serves it,
        // and the document it announces really resolves.
        let case = format!("{} v{} accepted", candidate.id, candidate.version);
        let served = get_report(
            &router,
            &format!("?reportId={}&termToken={token}", candidate.id),
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the receipt of this report's own acceptance must serve it, got {} \
             with {:?}",
            served.status, served.body
        );
        let url = served.body["documentPresignedUrl"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a served download announces a document, got {:?}", served.body)
            })
            .to_string();
        assert!(
            !url.is_empty(),
            "case {case:?}: the announced document URL must not be empty, got {:?}",
            served.body
        );
        let document = follow_announced_url(&router, &case, &url).await;
        assert_eq!(
            document.status, 200,
            "case {case:?}: the announced document must resolve, got {} for {url:?}",
            document.status
        );
        assert!(
            !document.bytes.is_empty(),
            "case {case:?}: the announced document must carry bytes, got {} for {url:?}",
            document.bytes.len()
        );
        positives += 1;

        // And the refusal: every OTHER receipt — another click-through report's, and one of
        // the other acceptance class — covers another term document, so it unlocks nothing
        // here.
        for (other, other_token, _) in receipts
            .iter()
            .filter(|(other, _, _)| other.id != candidate.id)
        {
            let case = format!(
                "{} under the receipt for {} {}",
                candidate.id, other.id, other.acceptance_type
            );
            assert_invalid_token(
                &case,
                &get_report(
                    &router,
                    &format!("?reportId={}&termToken={other_token}", candidate.id),
                )
                .await,
            );
            refusals += 1;
        }
    }

    assert!(
        positives >= EXPLICIT_CLASS_FLOOR && refusals >= EXPLICIT_CLASS_FLOOR,
        "the rule must be asserted on every click-through candidate and on every other \
         receipt, got {positives} downloads and {refusals} refusals"
    );
}
