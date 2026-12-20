// SPDX-License-Identifier: CC0-1.0

//! What `ListAdvancedPromptOptimizationJobs` reports, over the same `MultiServiceRouter` the
//! emulator boots (`crate::support`).
//!
//! THE RULE UNDER TEST: the listing projects the stored advanced prompt optimization jobs of
//! the account-region the request addressed — one `AdvancedPromptOptimizationJobSummary`
//! apiece, every member of it off the same record `GetAdvancedPromptOptimizationJob` reports
//! and in the same modelled wire form, including the status that job holds at the instant of
//! the call — ordered by the creation time its `sortBy` admits in the direction `sortOrder`
//! asks for, and paged with `maxResults` / `nextToken` so the pages partition the listing
//! with neither a gap nor a repeat; a `nextToken` this service did not issue is refused with
//! 400 `ValidationException`.
//!
//! The assertions run over a SET of jobs and requests that differ along what the rule
//! generalises over: the Region a job was created in, its name and how many model
//! configurations it carries, the page size asked for, the sort order, whether a job has been
//! stopped, and the forms a pagination token arrives in.
//!
//! Every expectation is derived from the model
//! (`smithy_query(query="operation",operation="ListAdvancedPromptOptimizationJobs")` /
//! `query="shape",shape="AdvancedPromptOptimizationJobSummary,SortJobsBy,SortOrder"`).

use ::aws_smithy_schema::traits::TimestampFormat;
use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::ops::types::AdvancedPromptOptimizationJobSummary;

use crate::support::{date_time_seconds, emulator, label, Emulator, Reply, REGION};

/// One other Region a job is created in, and a third no job of this suite is created in: a
/// job's ARN carries the Region it was submitted in, so a job of another Region is another
/// account-region's resource.
const OTHER_REGION: &str = "eu-central-1";
const EMPTY_REGION: &str = "ap-southeast-2";

/// `S3Uri` / `S3UriFolder` values the input and output configurations admit
/// (`smithy_query(query="shape",shape="AdvancedPromptOptimizationInputConfig,AdvancedPromptOptimizationOutputConfig")`).
const INPUT_URI: &str = "s3://prompt-optimization-input/templates.jsonl";
const OUTPUT_URI: &str = "s3://prompt-optimization-output/results/";

/// `AdvancedPromptOptimizationModelIdentifier` values the model admits
/// (`smithy_query(query="shape",shape="ModelConfiguration")`).
const MODEL_IDS: &[&str] = &[
    "anthropic.claude-v2",
    "amazon.titan-text-express-v1",
    "meta.llama3-8b-instruct-v1",
];

/// `AdvancedPromptOptimizationJobStatus` values a job of this suite holds: the status every
/// accepted job carries while it runs, and the two a stop walks it through
/// (`smithy_query(query="shape",shape="AdvancedPromptOptimizationJobStatus")`).
const IN_PROGRESS: &str = "InProgress";
const STOPPING: &str = "Stopping";
const STOPPED: &str = "Stopped";

/// The largest page this listing answers with: `maxResults` is `@range(1..1000)` and
/// `AdvancedPromptOptimizationJobSummaries` carries no `@length`, so 1000 is the whole span
/// the member admits.
const MAX_PAGE_SIZE: usize = 1000;

/// How long a case polls the listing for before it concludes the move the clock owes is
/// stuck: an absolute bound, generous next to the sub-second span this service arms, so a
/// loaded machine has room.
const POLL_BUDGET: std::time::Duration = std::time::Duration::from_secs(45);

/// How long a case waits between two listings while it polls.
const POLL_STEP: std::time::Duration = std::time::Duration::from_millis(50);

/// One job this suite creates: the Region it is submitted in, its name, and how many model
/// configurations it carries (`ModelConfigurations` is `@length(1..5)`).
struct Job {
    region: &'static str,
    name: &'static str,
    model_configurations: usize,
}

/// Seven jobs: six in [`REGION`], so more than one page of them at every page size a case
/// asks for, and one in another Region.
const JOBS: &[Job] = &[
    Job {
        region: REGION,
        name: "a",
        model_configurations: 1,
    },
    Job {
        region: REGION,
        name: "optimization.name+two-2",
        model_configurations: 3,
    },
    Job {
        region: REGION,
        name: "listing-third",
        model_configurations: 5,
    },
    Job {
        region: REGION,
        name: "listing-fourth",
        model_configurations: 2,
    },
    Job {
        region: REGION,
        name: "listing-fifth",
        model_configurations: 1,
    },
    Job {
        region: REGION,
        name: "listing-sixth",
        model_configurations: 4,
    },
    Job {
        region: OTHER_REGION,
        name: "listing-elsewhere",
        model_configurations: 1,
    },
];

/// The request body of one row of [`JOBS`].
fn create_body(job: &Job) -> Value {
    let configurations: Vec<Value> = (0..job.model_configurations)
        .map(|index| json!({ "modelId": MODEL_IDS[index % MODEL_IDS.len()] }))
        .collect();
    json!({
        "jobName": job.name,
        "inputConfig": { "s3Uri": INPUT_URI },
        "outputConfig": { "s3Uri": OUTPUT_URI },
        "modelConfigurations": configurations,
    })
}

/// Create every job of [`JOBS`], in order, and hand back the `jobArn` each one minted.
async fn given_jobs(emu: &Emulator) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    for job in JOBS {
        let created = emu
            .call_in_region(
                job.region,
                "POST",
                "/advanced-prompt-optimization-jobs",
                Some(create_body(job)),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the create that seeds this row must answer 200, got {} {:?}",
            job.name, created.status, created.body
        );
        arns.push(created.text("jobArn"));
    }
    arns
}

/// `GET /advanced-prompt-optimization-jobs` in `region`, with `query` appended when it
/// carries anything.
async fn list_in_region(emu: &Emulator, region: &str, query: &str) -> Reply {
    let path = if query.is_empty() {
        "/advanced-prompt-optimization-jobs".to_string()
    } else {
        format!("/advanced-prompt-optimization-jobs?{query}")
    };
    emu.call_in_region(region, "GET", &path, None).await
}

/// The same, asserting the modelled success status: the operation is bound to
/// `@http(code: 200)`.
async fn listed(emu: &Emulator, region: &str, query: &str) -> Value {
    let reply = list_in_region(emu, region, query).await;
    assert_eq!(
        reply.status, 200,
        "case {query:?}: ListAdvancedPromptOptimizationJobs is bound to @http(code: 200), got \
         {} {:?}",
        reply.status, reply.body
    );
    reply.body
}

/// The summaries a listing page carries, in the order it reports them.
fn summaries_of(body: &Value) -> Vec<Value> {
    body.get("jobSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `jobArn` of each summary a page carries, in the order it reports them.
fn arns_of(body: &Value) -> Vec<String> {
    summaries_of(body)
        .iter()
        .map(|summary| {
            summary
                .get("jobArn")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("every summary carries a jobArn, got {summary}"))
                .to_string()
        })
        .collect()
}

/// Every job ARN a listing reports across its pages, following `nextToken` the way a client
/// does.
async fn every_arn(emu: &Emulator, region: &str, query: &str) -> Vec<String> {
    let mut arns: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let paged = match token.as_deref() {
            Some(token) => format!("{query}&nextToken={token}"),
            None => query.to_string(),
        };
        let body = listed(emu, region, paged.trim_start_matches('&')).await;
        let page = arns_of(&body);
        assert!(
            page.len() <= MAX_PAGE_SIZE,
            "case {query:?}: a page carries at most {MAX_PAGE_SIZE} summaries, got {}",
            page.len()
        );
        arns.extend(page);
        token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            return arns;
        }
        assert!(
            arns.len() <= JOBS.len(),
            "case {query:?}: the pages must not repeat a job, got {arns:?}"
        );
    }
}

/// The ARNs of the jobs this suite created in `region`, in creation order — which is the
/// order the one `sortBy` value, `CreationTime`, ascending, puts them in.
fn created_in(region: &str, arns: &[String]) -> Vec<String> {
    JOBS.iter()
        .zip(arns)
        .filter(|(job, _)| job.region == region)
        .map(|(_, arn)| arn.clone())
        .collect()
}

/// Read one job back, the way `GetAdvancedPromptOptimizationJob` is bound.
async fn get(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "GET",
        &format!(
            "/advanced-prompt-optimization-jobs/{}",
            label(identifier)
        ),
        None,
    )
    .await
}

/// The `jobStatus` the listing reports for `arn`, or `None` when the listing does not carry
/// it.
async fn listed_status(emu: &Emulator, region: &str, arn: &str) -> Option<String> {
    let body = listed(emu, region, "").await;
    summaries_of(&body)
        .iter()
        .find(|summary| summary.get("jobArn").and_then(Value::as_str) == Some(arn))
        .and_then(|summary| summary.get("jobStatus").and_then(Value::as_str))
        .map(str::to_string)
}

// ---------------------------------------------------------------------------------------
// The listing reports the jobs of the addressed account-region, in the order it is asked for.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_listing_reports_every_job_of_the_region_in_the_order_asked_for() {
    let emu = emulator();
    let arns = given_jobs(&emu).await;
    let here = created_in(REGION, &arns);
    let mut reversed = here.clone();
    reversed.reverse();

    // (case, the query, the ARNs it reports)
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        ("no sort member at all", "", here.clone()),
        (
            "the one sortBy value the member admits",
            "sortBy=CreationTime",
            here.clone(),
        ),
        (
            "sortOrder Ascending, which is the order an absent member takes",
            "sortBy=CreationTime&sortOrder=Ascending",
            here.clone(),
        ),
        (
            "sortOrder Descending",
            "sortBy=CreationTime&sortOrder=Descending",
            reversed.clone(),
        ),
        (
            "sortOrder Descending with no sortBy beside it",
            "sortOrder=Descending",
            reversed,
        ),
    ];
    for (case, query, expected) in rows {
        let reported = every_arn(&emu, REGION, query).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the jobs {expected:?}, got {reported:?}"
        );
    }

    // A job created in another Region is another account-region's resource, so each Region
    // reports its own jobs and no other.
    let elsewhere = every_arn(&emu, OTHER_REGION, "").await;
    assert_eq!(
        elsewhere,
        created_in(OTHER_REGION, &arns),
        "case \"another region\": a listing reports that region's own jobs, got {elsewhere:?}"
    );

    // A Region nothing was submitted in reports an EMPTY list rather than a response without
    // the member, and hands back no cursor: there is no further page to ask for.
    let empty = listed(&emu, EMPTY_REGION, "").await;
    assert_eq!(
        empty.get("jobSummaries"),
        Some(&json!([])),
        "case \"a region with no job\": expected an empty jobSummaries, got {empty:?}"
    );
    assert_eq!(
        empty.get("nextToken"),
        None,
        "case \"a region with no job\": a listing with nothing left to report carries no \
         nextToken, got {empty:?}"
    );

    // The listing is a REPORTING operation, so two listings of one unchanged store agree:
    // reading it changes nothing a later caller sees.
    let again = every_arn(&emu, REGION, "").await;
    assert_eq!(
        again, here,
        "case \"a second listing\": a read changes nothing, got {again:?}"
    );
}

// ---------------------------------------------------------------------------------------
// The pages partition the listing.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_pages_partition_the_listing_whatever_the_page_size() {
    let emu = emulator();
    let arns = given_jobs(&emu).await;
    let here = created_in(REGION, &arns);
    let mut reversed = here.clone();
    reversed.reverse();

    // (case, maxResults, the size of the first page it yields)
    let rows = [
        ("one job per page", Some(1), 1),
        ("two jobs per page", Some(2), 2),
        ("one short of the listing", Some(here.len() - 1), here.len() - 1),
        ("exactly the listing", Some(here.len()), here.len()),
        ("more than the region holds", Some(100), here.len()),
        ("the modelled maximum", Some(MAX_PAGE_SIZE), here.len()),
        ("no maxResults at all", None, here.len()),
    ];
    for (case, max_results, first_page) in rows {
        let query = max_results.map_or_else(String::new, |max| format!("maxResults={max}"));
        let body = listed(&emu, REGION, &query).await;
        let page = arns_of(&body);
        assert_eq!(
            page.len(),
            first_page,
            "case {case:?}: expected {first_page} summaries on the first page, got {page:?}"
        );
        assert_eq!(
            page,
            here[..first_page],
            "case {case:?}: the first page is the first {first_page} jobs in creation order, \
             got {page:?}"
        );
        // A cursor is handed back exactly when a job of this Region is still unreported.
        let carried = body.get("nextToken").and_then(Value::as_str);
        assert_eq!(
            carried.is_some(),
            first_page < here.len(),
            "case {case:?}: a cursor is handed back only while jobs are left to report, got \
             {carried:?}"
        );
        // The pages partition the listing: every job of the Region, once, in order, at this
        // page size — in both directions, because the cursor names a position in the order
        // the request asked for.
        let ascending = every_arn(&emu, REGION, &query).await;
        assert_eq!(
            ascending, here,
            "case {case:?}: the pages report every job of the region once, got {ascending:?}"
        );
        let descending_query = if query.is_empty() {
            "sortOrder=Descending".to_string()
        } else {
            format!("{query}&sortOrder=Descending")
        };
        let descending = every_arn(&emu, REGION, &descending_query).await;
        assert_eq!(
            descending, reversed,
            "case {case:?} (descending): the pages report every job of the region once, got \
             {descending:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// A summary is the record a read of that one job reports.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_summary_reports_what_a_read_of_the_same_job_reports() {
    let emu = emulator();
    let arns = given_jobs(&emu).await;
    let here = created_in(REGION, &arns);

    let body = listed(&emu, REGION, "").await;
    let summaries = summaries_of(&body);
    assert_eq!(
        summaries.len(),
        here.len(),
        "the listing must report every job this suite created in {REGION}, got {body:?}"
    );

    for summary in &summaries {
        let arn = summary
            .get("jobArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("every summary carries a jobArn, got {summary}"));
        assert!(
            here.contains(&arn.to_string()),
            "case {arn:?}: the listing reports a job some create minted, got {summary}"
        );
        let read = get(&emu, REGION, arn).await;
        assert_eq!(
            read.status, 200,
            "case {arn:?}: the job the listing reported must be readable, got {} {:?}",
            read.status, read.body
        );
        // Both instants are modelled `@timestampFormat("date-time")`, so each is RFC 3339
        // TEXT on the restJson1 wire rather than the protocol's default epoch number — the
        // form no generated client reads back into the modelled `date-time`.
        for member in ["creationTime", "lastModifiedTime"] {
            let value = summary.get(member).cloned().unwrap_or(Value::Null);
            let text = value.as_str().unwrap_or_else(|| {
                panic!(
                    "case {arn:?}: {member} is modelled @timestampFormat(\"date-time\"), so it \
                     must be an RFC 3339 string, got {value}"
                )
            });
            // It parses with the codec the wire uses, so it is that form and not some other
            // string.
            date_time_seconds(arn, text);
        }
        // Every member `AdvancedPromptOptimizationJobSummary` carries is also a member the
        // read reports, and the two come off ONE stored record — the instants included, which
        // are `@timestampFormat("date-time")` in both, so the two spellings are compared as
        // they arrive.
        for member in [
            "jobArn",
            "jobName",
            "jobStatus",
            "creationTime",
            "lastModifiedTime",
        ] {
            assert_eq!(
                summary.get(member).cloned().unwrap_or(Value::Null),
                read.get(member),
                "case {arn:?}: {member} must agree between the listing and the read, got {:?} \
                 and {:?}",
                summary.get(member),
                read.get(member)
            );
        }
        // The members the summary is modelled with are all present, so a client reading it
        // finds the required ones.
        for member in ["jobArn", "jobName", "jobStatus", "creationTime"] {
            assert!(
                summary.get(member).is_some_and(|value| !value.is_null()),
                "case {arn:?}: {member} is modelled @required, got {summary}"
            );
        }
        // A summary carries the members of the SUMMARY shape and no member of the read that
        // the shape does not declare.
        for absent in ["inputConfig", "outputConfig", "modelConfigurations"] {
            assert_eq!(
                summary.get(absent),
                None,
                "case {arn:?}: {absent} is no member of AdvancedPromptOptimizationJobSummary, \
                 got {summary}"
            );
        }
    }
}

/// RULE, on the schema the codec reads the wire form off: each `Timestamp` member of the
/// summary reports the `@timestampFormat("date-time")` the model marks it with, and a member
/// the model gives no `@timestampFormat` reports none.
///
/// Beside the end-to-end rows above because the codec picks a timestamp's rendering per
/// MEMBER, from that member's own schema
/// (`aws_smithy_schema::Schema::timestamp_format`): a summary whose instants lose the format
/// fails here rather than silently writing an epoch number.
#[test]
fn the_summary_members_report_the_timestamp_format_the_model_marks() {
    // (case, the member schema, whether the model marks that member `date-time`)
    let rows: &[(&str, &::aws_smithy_schema::Schema, bool)] = &[
        (
            "AdvancedPromptOptimizationJobSummary$creationTime",
            &AdvancedPromptOptimizationJobSummary::M_CREATION_TIME,
            true,
        ),
        (
            "AdvancedPromptOptimizationJobSummary$lastModifiedTime",
            &AdvancedPromptOptimizationJobSummary::M_LAST_MODIFIED_TIME,
            true,
        ),
        // The control rows: a member the model gives no `@timestampFormat` reports none, so
        // the assertion is about the trait the model states rather than about every member.
        (
            "AdvancedPromptOptimizationJobSummary$jobArn",
            &AdvancedPromptOptimizationJobSummary::M_JOB_ARN,
            false,
        ),
        (
            "AdvancedPromptOptimizationJobSummary$jobStatus",
            &AdvancedPromptOptimizationJobSummary::M_JOB_STATUS,
            false,
        ),
    ];
    for (case, schema, modelled) in rows {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        let carries = matches!(format, Some(TimestampFormat::DateTime));
        assert_eq!(
            carries, *modelled,
            "case {case}: expected the member schema to carry @timestampFormat(date-time) \
             {modelled}, got {format:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// The status a summary reports is the status that job holds now.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_summary_reports_the_status_the_job_holds_now() {
    let emu = emulator();
    let arns = given_jobs(&emu).await;
    let here = created_in(REGION, &arns);

    // Every accepted job runs, so every summary reports it in progress.
    for arn in &here {
        let status = listed_status(&emu, REGION, arn).await;
        assert_eq!(
            status.as_deref(),
            Some(IN_PROGRESS),
            "case {arn:?}: an accepted job is reported {IN_PROGRESS}, got {status:?}"
        );
    }

    // A stop moves ONE job, and the listing reports that move from the stop onwards while
    // every other job is still reported running.
    let stopped = here[1].clone();
    let stop = emu
        .call_in_region(
            REGION,
            "POST",
            &format!(
                "/advanced-prompt-optimization-jobs/{}/stop",
                label(&stopped)
            ),
            None,
        )
        .await;
    assert_eq!(
        stop.status, 200,
        "case {stopped:?}: the stop that seeds this row must answer 200, got {} {:?}",
        stop.status, stop.body
    );
    let status = listed_status(&emu, REGION, &stopped).await;
    assert!(
        status.as_deref() == Some(STOPPING) || status.as_deref() == Some(STOPPED),
        "case {stopped:?}: a stopped job is reported {STOPPING} and then {STOPPED}, got \
         {status:?}"
    );
    for arn in here.iter().filter(|arn| *arn != &stopped) {
        let other = listed_status(&emu, REGION, arn).await;
        assert_eq!(
            other.as_deref(),
            Some(IN_PROGRESS),
            "case {arn:?}: a job nobody stopped is still reported {IN_PROGRESS}, got {other:?}"
        );
    }

    // The move to `Stopped` is owed by the CLOCK, so a client polling the LISTING reads it
    // there — the same status a read of that one job reports at the same instant. The case
    // waits for the CONDITION rather than for a span.
    let started = std::time::Instant::now();
    loop {
        let status = listed_status(&emu, REGION, &stopped).await;
        if status.as_deref() == Some(STOPPED) {
            break;
        }
        assert!(
            started.elapsed() < POLL_BUDGET,
            "case {stopped:?}: a client polling the listing must read the job {STOPPED} \
             inside {POLL_BUDGET:?}, last read {status:?}"
        );
        tokio::time::sleep(POLL_STEP).await;
    }
    let read = get(&emu, REGION, &stopped).await;
    assert_eq!(
        read.get("jobStatus"),
        json!(STOPPED),
        "case {stopped:?}: the read of the job agrees with the listing, got {:?}",
        read.body
    );
}

// ---------------------------------------------------------------------------------------
// A pagination token this service did not issue is refused.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused() {
    let emu = emulator();
    let arns = given_jobs(&emu).await;
    let here = created_in(REGION, &arns);

    // A cursor this listing itself handed back resumes the listing: the control row the
    // refusals below are refusals against.
    let first = listed(&emu, REGION, "maxResults=1").await;
    let issued = first
        .get("nextToken")
        .and_then(Value::as_str)
        .expect("a listing with jobs left to report hands back a cursor")
        .to_string();
    let resumed = listed(&emu, REGION, &format!("maxResults=1&nextToken={issued}")).await;
    assert_eq!(
        arns_of(&resumed),
        here[1..2],
        "case \"a cursor this listing issued\": the next page starts where the first left \
         off, got {resumed:?}"
    );

    // (case, the token) — forms a token can arrive in that this listing never rendered: the
    // cursor is a fixed-width instant, a colon, and the ARN of the row it names.
    let rows: Vec<(&str, String)> = vec![
        ("a word", "not-a-cursor".to_string()),
        ("a bare number", "12345".to_string()),
        (
            "an instant half too short",
            format!("1234567890123456789:{}", here[0]),
        ),
        (
            "an instant half too long",
            format!("123456789012345678901:{}", here[0]),
        ),
        (
            "an instant half that is not a number",
            format!("0000000000000000000x:{}", here[0]),
        ),
        (
            "an instant half with nothing after it",
            "00000000000000000000:".to_string(),
        ),
        ("a token from somewhere else", "eyJhIjoxfQ==".to_string()),
    ];
    for (case, token) in rows {
        let reply = list_in_region(&emu, REGION, &format!("nextToken={token}")).await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: a token this service did not issue is refused 400 \
             ValidationException, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
