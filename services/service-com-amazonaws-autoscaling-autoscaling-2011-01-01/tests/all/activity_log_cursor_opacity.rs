// SPDX-License-Identifier: CC0-1.0

//! The `NextToken` a paginated read of the scaling activities hands back is an OPAQUE cursor.
//!
//! RULE under test: `ActivitiesType$NextToken` is "a string that indicates that the response
//! contains more items than can be returned in a single response. To receive additional items,
//! specify this string for the NextToken value when requesting the next set of items. This
//! value is null when there are no more items to return."
//! (`smithy_query(query="doc",shape="ActivitiesType",member="NextToken")`), and the input
//! member's own documentation adds that a caller "received this token from a previous call". So
//! a token is a continuation CURSOR the service resolves back into a position, and nothing a
//! caller reads, counts or writes for itself:
//!
//! 1. it follows a page only while items remain BEYOND that page — a response that already
//!    carries every activity the read selected advertises none;
//! 2. the token the service issued resumes exactly at the first activity its page did not hold,
//!    so walking the tokens to the end reports every activity exactly once, in the order the
//!    unpaged read reports them;
//! 3. it is not a spelling of the position a client could have written itself: the plain
//!    position and the counter spelling of it are strings this service never issued, and a
//!    string it never issued names no page and is refused with the modelled `InvalidNextToken`
//!    quoting the token the caller sent.
//!
//! The tables below span what the rule generalises over: the page size a read pages with (one
//! activity at a time up to the whole list and past it), the position a cursor resumes at, and
//! the forms an unissued token takes — a counter spelling, a bare position, an empty string, a
//! word, and a mangled copy of a token this service DID issue.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{borrowed, new_engine, p, query, router_with, tag_value, tag_values, xml_unescape};

/// The launch template the group in this suite launches from: one of the suite-wide templates
/// `router_with` seeds into the account's own Amazon EC2 store.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// The zone the group places its instances in.
const ZONE: &str = "us-west-2a";

/// How many instances the group launches, and so how many activities its log holds: enough for
/// a page to stop short of the list more than once.
const ACTIVITIES: usize = 3;

/// How long this suite waits for the log to settle before calling it a failure.
///
/// A BACKSTOP, not a wait: the loop looks AGAIN until nothing is in progress, so this only
/// turns a state that never arrives into a failure instead of a hang.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The sentence a paginated read refuses a `NextToken` it did not issue with, written out here
/// rather than taken from the implementation: fixed text quoting the token the caller sent.
fn invalid_token_message(token: &str) -> String {
    format!("The token '{token}' was invalid")
}

/// Read the activities of `group`, with the pagination members given.
async fn read(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    pagination: &[(String, String)],
) -> String {
    let mut params = vec![p("AutoScalingGroupName", group)];
    params.extend(pagination.iter().cloned());
    let (status, body) = query(router, "DescribeScalingActivities", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeScalingActivities expected 200, got {status}: {body}"
    );
    body
}

/// Create one group holding `capacity` instances and look again until its activity log holds
/// nothing still running.
async fn settled_group(router: &MultiServiceRouter, group: &str, capacity: usize) {
    let (status, body) = query(
        router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
            ("MinSize", "0"),
            ("MaxSize", "5"),
            ("DesiredCapacity", capacity.to_string().as_str()),
            ("AvailabilityZones.member.1", ZONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateAutoScalingGroup for {group} expected 200, got {status}: {body}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = read(router, "settling the log", group, &[]).await;
        let codes = tag_values(&body, "StatusCode");
        if codes.len() == capacity
            && codes
                .iter()
                .all(|code| code != "InProgress" && code != "PreInService")
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the log of {group} never settled on {capacity} finished activities, got {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// A read pages through cursors it issues itself: each one resumes where its page stopped, the
/// last page carries none, and no cursor is a position a caller could have written.
#[tokio::test]
async fn the_activity_log_pages_through_opaque_cursors() {
    let router = router_with(new_engine());
    let group = "asg-cursor-opacity";
    settled_group(&router, group, ACTIVITIES).await;

    // The whole log, as the unpaged read reports it: the order every walk below must reproduce,
    // and a page that holds everything advertises no continuation.
    let whole = read(&router, "the whole log", group, &[]).await;
    let every_activity = tag_values(&whole, "ActivityId");
    assert_eq!(
        every_activity.len(),
        ACTIVITIES,
        "the group must record one activity per instance it launched, got {whole}"
    );
    assert!(
        tag_value(&whole, "NextToken").is_empty(),
        "a page holding every activity advertises no continuation, got {whole}"
    );

    // One row per page size the rule generalises over, from a page of one up to a page larger
    // than the whole log.
    for size in 1..=ACTIVITIES + 1 {
        let case = format!("pages of {size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token = String::new();
        let mut issued: Vec<String> = Vec::new();
        while walked.len() < ACTIVITIES {
            let mut pagination = vec![p("MaxRecords", size.to_string())];
            if !token.is_empty() {
                pagination.push(p("NextToken", token.clone()));
            }
            let body = read(&router, &case, group, &pagination).await;
            let page = tag_values(&body, "ActivityId");
            let expected = size.min(ACTIVITIES - walked.len());
            assert_eq!(
                page.len(),
                expected,
                "case {case:?}: expected {expected} activities on the page after {} walked, got \
                 {body}",
                walked.len()
            );
            walked.extend(page);
            token = tag_value(&body, "NextToken");
            let more = walked.len() < ACTIVITIES;
            assert_eq!(
                !token.is_empty(),
                more,
                "case {case:?}: expected a continuation: {more} after {} activities, got {body}",
                walked.len()
            );
            if more {
                // The cursor states no position a caller could have written for itself: neither
                // the plain position it resumes at nor the counter spelling of it.
                let position = walked.len();
                assert!(
                    token != position.to_string()
                        && token != format!("next-{position}")
                        && token.parse::<usize>().is_err(),
                    "case {case:?}: the cursor must not spell the position {position} it \
                     resumes at, got {token:?}"
                );
                issued.push(token.clone());
            }
        }
        assert_eq!(
            walked, every_activity,
            "case {case:?}: the pages together must report every activity once, in the order the \
             unpaged read reports them"
        );
        // One position, one cursor: a cursor this service hands out resolves back to the
        // position it was issued for, so two positions are never the same string.
        let mut distinct = issued.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            issued.len(),
            "case {case:?}: each position must have its own cursor, got {issued:?}"
        );
    }
}

/// A string this service never issued names no page: it is refused with the modelled
/// `InvalidNextToken`, quoting the token the caller sent.
#[tokio::test]
async fn a_cursor_this_service_never_issued_names_no_page() {
    let router = router_with(new_engine());
    let group = "asg-cursor-refusals";
    settled_group(&router, group, ACTIVITIES).await;

    // The cursor the service DOES issue for the second page, which the mangled forms below are
    // built from — and which is served, so the rows that are refused are refused for what they
    // are and not for the page they name.
    let first = read(
        &router,
        "the first page",
        group,
        &[p("MaxRecords", "1".to_string())],
    )
    .await;
    let issued = tag_value(&first, "NextToken");
    assert!(
        !issued.is_empty(),
        "a page that stops short of the log must carry a cursor, got {first}"
    );
    let resumed = read(
        &router,
        "the cursor the service issued",
        group,
        &[p("NextToken", issued.clone())],
    )
    .await;
    assert_eq!(
        tag_values(&resumed, "ActivityId").len(),
        ACTIVITIES - 1,
        "the issued cursor must resume at the activity its page did not hold, got {resumed}"
    );

    // (case, the token the request sends)
    let rows: Vec<(String, String)> = vec![
        ("a counter spelling of the first position".to_string(), "next-1".to_string()),
        ("a counter spelling of a later position".to_string(), "next-2".to_string()),
        ("a bare position".to_string(), "1".to_string()),
        ("a bare zero".to_string(), "0".to_string()),
        ("no token at all".to_string(), String::new()),
        ("a word".to_string(), "not-a-token-this-service-issued".to_string()),
        (
            "an issued cursor in upper case".to_string(),
            issued.to_uppercase(),
        ),
        (
            "an issued cursor with a byte appended".to_string(),
            format!("{issued}00"),
        ),
    ];

    for (case, token) in &rows {
        let (status, body) = query(
            &router,
            "DescribeScalingActivities",
            &[
                ("AutoScalingGroupName", group),
                ("NextToken", token.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the token {token:?} to be refused, got {status}: {body}"
        );
        assert_eq!(
            tag_value(&body, "Code"),
            "InvalidNextToken",
            "case {case:?}: expected the modelled InvalidNextToken, got {body}"
        );
        assert_eq!(
            xml_unescape(&tag_value(&body, "Message")),
            invalid_token_message(token),
            "case {case:?}: the refusal must quote the token the caller sent, got {body}"
        );
    }
}
