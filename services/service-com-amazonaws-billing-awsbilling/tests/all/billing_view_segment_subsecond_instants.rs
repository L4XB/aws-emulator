// SPDX-License-Identifier: CC0-1.0

//! Sub-second instants in a billing view's segment timeline, end to end over
//! the awsJson1_0 wire.
//!
//! Every assertion here is about one RULE: the key an instant is ordered by
//! inside a billing view's timeline renders that instant in FULL — to the
//! resolution the modeled `Timestamp` carries — so two instants inside one
//! second are two keys. The keys do two jobs that both need it: they separate
//! the records of one view's timeline in the store, so two records that began
//! at different instants are two records; and they are the cut points a page
//! resumes strictly after, so every entry of the walk is reported by exactly
//! one page.
//!
//! The rows differ along what the rule generalises over: the sub-second part of
//! the instant — a microsecond, a millisecond, a quarter, a half, and the last
//! millisecond of the second — and, for the store, several records whose begins
//! fall inside one and the same second.
//!
//! The harness (`call`, `standalone_emulator_with_engine`,
//! `set_organization_management_account`, `ACCOUNT_ID`, `PRIMARY_ARN`) is the
//! one `billing_views.rs` owns, and the segment reading (`list`, `over`,
//! `Reported`) is `billing_view_segments.rs`'s.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::json;
use service_com_amazonaws_billing_awsbilling::state::{
    BillingViewSegment, BILLING_DOMAIN_BILLABLE,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use service_com_amazonaws_organizations_awsorganizationsv20161128::ComAmazonawsOrganizationsAwsorganizationsv20161128State;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_view_segments::{list, over, Reported};
use crate::billing_views::{
    set_organization_management_account, standalone_emulator_with_engine, ACCOUNT_ID, PRIMARY_ARN,
};

/// The whole second every world below puts a change inside: 2025-02-10T12:00:00Z,
/// far enough in the past that the clock cannot move it into the future (a
/// requested `beginDateInclusive` "can't be in the future").
const SECOND: i64 = 1_739_188_800;

/// The end of the period every request below asks about — an hour after
/// [`SECOND`], so every change falls well inside it.
const PERIOD_END: i64 = SECOND + 3_600;

/// A second 12-digit account, the one the organization is managed by.
const MANAGEMENT_ACCOUNT_ID: &str = "123456789012";

/// Three more 12-digit accounts, the management accounts the records of the
/// store-side world state themselves, one per record.
const RECORDED_MANAGEMENT_ACCOUNT_IDS: [&str; 3] =
    ["555555555555", "666666666666", "777777777777"];

/// The sub-second parts a change is placed at, in nanoseconds inside
/// [`SECOND`]: the class the rule generalises over, from the smallest part the
/// store's own scale resolves at this distance from the epoch up to the last
/// millisecond the second holds.
const SUBSECOND_NANOS: [(&str, u32); 5] = [
    ("a microsecond into the second", 1_000),
    ("a millisecond into the second", 1_000_000),
    ("a quarter of the way into the second", 250_000_000),
    ("halfway into the second", 500_000_000),
    ("the last millisecond of the second", 999_000_000),
];

/// How far a reported instant may sit from the instant the world recorded, in
/// seconds: the store compares and reports instants on a seconds scale, whose
/// own resolution at this distance from the epoch is finer than a microsecond
/// but coarser than a nanosecond.
const REPORTED_INSTANT_TOLERANCE: f64 = 1e-6;

/// Record, in the AWS Organizations store this engine holds, that the caller's
/// account joined an organization managed by [`MANAGEMENT_ACCOUNT_ID`] at
/// `joined` — the instant that store's own `JoinedTimestamp` reports, which is
/// the segment boundary a read cuts the recorded period at.
///
/// The whole-second sibling of this helper is
/// `billing_view_segment_relationships.rs`'s; this one places the join at a
/// sub-second instant, which is what these rows are about.
fn join_organization_at(engine: &Arc<engine::InMemoryEngine>, joined: aws_smithy_types::DateTime) {
    set_organization_management_account(engine, Some(MANAGEMENT_ACCOUNT_ID));
    let organizations = engine.state::<ComAmazonawsOrganizationsAwsorganizationsv20161128State>();
    let mut organizations = organizations.lock();
    let account = organizations
        .accounts
        .get_mut(ACCOUNT_ID)
        .expect("creating an organization records the account that joined it");
    account.joined_timestamp = joined;
}

/// Walk the whole timeline one entry at a time, as a caller that replays each
/// `nextToken` does, and answer every entry the pages reported.
async fn paged_walk(router: &MultiServiceRouter, case: &str, page_size: usize) -> Vec<Reported> {
    let mut walked: Vec<Reported> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut request = over(SECOND, PERIOD_END);
        request["maxResults"] = json!(page_size);
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let (page, next) = list(router, case, &request).await;
        assert!(
            page.len() <= page_size,
            "case {case:?}: a page holds at most maxResults segments, got {}",
            page.len()
        );
        walked.extend(page);
        pages += 1;
        assert!(
            pages <= 16,
            "case {case:?}: the walk must terminate, got {pages} pages"
        );
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    walked
}

#[tokio::test]
async fn a_change_inside_the_requested_begin_second_is_reported_by_a_resumed_page() {
    // The requested period opens on a whole second and the relationship changes
    // later inside that SAME second, so the recorded period reports as two
    // entries whose begins differ only below the second. A page cut between
    // them resumes strictly after the first entry's cut point, which the second
    // entry must be above.
    for (case, nanos) in SUBSECOND_NANOS {
        let (router, engine) = standalone_emulator_with_engine();
        join_organization_at(
            &engine,
            aws_smithy_types::DateTime::from_secs_and_nanos(SECOND, nanos),
        );

        let (whole, token) = list(&router, case, &over(SECOND, PERIOD_END)).await;
        assert_eq!(
            token, None,
            "case {case:?}: one page holds every segment, got {token:?}"
        );
        assert_eq!(
            whole.len(),
            2,
            "case {case:?}: the change inside the second cuts the recorded period \
             in two, got {whole:?}"
        );
        assert_eq!(
            whole[0].management_account_id, None,
            "case {case:?}: the entry before the join reports no management \
             account, got {:?}",
            whole[0]
        );
        assert_eq!(
            whole[1].management_account_id,
            Some(MANAGEMENT_ACCOUNT_ID.to_string()),
            "case {case:?}: the entry from the join on reports the organization's \
             management account, got {:?}",
            whole[1]
        );
        assert_eq!(
            whole[0].begin,
            Some(SECOND as f64),
            "case {case:?}: the first entry begins where the request does, got {:?}",
            whole[0].begin
        );
        let joined = SECOND as f64 + f64::from(nanos) / 1e9;
        let second_begin = whole[1].begin.expect("a reported segment has a begin");
        assert!(
            (second_begin - joined).abs() <= REPORTED_INSTANT_TOLERANCE,
            "case {case:?}: the second entry begins at the join instant {joined}, \
             got {second_begin}"
        );
        assert!(
            second_begin > SECOND as f64 && second_begin < (SECOND + 1) as f64,
            "case {case:?}: the second entry begins inside the requested begin \
             second, got {second_begin}"
        );

        // One entry per page: every entry the unpaged answer holds is reported
        // by exactly one page, so nothing is dropped between them.
        let walked = paged_walk(&router, case, 1).await;
        assert_eq!(
            walked, whole,
            "case {case:?}: the paged walk reports the unpaged answer {whole:?}, \
             got {walked:?}"
        );
    }
}

/// Epoch seconds and nanoseconds as the instant the store holds.
fn instant(secs: i64, nanos: u32) -> SystemTime {
    UNIX_EPOCH
        + Duration::new(
            u64::try_from(secs).expect("a post-epoch instant"),
            nanos,
        )
}

#[tokio::test]
async fn records_of_one_view_beginning_inside_one_second_are_all_kept() {
    // The timeline the store holds: the open record a fresh account's PRIMARY
    // view carries, closed at the second the changes fall in, then one record
    // per sub-second instant inside that second. Each one states its own
    // management account, so the records can be told apart in what a read
    // reports.
    let (router, engine) = standalone_emulator_with_engine();
    let begins: Vec<(&str, u32)> = SUBSECOND_NANOS[2..].to_vec();
    {
        let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
        let mut state = state.lock();
        let mut recorded = vec![BillingViewSegment {
            end_date_exclusive: Some(instant(SECOND, 0)),
            ..BillingViewSegment::in_effect(PRIMARY_ARN, BILLING_DOMAIN_BILLABLE)
        }];
        for (index, (_, nanos)) in begins.iter().enumerate() {
            let end = begins
                .get(index + 1)
                .map(|(_, next)| instant(SECOND, *next));
            recorded.push(BillingViewSegment {
                begin_date_inclusive: Some(instant(SECOND, *nanos)),
                end_date_exclusive: end,
                management_account_id: Some(RECORDED_MANAGEMENT_ACCOUNT_IDS[index].to_string()),
                ..BillingViewSegment::in_effect(PRIMARY_ARN, BILLING_DOMAIN_BILLABLE)
            });
        }
        for record in recorded {
            assert!(
                state.record_billing_view_segment(record.clone()),
                "case \"seeding\": the recorded segment must fit in the store, {record:?}"
            );
        }
        let held = state
            .billing_view_segments_of(PRIMARY_ARN)
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            held.len(),
            begins.len() + 1,
            "case \"seeding\": records that began at different instants inside one \
             second are different records, got {held:?}"
        );
    }

    // Every record whose period the request covers is reported, and the one
    // record closed at the second the request opens on is not.
    let case = "three records beginning inside one second";
    let (whole, token) = list(&router, case, &over(SECOND, PERIOD_END)).await;
    assert_eq!(
        token, None,
        "case {case:?}: one page holds every segment, got {token:?}"
    );
    let reported_management: Vec<Option<String>> = whole
        .iter()
        .map(|item| item.management_account_id.clone())
        .collect();
    let want: Vec<Option<String>> = RECORDED_MANAGEMENT_ACCOUNT_IDS
        .iter()
        .map(|account| Some((*account).to_string()))
        .collect();
    assert_eq!(
        reported_management, want,
        "case {case:?}: each record reports its own management account, oldest \
         first, got {whole:?}"
    );
    let begins_reported: Vec<Option<f64>> = whole.iter().map(|item| item.begin).collect();
    assert!(
        begins_reported.windows(2).all(|pair| pair[0] < pair[1]),
        "case {case:?}: the reported segments rise through the second, got \
         {begins_reported:?}"
    );

    // And the same walk one entry at a time reports each of them once.
    let walked = paged_walk(&router, case, 1).await;
    assert_eq!(
        walked, whole,
        "case {case:?}: the paged walk reports the unpaged answer {whole:?}, got \
         {walked:?}"
    );
}
