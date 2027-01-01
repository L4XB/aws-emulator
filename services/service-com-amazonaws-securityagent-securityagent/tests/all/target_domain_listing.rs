// SPDX-License-Identifier: CC0-1.0

//! What `ListTargetDomains` reports, end to end over the wire: the target domains the store
//! holds, as summaries, paged.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: every summary must come back out of the shared store,
//! under the records `CreateTargetDomain` persisted there.
//!
//! The rules this suite owns:
//!
//! * a listing reports every target domain the store holds and nothing else, each summary
//!   carrying the three members the shape declares, read off the stored record — the same
//!   values the record's own reader (`BatchGetTargetDomains`) reports;
//! * it tracks the store, so a create appears in it and a delete disappears from it;
//! * a page holds at most `maxResults` summaries, `nextToken` is present exactly when a
//!   record remains and resumes where the page ended, so paging reaches every target domain
//!   once whatever the page size;
//! * a `maxResults` outside the range the listing serves is refused as a bad request, at
//!   each bound and one past it;
//! * a `nextToken` this listing never issued names no resume point, so the listing starts
//!   again at its first record rather than being refused;
//! * listing is REPORTING, so no listing — paged any way, repeated any number of times —
//!   changes what a later caller sees.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along the number of
//! target domains stored, the verification method and domain name each was registered with,
//! the page size asked for (one, several, the exact count, past the count, each bound of the
//! range, one past each bound, absent) and the FORM of a token the listing never issued.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{MAX_PAGE_SIZE, MIN_PAGE_SIZE};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, emulator, member, ok};

/// The sentence this service states when a listing is asked for more entries in one page
/// than it serves. Source: the recorded 400 for a page size one past the limit — fixed text
/// naming the limit, written out here independently of the constant the handler states it
/// from.
const LIMIT_EXCEEDED: &str = "Limit cannot exceed 100";

/// The sentence this service states when a listing is asked for a page that cannot hold an
/// entry at all: worded like [`LIMIT_EXCEEDED`], naming the smallest page size served.
const BELOW_MINIMUM: &str = "Limit cannot be less than 1";

/// One target domain as a summary reports it: the three members `TargetDomainSummary`
/// declares (`smithy_query(query="shape",shape="TargetDomainSummary",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`
/// — `targetDomainId` and `domainName`, both `@required`, plus `verificationStatus`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Summary {
    target_domain_id: String,
    domain_name: String,
    verification_status: String,
}

/// The summary members of one target domain payload — a create echo, a batch-read record or
/// a listing entry, which all carry the same three values for the same stored record.
fn summary_of(payload: &Value, case: &str) -> Summary {
    Summary {
        target_domain_id: member(payload, "targetDomainId")
            .unwrap_or_else(|| panic!("case {case:?}: no targetDomainId: {payload}")),
        domain_name: member(payload, "domainName")
            .unwrap_or_else(|| panic!("case {case:?}: no domainName: {payload}")),
        verification_status: member(payload, "verificationStatus")
            .unwrap_or_else(|| panic!("case {case:?}: no verificationStatus: {payload}")),
    }
}

/// `CreateTargetDomain`, as the summary the stored record then owes.
async fn register(
    router: &MultiServiceRouter,
    domain: &str,
    method: &str,
    case: &str,
) -> Summary {
    let created = ok(
        router,
        "CreateTargetDomain",
        &json!({"targetDomainName": domain, "verificationMethod": method}),
        case,
    )
    .await;
    summary_of(&created, case)
}

/// One page of `ListTargetDomains`, as the whole answer it gave.
async fn list_page(
    router: &MultiServiceRouter,
    page_size: Option<i32>,
    token: Option<&str>,
) -> crate::support::Answer {
    let mut request = json!({});
    if let Some(size) = page_size {
        request["maxResults"] = json!(size);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    call(router, "ListTargetDomains", &request).await
}

/// The summaries one page carries. The member is always an ARRAY on a read of the store, so
/// a page that holds nothing is an empty list rather than a missing member.
fn summaries(payload: &Value, case: &str) -> Vec<Summary> {
    array(payload, "targetDomainSummaries", case)
        .iter()
        .map(|entry| summary_of(entry, case))
        .collect()
}

/// Every summary the listing reports, paged to the end with `page_size` (or the service's
/// default page size when `None`), asserting the page contract on the way: a page holds at
/// most the size asked for, a page carrying a cursor is not empty, and paging terminates.
async fn list_all(router: &MultiServiceRouter, page_size: Option<i32>, case: &str) -> Vec<Summary> {
    let mut all = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let answer = list_page(router, page_size, token.as_deref()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected ListTargetDomains to answer 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let page = summaries(&answer.body, case);
        if let Some(size) = page_size {
            assert!(
                page.len() <= size as usize,
                "case {case:?}: a page held {} summaries for maxResults {size}: {page:?}",
                page.len(),
            );
        }
        let empty = page.is_empty();
        all.extend(page);
        token = member(&answer.body, "nextToken");
        if token.is_none() {
            break;
        }
        assert!(
            !empty,
            "case {case:?}: a page that carries a nextToken must not be empty: {}",
            answer.body
        );
        pages += 1;
        assert!(
            pages <= 2_000,
            "case {case:?}: pagination did not terminate, got {} summaries",
            all.len()
        );
    }
    all
}

/// The target domains every case seeds, as the summaries the store then owes, in the order a
/// listing walks them (by the id the service minted, which is the one stable order the store
/// holds them in).
///
/// The rows differ along the verification method (every member of the modelled
/// `DomainVerificationMethod` enum, so the rule is asserted over records whose stored
/// challenge differs), the label count and length of the domain name, and two registrations
/// of ONE domain name, which are two distinct records.
async fn seed(router: &MultiServiceRouter) -> Vec<Summary> {
    let registrations = [
        ("example.com", "DNS_TXT"),
        ("api.payments.example.com", "HTTP_ROUTE"),
        ("internal.example.org", "PRIVATE_VPC"),
        (
            "a-very-long-label-that-a-client-might-well-register.example.net",
            "DNS_TXT",
        ),
        ("example.com", "HTTP_ROUTE"),
    ];
    let mut stored = Vec::new();
    for (domain, method) in registrations {
        stored.push(register(router, domain, method, &format!("seeding {domain} {method}")).await);
    }
    sorted(stored)
}

/// `summaries` in the order a listing walks them: by `targetDomainId`.
fn sorted(mut summaries: Vec<Summary>) -> Vec<Summary> {
    summaries.sort_by(|left, right| left.target_domain_id.cmp(&right.target_domain_id));
    summaries
}

/// RULE: a listing reports every target domain the store holds, each summary read off the
/// stored record, once — whatever page size the walk asks for — and a summary carries the
/// values the record's own reader reports for the same record.
#[tokio::test]
async fn a_listing_reports_every_stored_target_domain_once() {
    let router = emulator();

    // An account holding no target domain: the listing is EMPTY and owes no cursor, rather
    // than being refused or omitting the member.
    let first = list_page(&router, None, None).await;
    assert_eq!(
        first.status, 200,
        "case \"an account holding nothing\": expected 200, got {} ({}) with {}",
        first.status, first.error_code, first.body
    );
    assert_eq!(
        summaries(&first.body, "an account holding nothing"),
        Vec::new(),
        "case \"an account holding nothing\": expected an empty listing, got {}",
        first.body
    );
    assert!(
        member(&first.body, "nextToken").is_none(),
        "case \"an account holding nothing\": an empty page owes no nextToken: {}",
        first.body
    );

    let expected = seed(&router).await;

    // (case, the page size the walk asks for) — the rows differ along the size: one at a
    // time, several, the exact count, past the count, the largest the listing serves, and
    // the default (`maxResults` absent).
    let sizes: Vec<(&str, Option<i32>)> = vec![
        ("one summary per page", Some(MIN_PAGE_SIZE)),
        ("two summaries per page", Some(2)),
        ("the exact count", Some(expected.len() as i32)),
        ("one past the count", Some(expected.len() as i32 + 1)),
        ("the largest page the listing serves", Some(MAX_PAGE_SIZE)),
        ("the default page size", None),
    ];

    for (case, page_size) in sizes {
        let listed = list_all(&router, page_size, case).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the stored target domains {expected:?}, got {listed:?}"
        );
        let ids: BTreeSet<&str> = listed
            .iter()
            .map(|summary| summary.target_domain_id.as_str())
            .collect();
        assert_eq!(
            ids.len(),
            listed.len(),
            "case {case:?}: every target domain is listed once, got {listed:?}"
        );
    }

    // The summaries are the STORED records: the record reader reports the same three values
    // for each of the same ids.
    let read = ok(
        &router,
        "BatchGetTargetDomains",
        &json!({
            "targetDomainIds": expected
                .iter()
                .map(|summary| summary.target_domain_id.clone())
                .collect::<Vec<_>>(),
        }),
        "the records behind the summaries",
    )
    .await;
    let records = sorted(
        array(&read, "targetDomains", "the records behind the summaries")
            .iter()
            .map(|record| summary_of(record, "the records behind the summaries"))
            .collect(),
    );
    assert_eq!(
        records, expected,
        "case \"the records behind the summaries\": expected the listing to report the stored \
         records {expected:?}, got {records:?}"
    );
}

/// RULE: a listing reports the store as it is NOW, so a record created appears in it and a
/// record deleted is gone from it while every other record is left alone.
#[tokio::test]
async fn a_listing_tracks_the_store() {
    let router = emulator();
    let mut expected = seed(&router).await;

    // A create appears in the listing.
    let added = register(
        &router,
        "added-after-the-first-listing.example.com",
        "DNS_TXT",
        "a later create",
    )
    .await;
    expected = sorted([expected, vec![added]].concat());
    let listed = list_all(&router, Some(2), "after a later create").await;
    assert_eq!(
        listed, expected,
        "case \"after a later create\": expected {expected:?}, got {listed:?}"
    );

    // (case, which record the delete removes) — the rows differ along where in the listing
    // the removed record sat: first, middle and last.
    for position in ["the first", "the middle", "the last"] {
        let index = match position {
            "the first" => 0,
            "the last" => expected.len() - 1,
            _ => expected.len() / 2,
        };
        let case = format!("after deleting {position} listed target domain");
        let removed = expected.remove(index);
        ok(
            &router,
            "DeleteTargetDomain",
            &json!({"targetDomainId": removed.target_domain_id}),
            &case,
        )
        .await;
        let listed = list_all(&router, Some(2), &case).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the remaining {expected:?}, got {listed:?}"
        );
        assert!(
            listed
                .iter()
                .all(|summary| summary.target_domain_id != removed.target_domain_id),
            "case {case:?}: the deleted {:?} must not be listed, got {listed:?}",
            removed.target_domain_id
        );
    }
}

/// RULE: a page holds at most the page size, and `nextToken` is present exactly when a record
/// remains and resumes where the page ended.
#[tokio::test]
async fn a_page_is_bounded_and_its_cursor_resumes_where_it_ended() {
    let router = emulator();
    let expected = seed(&router).await;
    let count = expected.len();

    // (case, page size, how many summaries the first page owes, whether a cursor is due)
    let rows: Vec<(&str, Option<i32>, usize, bool)> = vec![
        ("one at a time", Some(MIN_PAGE_SIZE), 1, true),
        ("two at a time", Some(2), 2, true),
        (
            "one short of the count",
            Some(count as i32 - 1),
            count - 1,
            true,
        ),
        ("the exact count", Some(count as i32), count, false),
        ("one past the count", Some(count as i32 + 1), count, false),
        (
            "the largest page the listing serves",
            Some(MAX_PAGE_SIZE),
            count,
            false,
        ),
        ("the default page size", None, count, false),
    ];

    for (case, page_size, owed, cursor_due) in rows {
        let answer = list_page(&router, page_size, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let page = summaries(&answer.body, case);
        assert_eq!(
            page.len(),
            owed,
            "case {case:?}: expected {owed} summaries on the first page, got {page:?}"
        );
        assert_eq!(
            page.as_slice(),
            &expected[..owed],
            "case {case:?}: expected the first {owed} stored records, got {page:?}"
        );
        let token = member(&answer.body, "nextToken");
        assert_eq!(
            token.is_some(),
            cursor_due,
            "case {case:?}: expected nextToken present={cursor_due}, got {token:?}"
        );
        // The cursor resumes AT the next record, so the page after it starts exactly where
        // this one ended: no record is skipped and none is repeated.
        if let Some(token) = token {
            let next = list_page(&router, page_size, Some(&token)).await;
            assert_eq!(
                next.status, 200,
                "case {case:?}: expected the resumed page to answer 200, got {} with {}",
                next.status, next.body
            );
            let resumed = summaries(&next.body, case);
            let remaining = expected.len() - owed;
            let taken = resumed.len().min(remaining);
            assert_eq!(
                resumed.as_slice(),
                &expected[owed..owed + taken],
                "case {case:?}: expected the resumed page to start at record {owed}, got \
                 {resumed:?}"
            );
            assert!(
                !resumed.is_empty(),
                "case {case:?}: a cursor was due, so the resumed page must carry a record"
            );
        }
    }
}

/// RULE: a `maxResults` outside the range this listing serves is refused with HTTP 400
/// `ValidationException`, stating the bound the value went past; a value AT either bound is
/// served. The rows are each published bound and one past it, plus the extremes of the
/// member's own type.
#[tokio::test]
async fn a_page_size_outside_the_range_the_listing_serves_is_refused() {
    let router = emulator();
    let expected = seed(&router).await;

    // (the page size, the sentence the refusal states) — one past each bound, and the
    // extremes a client can put in the modelled 32-bit member.
    let refused: Vec<(i32, &str)> = vec![
        (MIN_PAGE_SIZE - 1, BELOW_MINIMUM),
        (-1, BELOW_MINIMUM),
        (i32::MIN, BELOW_MINIMUM),
        (MAX_PAGE_SIZE + 1, LIMIT_EXCEEDED),
        (MAX_PAGE_SIZE + 10, LIMIT_EXCEEDED),
        (i32::MAX, LIMIT_EXCEEDED),
    ];

    for (size, sentence) in refused {
        for token in [None, Some("carried with a cursor")] {
            // The refusal does not depend on whether the request also carries a cursor, so
            // each size is driven with and without one the listing issued.
            let cursor = match token {
                None => None,
                Some(_) => {
                    let first = list_page(&router, Some(2), None).await;
                    member(&first.body, "nextToken")
                }
            };
            let case = format!("maxResults {size}{}", if token.is_some() { " with an issued nextToken" } else { "" });
            let answer = list_page(&router, Some(size), cursor.as_deref()).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code, "ValidationException",
                "case {case:?}: expected ValidationException, got {:?} with {}",
                answer.error_code, answer.body
            );
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(sentence),
                "case {case:?}: expected the message {sentence:?}, got {}",
                answer.body
            );
        }
    }

    // Each bound itself is SERVED: the smallest page the listing holds and the largest.
    for size in [MIN_PAGE_SIZE, MAX_PAGE_SIZE] {
        let case = format!("maxResults {size}, the bound itself");
        let answer = list_page(&router, Some(size), None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the bound itself to be served, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let page = summaries(&answer.body, &case);
        let owed = (size as usize).min(expected.len());
        assert_eq!(
            page.as_slice(),
            &expected[..owed],
            "case {case:?}: expected the first {owed} stored records, got {page:?}"
        );
    }

    // And no refusal changed the store.
    let listed = list_all(&router, None, "after the refusals").await;
    assert_eq!(
        listed, expected,
        "case \"after the refusals\": a refused page request must not change the store, \
         expected {expected:?}, got {listed:?}"
    );
}

/// RULE: a `nextToken` this listing never issued names no resume point, so the listing starts
/// again at its first record and answers exactly the page the same request without a token
/// answers — it is not refused.
#[tokio::test]
async fn a_next_token_the_listing_never_issued_restarts_the_listing() {
    let router = emulator();
    let expected = seed(&router).await;

    // A cursor ANOTHER paginated listing of this service issued: it names a resume point in
    // another key space, so it is no cursor of this listing's.
    for role in ["First", "Second"] {
        ok(
            &router,
            "CreateApplication",
            &json!({"roleArn": format!("arn:aws:iam::000000000000:role/{role}")}),
            "a stored application",
        )
        .await;
    }
    let applications = ok(
        &router,
        "ListApplications",
        &json!({"maxResults": 1}),
        "another listing's cursor",
    )
    .await;
    let foreign = member(&applications, "nextToken")
        .expect("two applications exist, so ListApplications owes a nextToken");

    // The rows differ along the FORM of the token: free text, a hex body without this
    // listing's prefix, this listing's prefix with a body that is not hex, this listing's
    // prefix over a hex body naming no stored record, JSON, the empty string, and a cursor
    // another listing of this service issued.
    for token in [
        "not-a-token",
        "deadbeef",
        "targetdomain-v1:zzzz",
        "targetdomain-v1:6e6f742d612d7265636f7264",
        "{\"page\":2}",
        "",
        foreign.as_str(),
    ] {
        for page_size in [None, Some(MIN_PAGE_SIZE), Some(2)] {
            let case = format!("token {token:?} with maxResults {page_size:?}");
            let restarted = list_page(&router, page_size, Some(token)).await;
            assert_eq!(
                restarted.status, 200,
                "case {case:?}: expected 200, got {} ({}) with {}",
                restarted.status, restarted.error_code, restarted.body
            );
            // The same page the request WITHOUT a token answers, cursor included.
            let unpaged = list_page(&router, page_size, None).await;
            assert_eq!(
                summaries(&restarted.body, &case),
                summaries(&unpaged.body, &case),
                "case {case:?}: expected the listing to restart at its first record, got {}",
                restarted.body
            );
            assert_eq!(
                member(&restarted.body, "nextToken"),
                member(&unpaged.body, "nextToken"),
                "case {case:?}: expected the cursor of the restarted listing, got {}",
                restarted.body
            );
        }
    }

    // And the store is untouched by any of it.
    let listed = list_all(&router, None, "after the restarts").await;
    assert_eq!(
        listed, expected,
        "case \"after the restarts\": expected {expected:?}, got {listed:?}"
    );
}

/// RULE: listing the account's target domains is REPORTING
/// (`smithy_query(query="operation",operation="ListTargetDomains")`: `@readonly`), so no
/// listing changes what a later caller sees — however it is paged, however many times it is
/// repeated, and whether its walk is finished or abandoned with a cursor in hand.
#[tokio::test]
async fn a_listing_reports_without_changing_what_a_later_caller_sees() {
    let router = emulator();
    let baseline = seed(&router).await;

    // (case, the page size each walk asks for) — the rows differ along the size, which is
    // what decides how many calls one walk takes and how many cursors it issues.
    let sizes: Vec<(&str, Option<i32>)> = vec![
        ("one summary per page", Some(MIN_PAGE_SIZE)),
        ("two summaries per page", Some(2)),
        ("the exact count", Some(baseline.len() as i32)),
        ("the largest page the listing serves", Some(MAX_PAGE_SIZE)),
        ("the default page size", None),
    ];

    for (case, page_size) in sizes {
        for round in 1..=3 {
            let walk = format!("{case}, walk {round}");
            let listed = list_all(&router, page_size, &walk).await;
            assert_eq!(
                listed, baseline,
                "case {walk:?}: expected the listing to still report {baseline:?}, got {listed:?}"
            );
        }

        // A walk ABANDONED after its first page: the cursor it issued names a resume point in
        // the store and nothing in the listing, so replaying it answers the same page twice
        // and never finishing the walk removes nothing.
        let first = list_page(&router, page_size, None).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: expected the first page to answer 200, got {} ({}) with {}",
            first.status, first.error_code, first.body
        );
        if let Some(token) = member(&first.body, "nextToken") {
            let mut replays = Vec::new();
            for round in 1..=2 {
                let replay = format!("{case}, the abandoned cursor replayed {round}");
                let page = list_page(&router, page_size, Some(&token)).await;
                assert_eq!(
                    page.status, 200,
                    "case {replay:?}: expected 200, got {} with {}",
                    page.status, page.body
                );
                replays.push(summaries(&page.body, &replay));
            }
            assert_eq!(
                replays[0], replays[1],
                "case {case:?}: replaying one cursor must answer the same page, got {:?} then \
                 {:?}",
                replays[0], replays[1]
            );
        }
    }

    // And the records themselves are untouched: the target domain reader reports every one of
    // them, with the names and the statuses the listing reported.
    let read = ok(
        &router,
        "BatchGetTargetDomains",
        &json!({
            "targetDomainIds": baseline
                .iter()
                .map(|summary| summary.target_domain_id.clone())
                .collect::<Vec<_>>(),
        }),
        "the records after every listing",
    )
    .await;
    let found = sorted(
        array(&read, "targetDomains", "the records after every listing")
            .iter()
            .map(|record| summary_of(record, "the records after every listing"))
            .collect(),
    );
    assert_eq!(
        found, baseline,
        "case \"the records after every listing\": expected {baseline:?}, got {found:?}"
    );
}
