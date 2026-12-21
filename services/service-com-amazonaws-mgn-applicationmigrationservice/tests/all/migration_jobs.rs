// SPDX-License-Identifier: CC0-1.0

//! mgn migration jobs, end to end over HTTP: `StartTest`, `StartCutover`,
//! `TerminateTargetInstances` and `DescribeJobs`.
//!
//! The rules under test:
//!
//! * `DescribeJobs` reports the jobs the account's starts RECORDED and nothing else: the
//!   job a start answers is the record a later describe reports, and a job of another
//!   account, or of an account nothing initialized, is not reported at all.
//! * The page is sorted by `creationDateTime`, latest first, whatever order the jobs were
//!   recorded in; `filters` narrow it by `jobIDs` and by an INCLUSIVE `fromDate`/`toDate`
//!   window compared as the instant each names, not as its text.
//! * `maxResults` sizes the page and `nextToken` resumes after the `jobID` the previous
//!   page ended on; a token this service never issued is refused.
//! * A start mints a `jobID` in the modelled shape and the job's ARN, records ONE
//!   participating server per source server the request named, and carries the `type` and
//!   `initiatedBy` of the API that started it.
//! * Every `sourceServerID` a start names must be a source server the account holds: a
//!   request naming ids that resolve to nothing is the modelled `ConflictException`,
//!   carrying one `errors` entry per unresolved id, and NOTHING is recorded for the
//!   request.
//! * `StartTest` and `StartCutover` put every participating server into the life cycle
//!   state they document, beside the job that caused it, and
//!   `TerminateTargetInstances` refuses a server in one of the states it documents itself
//!   as not working for.
//! * A job's status and its servers' launch statuses follow from the stored instant:
//!   `PENDING` while its start is due, `COMPLETED` once its work is, with nothing having
//!   to run to move either on.
//!
//! Nothing in this service registers a source server (in AWS the replication agent does,
//! and that protocol is not part of this API), so the servers the jobs run on are seeded
//! straight into the store, exactly as `remote_source_action_jobs.rs` does. Jobs whose
//! creation INSTANT the rule is about are seeded the same way, since no sequence of calls
//! can record a job at a chosen instant.
//!
//! The harness (`Mgn`, `error_code`, the region and account constants) is the one
//! `application_lifecycle.rs` defines.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::{
    iso8601_at, migration_job_arn, source_server_arn, MigrationJob, MigrationJobKind, SourceServer,
};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};

/// How long this test waits for a transition the clock owes before giving up: generous,
/// so the outcome depends on the condition rather than on how fast the host runs.
const TRANSITION_DEADLINE: Duration = Duration::from_secs(120);

/// How long it waits between two looks at the condition.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// `^mgnjob-[0-9a-zA-Z]{17}$` — the model's `JobID` pattern (length 24..24).
fn is_job_id(value: &str) -> bool {
    value.len() == 24
        && value.starts_with("mgnjob-")
        && value[7..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// A `sourceServerID` of the shape the model requires: `^s-[0-9a-zA-Z]{17}$`, length
/// 19..19 — so every id seeded here is one the service could have minted.
fn server_id(ordinal: usize) -> String {
    format!("s-{ordinal:017}")
}

/// A `jobID` of the shape the model requires, for a job seeded at a chosen instant.
fn seeded_job_id(ordinal: usize) -> String {
    format!("mgnjob-{ordinal:017}")
}

/// Seed `count` source servers of `account` into the store, answering their
/// `sourceServerID`s in registration order.
fn seed_source_servers(mgn: &Mgn, account: &str, count: usize) -> Vec<String> {
    let store = mgn.store();
    let mut state = store.lock();
    (0..count)
        .map(|ordinal| {
            let source_server_id = server_id(ordinal);
            let stored = state.insert_source_server(SourceServer {
                arn: source_server_arn(REGION, &source_server_id),
                source_server_id: source_server_id.clone(),
                account_id: account.to_string(),
                ..SourceServer::default()
            });
            assert!(stored, "seeding source server {ordinal} must store it");
            source_server_id
        })
        .collect()
}

/// One initialized emulator holding `servers` seeded source servers of the emulator's own
/// account.
async fn prepared(servers: usize) -> (Mgn, Vec<String>) {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let server_ids = seed_source_servers(&mgn, EMULATOR_ACCOUNT, servers);
    (mgn, server_ids)
}

/// `DescribeJobs` with `request`, asserting 200 and answering the response.
async fn describe(mgn: &Mgn, case: &str, request: &Value) -> Value {
    let (status, body) = mgn.call("DescribeJobs", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeJobs expected 200, got {status} with {body:?}"
    );
    body
}

/// The `jobID`s a `DescribeJobs` answer reports, in the order it reported them.
fn reported_job_ids(answer: &Value) -> Vec<String> {
    answer["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item["jobID"]
                .as_str()
                .unwrap_or_else(|| panic!("no jobID in {item:?}"))
                .to_string()
        })
        .collect()
}

/// Put a job of `account` straight into the store, created at `created_at` — a
/// precondition no sequence of calls can reach, since a start stamps the job with the
/// instant it ran at.
fn seed_job(mgn: &Mgn, account: &str, ordinal: usize, created_at: SystemTime) -> String {
    let job_id = seeded_job_id(ordinal);
    let stored = mgn.store().lock().insert_migration_job(MigrationJob {
        arn: migration_job_arn(REGION, &job_id),
        job_id: job_id.clone(),
        account_id: account.to_string(),
        kind: MigrationJobKind::Test,
        created_at,
        participating_server_ids: vec![server_id(ordinal)],
        tags: BTreeMap::new(),
    });
    assert!(stored, "seeding job {ordinal} must store it");
    job_id
}

/// A fixed instant to seed jobs around, so the window rows below name instants rather
/// than whatever the host clock reads: whole seconds, so the same instant also renders
/// without a fraction.
fn base_instant() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_000_000)
}

/// The same instant as `iso8601_at` renders it, with the all-zero fraction dropped: the
/// SECOND-precision spelling of it, which a client's filter may carry.
fn iso8601_whole_seconds(at: SystemTime) -> String {
    let rendered = iso8601_at(at);
    rendered
        .strip_suffix(".000000000Z")
        .map(|seconds| format!("{seconds}Z"))
        .unwrap_or(rendered)
}

/// RULE: every start records a job the account's `DescribeJobs` then reports — the same
/// record, with the `type` and `initiatedBy` of the API that started it and one
/// participating server per source server the request named.
///
/// The rows span the three starts, the server counts (one, several) and a request that
/// names one server twice, which asks for one participation rather than two.
#[tokio::test]
async fn every_start_records_a_job_a_later_describe_reports() {
    let cases: Vec<(&str, &str, usize, &str, &str)> = vec![
        ("one server, test", "StartTest", 1, "LAUNCH", "START_TEST"),
        (
            "several servers, test",
            "StartTest",
            3,
            "LAUNCH",
            "START_TEST",
        ),
        (
            "one server, cutover",
            "StartCutover",
            1,
            "LAUNCH",
            "START_CUTOVER",
        ),
        (
            "several servers, cutover",
            "StartCutover",
            2,
            "LAUNCH",
            "START_CUTOVER",
        ),
        (
            "one server, terminate",
            "TerminateTargetInstances",
            1,
            "TERMINATE",
            "TERMINATE",
        ),
        (
            "several servers, terminate",
            "TerminateTargetInstances",
            4,
            "TERMINATE",
            "TERMINATE",
        ),
    ];

    for (case, operation, servers, job_type, initiated_by) in cases {
        let (mgn, server_ids) = prepared(servers).await;
        // The same server named twice: one participation, not two.
        let named: Vec<String> = server_ids
            .iter()
            .cloned()
            .chain(std::iter::once(server_ids[0].clone()))
            .collect();
        let (status, answer) = mgn
            .call(
                operation,
                &json!({"sourceServerIDs": named, "tags": {"env": "dev"}}),
            )
            .await;
        assert_eq!(
            status, 202,
            "case {case:?}: {operation} expected 202, got {status} with {answer:?}"
        );
        let job = answer["job"].clone();
        let job_id = job["jobID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no jobID in {job:?}"))
            .to_string();
        assert!(
            is_job_id(&job_id),
            "case {case:?}: the jobID must match the modelled pattern, got {job_id:?}"
        );
        assert_eq!(
            job["arn"].as_str(),
            Some(format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:job/{job_id}").as_str()),
            "case {case:?}: the job's ARN names the job, got {job:?}"
        );
        assert_eq!(
            job["type"].as_str(),
            Some(job_type),
            "case {case:?}: expected type {job_type}, got {job:?}"
        );
        assert_eq!(
            job["initiatedBy"].as_str(),
            Some(initiated_by),
            "case {case:?}: expected initiatedBy {initiated_by}, got {job:?}"
        );
        assert_eq!(
            job["tags"]["env"].as_str(),
            Some("dev"),
            "case {case:?}: the job carries the tags the start named, got {job:?}"
        );
        let participants: Vec<String> = job["participatingServers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|server| {
                server["sourceServerID"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no sourceServerID in {server:?}"))
                    .to_string()
            })
            .collect();
        assert_eq!(
            participants, server_ids,
            "case {case:?}: one participating server per named source server, got {job:?}"
        );

        // The round trip: the record the start answered is the record the describe reports.
        let listed = describe(&mgn, case, &json!({})).await;
        assert_eq!(
            reported_job_ids(&listed),
            vec![job_id.clone()],
            "case {case:?}: DescribeJobs reports the recorded job, got {listed:?}"
        );
        let reported = listed["items"][0].clone();
        assert_eq!(
            reported["type"], job["type"],
            "case {case:?}: the reported job is the recorded one, got {reported:?}"
        );
        assert_eq!(
            reported["creationDateTime"], job["creationDateTime"],
            "case {case:?}: the creationDateTime a read reports is the recorded one, got \
             {reported:?}"
        );
        assert_eq!(
            reported["participatingServers"], job["participatingServers"],
            "case {case:?}: the reported participants are the recorded ones, got {reported:?}"
        );
    }
}

/// RULE: a bulk source-server job operation resolves every `sourceServerIDs` element
/// against the account's source servers before it starts anything, and a request naming
/// ids that resolve to nothing is refused with the modelled `ConflictException` (HTTP
/// 409) whose `errors` list carries ONE entry per unresolved id — the id in `resourceId`,
/// the source-server kind in `resourceType`, the not-found condition's own error shape in
/// `code` and this service's missing-source-server sentence in `message` — with NOTHING
/// recorded for the request, so a start that names one unknown server among known ones
/// records no partial job either.
///
/// The rows vary what the rule generalises over: how many ids the request carries, how
/// many of them resolve to nothing, where in the list they sit, and whether an id names
/// no server at all or one another account holds.
#[tokio::test]
async fn a_start_naming_unresolved_source_servers_records_nothing() {
    for operation in ["StartTest", "StartCutover", "TerminateTargetInstances"] {
        let (mgn, server_ids) = prepared(2).await;
        // Another account's server is as unresolvable here as one nothing registered at
        // all.
        let other_account_server = {
            let store = mgn.store();
            let mut state = store.lock();
            let source_server_id = server_id(800);
            state.insert_source_server(SourceServer {
                arn: source_server_arn(REGION, &source_server_id),
                source_server_id: source_server_id.clone(),
                account_id: OTHER_ACCOUNT.to_string(),
                ..SourceServer::default()
            });
            source_server_id
        };
        let unowned = server_id(900);
        let also_unowned = server_id(901);
        // (row, the request's sourceServerIDs, the unresolved ids the refusal must report
        // in order)
        let rows: Vec<(&str, Vec<String>, Vec<String>)> = vec![
            (
                "only an unregistered server",
                vec![unowned.clone()],
                vec![unowned.clone()],
            ),
            (
                "an unregistered server after a known one",
                vec![server_ids[0].clone(), unowned.clone()],
                vec![unowned.clone()],
            ),
            (
                "an unregistered server before a known one",
                vec![unowned.clone(), server_ids[0].clone()],
                vec![unowned.clone()],
            ),
            (
                "a server of another account",
                vec![other_account_server.clone()],
                vec![other_account_server.clone()],
            ),
            (
                "two unregistered servers around a known one",
                vec![
                    also_unowned.clone(),
                    server_ids[1].clone(),
                    unowned.clone(),
                ],
                vec![also_unowned.clone(), unowned.clone()],
            ),
            (
                "an unregistered server and another account's, named twice",
                vec![
                    unowned.clone(),
                    other_account_server.clone(),
                    unowned.clone(),
                ],
                vec![unowned.clone(), other_account_server.clone()],
            ),
        ];
        for (row, source_server_ids, missing) in rows {
            let case = format!("{operation}: {row}");
            let (status, body) = mgn
                .call(operation, &json!({"sourceServerIDs": source_server_ids}))
                .await;
            assert_eq!(
                status, 409,
                "case {case:?}: expected 409, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {body:?}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(not_found_sentence(&missing[0]).as_str()),
                "case {case:?}: the refusal is worded as this service words a missing source \
                 server, got {body:?}"
            );
            let reported = body["errors"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                reported.len(),
                missing.len(),
                "case {case:?}: expected one errors entry per unresolved id, got {body:?}"
            );
            for (entry, unresolved) in reported.iter().zip(&missing) {
                assert_eq!(
                    entry["resourceId"].as_str(),
                    Some(unresolved.as_str()),
                    "case {case:?}: the entry names the id it is about, got {entry:?}"
                );
                assert_eq!(
                    entry["resourceType"].as_str(),
                    Some("Source server"),
                    "case {case:?}: the entry names the resource kind, got {entry:?}"
                );
                assert_eq!(
                    entry["code"].as_str(),
                    Some("ResourceNotFoundException"),
                    "case {case:?}: the entry names the condition, got {entry:?}"
                );
                assert_eq!(
                    entry["message"].as_str(),
                    Some(not_found_sentence(unresolved).as_str()),
                    "case {case:?}: the entry is worded as this service words a missing \
                     source server, got {entry:?}"
                );
            }
            let listed = describe(&mgn, &case, &json!({})).await;
            assert_eq!(
                reported_job_ids(&listed),
                Vec::<String>::new(),
                "case {case:?}: a refused start records no job, got {listed:?}"
            );
        }
    }
}

/// The sentence this service words a missing source server with, for `source_server_id`.
fn not_found_sentence(source_server_id: &str) -> String {
    format!("Source server with Id: '{source_server_id}' was not found")
}

/// RULE: `StartTest` and `StartCutover` put every participating server into the life
/// cycle state they document, beside the job that caused it; a `TerminateTargetInstances`
/// request naming a server in one of the states that command documents itself as not
/// working for is the modelled `ConflictException`, and records nothing.
#[tokio::test]
async fn a_launch_moves_its_servers_life_cycle_and_blocks_a_terminate() {
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        ("test", "StartTest", "TESTING", "lastTest"),
        ("cutover", "StartCutover", "CUTTING_OVER", "lastCutover"),
    ];
    for (case, operation, life_cycle_state, last) in cases {
        let (mgn, server_ids) = prepared(1).await;
        let (status, answer) = mgn
            .call(operation, &json!({"sourceServerIDs": server_ids.clone()}))
            .await;
        assert_eq!(
            status, 202,
            "case {case:?}: {operation} expected 202, got {status} with {answer:?}"
        );
        let job_id = answer["job"]["jobID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no jobID in {answer:?}"))
            .to_string();

        let (status, servers) = mgn.call("DescribeSourceServers", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeSourceServers expected 200, got {status} with {servers:?}"
        );
        let life_cycle = servers["items"][0]["lifeCycle"].clone();
        assert_eq!(
            life_cycle["state"].as_str(),
            Some(life_cycle_state),
            "case {case:?}: expected lifeCycle.state {life_cycle_state}, got {life_cycle:?}"
        );
        assert_eq!(
            life_cycle[last]["initiated"]["jobID"].as_str(),
            Some(job_id.as_str()),
            "case {case:?}: the life cycle names the job that initiated it, got {life_cycle:?}"
        );

        // The state this launch left the server in is one TerminateTargetInstances
        // documents itself as not working for.
        let (status, refusal) = mgn
            .call(
                "TerminateTargetInstances",
                &json!({"sourceServerIDs": server_ids.clone()}),
            )
            .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409, got {status} with {refusal:?}"
        );
        assert_eq!(
            error_code(&refusal),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {refusal:?}"
        );
        assert_eq!(
            refusal["resourceId"].as_str(),
            Some(server_ids[0].as_str()),
            "case {case:?}: the refusal names the server it is about, got {refusal:?}"
        );
        let listed = describe(&mgn, case, &json!({})).await;
        assert_eq!(
            reported_job_ids(&listed),
            vec![job_id],
            "case {case:?}: the refused terminate records no second job, got {listed:?}"
        );
    }
}

/// RULE: the page is sorted by `creationDateTime`, latest first, whatever order the jobs
/// were recorded in, and `filters.jobIDs` narrows it to the jobs it names — an absent or
/// empty list naming every one of them.
#[tokio::test]
async fn jobs_are_reported_newest_first_and_narrowed_by_id() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let base = base_instant();
    // Recorded out of order on purpose: the order the page reports is the order of the
    // creation instants, not of the inserts.
    let middle = seed_job(&mgn, EMULATOR_ACCOUNT, 1, base + Duration::from_secs(60));
    let newest = seed_job(&mgn, EMULATOR_ACCOUNT, 2, base + Duration::from_secs(120));
    let oldest = seed_job(&mgn, EMULATOR_ACCOUNT, 0, base);
    let newest_first = vec![newest.clone(), middle.clone(), oldest.clone()];

    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        ("no filters", json!({}), newest_first.clone()),
        (
            "an empty jobIDs list selects every job",
            json!({"filters": {"jobIDs": []}}),
            newest_first.clone(),
        ),
        (
            "one id",
            json!({"filters": {"jobIDs": [middle.clone()]}}),
            vec![middle.clone()],
        ),
        (
            "two ids, still newest first",
            json!({"filters": {"jobIDs": [oldest.clone(), newest.clone()]}}),
            vec![newest.clone(), oldest.clone()],
        ),
        (
            "an id no job carries",
            json!({"filters": {"jobIDs": [seeded_job_id(99)]}}),
            Vec::new(),
        ),
    ];
    for (case, request, expected) in cases {
        let answer = describe(&mgn, case, &request).await;
        assert_eq!(
            reported_job_ids(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {answer:?}"
        );
    }
}

/// RULE: `fromDate` and `toDate` bound the reported jobs INCLUSIVELY, on the instant each
/// names rather than on its text — so a filter spelled to the second selects a job created
/// in that second, whatever fraction the service renders.
#[tokio::test]
async fn the_date_window_selects_on_the_instant_it_names() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let base = base_instant();
    let middle_at = base + Duration::from_secs(60);
    let newest_at = base + Duration::from_secs(120);
    let oldest = seed_job(&mgn, EMULATOR_ACCOUNT, 0, base);
    let middle = seed_job(&mgn, EMULATOR_ACCOUNT, 1, middle_at);
    let newest = seed_job(&mgn, EMULATOR_ACCOUNT, 2, newest_at);

    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "fromDate is inclusive",
            json!({"filters": {"fromDate": iso8601_at(middle_at)}}),
            vec![newest.clone(), middle.clone()],
        ),
        (
            "fromDate spelled to the second is the same instant",
            json!({"filters": {"fromDate": iso8601_whole_seconds(middle_at)}}),
            vec![newest.clone(), middle.clone()],
        ),
        (
            "toDate is inclusive",
            json!({"filters": {"toDate": iso8601_at(middle_at)}}),
            vec![middle.clone(), oldest.clone()],
        ),
        (
            "toDate spelled to the second is the same instant",
            json!({"filters": {"toDate": iso8601_whole_seconds(middle_at)}}),
            vec![middle.clone(), oldest.clone()],
        ),
        (
            "both bounds close the window on one job",
            json!({"filters": {
                "fromDate": iso8601_at(middle_at),
                "toDate": iso8601_at(middle_at),
            }}),
            vec![middle.clone()],
        ),
        (
            "a window after every job",
            json!({"filters": {"fromDate": iso8601_at(newest_at + Duration::from_secs(1))}}),
            Vec::new(),
        ),
        (
            "a window before every job",
            json!({"filters": {"toDate": iso8601_at(base - Duration::from_secs(1))}}),
            Vec::new(),
        ),
        (
            "a window and an id agree",
            json!({"filters": {
                "jobIDs": [oldest.clone(), middle.clone()],
                "fromDate": iso8601_at(middle_at),
            }}),
            vec![middle.clone()],
        ),
    ];
    for (case, request, expected) in cases {
        let answer = describe(&mgn, case, &request).await;
        assert_eq!(
            reported_job_ids(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {answer:?}"
        );
    }
}

/// RULE: `maxResults` sizes the page and `nextToken` resumes after the `jobID` the
/// previous page ended on, so a caller that follows the tokens sees every job exactly
/// once; a token this service never issued is refused rather than served as some other
/// page.
#[tokio::test]
async fn pages_resume_after_the_job_the_token_names() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let base = base_instant();
    let ids: Vec<String> = (0..5)
        .map(|ordinal| {
            seed_job(
                &mgn,
                EMULATOR_ACCOUNT,
                ordinal,
                base + Duration::from_secs(60 * ordinal as u64),
            )
        })
        .collect();
    let newest_first: Vec<String> = ids.iter().rev().cloned().collect();

    for page_size in [1usize, 2, 5, 1000] {
        let case = format!("maxResults {page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({"maxResults": page_size});
            if let Some(token) = token.as_ref() {
                request["nextToken"] = json!(token);
            }
            let answer = describe(&mgn, &case, &request).await;
            let page = reported_job_ids(&answer);
            assert!(
                page.len() <= page_size.min(newest_first.len()),
                "case {case:?}: a page holds at most maxResults jobs, got {answer:?}"
            );
            seen.extend(page);
            match answer["nextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen, newest_first,
            "case {case:?}: following the tokens reports every job once, newest first"
        );
    }

    let (status, refusal) = mgn
        .call("DescribeJobs", &json!({"nextToken": "not-a-token"}))
        .await;
    assert_eq!(
        status, 400,
        "an unissued nextToken is refused, got {status} with {refusal:?}"
    );
    assert_eq!(
        error_code(&refusal),
        "ValidationException",
        "an unissued nextToken is a ValidationException, got {refusal:?}"
    );
    assert_eq!(
        refusal["fieldList"][0]["name"].as_str(),
        Some("nextToken"),
        "the refusal names the member it is about, got {refusal:?}"
    );
}

/// RULE: a job belongs to the account it was recorded for, and `DescribeJobs` answers
/// only that account's jobs — an account nothing initialized is refused before any job is
/// reported for it.
#[tokio::test]
async fn jobs_are_reported_only_to_the_account_that_holds_them() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let base = base_instant();
    let own = seed_job(&mgn, EMULATOR_ACCOUNT, 0, base);
    seed_job(&mgn, OTHER_ACCOUNT, 1, base + Duration::from_secs(60));

    let answer = describe(&mgn, "the served account", &json!({})).await;
    assert_eq!(
        reported_job_ids(&answer),
        vec![own],
        "another account's job is not this account's to read, got {answer:?}"
    );

    let (status, refusal) = mgn
        .call("DescribeJobs", &json!({"accountID": OTHER_ACCOUNT}))
        .await;
    assert_eq!(
        status, 400,
        "an uninitialized account is refused, got {status} with {refusal:?}"
    );
    assert_eq!(
        error_code(&refusal),
        "UninitializedAccountException",
        "an uninitialized account is refused with the modelled shape, got {refusal:?}"
    );
}

/// RULE: a job's status and its servers' launch statuses follow from the instant it was
/// recorded at — it is `PENDING` with every server `PENDING` while its start is still
/// due, and `COMPLETED` with every server in its kind's finished status once its work is,
/// with nothing having to run to move either on.
#[tokio::test]
async fn a_job_progresses_from_the_clock_alone() {
    let (mgn, server_ids) = prepared(2).await;
    let (status, answer) = mgn
        .call("StartTest", &json!({"sourceServerIDs": server_ids}))
        .await;
    assert_eq!(
        status, 202,
        "StartTest expected 202, got {status} with {answer:?}"
    );
    let job = answer["job"].clone();
    let job_id = job["jobID"]
        .as_str()
        .unwrap_or_else(|| panic!("no jobID in {job:?}"))
        .to_string();
    assert_eq!(
        job["status"].as_str(),
        Some("PENDING"),
        "a job a caller reads straight after starting it is still pending, got {job:?}"
    );
    assert_eq!(
        job["participatingServers"][0]["launchStatus"].as_str(),
        Some("PENDING"),
        "its servers are pending with it, got {job:?}"
    );
    assert!(
        job["endDateTime"].is_null(),
        "a job that has not finished reports no endDateTime, got {job:?}"
    );

    // Wait for the CONDITION — the job reporting the status the clock owes it — rather
    // than for a fixed time.
    let deadline = Instant::now() + TRANSITION_DEADLINE;
    let completed = loop {
        let answer = describe(
            &mgn,
            "the clock owes the job its completion",
            &json!({"filters": {"jobIDs": [job_id.clone()]}}),
        )
        .await;
        let reported = answer["items"][0].clone();
        if reported["status"].as_str() == Some("COMPLETED") {
            break reported;
        }
        assert!(
            Instant::now() < deadline,
            "the job must reach COMPLETED once its work is due, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        completed["participatingServers"][0]["launchStatus"].as_str(),
        Some("LAUNCHED"),
        "a completed LAUNCH job has launched its servers, got {completed:?}"
    );
    assert!(
        completed["endDateTime"].as_str().is_some(),
        "a completed job reports the instant it ended, got {completed:?}"
    );
    // The emulator launches no EC2 instance, so no job names one: an id here would stand
    // for an instance no EC2 read answers for.
    assert!(
        completed["participatingServers"][0]["launchedEc2InstanceID"].is_null(),
        "no launched instance id is reported, got {completed:?}"
    );
}
