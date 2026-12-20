// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetSystemLogsForJobRun`, and for the download it hands out an address
//! for.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and every download
//! goes through the same `MultiServiceRouter::dispatch` a client's own `GET` of the URL would,
//! so what is asserted is HTTP behaviour and not a direct call into a handler.
//!
//! THE RULE UNDER TEST: the operation answers a job run's `SystemLogsUrl` — "The URL to
//! download the system logs for the job run" — as an address PRESIGNED against this emulator,
//! valid for the bounded span this service signs such an address for, which a client then
//! downloads THAT run's own log from; the log is rendered from the run's stored record, so it
//! reports the state the clock had reached and the reason the run's own execution gave; and a
//! (`JobName`, `RunId`) pair this endpoint resolves no run from is refused with
//! `EntityNotFoundException` in the sentence every job-run lookup words that miss with, rather
//! than handed an address for a log that is not there.
//!
//! The rows differ along what the rule generalises over: the command the job runs, the capacity
//! form (a worker configuration, DPUs, overrides the START carried), the form of the `JobName`
//! (including one whose characters have to be encoded into a URL), how far through its
//! lifecycle the run is, and — for the miss — which half of the pair resolves to nothing.
//!
//! Nothing here waits for a fixed span: a test that needs a state the clock owes makes that
//! transition DUE in the store and polls the run back, so no outcome depends on how fast the
//! host runs.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, DEFAULT_GLUE_VERSION, DEFAULT_JOB_MODE, JOB_RUN_LOGS_URL_VALIDITY,
    PYTHON_SHELL_JOB_LOG_GROUP, SPARK_JOB_LOG_GROUP, SYSTEM_LOGS_MEDIA_TYPE,
};
use smithy_server_runtime::{MultiServiceRouter, MAX_SIGNED_URL_EXPIRY, UNSERVED_URL_BASE};
use std::time::Duration;

use crate::job_runs::{
    assert_script_was_unreadable, emulator_with_engine, get_run, job_body, run_at_rest, start_run,
};
use crate::session_system_logs::{
    addressed_location, assert_log_lines, download, query_fields, SIGNATURE_FIELDS,
};
use crate::wire::{call, call_in_region, error_code, error_message, ok, REGION};

/// The operation under test.
const OPERATION: &str = "GetSystemLogsForJobRun";

/// Every modelled `JobRunState` value, one of which the log's state line must name. Source:
/// `smithy_query shape=JobRunState`.
const JOB_RUN_STATES: [&str; 10] = [
    "STARTING",
    "RUNNING",
    "STOPPING",
    "STOPPED",
    "SUCCEEDED",
    "FAILED",
    "TIMEOUT",
    "ERROR",
    "WAITING",
    "EXPIRED",
];

/// The `SystemLogsUrl` the operation answers for one run, which must be served.
async fn system_logs_url(
    router: &MultiServiceRouter,
    case: &str,
    job_name: &str,
    run_id: &str,
) -> String {
    let (status, body) = call(
        router,
        OPERATION,
        &json!({ "JobName": job_name, "RunId": run_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: {OPERATION}({job_name}, {run_id}) must answer 200, got {status} with {body}"
    );
    body["SystemLogsUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: the answer must carry a SystemLogsUrl, got {body}"))
        .to_string()
}

/// THE RULE's presigning half, asserted on one URL: an address this emulator hands a caller to
/// follow later leads BACK to this emulator rather than to the vendor's own domain, is signed
/// for this service, addresses the system log of the run it was asked for, and carries the
/// bounded validity this service gives such an address.
fn assert_presigned_for_this_run(case: &str, url: &str, job_name: &str, run_id: &str) {
    assert!(
        url.starts_with(UNSERVED_URL_BASE),
        "case {case}: a presigned URL leads back to this emulator ({UNSERVED_URL_BASE}), got {url}"
    );
    let location = addressed_location(url);
    assert!(
        location.contains(&format!("/{REGION}/logs/system/"))
            && location.contains("/system/jobs/")
            && location.contains("/jobRun/"),
        "case {case}: the address must name this Region's job run's system log under its system \
         segment, got {url}"
    );
    let fields = query_fields(case, url);
    for field in SIGNATURE_FIELDS {
        assert!(
            fields.get(field).is_some_and(|value| !value.is_empty()),
            "case {case}: a presigned URL carries {field}, got {url}"
        );
    }
    assert!(
        fields
            .get("X-Amz-Credential")
            .is_some_and(|scope| scope.contains("glue")),
        "case {case}: the URL must be signed for this service, got {url}"
    );
    let expires = fields["X-Amz-Expires"].parse::<u64>().unwrap_or_else(|error| {
        panic!("case {case}: X-Amz-Expires counts seconds, got {error} in {url}")
    });
    assert_eq!(
        expires,
        JOB_RUN_LOGS_URL_VALIDITY.as_secs(),
        "case {case}: the URL must declare the validity this service gives a log address, got \
         {url}"
    );
    assert!(
        expires > 0 && Duration::from_secs(expires) <= MAX_SIGNED_URL_EXPIRY,
        "case {case}: the validity must be bounded (0 < {expires}s <= {}s), got {url}",
        MAX_SIGNED_URL_EXPIRY.as_secs()
    );
    // The location names the PAIR the log is of, so no two runs share an address. A name
    // whose characters need it travels percent-encoded, which is why the comparison is made
    // on the DECODED location.
    let decoded = location.replace("%20", " ");
    assert!(
        decoded.contains(job_name) && decoded.contains(run_id),
        "case {case}: the address must name the run {run_id} of {job_name} it is the log of, got \
         {url}"
    );
}

/// The one state line a run's log carries, which must name a modelled `JobRunState`.
fn state_line(case: &str, log: &str, run_id: &str) -> String {
    let marker = format!("job run {run_id} state ");
    let line = log
        .lines()
        .find(|line| line.contains(&marker))
        .unwrap_or_else(|| panic!("case {case}: the log must report the run's state, got {log}"))
        .to_string();
    assert!(
        JOB_RUN_STATES
            .iter()
            .any(|state| line.ends_with(&format!("state {state}"))),
        "case {case}: the state line must name a modelled JobRunState, got {line:?}"
    );
    line
}

/// RULE: the operation answers the presigned address of the run's own system log, and a download
/// of that address serves this emulator's record of THAT run — the capacity its start asked for
/// and the group its logs are written under included.
///
/// The rows differ along the command the job runs, the capacity form, where that capacity was
/// named (the definition or the start), and the form of the `JobName`.
#[tokio::test]
async fn the_logs_url_downloads_the_runs_own_record() {
    let (router, _engine) = emulator_with_engine();

    // (case, the job name, the create members over the required ones, the start members over
    // `JobName`, a fragment of the capacity line the log must state for the run)
    let rows: [(&str, &str, Value, Value, String); 6] = [
        (
            "a run of a Spark ETL job with nothing overridden",
            "logs-default",
            json!({}),
            json!({}),
            format!("glueVersion={DEFAULT_GLUE_VERSION}"),
        ),
        (
            "a run on a named Glue version with a worker configuration",
            "logs-versioned",
            json!({ "GlueVersion": "5.0", "WorkerType": "G.2X", "NumberOfWorkers": 5 }),
            json!({}),
            "workerType=G.2X".to_string(),
        ),
        (
            "a run of a Python shell job asking for DPU capacity",
            "logs.capacity.9",
            json!({
                "Command": {
                    "Name": "pythonshell",
                    "ScriptLocation": "s3://etl-scripts/etl.py",
                    "PythonVersion": "3.9",
                },
                "MaxCapacity": 1.0,
            }),
            json!({}),
            "maxCapacity=1".to_string(),
        ),
        (
            "a run whose job name has to be encoded into a URL",
            "team job 7",
            json!({}),
            json!({}),
            format!("jobMode={DEFAULT_JOB_MODE}"),
        ),
        (
            "a run whose capacity the START overrode",
            "logs-overridden",
            json!({ "WorkerType": "G.2X", "NumberOfWorkers": 5 }),
            json!({ "WorkerType": "G.1X", "NumberOfWorkers": 2 }),
            "workerType=G.1X".to_string(),
        ),
        (
            // `NameString` admits the whole printable range, so a job's name may carry the
            // path separator the address is built out of. Source: `smithy_query
            // operation=GetSystemLogsForJobRun` (`JobName`, pattern
            // ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$).
            "a run whose job name carries the path separator",
            "team/etl/nightly",
            json!({}),
            json!({}),
            format!("glueVersion={DEFAULT_GLUE_VERSION}"),
        ),
    ];

    for (case, job_name, job, start, capacity) in rows {
        ok(&router, "CreateJob", &job_body(job_name, job)).await;
        let mut body = json!({ "JobName": job_name });
        for (member, value) in start.as_object().into_iter().flatten() {
            body[member] = value.clone();
        }
        let run_id = start_run(&router, &body).await;

        let url = system_logs_url(&router, case, job_name, &run_id).await;
        assert_presigned_for_this_run(case, &url, job_name, &run_id);

        let served = download(&router, &url).await;
        assert_eq!(
            served.status, 200,
            "case {case}: the address must serve the log, got {} with {:?}",
            served.status, served.text
        );
        assert_eq!(
            served.content_type.as_deref(),
            Some(SYSTEM_LOGS_MEDIA_TYPE),
            "case {case}: the log is served as text, got {:?}",
            served.content_type
        );
        assert_log_lines(case, &served.text);
        assert!(
            served.text.contains(&format!(
                "job run {run_id} of job {job_name} started, allocating capacity ("
            )),
            "case {case}: the log must report the run's own start, got {}",
            served.text
        );
        assert!(
            served.text.contains(&capacity),
            "case {case}: the log must state the capacity the run was started with ({capacity}), \
             got {}",
            served.text
        );
        state_line(case, &served.text, &run_id);

        // The group the log says the run writes under is the group the RUN READ reports for it,
        // so the two cannot disagree about where a run logs.
        let read = get_run(&router, job_name, &run_id).await;
        let log_group = read["LogGroupName"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: GetJobRun must report a LogGroupName, got {read}"));
        let served = download(&router, &url).await;
        assert!(
            served
                .text
                .contains(&format!("job run {run_id} writes its logs under {log_group}")),
            "case {case}: the log must name the group the run writes under ({log_group}), got {}",
            served.text
        );
    }
}

/// RULE: the log follows the run's own record, so the state the clock has since made due and the
/// reason the run's own execution gave are what the download reports — and handing out the
/// address, or following it, moves nothing a later caller sees.
#[tokio::test]
async fn the_log_reports_the_state_the_clock_reached_and_the_runs_own_reason() {
    let (router, engine) = emulator_with_engine();
    let case = "a run that has come to rest";
    let job_name = "logs-at-rest";
    ok(&router, "CreateJob", &job_body(job_name, json!({}))).await;
    let run_id = start_run(&router, &json!({ "JobName": job_name })).await;

    // The run is polled back until it has come to rest, with what the clock owes it made due on
    // every turn, so nothing here waits out a span.
    let at_rest = run_at_rest(&router, &engine, case, job_name, &run_id).await;
    let state = at_rest["JobRunState"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: GetJobRun must report a JobRunState, got {at_rest}"))
        .to_string();
    assert_script_was_unreadable(case, &at_rest);
    let reason = at_rest["ErrorMessage"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a failed run must report an ErrorMessage, got {at_rest}"))
        .to_string();

    let url = system_logs_url(&router, case, job_name, &run_id).await;
    let served = download(&router, &url).await;
    assert_eq!(
        served.status, 200,
        "case {case}: the address must serve the log, got {} with {:?}",
        served.status, served.text
    );
    assert_log_lines(case, &served.text);
    assert!(
        state_line(case, &served.text, &run_id).ends_with(&format!("state {state}")),
        "case {case}: the log must report the state the run read reports ({state}), got {}",
        served.text
    );
    assert!(
        served
            .text
            .contains(&format!("job run {run_id} reported {reason}")),
        "case {case}: the log must report the reason the run's own execution gave, got {}",
        served.text
    );

    // A run that FAILED is logged as a failure rather than as something that merely happened.
    let failure = served
        .text
        .lines()
        .find(|line| line.contains(&format!("job run {run_id} state ")))
        .unwrap_or_default();
    assert!(
        failure.contains(" ERROR "),
        "case {case}: the state a run failed in is logged at ERROR, got {failure:?}"
    );

    // Reading the address and following it write nothing a later caller can see: the run reads
    // back in the same state, and a second read addresses the same location.
    let again = get_run(&router, job_name, &run_id).await;
    assert_eq!(
        again["JobRunState"].as_str(),
        Some(state.as_str()),
        "case {case}: a read of the log address must not move the run, got {again}"
    );
    let second = system_logs_url(&router, "a second read of the address", job_name, &run_id).await;
    assert_eq!(
        addressed_location(&second),
        addressed_location(&url),
        "case {case}: two reads address one log, got {second}"
    );

    // And nothing is served from the location without the presigned presentation it was handed
    // out with.
    let bare = download(&router, addressed_location(&url)).await;
    assert_ne!(
        bare.status, 200,
        "case {case}: an unsigned location serves nothing, got {} with {:?}",
        bare.status, bare.text
    );
    assert!(
        !bare.text.contains("allocating capacity"),
        "case {case}: no log is served from an unsigned location, got {:?}",
        bare.text
    );
}

/// RULE: a run OUTLIVES the definition it was started of, so a delete of that definition leaves
/// this call answering the address of that run's log.
#[tokio::test]
async fn a_run_of_a_deleted_definition_still_has_its_log_served() {
    let (router, engine) = emulator_with_engine();
    let case = "a run whose job definition a delete removed";
    let job_name = "logs-deleted-job";
    ok(&router, "CreateJob", &job_body(job_name, json!({}))).await;
    let run_id = start_run(&router, &json!({ "JobName": job_name })).await;
    run_at_rest(&router, &engine, case, job_name, &run_id).await;

    ok(&router, "DeleteJob", &json!({ "JobName": job_name })).await;
    let (status, read) = call(&router, "GetJob", &json!({ "JobName": job_name })).await;
    assert_eq!(
        status, 400,
        "case {case}: the definition itself must be gone, got {status} with {read}"
    );

    let url = system_logs_url(&router, case, job_name, &run_id).await;
    assert_presigned_for_this_run(case, &url, job_name, &run_id);
    let served = download(&router, &url).await;
    assert_eq!(
        served.status, 200,
        "case {case}: the run's log must still be served, got {} with {:?}",
        served.status, served.text
    );
    assert!(
        served.text.contains(&format!("job run {run_id} of job {job_name}")),
        "case {case}: the log must still be that run's own, got {}",
        served.text
    );
}

/// RULE: a (`JobName`, `RunId`) pair this endpoint resolves no run from is refused as the
/// modelled entity miss, in the one sentence every job-run lookup words that miss with — fixed
/// text stating the pair it could not resolve, carrying no part of the request — and handed no
/// address at all.
///
/// The rows differ along which half of the pair resolves nothing: the job, the run id, a run id
/// of another job, and a run of another Region.
#[tokio::test]
async fn a_pair_no_run_resolves_from_is_refused_as_the_entity_miss() {
    let (router, _engine) = emulator_with_engine();

    // A run this endpoint DOES hold throughout, so each refusal below is about the pair the
    // request carried and not about an endpoint holding no runs at all.
    let held = "logs-held";
    ok(&router, "CreateJob", &job_body(held, json!({}))).await;
    let held_run = start_run(&router, &json!({ "JobName": held })).await;

    // A run of ANOTHER job of this Region, so a pair that crosses the two resolves nothing.
    let other = "logs-other-job";
    ok(&router, "CreateJob", &job_body(other, json!({}))).await;
    let other_run = start_run(&router, &json!({ "JobName": other })).await;

    // A run of another Region: a job exists only in the Region it was created in, so this
    // endpoint holds no run under that pair.
    let elsewhere_region = "eu-west-1";
    let (status, created) = call_in_region(
        &router,
        elsewhere_region,
        "CreateJob",
        &job_body("logs-elsewhere", json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "the job of another Region must be created there, got {status} with {created}"
    );
    let (status, started) = call_in_region(
        &router,
        elsewhere_region,
        "StartJobRun",
        &json!({ "JobName": "logs-elsewhere" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the run of another Region must start there, got {status} with {started}"
    );
    let elsewhere_run = started["JobRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartJobRun must answer a JobRunId, got {started}"))
        .to_string();

    // (case, the job name, the run id)
    let rows: [(&str, &str, &str); 5] = [
        ("a job nothing created", "no-such-job", held_run.as_str()),
        ("a run id nothing minted", held, "jr_0000000000000000"),
        ("a run id in another form", held, "11111111-2222-3333-4444"),
        ("a run of another job", held, other_run.as_str()),
        (
            "a run of another Region",
            "logs-elsewhere",
            elsewhere_run.as_str(),
        ),
    ];

    for (case, job_name, run_id) in rows {
        let (status, body) = call(
            &router,
            OPERATION,
            &json!({ "JobName": job_name, "RunId": run_id }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: an unresolvable pair must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::JOB_RUN_NOT_FOUND,
            "case {case}: the miss must carry the sentence every job-run lookup words it with, \
             got {body}"
        );
        assert!(
            !error_message(&body).contains(run_id) && !error_message(&body).contains(job_name),
            "case {case}: the sentence carries no part of the request, got {body}"
        );
        assert!(
            body["SystemLogsUrl"].is_null(),
            "case {case}: a refused call hands out no address, got {body}"
        );
    }

    // And the pair that DOES resolve is still served, so the refusals are about the pair.
    let url = system_logs_url(&router, "the run this endpoint holds", held, &held_run).await;
    assert_presigned_for_this_run("the run this endpoint holds", &url, held, &held_run);
}

/// RULE: the group a run's log says it writes under is the group the run's COMMAND logs under,
/// so a Python shell job's run and a Spark job's run are logged apart.
///
/// The rows differ along the command the job runs, which is what the group is resolved from.
#[tokio::test]
async fn a_runs_log_names_the_group_its_command_logs_under() {
    let (router, _engine) = emulator_with_engine();

    // (case, the job name, the command the job runs, the group its runs log under)
    let rows: [(&str, &str, Value, &str); 2] = [
        (
            "a run of a Spark ETL job",
            "logs-group-spark",
            json!({ "Name": "glueetl", "ScriptLocation": "s3://etl-scripts/etl.py" }),
            SPARK_JOB_LOG_GROUP,
        ),
        (
            "a run of a Python shell job",
            "logs-group-pythonshell",
            json!({
                "Name": "pythonshell",
                "ScriptLocation": "s3://etl-scripts/etl.py",
                "PythonVersion": "3.9",
            }),
            PYTHON_SHELL_JOB_LOG_GROUP,
        ),
    ];

    for (case, job_name, command, group) in rows {
        ok(
            &router,
            "CreateJob",
            &job_body(job_name, json!({ "Command": command })),
        )
        .await;
        let run_id = start_run(&router, &json!({ "JobName": job_name })).await;
        let url = system_logs_url(&router, case, job_name, &run_id).await;
        let served = download(&router, &url).await;
        assert!(
            served
                .text
                .contains(&format!("job run {run_id} writes its logs under {group}")),
            "case {case}: the log must name the group this command's runs write under ({group}), \
             got {}",
            served.text
        );
    }
}
