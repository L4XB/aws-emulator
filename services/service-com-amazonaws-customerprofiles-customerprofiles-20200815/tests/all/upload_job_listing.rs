// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListUploadJobs`: "this API retrieves a list of upload jobs for the
//! specified domain".
//!
//! The rule under test: the listing reports every upload job of the domain it addressed and
//! no other domain's, in `JobId` order, each item projected from the same stored record
//! `GetUploadJob` serves — so a listed job's status, `StatusReason` and `CompletedAt` are the
//! ones the clock owes it — with `MaxResults` bounding the page and the previous page's
//! `NextToken` resuming the order exactly once. It REPORTS, so a repeated listing answers the
//! same and only writes change what it reports. A domain that is not stored is
//! `ResourceNotFoundException` (404), worded as the rest of the upload-job read surface words
//! an absent domain.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`; the upload-job helpers are shared with
//! `tests/all/upload_job_processing.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::upload_job_processing::{create_job, field, settled_job, start_job, stop_job, upload_file};

/// The members every listed item is compared on, which a listed item carries from the same
/// record the reader serves (`smithy_query(query="shape", shape="UploadJobItem")` declares
/// these and `CompletedAt`, which the suite that drives a job past its processing span
/// compares beside them).
const ITEM_MEMBERS: [&str; 6] = [
    "JobId",
    "DisplayName",
    "Status",
    "StatusReason",
    "CreatedAt",
    "DataExpiry",
];

/// The `UploadJobStatus` a job carries until a call starts it: "CREATED: The upload job has
/// been created, but has not started processing yet."
const CREATED: &str = "CREATED";

/// The `UploadJobStatus` of a job a call stopped: "STOPPED: The upload job has been manually
/// stopped or terminated before completion."
const STOPPED: &str = "STOPPED";

/// The `UploadJobStatus` of a job that ingested every record it read: "SUCCEEDED: The upload
/// job has successfully completed the ingestion and processing of all profile data."
const SUCCEEDED: &str = "SUCCEEDED";

/// The `UploadJobStatus` of a job that ingested nothing: "FAILED: The upload job has failed to
/// complete."
const FAILED: &str = "FAILED";

/// `ListUploadJobs` over the wire: `GET /domains/{DomainName}/upload-jobs`, with the paging
/// parameters the model binds to the query string (`max-results`, `next-token`).
async fn list(
    emulator: &Emulator,
    domain: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("max-results={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("next-token={token}"));
    }
    let path = if query.is_empty() {
        format!("/domains/{domain}/upload-jobs")
    } else {
        format!("/domains/{domain}/upload-jobs?{}", query.join("&"))
    };
    emulator.send("GET", &path, None).await
}

/// The `JobId`s one listing reports, in the order it reported them.
fn listed_ids(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("JobId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The listed item carrying `job_id`, or `Value::Null` when the listing does not report one.
fn listed_item(body: &Value, job_id: &str) -> Value {
    body.get("Items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("JobId").and_then(Value::as_str) == Some(job_id))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

/// Walk every page of `domain`'s listing with pages of `page_size`, returning the `JobId`s in
/// the order they were reported.
async fn walk(emulator: &Emulator, domain: &str, page_size: u32) -> Vec<String> {
    let mut walked = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let (status, page) = list(emulator, domain, Some(page_size), token.as_deref()).await;
        assert_eq!(
            status, 200,
            "case {page_size:?}: expected ListUploadJobs 200, got {status} {page:?}"
        );
        let ids = listed_ids(&page);
        assert!(
            ids.len() <= page_size as usize,
            "case {page_size:?}: expected at most {page_size} items, got {ids:?}"
        );
        walked.extend(ids);
        match page.get("NextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    walked
}

/// RULE: the listing reports every upload job of the domain it addressed, in `JobId` order,
/// each item projected from the same record `GetUploadJob` serves, and `MaxResults` with the
/// previous page's `NextToken` walks that order exactly once.
#[tokio::test]
async fn a_listing_reports_the_upload_jobs_of_its_domain_in_job_id_order() {
    let emulator = Emulator::new();
    emulator.create_domain("listjobs", 90).await;
    emulator.create_domain("otherjobs", 90).await;

    // The rows differ along what the rule generalises over: the size of the field mapping,
    // the display name, the unique key, and whether `DataExpiry` is stated at all — every
    // member a summary carries.
    let rows: Vec<(&str, Value)> = vec![
        (
            "no DataExpiry, so the documented default applies",
            json!({
                "DisplayName": "contacts.csv",
                "Fields": { "email": field("email", "EMAIL_ADDRESS", "_profile.EmailAddress") },
                "UniqueKey": "email",
            }),
        ),
        (
            "a DataExpiry at the modelled minimum",
            json!({
                "DisplayName": "one-day.csv",
                "Fields": { "phone": field("phone", "PHONE_NUMBER", "_profile.PhoneNumber") },
                "UniqueKey": "phone",
                "DataExpiry": 1,
            }),
        ),
        (
            "a DataExpiry at the modelled maximum",
            json!({
                "DisplayName": "d",
                "Fields": { "account": field("account", "STRING", "_profile.AccountNumber") },
                "UniqueKey": "account",
                "DataExpiry": 1098,
            }),
        ),
        (
            "a display name at the maximum length and a mapping of several columns",
            json!({
                "DisplayName": "n".repeat(255),
                "Fields": {
                    "first_name": field("first_name", "NAME", "_profile.FirstName"),
                    "last_name": field("last_name", "NAME", "_profile.LastName"),
                    "email": field("email", "EMAIL_ADDRESS", "_profile.EmailAddress"),
                },
                "UniqueKey": "email",
                "DataExpiry": 90,
            }),
        ),
        (
            "a unique key at the maximum length",
            json!({
                "DisplayName": "long-key.csv",
                "Fields": { "k": { "Target": "_profile.Attributes.K" } },
                "UniqueKey": "k".repeat(1000),
                "DataExpiry": 2,
            }),
        ),
    ];

    let mut created: Vec<String> = Vec::new();
    for (case, request) in &rows {
        let job_id = create_job(&emulator, "listjobs", request.clone()).await;
        assert!(
            !created.contains(&job_id),
            "case {case:?}: expected a fresh JobId, got the already-minted {job_id:?}"
        );
        created.push(job_id);
    }
    // A job belongs to the domain it was created under, so another domain's job belongs to
    // no listing but its own.
    let elsewhere = create_job(
        &emulator,
        "otherjobs",
        json!({
            "DisplayName": "elsewhere.csv",
            "Fields": { "email": field("email", "EMAIL_ADDRESS", "_profile.EmailAddress") },
            "UniqueKey": "email",
        }),
    )
    .await;

    // `JobId` order: the ids are minted, so the expected order is the SORTED set rather than
    // the order the creates happened to run in.
    let mut expected = created.clone();
    expected.sort();

    let (status, listed) = list(&emulator, "listjobs", None, None).await;
    assert_eq!(
        status, 200,
        "case \"one page\": expected ListUploadJobs 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed_ids(&listed),
        expected,
        "case \"one page\": expected the domain's jobs in JobId order, got {:?}",
        listed_ids(&listed)
    );
    assert_eq!(
        listed.get("NextToken"),
        None,
        "case \"one page\": expected no NextToken on the last page, got {:?}",
        listed.get("NextToken")
    );

    // Each item is the same record the reader serves, member for member.
    for job_id in &expected {
        let (status, read) = emulator.get_upload_job("listjobs", job_id).await;
        assert_eq!(
            status, 200,
            "case {job_id:?}: expected GetUploadJob 200, got {status} {read:?}"
        );
        let item = listed_item(&listed, job_id);
        for member in ITEM_MEMBERS {
            assert_eq!(
                item.get(member),
                read.get(member),
                "case {job_id:?}: expected the listing's {member} to be the reader's ({:?}), \
                 got {:?}",
                read.get(member),
                item.get(member)
            );
        }
        assert_eq!(
            item.get("Status").and_then(Value::as_str),
            Some(CREATED),
            "case {job_id:?}: expected a job nothing started to be listed as {CREATED}, got \
             {item:?}"
        );
        // A summary carries only the members the model binds to it.
        for member in ["Fields", "UniqueKey", "ResultsSummary"] {
            assert_eq!(
                item.get(member),
                None,
                "case {job_id:?}: expected no {member} on a summary, got {:?}",
                item.get(member)
            );
        }
    }

    // Paging walks that same order exactly once, whatever the page size: the published
    // bounds of `MaxResults` (range 1..500), the number of jobs stored, and the sizes around
    // it.
    for page_size in [1_u32, 2, 3, expected.len() as u32, 500] {
        let walked = walk(&emulator, "listjobs", page_size).await;
        assert_eq!(
            walked, expected,
            "case {page_size:?}: expected paging to walk the JobId order exactly once, got \
             {walked:?}"
        );
    }

    // A listing reports, so a second one answers exactly the same.
    let (status, again) = list(&emulator, "listjobs", None, None).await;
    assert_eq!(
        (status, &again),
        (200, &listed),
        "case \"a repeated listing\": a read must not change what a later caller sees"
    );

    // The other domain reports only its own job.
    let (status, other) = list(&emulator, "otherjobs", None, None).await;
    assert_eq!(
        (status, listed_ids(&other)),
        (200, vec![elsewhere]),
        "case \"another domain\": expected only that domain's own job, got {other:?}"
    );
}

/// RULE: a listed job's `Status`, `StatusReason` and `CompletedAt` are the ones the job's own
/// read reports, so what a start and a stop make of a job is what the listing reports for it —
/// over a table of jobs differing in the file they were started on and in how their processing
/// ended.
#[tokio::test]
async fn a_listed_job_reports_the_state_its_own_read_reports() {
    let emulator = Emulator::new();
    emulator.create_domain("statedom", 90).await;

    let fields = json!({
        "email": field("email", "EMAIL_ADDRESS", "_profile.EmailAddress"),
        "first_name": field("first_name", "NAME", "_profile.FirstName"),
    });

    // (case, the file written to the job's upload target, whether a stop interrupts the run,
    // the `UploadJobStatus` the job must then report)
    let rows: Vec<(&str, Option<&str>, bool, &str)> = vec![
        ("a job nothing started", None, false, CREATED),
        (
            "a started job whose records are ingested",
            Some("email,first_name\nada@example.com,Ada\ngrace@example.com,Grace\n"),
            false,
            SUCCEEDED,
        ),
        (
            "a started job whose records cannot be processed",
            Some("email,first_name\n,\n"),
            false,
            FAILED,
        ),
        (
            "a started job a call stopped",
            Some("email,first_name\nalan@example.com,Alan\n"),
            true,
            STOPPED,
        ),
    ];

    let mut jobs: Vec<(&str, String)> = Vec::new();
    for (case, file, stopped, _) in &rows {
        let job_id = create_job(
            &emulator,
            "statedom",
            json!({
                "DisplayName": format!("{case}.csv"),
                "Fields": fields.clone(),
                "UniqueKey": "email",
            }),
        )
        .await;
        if let Some(file) = file {
            upload_file(&emulator, "statedom", &job_id, file).await;
            let (status, started) = start_job(&emulator, "statedom", &job_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected StartUploadJob 200, got {status} {started:?}"
            );
            if *stopped {
                let (status, answer) = stop_job(&emulator, "statedom", &job_id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected StopUploadJob 200, got {status} {answer:?}"
                );
            } else {
                // The completion is owed by the clock: look again until the job reports a
                // status other than `IN_PROGRESS` rather than sleeping out the span.
                settled_job(&emulator, "statedom", &job_id).await;
            }
        }
        jobs.push((case, job_id));
    }

    let (status, listed) = list(&emulator, "statedom", None, None).await;
    assert_eq!(
        status, 200,
        "case \"the settled listing\": expected ListUploadJobs 200, got {status} {listed:?}"
    );

    for ((case, job_id), (_, file, _, expected)) in jobs.iter().zip(&rows) {
        let (status, read) = emulator.get_upload_job("statedom", job_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetUploadJob 200, got {status} {read:?}"
        );
        let item = listed_item(&listed, job_id);
        for member in ITEM_MEMBERS.into_iter().chain(["CompletedAt"]) {
            assert_eq!(
                item.get(member),
                read.get(member),
                "case {case:?}: expected the listing's {member} to be the reader's ({:?}), \
                 got {:?}",
                read.get(member),
                item.get(member)
            );
        }
        // What the calls made of the job is what the listing reports: a job nothing started
        // is still `CREATED`, a stopped one is `STOPPED`, and a job whose processing fell due
        // reports the terminal status its records came to.
        assert_eq!(
            item.get("Status").and_then(Value::as_str),
            Some(*expected),
            "case {case:?}: expected the listed status {expected:?}, got {item:?}"
        );
        let completed = item.get("CompletedAt").is_some();
        assert_eq!(
            completed,
            file.is_some(),
            "case {case:?}: expected CompletedAt only for a job whose processing ended, got \
             {item:?}"
        );
    }
}

/// RULE: the listing serves the stored records, so a domain holding no job lists none with no
/// `NextToken`, and every create is reported by it at every page size.
#[tokio::test]
async fn a_listing_follows_the_creates_that_change_what_a_domain_holds() {
    let emulator = Emulator::new();
    emulator.create_domain("growdom", 90).await;

    // A domain that holds no job yet lists none.
    let (status, empty) = list(&emulator, "growdom", None, None).await;
    assert_eq!(
        status, 200,
        "case \"a domain holding no job\": expected ListUploadJobs 200, got {status} {empty:?}"
    );
    assert_eq!(
        listed_ids(&empty),
        Vec::<String>::new(),
        "case \"a domain holding no job\": expected an empty listing, got {empty:?}"
    );
    assert_eq!(
        empty.get("NextToken"),
        None,
        "case \"a domain holding no job\": expected no NextToken, got {:?}",
        empty.get("NextToken")
    );

    let mut held: Vec<String> = Vec::new();
    for index in 0..5_u32 {
        let job_id = create_job(
            &emulator,
            "growdom",
            json!({
                "DisplayName": format!("file-{index}.csv"),
                "Fields": { "email": field("email", "EMAIL_ADDRESS", "_profile.EmailAddress") },
                "UniqueKey": "email",
            }),
        )
        .await;
        held.push(job_id);
        held.sort();

        for page_size in [1_u32, 2, 500] {
            let walked = walk(&emulator, "growdom", page_size).await;
            assert_eq!(
                walked, held,
                "case {index}/{page_size}: expected the domain's jobs in JobId order, got \
                 {walked:?}"
            );
        }
    }
}

/// RULE: a listing of a domain that is not stored is `ResourceNotFoundException` (404),
/// worded as the service words an absent domain on the LISTING path — the plain "not found"
/// sentence, the one the stop of a job also carries, rather than the "could not be found"
/// sentence the create, read and start of a job carry.
#[tokio::test]
async fn listing_an_absent_domain_is_not_found() {
    let emulator = Emulator::new();
    emulator.create_domain("here", 90).await;

    for (case, domain) in [
        ("a domain that was never created", "nowhere"),
        ("a domain whose name differs in case", "Here"),
        ("a hyphenated domain that was never created", "not-here-2"),
    ] {
        let (status, refused) = list(&emulator, domain, None, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected ListUploadJobs 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {refused:?}"
        );
        let expected = format!("Domain with name {domain} not found");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );
    }
}
