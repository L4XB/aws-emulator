// SPDX-License-Identifier: CC0-1.0

//! Cover for `ListSchedules`: the listing of the schedules this account holds, served
//! one modelled page at a time and narrowed to the schedules that run one job.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a
//! restJson1 `GET /schedules`), so what is asserted is the HTTP status, the error code
//! and the JSON body a client sees.
//!
//! The tables below span the classes the implementation generalises over rather than
//! one recorded request: every page size from the smallest published one to the largest
//! and the server's own default, a store whose creation order is not its name order,
//! each shape of a schedule's `JobNames` list (none, one, several), each published bound
//! of `MaxResults` and one past it, and each form a token the service never issued can
//! take.

use serde_json::{json, Value};

use crate::databrew_harness::{job_outputs, label, Emulator, Reply, ARN_PREFIX, CALLER_PRINCIPAL};

/// `ListSchedules`: `GET /schedules` (model: `smithy_query(query="operation",
/// operation="ListSchedules")`), with the query string a case asks for.
async fn list_schedules(emulator: &Emulator, query: &str) -> Reply {
    let uri = match query {
        "" => "/schedules".to_string(),
        query => format!("/schedules?{query}"),
    };
    emulator.call("GET", &uri, None).await
}

/// `DescribeSchedule`: `GET /schedules/{Name}`.
async fn describe_schedule(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call("GET", &format!("/schedules/{}", label(name)), None)
        .await
}

/// `CreateRecipeJob`: the job a schedule names. `RoleArn` and one selected output are
/// the only other members it requires.
async fn given_job(emulator: &Emulator, name: &str) {
    let created = emulator
        .call(
            "POST",
            "/recipeJobs",
            Some(json!({
                "Name": name,
                "RoleArn": "arn:aws:iam::000000000000:role/brew",
                "Outputs": job_outputs("out/"),
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the job {name:?} a schedule names must be created, got {} {:?}",
        created.status, created.body
    );
}

/// `CreateSchedule`: `POST /schedules`, naming `job_names` and carrying the extra
/// members the row asks for.
async fn given_schedule(
    emulator: &Emulator,
    name: &str,
    job_names: &[&str],
    extra: &[(&str, Value)],
) {
    let mut body = json!({
        "Name": name,
        "CronExpression": "cron(0 12 * * ? *)",
        "JobNames": job_names,
    });
    for (member, value) in extra {
        body[*member] = value.clone();
    }
    let created = emulator.call("POST", "/schedules", Some(body)).await;
    assert_eq!(
        created.status, 200,
        "the schedule {name:?} the listing reports must be created, got {} {:?}",
        created.status, created.body
    );
}

/// The `Name` of every schedule a listing reported, in the order it reported them.
fn listed_names(reply: &Reply) -> Vec<String> {
    reply.body["Schedules"]
        .as_array()
        .map(|schedules| {
            schedules
                .iter()
                .map(|schedule| schedule["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The one schedule of `name` the listing reported, or `None` when it reported none.
fn listed_schedule(reply: &Reply, name: &str) -> Option<Value> {
    reply.body["Schedules"]
        .as_array()?
        .iter()
        .find(|schedule| schedule["Name"].as_str() == Some(name))
        .cloned()
}

/// The account every resource of this emulator belongs to, read out of the ARN prefix
/// its resources carry rather than written out a second time.
fn emulator_account() -> &'static str {
    ARN_PREFIX
        .split(':')
        .nth(4)
        .expect("the ARN prefix carries an account id")
}

/// Every page of the listing, followed to the end, as the names it reported — asserting
/// on the way that no page is larger than `page_size` asked for.
async fn walk_every_page(
    emulator: &Emulator,
    case: &str,
    page_size: Option<i32>,
    job_name: Option<&str>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // A listing of a bounded store terminates in a bounded number of pages; the bound
    // is generous so a correct emulator never reaches it.
    for _ in 0..100 {
        let mut query: Vec<String> = Vec::new();
        if let Some(page_size) = page_size {
            query.push(format!("maxResults={page_size}"));
        }
        if let Some(job_name) = job_name {
            query.push(format!("jobName={job_name}"));
        }
        if let Some(token) = &token {
            query.push(format!("nextToken={token}"));
        }
        let listed = list_schedules(emulator, &query.join("&")).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListSchedules to answer 200, got {} {:?}",
            listed.status, listed.body
        );
        let page = listed_names(&listed);
        if let Some(page_size) = page_size {
            assert!(
                page.len() <= page_size as usize,
                "case {case:?}: a page must carry at most {page_size} schedules, got {page:?}"
            );
        }
        names.extend(page);
        let next = listed.text("NextToken");
        token = (!next.is_empty()).then_some(next);
        if token.is_none() {
            return names;
        }
    }
    panic!("case {case:?}: the listing must end, it reported {names:?} and asked for more");
}

/// The listing reports every schedule this account holds, in name order, whatever page
/// size it is asked for — and the token resumes after the page it was handed out with.
///
/// The rows differ along the page size: each published bound of `MaxResults` (range
/// 1..100, model: `smithy_query(query="operation", operation="ListSchedules")`), a size
/// inside it, and no `MaxResults` at all, which the server sizes itself.
#[tokio::test]
async fn a_schedule_listing_walks_every_schedule_in_name_order() {
    let emulator = Emulator::new();

    // A store with nothing in it: `Schedules` is required, so the listing reports an
    // empty list rather than omitting the member, and there is nothing to resume after.
    let empty = list_schedules(&emulator, "").await;
    assert_eq!(
        empty.status, 200,
        "case \"an account with no schedule\": expected 200, got {} {:?}",
        empty.status, empty.body
    );
    assert_eq!(
        empty.member("Schedules"),
        json!([]),
        "case \"an account with no schedule\": expected an empty list, got {:?}",
        empty.body
    );
    assert!(
        empty.is_absent("NextToken"),
        "case \"an account with no schedule\": expected no NextToken, got {:?}",
        empty.body["NextToken"]
    );

    // Created in an order that is NOT their name order, and spanning the documented
    // character set, so the listing's order is the stored names' rather than the
    // creates' ("Valid characters are alphanumeric (A-Z, a-z, 0-9), hyphen (-), period
    // (.), and space" — `smithy_query(query="doc", shape="CreateScheduleRequest",
    // member="Name")`).
    let created_in_this_order = [
        "zulu", "alpha", "mike schedule", "bravo.2", "Charlie", "delta-9", "echo",
    ];
    given_job(&emulator, "nightly").await;
    for name in created_in_this_order {
        given_schedule(&emulator, name, &["nightly"], &[]).await;
    }
    let mut expected: Vec<String> = created_in_this_order
        .iter()
        .map(ToString::to_string)
        .collect();
    expected.sort();

    for (case, page_size) in [
        ("the smallest published page", Some(1)),
        ("a page inside the published range", Some(3)),
        ("the largest published page", Some(100)),
        ("no MaxResults: the page the server sizes", None),
    ] {
        assert_eq!(
            walk_every_page(&emulator, case, page_size, None).await,
            expected,
            "case {case:?}: the pages together must report every schedule in name order"
        );
    }

    // A page carries at most what was asked for, and the token resumes AFTER it rather
    // than restarting.
    let first = list_schedules(&emulator, "maxResults=2").await;
    assert_eq!(
        listed_names(&first),
        expected[..2].to_vec(),
        "case \"the first page of two\": unexpected page, got {:?}",
        first.body["Schedules"]
    );
    let token = first.text("NextToken");
    assert!(
        !token.is_empty(),
        "case \"the first page of two\": expected a NextToken, got {:?}",
        first.body
    );
    let second = list_schedules(&emulator, &format!("maxResults=2&nextToken={token}")).await;
    assert_eq!(
        listed_names(&second),
        expected[2..4].to_vec(),
        "case \"the page after the token\": unexpected page, got {:?}",
        second.body["Schedules"]
    );

    // The listing is a read: it changes nothing a later caller sees, so the same
    // request served again answers the same page.
    let again = list_schedules(&emulator, "maxResults=2").await;
    assert_eq!(
        again.body, first.body,
        "case \"the same page twice\": a listing must change nothing, got {:?} then {:?}",
        first.body, again.body
    );
}

/// Naming a job narrows the listing to the schedules that run THAT job, and each of them
/// is reported exactly once across the pages, whatever page size the walk asks for.
///
/// The rows differ along how many of the stored schedules run the named job — none, one,
/// several, and every one of them — and along the shape of each schedule's `JobNames`
/// list, since a schedule runs "a list of jobs" (model: `Schedule$JobNames`) and so can
/// match through any entry of it.
#[tokio::test]
async fn a_listing_narrowed_to_a_job_reports_the_schedules_that_run_it() {
    let emulator = Emulator::new();
    for job in ["alpha-job", "beta-job", "gamma-job"] {
        given_job(&emulator, job).await;
    }

    // name -> the jobs that schedule runs.
    let stored: [(&str, &[&str]); 6] = [
        ("every-job", &["alpha-job", "beta-job", "gamma-job"]),
        ("first-only", &["alpha-job"]),
        ("last-of-two", &["beta-job", "alpha-job"]),
        ("beta-and-gamma", &["beta-job", "gamma-job"]),
        ("no-job", &[]),
        ("gamma-only", &["gamma-job"]),
    ];
    for (name, job_names) in stored {
        given_schedule(&emulator, name, job_names, &[]).await;
    }

    let cases: [(&str, &str, Vec<&str>); 4] = [
        (
            "a job two schedules run",
            "gamma-job",
            vec!["beta-and-gamma", "every-job", "gamma-only"],
        ),
        (
            "a job named first by one schedule and last by another",
            "alpha-job",
            vec!["every-job", "first-only", "last-of-two"],
        ),
        (
            "a job three schedules run",
            "beta-job",
            vec!["beta-and-gamma", "every-job", "last-of-two"],
        ),
        ("a job no schedule runs", "alpha-job-2", vec![]),
    ];

    for (case, job_name, expected) in cases {
        let expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
        // Every page size, so the narrowing is not an artefact of one page holding
        // everything: a page is full whenever enough MATCHING schedules remain.
        for page_size in [Some(1), Some(2), Some(100), None] {
            let walked = walk_every_page(&emulator, case, page_size, Some(job_name)).await;
            assert_eq!(
                walked, expected,
                "case {case:?} (maxResults {page_size:?}): expected {expected:?}, got {walked:?}"
            );
        }
    }

    // A schedule that names no job at all is reported only by the unnarrowed listing.
    let all = walk_every_page(&emulator, "no jobName at all", Some(2), None).await;
    let mut every_name: Vec<String> = stored.iter().map(|(name, _)| name.to_string()).collect();
    every_name.sort();
    assert_eq!(
        all, every_name,
        "case \"no jobName at all\": expected every schedule, got {all:?}"
    );
}

/// One row of [`a_listed_schedule_reports_what_a_read_by_name_reports`]: the case's
/// label, the schedule's name, the jobs it runs, the extra members its create carries,
/// and whether it is updated after it is created.
type ShapeCase = (
    &'static str,
    &'static str,
    &'static [&'static str],
    Vec<(&'static str, Value)>,
    bool,
);

/// A schedule read out of the listing carries what a read of it by name reports, for
/// every shape a schedule can take.
///
/// `Schedule` carries the same members as `DescribeScheduleResponse` apart from the
/// owning account (model: `smithy_query(query="shape", shape="Schedule")`), so a client
/// reading a schedule out of a listing learns what a read by name would say.
#[tokio::test]
async fn a_listed_schedule_reports_what_a_read_by_name_reports() {
    let emulator = Emulator::new();
    for job in ["one-job", "other-job"] {
        given_job(&emulator, job).await;
    }

    let cases: [ShapeCase; 5] = [
        ("no jobs, no tags", "plain", &[], Vec::new(), false),
        ("one job", "single", &["one-job"], Vec::new(), false),
        (
            "several jobs, in the order the create gave",
            "several",
            &["other-job", "one-job"],
            Vec::new(),
            false,
        ),
        (
            "tags the create carried",
            "tagged schedule",
            &["one-job"],
            vec![("Tags", json!({"team": "data", "env": "test"}))],
            false,
        ),
        (
            "a schedule an update modified",
            "updated.1",
            &["one-job"],
            Vec::new(),
            true,
        ),
    ];

    for (case, name, job_names, extra, update) in cases {
        given_schedule(&emulator, name, job_names, &extra).await;
        if update {
            let updated = emulator
                .call(
                    "PUT",
                    &format!("/schedules/{}", label(name)),
                    Some(json!({"CronExpression": "cron(0 1 * * ? *)", "JobNames": ["other-job"]})),
                )
                .await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: the update must be served, got {} {:?}",
                updated.status, updated.body
            );
        }

        let listed = list_schedules(&emulator, "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListSchedules to answer 200, got {} {:?}",
            listed.status, listed.body
        );
        let schedule = listed_schedule(&listed, name).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must report {name:?}, got {:?}",
                listed.body
            )
        });
        let described = describe_schedule(&emulator, name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeSchedule to answer 200, got {} {:?}",
            described.status, described.body
        );

        // Every member the listed shape shares with the read of one schedule by name.
        for member in [
            "Name",
            "CronExpression",
            "JobNames",
            "Tags",
            "ResourceArn",
            "CreateDate",
            "CreatedBy",
            "LastModifiedDate",
            "LastModifiedBy",
        ] {
            assert_eq!(
                schedule.get(member).cloned().unwrap_or(Value::Null),
                described.member(member),
                "case {case:?}: the listed {member} must be the one a read by name \
                 reports, got {:?} and {:?}",
                schedule.get(member),
                described.member(member)
            );
        }
        assert_eq!(
            schedule["ResourceArn"].as_str().unwrap_or_default(),
            format!("{ARN_PREFIX}schedule/{name}"),
            "case {case:?}: unexpected ResourceArn, got {:?}",
            schedule["ResourceArn"]
        );
        assert_eq!(
            schedule["CreatedBy"].as_str().unwrap_or_default(),
            CALLER_PRINCIPAL,
            "case {case:?}: expected CreatedBy to name the calling principal, got {:?}",
            schedule["CreatedBy"]
        );
        // `AccountId` is "the ID of the Amazon Web Services account that owns the
        // schedule" (model: `Schedule$AccountId`), which the listed shape carries and
        // the read by name does not.
        assert_eq!(
            schedule["AccountId"].as_str().unwrap_or_default(),
            emulator_account(),
            "case {case:?}: expected the owning account, got {:?}",
            schedule["AccountId"]
        );
        // Both modification members are reported only once something has modified the
        // schedule; the model makes both optional.
        for member in ["LastModifiedDate", "LastModifiedBy"] {
            assert_eq!(
                schedule.get(member).is_some(),
                update,
                "case {case:?}: unexpected {member}, got {:?}",
                schedule.get(member)
            );
        }
    }
}

/// A `MaxResults` outside the published range is refused, and each published bound is
/// served.
///
/// Source: `MaxResults100` ranges 1..100 (model: `smithy_query(query="operation",
/// operation="ListSchedules")`), so each bound is tried, and one value past it.
#[tokio::test]
async fn a_max_results_outside_the_published_range_is_refused() {
    let emulator = Emulator::new();
    given_schedule(&emulator, "only", &[], &[]).await;

    for (case, max_results) in [("the smallest published value", 1), ("the largest", 100)] {
        let listed = list_schedules(&emulator, &format!("maxResults={max_results}")).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?} (maxResults {max_results}): expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed_names(&listed),
            vec!["only".to_string()],
            "case {case:?}: unexpected listing, got {:?}",
            listed.body["Schedules"]
        );
    }

    for (case, max_results) in [("below the minimum", 0), ("above the maximum", 101)] {
        let refused = list_schedules(&emulator, &format!("maxResults={max_results}")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (maxResults {max_results}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
    }
}

/// A `NextToken` this listing never issued is refused with the modelled
/// `ValidationException` (HTTP 400 — the only client error `ListSchedules` models)
/// naming that token, and the refused call leaves the listing as it was.
///
/// The rows span the forms such a token takes: text that is no token at all, a
/// truncated one, one whose bytes are not a name, and one in another format's encoding.
#[tokio::test]
async fn a_next_token_the_listing_never_issued_is_refused() {
    let emulator = Emulator::new();
    for name in ["one", "two", "three"] {
        given_schedule(&emulator, name, &[], &[]).await;
    }
    let before = list_schedules(&emulator, "").await;

    for (case, token) in [
        ("text that is no token at all", "not-a-token"),
        ("a truncated token", "abc"),
        ("bytes that are not a name", "ff"),
        ("a token in another format's encoding", "bmV4dC1wYWdl"),
    ] {
        let refused = list_schedules(&emulator, &format!("nextToken={token}")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (nextToken {token:?}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.error_message(),
            format!("Invalid next token: {token}"),
            "case {case:?}: unexpected message, got {:?}",
            refused.body
        );
    }

    let after = list_schedules(&emulator, "").await;
    assert_eq!(
        after.body, before.body,
        "a refused token must leave the listing as it was, got {:?} then {:?}",
        before.body, after.body
    );

    // The positive control: the token this listing DID issue resumes after its page.
    let first = list_schedules(&emulator, "maxResults=1").await;
    let token = first.text("NextToken");
    let resumed = list_schedules(&emulator, &format!("nextToken={token}")).await;
    assert_eq!(
        resumed.status, 200,
        "case \"the token this listing issued\": expected 200, got {} {:?}",
        resumed.status, resumed.body
    );
    assert_eq!(
        listed_names(&resumed),
        vec!["three".to_string(), "two".to_string()],
        "case \"the token this listing issued\": expected the schedules after the first \
         page, got {:?}",
        resumed.body["Schedules"]
    );
}

/// A schedule a delete took is gone from the listing, and the listing reports what the
/// store holds rather than what was ever created.
#[tokio::test]
async fn a_deleted_schedule_leaves_the_listing() {
    let emulator = Emulator::new();
    for name in ["keep", "drop"] {
        given_schedule(&emulator, name, &[], &[]).await;
    }
    let deleted = emulator
        .call("DELETE", &format!("/schedules/{}", label("drop")), None)
        .await;
    assert_eq!(
        deleted.status, 200,
        "the schedule must be deleted, got {} {:?}",
        deleted.status, deleted.body
    );

    let listed = list_schedules(&emulator, "").await;
    assert_eq!(
        listed_names(&listed),
        vec!["keep".to_string()],
        "case \"a deleted schedule\": the listing must report only what the store holds, \
         got {:?}",
        listed.body["Schedules"]
    );
}
