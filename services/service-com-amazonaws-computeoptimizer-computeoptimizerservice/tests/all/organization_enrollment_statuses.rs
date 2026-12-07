// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetEnrollmentStatusesForOrganization`.
//!
//! Every assertion drives the service the way a client does — an awsJson1_0 `POST /`
//! through the same `MultiServiceRouter` the emulator binary mounts — so a response that is
//! not computed from persisted state fails here.
//!
//! WHICH accounts an organization holds is recorded by AWS Organizations, and no operation
//! of THIS API creates one, so the fixtures below record the organization and its member
//! accounts into the AWS Organizations store the way that service would, record what THIS API
//! writes about them — their enrollment — into its own store, and then read them back only
//! over the wire. What is asserted is
//! the RULE the read follows — it is served to an organization's MANAGEMENT account only, and
//! reports one row per member account the organization holds, each carrying the `Status` its
//! enrollment has reached, selected by the `Status` filter and paged at `maxResults` — over a
//! table of inputs, never one recorded call. The one thing this API does write for a member
//! account is its ENROLLMENT, through an `UpdateEnrollmentStatus` call that includes member
//! accounts; that write is asserted here too, from both sides.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::ops::get_enrollment_statuses_for_organization::NOT_A_MANAGEMENT_ACCOUNT_MESSAGE;
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::ops::types::STATUS_VALUES;
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    enrollment_status_reason, now_secs, service_state, MemberAccountEnrollment,
    ENROLLMENT_STATUSES_MAX_PAGE_SIZE, MAX_PAGE_SIZE, MEMBER_ENROLLMENT_DELAY,
    MEMBER_ENROLLMENT_PENDING_REASON,
};
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, call_organizations, emulator, emulator_with_engine, emulator_with_organizations,
    error_code, join_another_accounts_organization, record_organization,
    record_organization_accounts, ACCOUNT,
};

/// The `lastUpdatedTimestamp` the recorded member accounts carry, in epoch seconds — the
/// form awsJson1_0 renders a timestamp in.
const RECORDED_AT_SECONDS: i64 = 1_761_000_000;

/// One member account of the organization, with the enrollment already settled at `status`:
/// what AWS Organizations plus an earlier enrollment leaves in the store.
fn recorded(account_id: &str, status: &str) -> MemberAccountEnrollment {
    let mut member = MemberAccountEnrollment::new(account_id);
    member.status = status.to_string();
    member.status_reason = Some(format!("The member account enrollment is {status}."));
    member.last_updated_timestamp = Some(::aws_smithy_types::DateTime::from_secs(
        RECORDED_AT_SECONDS,
    ));
    member
}

/// The organization every fixture below reads: five member accounts spanning all four
/// `Status` values (`crate::ops::types::STATUS_VALUES`), with two accounts sharing one
/// status so a filter selects a SET rather than a single row.
fn corpus() -> Vec<MemberAccountEnrollment> {
    vec![
        recorded("200000000001", "Active"),
        recorded("200000000002", "Inactive"),
        recorded("200000000003", "Active"),
        recorded("200000000004", "Failed"),
        recorded("200000000005", "Pending"),
    ]
}

/// Record `members` as accounts of the organization, the way AWS Organizations would — the
/// membership into that service's store, the enrollment this API has written for each into
/// this service's ([`record_organization`]).
fn record(engine: &Arc<engine::InMemoryEngine>, members: &[MemberAccountEnrollment]) {
    record_organization(engine, members);
}

/// Everything the store holds about the enrollment of the account and of its organization,
/// so a test can prove a read moved none of it.
fn snapshot(engine: &Arc<engine::InMemoryEngine>) -> String {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let guard = state.lock();
    format!("{:?} {:?}", guard.enrollment, guard.organization_members)
}

/// An emulator whose store holds [`corpus`], and the engine it was built on.
fn emulator_with_corpus() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_engine();
    record(&engine, &corpus());
    (router, engine)
}

/// Read the organization's enrollment statuses, asserting the call was accepted.
async fn get_org(router: &MultiServiceRouter, case: &str, request: Value) -> Value {
    let (status, body) = call(
        router,
        "GetEnrollmentStatusesForOrganization",
        request.clone(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {request}, got {status}: {body}"
    );
    body
}

/// The `accountId` of every row in a response, in the order reported.
fn reported_ids(body: &Value) -> Vec<String> {
    body["accountEnrollmentStatuses"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a list of accountEnrollmentStatuses, got {body}"))
        .iter()
        .map(|row| row["accountId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `status` of every row in a response, in the order reported.
fn reported_statuses(body: &Value) -> Vec<String> {
    body["accountEnrollmentStatuses"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a list of accountEnrollmentStatuses, got {body}"))
        .iter()
        .map(|row| row["status"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Walk the whole sequence `request` selects, one page at a time, returning the account ids
/// of each page in order. `max_pages` bounds the walk so a token that never terminates fails
/// the test instead of hanging it.
async fn walk_pages(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
    max_pages: usize,
) -> Vec<Vec<String>> {
    let mut pages: Vec<Vec<String>> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..max_pages {
        let mut page_request = request.clone();
        if let Some(token) = token.as_deref() {
            page_request["nextToken"] = json!(token);
        }
        let body = get_org(router, case, page_request).await;
        pages.push(reported_ids(&body));
        match body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return pages,
        }
    }
    panic!("case {case:?}: the walk did not finish within {max_pages} pages")
}

/// Enroll the account, optionally including the organization's member accounts.
async fn update_enrollment(router: &MultiServiceRouter, status: &str, include_members: bool) {
    let (http_status, body) = call(
        router,
        "UpdateEnrollmentStatus",
        json!({"status": status, "includeMemberAccounts": include_members}),
    )
    .await;
    assert_eq!(
        http_status, 200,
        "enrolling at {status} (includeMemberAccounts={include_members}): got {http_status}: \
         {body}"
    );
}

/// How often a wait below looks again at the condition it is waiting for.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long such a wait keeps looking before it fails the test. Generous next to the span it
/// waits out ([`MEMBER_ENROLLMENT_DELAY`]), so a slow or loaded host reaches the condition well
/// inside it.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// Whether the enrollment written for any member account is still reaching it at this instant
/// (`MemberAccountEnrollment::is_pending_at`).
fn an_enrollment_is_still_reaching_a_member(engine: &Arc<engine::InMemoryEngine>) -> bool {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let guard = state.lock();
    let now = now_secs();
    let mut members = guard.organization_members.iter_in_order();
    members.any(|member| member.is_pending_at(now))
}

/// Wait until the enrollment written for every member account has finished reaching it — the
/// span the clock makes due ([`MEMBER_ENROLLMENT_DELAY`]) — by looking again until that holds,
/// rather than by waiting a fixed time: what the test waits for is then the CONDITION, however
/// fast or loaded the host is.
async fn settle(engine: &Arc<engine::InMemoryEngine>) {
    let polls = POLL_DEADLINE.as_millis() / POLL_INTERVAL.as_millis();
    for _ in 0..polls {
        if !an_enrollment_is_still_reaching_a_member(engine) {
            return;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "no member account's enrollment settled within {POLL_DEADLINE:?}, far past the \
         {MEMBER_ENROLLMENT_DELAY:?} it takes to reach one"
    );
}

/// The account's own enrollment, as `GetEnrollmentStatus` reports it.
async fn get_enrollment(router: &MultiServiceRouter) -> Value {
    let (status, body) = call(router, "GetEnrollmentStatus", json!({})).await;
    assert_eq!(status, 200, "GetEnrollmentStatus: got {status}: {body}");
    body
}

/// An emulator that records no organization presents a STANDALONE account, and this operation
/// "returns the Compute Optimizer enrollment (opt-in) status of organization member accounts,
/// if your account is an organization management account": every read of it — filtered, paged
/// or bare — is refused with the operation's modelled 400 rather than answered with an empty
/// sequence, while `GetEnrollmentStatus`, the action that reports a standalone account's own
/// enrollment, still answers. Enrolling the account itself still creates no member account —
/// and asking that enrollment to include member accounts is refused for the same reason this
/// read is (`include_member_accounts.rs` pins that refusal across every operation taking it).
#[tokio::test]
async fn a_standalone_account_is_refused_the_organization_s_statuses() {
    let router = emulator();

    for (case, request) in [
        ("no selection at all", json!({})),
        (
            "a Status filter",
            json!({"filters": [{"name": "Status", "values": ["Active"]}]}),
        ),
        ("a page size", json!({"maxResults": 1})),
    ] {
        let (status, body) = call(
            &router,
            "GetEnrollmentStatusesForOrganization",
            request.clone(),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {request} to be refused, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: expected InvalidParameterValueException, got {body}"
        );
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            NOT_A_MANAGEMENT_ACCOUNT_MESSAGE,
            "case {case:?}: expected the not-a-management-account refusal, got {body}"
        );
        assert!(
            body["accountEnrollmentStatuses"].is_null(),
            "case {case:?}: a refused read reports no statuses, got {body}"
        );
    }

    // The account's OWN enrollment is readable by the same client throughout: "to get the
    // enrollment status of standalone accounts, use the GetEnrollmentStatus action."
    let enrollment = get_enrollment(&router).await;
    assert_eq!(
        enrollment["numberOfMemberAccountsOptedIn"],
        json!(0),
        "a standalone account has no member account opted in, got {enrollment}"
    );

    // Nothing is in flight to wait for here: a standalone account holds no member account
    // whose enrollment could still be reaching it.
    update_enrollment(&router, "Active", false).await;
    let enrollment = get_enrollment(&router).await;
    assert_eq!(
        enrollment["status"],
        json!("Active"),
        "the account's own enrollment is readable after enrolling, got {enrollment}"
    );
    assert_eq!(
        enrollment["numberOfMemberAccountsOptedIn"],
        json!(0),
        "enrolling a standalone account creates no member account, got {enrollment}"
    );
}

/// Every member of a recorded member account is reported back unchanged, in account-id
/// order, and reporting it twice changes nothing a later caller sees.
#[tokio::test]
async fn a_recorded_member_account_is_reported_member_for_member() {
    let (router, engine) = emulator_with_corpus();
    let before = snapshot(&engine);

    let body = get_org(&router, "the recorded organization", json!({})).await;
    let rows = body["accountEnrollmentStatuses"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a list of accountEnrollmentStatuses, got {body}"));
    assert_eq!(
        rows.len(),
        corpus().len(),
        "one row per recorded member account: expected {}, got {body}",
        corpus().len()
    );

    for member in corpus() {
        let case = member.account_id.clone();
        let reported = rows
            .iter()
            .find(|row| row["accountId"].as_str() == Some(case.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: no row for the recorded account, got {body}"));
        let expected = json!({
            "accountId": member.account_id,
            "status": member.status,
            "statusReason": member.status_reason,
            "lastUpdatedTimestamp": RECORDED_AT_SECONDS,
        });
        for (name, wanted) in expected.as_object().expect("an object of members") {
            assert_eq!(
                &reported[name], wanted,
                "case {case:?}: expected {name} {wanted}, got {reported}"
            );
        }
    }

    // In account-id order, which is the order a page boundary is taken in.
    let mut sorted = reported_ids(&body);
    sorted.sort();
    assert_eq!(
        reported_ids(&body),
        sorted,
        "the rows are reported in account-id order, got {body}"
    );

    // A read is a READ: the same call answers the same thing, and the store did not move.
    let again = get_org(&router, "the same read again", json!({})).await;
    assert_eq!(
        again, body,
        "two identical reads must answer identically, got {again}"
    );
    assert_eq!(
        snapshot(&engine),
        before,
        "reading the organization must not write to the store"
    );
}

/// The `Status` filter selects the member accounts whose status is one of its values: a
/// filter matches on that member, several values are ORed, several filters are ANDed, and a
/// filter carrying no values constrains nothing.
#[tokio::test]
async fn the_status_filter_selects_by_the_status_a_member_account_reports() {
    let (router, _engine) = emulator_with_corpus();
    let all: Vec<String> = corpus()
        .iter()
        .map(|member| member.account_id.clone())
        .collect();

    // One row per value of the model's own `Status` vocabulary
    // (`crate::ops::types::STATUS_VALUES`), plus the combinations the rule generalises
    // over: several values, several filters, and no values at all.
    let mut cases: Vec<(Value, Vec<String>)> = Vec::new();
    for status in STATUS_VALUES {
        let expected: Vec<String> = corpus()
            .iter()
            .filter(|member| member.status == *status)
            .map(|member| member.account_id.clone())
            .collect();
        cases.push((
            json!({"filters": [{"name": "Status", "values": [status]}]}),
            expected,
        ));
    }
    cases.push((
        json!({"filters": [{"name": "Status", "values": ["Active", "Failed"]}]}),
        vec![
            "200000000001".to_string(),
            "200000000003".to_string(),
            "200000000004".to_string(),
        ],
    ));
    cases.push((
        json!({"filters": [{"name": "Status", "values": []}]}),
        all.clone(),
    ));
    cases.push((json!({"filters": []}), all.clone()));
    cases.push((
        json!({"filters": [
            {"name": "Status", "values": ["Active"]},
            {"name": "Status", "values": ["Failed"]},
        ]}),
        Vec::new(),
    ));

    for (request, expected) in cases {
        let case = request.to_string();
        let body = get_org(&router, &case, request).await;
        assert_eq!(
            reported_ids(&body),
            expected,
            "case {case:?}: expected the accounts {expected:?}, got {body}"
        );
        for status in reported_statuses(&body) {
            assert!(
                STATUS_VALUES.contains(&status.as_str()),
                "case {case:?}: every reported status is a modelled Status, got {status}"
            );
        }
    }
}

/// A filter or a page token the service cannot honour is REFUSED, never answered with a page
/// of something else — the handler's own 400 for what it checks, the model's for what the
/// request boundary checks.
#[tokio::test]
async fn an_unhonourable_filter_or_token_is_refused() {
    let (router, engine) = emulator_with_corpus();
    let before = snapshot(&engine);

    // Rows the HANDLER refuses, with the error the operation models for a bad parameter.
    let token = get_org(&router, "a bounded first page", json!({"maxResults": 1}))
        .await
        .get("nextToken")
        .and_then(Value::as_str)
        .expect("a first page of five leaves a next page")
        .to_string();
    for (case, request) in [
        (
            "a filter with no name",
            json!({"filters": [{"values": ["Active"]}]}),
        ),
        (
            "a Status value outside the enum",
            json!({"filters": [{"name": "Status", "values": ["Enabled"]}]}),
        ),
        (
            "a Status value in the wrong case",
            json!({"filters": [{"name": "Status", "values": ["active"]}]}),
        ),
        (
            "a token this service never issued",
            json!({"nextToken": "not-a-token"}),
        ),
        (
            "a token that decodes to nothing this service issued",
            json!({"nextToken": "6162636465"}),
        ),
        (
            "a token resumed with a different selection",
            json!({
                "maxResults": 1,
                "nextToken": token,
                "filters": [{"name": "Status", "values": ["Active"]}],
            }),
        ),
    ] {
        let (status, body) = call(&router, "GetEnrollmentStatusesForOrganization", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: expected the operation's own refusal, got {body}"
        );
    }

    // Rows the MODEL refuses before the handler runs: a filter name outside
    // `EnrollmentFilterName`, and a `maxResults` one past each published bound of 0..1000.
    for (case, request) in [
        (
            "a filter name the model does not declare",
            json!({"filters": [{"name": "Finding", "values": ["Active"]}]}),
        ),
        (
            "a maxResults above the modelled range",
            json!({"maxResults": MAX_PAGE_SIZE + 1}),
        ),
        (
            "a maxResults below the modelled range",
            json!({"maxResults": -1}),
        ),
    ] {
        let (status, body) = call(&router, "GetEnrollmentStatusesForOrganization", request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValueException",
            "case {case:?}: expected the model's own refusal, got {body}"
        );
    }

    // Both published bounds of `maxResults` are inside the range and answered.
    for size in [0, MAX_PAGE_SIZE] {
        let body = get_org(&router, &format!("maxResults={size}"), json!({"maxResults": size})).await;
        assert_eq!(
            reported_ids(&body).len(),
            corpus().len(),
            "maxResults={size}: every member account fits one page, got {body}"
        );
    }

    assert_eq!(
        snapshot(&engine),
        before,
        "a refused or accepted read must not write to the store"
    );
}

/// An `UpdateEnrollmentStatus` call that includes member accounts writes its status to every
/// member account the organization holds; one that does not leaves them exactly as they
/// were. A member account reports `Pending` until the enrollment reaches it, and the
/// account's own `numberOfMemberAccountsOptedIn` counts the same records.
#[tokio::test]
async fn enrolling_the_organization_moves_every_member_account_it_includes() {
    // The rows cross the two statuses a client may set with `includeMemberAccounts`.
    let cases = [
        ("Active", true, "Active"),
        ("Inactive", true, "Inactive"),
        ("Active", false, ""),
        ("Inactive", false, ""),
    ];
    for (status, include_members, settled_status) in cases {
        let case = format!("status={status} includeMemberAccounts={include_members}");
        let (router, engine) = emulator_with_corpus();
        let before = get_org(&router, &case, json!({})).await;
        let stored_before = snapshot(&engine);

        update_enrollment(&router, status, include_members).await;
        let during = get_org(&router, &case, json!({})).await;

        if !include_members {
            assert_eq!(
                during, before,
                "case {case:?}: a call that includes no member account moves none, got {during}"
            );
            assert!(
                snapshot(&engine).contains("200000000001"),
                "case {case:?}: the member accounts are still stored"
            );
            // No member account has an enrollment in flight, which is exactly why none of
            // them moves later either.
            settle(&engine).await;
            let after = get_org(&router, &case, json!({})).await;
            assert_eq!(
                after, before,
                "case {case:?}: and none of them moves later either, got {after}"
            );
            // The count still agrees with the rows: one recorded member account is Active.
            let enrollment = get_enrollment(&router).await;
            assert_eq!(
                enrollment["numberOfMemberAccountsOptedIn"],
                json!(2),
                "case {case:?}: the two recorded Active member accounts are counted, got \
                 {enrollment}"
            );
            continue;
        }

        // The enrollment is written for every member account and takes a moment to reach
        // it, so straight after the call every row is the transient `Pending`.
        for row in during["accountEnrollmentStatuses"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected rows, got {during}"))
        {
            assert_eq!(
                row["status"], "Pending",
                "case {case:?}: a just-enrolled member account is Pending, got {row}"
            );
            assert_eq!(
                row["statusReason"], MEMBER_ENROLLMENT_PENDING_REASON,
                "case {case:?}: expected the pending reason, got {row}"
            );
            assert!(
                row["lastUpdatedTimestamp"].as_f64().unwrap_or_default() > 0.0,
                "case {case:?}: the enrollment was just written, got {row}"
            );
        }
        let enrollment = get_enrollment(&router).await;
        assert_eq!(
            enrollment["numberOfMemberAccountsOptedIn"],
            json!(0),
            "case {case:?}: a member account still Pending is not opted in, got {enrollment}"
        );

        // Once it has reached them, every member account reports the status the call asked
        // for, with the reason that status carries.
        settle(&engine).await;
        let after = get_org(&router, &case, json!({})).await;
        assert_eq!(
            reported_ids(&after),
            reported_ids(&before),
            "case {case:?}: enrolling changes no member account's identity, got {after}"
        );
        assert_eq!(
            reported_statuses(&after),
            vec![settled_status.to_string(); corpus().len()],
            "case {case:?}: expected every member account at {settled_status}, got {after}"
        );
        for row in after["accountEnrollmentStatuses"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected rows, got {after}"))
        {
            assert_eq!(
                row["statusReason"],
                json!(enrollment_status_reason(settled_status)),
                "case {case:?}: expected the reason that status carries, got {row}"
            );
        }

        // The account's own count is counted over those same records.
        let expected_opted_in = i64::from(settled_status == "Active") * corpus().len() as i64;
        let enrollment = get_enrollment(&router).await;
        assert_eq!(
            enrollment["numberOfMemberAccountsOptedIn"],
            json!(expected_opted_in),
            "case {case:?}: expected {expected_opted_in} opted-in member accounts, got \
             {enrollment}"
        );
        // And what the account's record CONFIRMS about its member accounts is read off those
        // same records: an organization whose member accounts this call enrolled confirms
        // them, one whose member accounts it opted out confirms none.
        assert_eq!(
            enrollment["memberAccountsEnrolled"],
            json!(settled_status == "Active"),
            "case {case:?}: expected memberAccountsEnrolled {}, got {enrollment}",
            settled_status == "Active"
        );
        assert_ne!(
            snapshot(&engine),
            stored_before,
            "case {case:?}: enrolling member accounts writes their enrollment"
        );
    }
}

/// `maxResults` caps a page and the `nextToken` resumes exactly where the previous page
/// stopped: whatever page size walks the organization, the sequence it reports is the same
/// one an unpaged read reports, each account exactly once.
#[tokio::test]
async fn pages_walk_every_member_account_exactly_once() {
    let (router, _engine) = emulator_with_corpus();
    let all = reported_ids(&get_org(&router, "the unpaged read", json!({})).await);
    assert_eq!(all.len(), corpus().len(), "the whole organization: {all:?}");

    // Every page size that splits the organization, no size at all, the lower bound `0`
    // (which carries no documented meaning and so reads as "no size asked for") and the
    // ceiling the model puts on `maxResults`.
    for page_size in [None, Some(0), Some(1), Some(2), Some(3), Some(5), Some(MAX_PAGE_SIZE)] {
        let case = format!("maxResults={page_size:?}");
        let mut request = json!({});
        if let Some(size) = page_size {
            request["maxResults"] = json!(size);
        }
        let pages = walk_pages(&router, &case, &request, all.len() + 2).await;
        let cap = page_size
            .filter(|size| *size > 0)
            .map_or(ENROLLMENT_STATUSES_MAX_PAGE_SIZE, |size| {
                size.min(ENROLLMENT_STATUSES_MAX_PAGE_SIZE)
            });
        for page in &pages {
            assert!(
                page.len() <= cap,
                "case {case:?}: a page must not exceed {cap}, got {} rows",
                page.len()
            );
        }
        let walked: Vec<String> = pages.concat();
        assert_eq!(
            walked, all,
            "case {case:?}: the walk must report the same sequence once, got {walked:?}"
        );
    }

    // A filtered walk pages the SELECTED sequence, not the whole organization.
    let request = json!({"maxResults": 1, "filters": [{"name": "Status", "values": ["Active"]}]});
    let pages = walk_pages(&router, "a filtered walk", &request, all.len() + 2).await;
    assert_eq!(
        pages.concat(),
        vec!["200000000001".to_string(), "200000000003".to_string()],
        "a filtered walk reports only the selected accounts, got {pages:?}"
    );
}

/// No `maxResults` a request may carry can make a page larger than the documented maximum of
/// 100 statuses, and the rest is still reachable through the `nextToken`.
#[tokio::test]
async fn a_page_never_exceeds_the_documented_maximum() {
    let (router, engine) = emulator_with_engine();
    let members: Vec<MemberAccountEnrollment> = (0..ENROLLMENT_STATUSES_MAX_PAGE_SIZE + 5)
        .map(|index| recorded(&format!("3000{index:08}"), "Active"))
        .collect();
    record(&engine, &members);

    let body = get_org(
        &router,
        "a maxResults above the documented page maximum",
        json!({"maxResults": MAX_PAGE_SIZE}),
    )
    .await;
    assert_eq!(
        reported_ids(&body).len(),
        ENROLLMENT_STATUSES_MAX_PAGE_SIZE,
        "a page is capped at {ENROLLMENT_STATUSES_MAX_PAGE_SIZE} statuses, got {} rows",
        reported_ids(&body).len()
    );
    assert!(
        body["nextToken"].is_string(),
        "the rest of the organization is still reachable, got {body}"
    );

    let pages = walk_pages(
        &router,
        "the whole walk",
        &json!({"maxResults": MAX_PAGE_SIZE}),
        members.len() + 2,
    )
    .await;
    let walked: Vec<String> = pages.concat();
    let mut expected: Vec<String> = members
        .iter()
        .map(|member| member.account_id.clone())
        .collect();
    expected.sort();
    assert_eq!(
        walked, expected,
        "the walk must report every member account exactly once, got {} rows",
        walked.len()
    );
}

/// `GetEnrollmentStatus$numberOfMemberAccountsOptedIn` counts the very member accounts
/// `GetEnrollmentStatusesForOrganization` reports as `Active`, so the two readers of one
/// organization cannot disagree.
#[tokio::test]
async fn the_opted_in_count_agrees_with_the_reported_rows() {
    let (router, engine) = emulator_with_corpus();

    for (case, extra) in [
        ("the recorded organization", Vec::new()),
        (
            "one more Active member account",
            vec![recorded("200000000006", "Active")],
        ),
        (
            "one more Failed member account",
            vec![recorded("200000000007", "Failed")],
        ),
        (
            "an Inactive account turned Active",
            vec![recorded("200000000002", "Active")],
        ),
    ] {
        record(&engine, &extra);
        let active = get_org(
            &router,
            case,
            json!({"filters": [{"name": "Status", "values": ["Active"]}]}),
        )
        .await;
        let reported = reported_ids(&active).len();
        let enrollment = get_enrollment(&router).await;
        assert_eq!(
            enrollment["numberOfMemberAccountsOptedIn"],
            json!(reported),
            "case {case:?}: expected the {reported} Active rows to be the counted ones, got \
             {enrollment}"
        );
    }
}

/// One member account per entry of `statuses`, with its enrollment already settled at that
/// status: an organization of the shape a row of the tables below needs. The ids are this
/// fixture's own, so they cannot be mistaken for [`corpus`]'s.
fn organization_of(statuses: &[&str]) -> Vec<MemberAccountEnrollment> {
    statuses
        .iter()
        .enumerate()
        .map(|(index, status)| recorded(&format!("3000000000{:02}", index + 1), status))
        .collect()
}

/// One row of the table
/// [`what_is_confirmed_about_the_member_accounts_is_read_off_their_records`] drives.
struct Confirmation {
    /// What this row is.
    case: &'static str,
    /// The statuses the organization's member accounts are recorded at before any call, one
    /// per account — the organization AWS Organizations plus an earlier enrollment left.
    recorded: &'static [&'static str],
    /// The `UpdateEnrollmentStatus` calls then made over it, in order: the status each asks
    /// for, and whether it includes the member accounts.
    calls: &'static [(&'static str, bool)],
    /// What the read must then confirm about the member accounts.
    confirmed: bool,
    /// And how many of them it must count as opted in.
    opted_in: i64,
}

/// What `GetEnrollmentStatus` "[c]onfirms ... of member accounts of the organization" is read
/// off THOSE accounts' records, never echoed from the last request: `memberAccountsEnrolled` is
/// true exactly when the organization holds a member account enrolled in the service.
///
/// So a call that does not include the member accounts leaves what is confirmed about them
/// exactly where their records leave it — it neither claims them nor disclaims them — and one
/// body can never confirm that none of them is enrolled while counting some of them as opted
/// in, nor while `GetEnrollmentStatusesForOrganization` reports them `Active`.
#[tokio::test]
async fn what_is_confirmed_about_the_member_accounts_is_read_off_their_records() {
    // The rows differ along WHAT THE STORE HOLDS — organizations whose member accounts are
    // enrolled, opted out, in a server-assigned status, and no organization at all — crossed
    // with the SEQUENCE of enrollment calls made over it, including the pairs a single call
    // cannot reach: an enrollment that includes the member accounts followed by one that does
    // not, in both directions.
    let cases = &[
        Confirmation {
            case: "no organization at all",
            recorded: &[],
            calls: &[("Active", false)],
            confirmed: false,
            opted_in: 0,
        },
        Confirmation {
            case: "no enrollment call over enrolled member accounts",
            recorded: &["Active", "Inactive"],
            calls: &[],
            confirmed: true,
            opted_in: 1,
        },
        Confirmation {
            case: "no enrollment call over member accounts none of which is enrolled",
            recorded: &["Inactive", "Failed", "Pending"],
            calls: &[],
            confirmed: false,
            opted_in: 0,
        },
        Confirmation {
            case: "an opt-out that does not include the enrolled member accounts",
            recorded: &["Active", "Active"],
            calls: &[("Inactive", false)],
            confirmed: true,
            opted_in: 2,
        },
        Confirmation {
            case: "an enrollment including the member accounts, then one that does not",
            recorded: &["Inactive", "Inactive"],
            calls: &[("Active", true), ("Active", false)],
            confirmed: true,
            opted_in: 2,
        },
        Confirmation {
            case: "an enrollment including the member accounts, then an opt-out that does not",
            recorded: &["Active", "Inactive"],
            calls: &[("Active", true), ("Inactive", false)],
            confirmed: true,
            opted_in: 2,
        },
        Confirmation {
            case: "an opt-out including the member accounts",
            recorded: &["Active", "Active"],
            calls: &[("Inactive", true)],
            confirmed: false,
            opted_in: 0,
        },
        Confirmation {
            case: "an opt-out including the member accounts, then an opt-in that does not",
            recorded: &["Active"],
            calls: &[("Inactive", true), ("Active", false)],
            confirmed: false,
            opted_in: 0,
        },
    ];

    for row in cases {
        let case = row.case;
        let (router, engine) = emulator_with_engine();
        let members = organization_of(row.recorded);
        record(&engine, &members);
        for (status, include_members) in row.calls {
            update_enrollment(&router, status, *include_members).await;
        }
        settle(&engine).await;

        let confirmed = row.confirmed;
        let opted_in = row.opted_in;
        let enrollment = get_enrollment(&router).await;
        assert_eq!(
            enrollment["memberAccountsEnrolled"],
            json!(confirmed),
            "case {case:?}: expected memberAccountsEnrolled {confirmed}, got {enrollment}"
        );
        assert_eq!(
            enrollment["numberOfMemberAccountsOptedIn"],
            json!(opted_in),
            "case {case:?}: expected {opted_in} opted-in member accounts, got {enrollment}"
        );
        // The two members of that one body are read off one set of records, so they cannot
        // contradict each other whatever the row asked for.
        assert!(
            confirmed || enrollment["numberOfMemberAccountsOptedIn"] == json!(0),
            "case {case:?}: a body that confirms no member account is enrolled counts none as \
             opted in, got {enrollment}"
        );
        if members.is_empty() {
            continue;
        }
        // And so are the rows the organization's own reader reports.
        let rows = get_org(&router, case, json!({})).await;
        let active = reported_statuses(&rows)
            .into_iter()
            .filter(|status| status == "Active")
            .count();
        assert_eq!(
            i64::try_from(active).unwrap_or(i64::MAX),
            opted_in,
            "case {case:?}: the Active rows are the counted ones, got {rows}"
        );
        assert!(
            confirmed || active == 0,
            "case {case:?}: a body that confirms no member account is enrolled leaves no row \
             Active, got {rows}"
        );
    }
}

/// The enrollment a call writes for the member accounts takes a moment to reach them, and what
/// the account's record confirms about them follows the enrollment WRITTEN for them rather than
/// the instant it lands: the confirmation is the same on both sides of that span, so what a
/// client reads does not depend on how fast the call was answered.
#[tokio::test]
async fn what_is_confirmed_holds_while_the_enrollment_is_still_reaching_the_members() {
    for (status, confirmed, opted_in) in [("Active", true, 2), ("Inactive", false, 0)] {
        let case = format!("status={status} includeMemberAccounts=true");
        let (router, engine) = emulator_with_engine();
        record(&engine, &organization_of(&["Inactive", "Active"]));

        update_enrollment(&router, status, true).await;
        let during = get_enrollment(&router).await;
        assert_eq!(
            during["memberAccountsEnrolled"],
            json!(confirmed),
            "case {case:?}: expected memberAccountsEnrolled {confirmed} straight after the \
             call, got {during}"
        );

        settle(&engine).await;
        let after = get_enrollment(&router).await;
        assert_eq!(
            after["memberAccountsEnrolled"],
            json!(confirmed),
            "case {case:?}: expected memberAccountsEnrolled {confirmed} once the enrollment \
             has reached them, got {after}"
        );
        assert_eq!(
            after["numberOfMemberAccountsOptedIn"],
            json!(opted_in),
            "case {case:?}: expected {opted_in} opted-in member accounts, got {after}"
        );
    }
}

// ---------------------------------------------------------------------------
// WHICH organization the read is answered against
//
// AWS Organizations is the service that records an account's membership of an organization, so
// the caller manages one exactly when THAT service holds an organization this account created,
// and the member accounts this reader reports are that organization's roster minus its
// management account, read when the request asks for it. The rows below span what that rule
// generalises over — the standings that are not a management account, and the organizations a
// management account can hold — and the organization itself is created the way a client creates
// one: `CreateOrganization` over AWS Organizations' own wire.
// ---------------------------------------------------------------------------

/// Where the account this emulator presents stands in AWS Organizations' record, for one row of
/// the table below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// AWS Organizations records no organization for this account at all.
    NoOrganization,
    /// It records an organization this account only BELONGS to — one another account manages.
    MemberOfAnother,
    /// It records the organization this account created and manages.
    Manages,
}

/// One organization a read can be answered against: how the account stands in AWS
/// Organizations' record, and the accounts the organization holds besides its own management
/// account.
struct Recorded {
    /// What this row is called in an assertion message.
    case: &'static str,
    /// See [`Standing`].
    standing: Standing,
    /// The member accounts recorded, in the order they are recorded — which is not necessarily
    /// the order the reader reports them in.
    members: &'static [&'static str],
}

/// The organizations the rule generalises over: the two standings that are not a management
/// account, and the organizations a management account can hold — differing in SIZE (none
/// besides itself, one, several) and in the ORDER the roster was written in.
fn standings() -> Vec<Recorded> {
    vec![
        Recorded {
            case: "no organization at all",
            standing: Standing::NoOrganization,
            members: &[],
        },
        Recorded {
            case: "an organization another account manages",
            standing: Standing::MemberOfAnother,
            members: &[],
        },
        Recorded {
            case: "an organization holding its management account only",
            standing: Standing::Manages,
            members: &[],
        },
        Recorded {
            case: "an organization holding one member account",
            standing: Standing::Manages,
            members: &["200000000001"],
        },
        Recorded {
            case: "an organization holding three member accounts",
            standing: Standing::Manages,
            members: &["200000000001", "200000000002", "200000000003"],
        },
        Recorded {
            case: "an organization whose roster was written out of order",
            standing: Standing::Manages,
            members: &["999999999999", "200000000007", "500000000000"],
        },
    ]
}

impl Recorded {
    /// The member accounts this row's organization holds, in the order the reader reports them:
    /// account-id order, whatever order they were recorded in.
    fn reported_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.members.iter().map(|id| (*id).to_string()).collect();
        ids.sort();
        ids
    }
}

/// An emulator standing as `row` describes, built on Compute Optimizer and AWS Organizations
/// over one engine.
async fn emulator_standing_as(row: &Recorded) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_organizations();
    match row.standing {
        Standing::NoOrganization => {}
        Standing::MemberOfAnother => join_another_accounts_organization(&engine),
        Standing::Manages => {
            create_organization(&router).await;
            let members: Vec<String> = row.members.iter().map(|id| (*id).to_string()).collect();
            record_organization_accounts(&engine, &members);
        }
    }
    (router, engine)
}

/// Create the organization the way a client does: `CreateOrganization` over AWS Organizations'
/// own wire, which makes the account this emulator presents that organization's management
/// account.
async fn create_organization(router: &MultiServiceRouter) {
    let (status, body) = call_organizations(router, "CreateOrganization", json!({})).await;
    assert_eq!(
        status, 200,
        "creating the organization: expected 200, got {status}: {body}"
    );
    assert_eq!(
        body["Organization"]["MasterAccountId"], ACCOUNT,
        "the account this emulator presents is the organization's management account, got {body}"
    );
}

/// The account ids AWS Organizations holds for this organization, in id order — the record this
/// service reads and never writes.
fn roster(engine: &Arc<engine::InMemoryEngine>) -> Vec<String> {
    let state = organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store");
    let held: Vec<String> = state.lock().accounts.keys().cloned().collect();
    held
}

/// Take `account_id` out of the organization, the way AWS Organizations'
/// `RemoveAccountFromOrganization` does.
fn remove_member_account(engine: &Arc<engine::InMemoryEngine>, account_id: &str) {
    let state = organizations::service_state(&**engine)
        .expect("the engine bears the AWS Organizations store");
    assert!(
        state.lock().remove_member_account(account_id),
        "the organization holds {account_id}"
    );
}

/// The read reports one row per member account of the organization AWS Organizations records
/// for the caller — and is refused when that service records no organization this account
/// manages, whatever else it records for it.
#[tokio::test]
async fn the_reported_rows_are_the_organization_aws_organizations_records() {
    for row in standings() {
        let case = row.case;
        let (router, _engine) = emulator_standing_as(&row).await;
        if row.standing != Standing::Manages {
            let (status, body) =
                call(&router, "GetEnrollmentStatusesForOrganization", json!({})).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a caller that manages no organization is refused, got {status}: \
                 {body}"
            );
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                NOT_A_MANAGEMENT_ACCOUNT_MESSAGE,
                "case {case:?}: expected the not-a-management-account refusal, got {body}"
            );
            continue;
        }
        let body = get_org(&router, case, json!({})).await;
        assert_eq!(
            reported_ids(&body),
            row.reported_ids(),
            "case {case:?}: expected one row per member account the organization holds, in \
             account-id order, got {body}"
        );
    }
}

/// The organization is read WHEN the request asks for it: an account that joins it after a read
/// is reported by the next one, one that leaves it is reported by no read after that — and no
/// read writes to the roster it reads.
#[tokio::test]
async fn the_reported_roster_is_the_one_held_at_the_instant_of_the_read() {
    let (router, engine) = emulator_with_organizations();
    create_organization(&router).await;
    record_organization_accounts(&engine, &["200000000001".to_string()]);

    let body = get_org(&router, "one member account", json!({})).await;
    assert_eq!(
        reported_ids(&body),
        vec!["200000000001".to_string()],
        "expected the one recorded member account, got {body}"
    );

    record_organization_accounts(&engine, &["200000000002".to_string()]);
    let body = get_org(&router, "a member account joined", json!({})).await;
    assert_eq!(
        reported_ids(&body),
        vec!["200000000001".to_string(), "200000000002".to_string()],
        "expected the account that joined to be reported too, got {body}"
    );

    let held = roster(&engine);
    let _ = get_org(&router, "a read writes nothing", json!({})).await;
    assert_eq!(
        roster(&engine),
        held,
        "a read of the enrollment statuses must leave the AWS Organizations roster exactly as \
         it was"
    );

    remove_member_account(&engine, "200000000001");
    let body = get_org(&router, "a member account left", json!({})).await;
    assert_eq!(
        reported_ids(&body),
        vec!["200000000002".to_string()],
        "expected the account that left to be reported by nothing, got {body}"
    );
}

/// Enrolling the organization writes the enrollment of exactly the accounts it held at that
/// instant: each reports the status the call asked for once it has reached them, and an account
/// that joins afterwards reports the enrollment an account starts with rather than a status no
/// call wrote for it.
#[tokio::test]
async fn including_member_accounts_enrolls_the_accounts_the_organization_holds() {
    let (router, engine) = emulator_with_organizations();
    create_organization(&router).await;
    record_organization_accounts(
        &engine,
        &["200000000001".to_string(), "200000000002".to_string()],
    );

    update_enrollment(&router, "Active", true).await;
    settle(&engine).await;

    let body = get_org(&router, "the organization's members are enrolled", json!({})).await;
    assert_eq!(
        reported_statuses(&body),
        vec!["Active".to_string(), "Active".to_string()],
        "expected every member account the organization held to report the status asked for, \
         got {body}"
    );
    let enrollment = get_enrollment(&router).await;
    assert_eq!(
        enrollment["memberAccountsEnrolled"],
        json!(true),
        "expected the enrolled member accounts to be confirmed, got {enrollment}"
    );
    assert_eq!(
        enrollment["numberOfMemberAccountsOptedIn"],
        json!(2),
        "expected both member accounts counted as opted in, got {enrollment}"
    );

    // An account that joins afterwards is a member account — reported — carrying the enrollment
    // an account starts with, because nothing has written one for it.
    record_organization_accounts(&engine, &["200000000003".to_string()]);
    let body = get_org(&router, "an account joined after the enrollment", json!({})).await;
    assert_eq!(
        reported_statuses(&body),
        vec![
            "Active".to_string(),
            "Active".to_string(),
            "Inactive".to_string()
        ],
        "expected the account that joined after the enrollment to report the enrollment an \
         account starts with, got {body}"
    );
    let enrollment = get_enrollment(&router).await;
    assert_eq!(
        enrollment["numberOfMemberAccountsOptedIn"],
        json!(2),
        "expected the account that joined not to be counted as opted in, got {enrollment}"
    );
}

// ---------------------------------------------------------------------------
// WHERE a resumed page of this walk starts
//
// The sequence this reader pages is RE-DERIVED on every call: its rows are the member accounts
// AWS Organizations currently holds for the organization, read live out of that service's store,
// and the `Status` each row reports is the one the CLOCK has made due. So a row can appear,
// disappear or stop satisfying the request's filter between two pages of one walk, and the only
// thing that still places a page boundary in such a sequence is the KEY it is ordered by — the
// member account id. The two tables below change the sequence between two pages of one walk,
// along the two things that move its rows (the roster, and a `Status` the clock owes), and
// assert what the resumed page reports against the rule: the member accounts the organization
// now holds that the request still selects and that sort AFTER the account the previous page
// stopped at, each exactly once.
// ---------------------------------------------------------------------------

/// The organization the walks below start over: member accounts whose ids leave a gap on either
/// side and between them, so an account can join ahead of the sequence, inside it, and past its
/// end.
const WALKED_MEMBERS: [&str; 3] = ["200000000002", "200000000004", "200000000006"];

/// The `nextToken` a page handed out, which the walk that continues it must carry.
fn next_token(case: &str, body: &Value) -> String {
    body["nextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a page of a longer sequence hands out a nextToken, got {body}")
        })
        .to_string()
}

/// Walk what REMAINS of a started walk: resume at `token`, follow each page's own token to the
/// end, and return the account ids reported, in order. `max_pages` bounds the walk so a token
/// that never terminates fails the test instead of hanging it.
async fn walk_from(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
    token: &str,
    max_pages: usize,
) -> Vec<String> {
    let mut reported: Vec<String> = Vec::new();
    let mut next = Some(token.to_string());
    for _ in 0..max_pages {
        let Some(token) = next else {
            return reported;
        };
        let mut page_request = request.clone();
        page_request["nextToken"] = json!(token);
        let body = get_org(router, case, page_request).await;
        reported.extend(reported_ids(&body));
        next = body["nextToken"].as_str().map(str::to_string);
    }
    panic!("case {case:?}: the walk did not finish within {max_pages} pages")
}

/// One change AWS Organizations makes to the roster between two pages of one walk.
struct RosterChange {
    /// What this row is called in an assertion message.
    case: &'static str,
    /// The accounts the organization gains before the walk is resumed.
    joins: &'static [&'static str],
    /// The accounts it loses before the walk is resumed.
    leaves: &'static [&'static str],
}

/// The roster changes the rule generalises over, differing in WHERE in the account-id order the
/// change falls — ahead of the whole sequence, between the account the first page stopped at and
/// the next, past the end, at the account already reported and at the one the next page would
/// report — because that is what moves the positions of the rows a resumed page is read off.
/// The control row changes nothing.
fn roster_changes() -> Vec<RosterChange> {
    vec![
        RosterChange {
            case: "the roster is unchanged",
            joins: &[],
            leaves: &[],
        },
        RosterChange {
            case: "an account joins ahead of the whole sequence",
            joins: &["200000000001"],
            leaves: &[],
        },
        RosterChange {
            case: "an account joins between the account reported and the next",
            joins: &["200000000003"],
            leaves: &[],
        },
        RosterChange {
            case: "an account joins past the end of the sequence",
            joins: &["200000000009"],
            leaves: &[],
        },
        RosterChange {
            case: "the account the first page reported leaves",
            joins: &[],
            leaves: &["200000000002"],
        },
        RosterChange {
            case: "the account the next page would report leaves",
            joins: &[],
            leaves: &["200000000004"],
        },
        RosterChange {
            case: "everything after the first page leaves",
            joins: &[],
            leaves: &["200000000004", "200000000006"],
        },
        RosterChange {
            case: "one account joins ahead while the one reported leaves",
            joins: &["200000000001"],
            leaves: &["200000000002"],
        },
    ]
}

/// A page resumes at the member ACCOUNT the previous page stopped at, so a roster AWS
/// Organizations changes mid-walk neither repeats an account the walk has reported nor steps
/// over one it has not.
#[tokio::test]
async fn a_resumed_page_continues_after_the_account_the_previous_page_stopped_at() {
    let walked: Vec<String> = WALKED_MEMBERS.iter().map(|id| (*id).to_string()).collect();
    let boundary = WALKED_MEMBERS[0];

    for change in roster_changes() {
        let case = change.case;
        let (router, engine) = emulator_with_engine();
        record_organization_accounts(&engine, &walked);

        let request = json!({"maxResults": 1});
        let first = get_org(&router, case, request.clone()).await;
        assert_eq!(
            reported_ids(&first),
            vec![boundary.to_string()],
            "case {case:?}: expected the first page to report {boundary}, got {first}"
        );
        let token = next_token(case, &first);

        let joins: Vec<String> = change.joins.iter().map(|id| (*id).to_string()).collect();
        record_organization_accounts(&engine, &joins);
        for account_id in change.leaves {
            remove_member_account(&engine, account_id);
        }

        // The rule's answer, computed from the roster as it NOW stands rather than written out:
        // the member accounts the organization holds that sort after the account the first page
        // stopped at, in account-id order.
        let expected: Vec<String> = roster(&engine)
            .into_iter()
            .filter(|held| held.as_str() != ACCOUNT && held.as_str() > boundary)
            .collect();
        let rest = walk_from(&router, case, &request, &token, expected.len() + 2).await;
        assert_eq!(
            rest, expected,
            "case {case:?}: expected the resumed walk to report {expected:?}, got {rest:?}"
        );
        assert!(
            !rest.contains(&boundary.to_string()),
            "case {case:?}: the resumed walk must not report {boundary} a second time, got \
             {rest:?}"
        );
    }
}

/// How far ahead of the test a member account's enrollment is still reaching it: long enough
/// that the row reports the transient `Pending` throughout, however fast or loaded the host is.
/// The instant is DERIVED from the stored record ([`MemberAccountEnrollment::status_at`]), so
/// nothing here waits for a clock.
const STILL_REACHING_FOR: f64 = 3_600.0;

/// One member account whose enrollment at `status` is still reaching it at `pending_until`:
/// what the store holds while a `Pending` row is owed, and — with an instant already past —
/// what the clock leaves once that enrollment has arrived.
fn enrolling(account_id: &str, status: &str, pending_until: f64) -> MemberAccountEnrollment {
    let mut member = recorded(account_id, status);
    member.pending_until = Some(pending_until);
    member
}

/// One row of the table below: the member accounts whose enrollment finishes reaching them
/// between two pages of one walk, so each stops reporting the transient `Pending` the walk is
/// filtered on.
struct Settles {
    /// What this row is called in an assertion message.
    case: &'static str,
    /// The accounts the clock settles before the walk is resumed.
    settled: &'static [&'static str],
}

/// The settlings the rule generalises over, differing in WHICH of the selected accounts leave
/// the selection: the one already reported, the one the next page would report, all of them —
/// with the control row, where none do.
fn settlings() -> Vec<Settles> {
    vec![
        Settles {
            case: "no enrollment has arrived yet",
            settled: &[],
        },
        Settles {
            case: "the enrollment of the account already reported arrives",
            settled: &["200000000002"],
        },
        Settles {
            case: "the enrollment of the account the next page would report arrives",
            settled: &["200000000004"],
        },
        Settles {
            case: "every selected account's enrollment arrives",
            settled: &["200000000002", "200000000004", "200000000006"],
        },
    ]
}

/// A walk filtered on a `Status` the CLOCK owes keeps its own token: a selection that shrinks
/// under the walker is answered with the rows that follow the page's boundary — none of them,
/// as an empty last page, once the selection holds none — never with a refusal of a token this
/// service itself minted.
#[tokio::test]
async fn a_walk_filtered_on_a_clock_owed_status_resumes_its_own_token() {
    let boundary = WALKED_MEMBERS[0];

    for row in settlings() {
        let case = row.case;
        let (router, engine) = emulator_with_engine();
        let members: Vec<MemberAccountEnrollment> = WALKED_MEMBERS
            .iter()
            .map(|id| enrolling(id, "Active", now_secs() + STILL_REACHING_FOR))
            .collect();
        record(&engine, &members);

        let request = json!({"maxResults": 1, "filters": [{"name": "Status", "values": ["Pending"]}]});
        let first = get_org(&router, case, request.clone()).await;
        assert_eq!(
            reported_ids(&first),
            vec![boundary.to_string()],
            "case {case:?}: expected the first page to report {boundary}, got {first}"
        );
        assert_eq!(
            reported_statuses(&first),
            vec!["Pending".to_string()],
            "case {case:?}: an enrollment still reaching a member account reports Pending, got \
             {first}"
        );
        let token = next_token(case, &first);

        // What the clock has made due: the enrollment has finished reaching these accounts, so
        // each now reports the status it asked for and leaves this walk's selection.
        let settled: Vec<MemberAccountEnrollment> = row
            .settled
            .iter()
            .map(|id| enrolling(id, "Active", now_secs() - 1.0))
            .collect();
        record(&engine, &settled);

        // The rule's answer: the member accounts that still report `Pending` and sort after the
        // account the first page stopped at, which is none at all once every one of them has
        // settled.
        let expected: Vec<String> = WALKED_MEMBERS[1..]
            .iter()
            .filter(|id| !row.settled.contains(*id))
            .map(|id| (*id).to_string())
            .collect();
        let rest = walk_from(&router, case, &request, &token, WALKED_MEMBERS.len() + 2).await;
        assert_eq!(
            rest, expected,
            "case {case:?}: expected the resumed walk to report {expected:?}, got {rest:?}"
        );
    }
}
