// SPDX-License-Identifier: CC0-1.0

//! `BatchDeleteAdvancedPromptOptimizationJob` end-to-end, over the same `MultiServiceRouter`
//! the emulator boots (`crate::support`): the delete is driven through HTTP and every claim
//! about it is read back through `GetAdvancedPromptOptimizationJob`.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **A job in a terminal status is accepted for deletion**: the call answers the modelled
//!    202, reports every job it accepted under `advancedPromptOptimizationJobs` with the
//!    `Deleting` status, and the stored job is `Deleting` from that call onwards — over
//!    batches differing in size (one, three, the same job twice), in the identifier spelling
//!    they name the job by (the ARN and the bare minted id, the two
//!    `AdvancedPromptOptimizationJobIdentifier` admits) and in the region they address. Each
//!    accepted job is reported by the ARN it is addressed by, whichever spelling the request
//!    used.
//! 2. **The `Deleting` status is owed the job's REMOVAL by the clock**: once
//!    `ADVANCED_PROMPT_OPTIMIZATION_JOB_DELETED_AFTER` has passed the job is gone, so a read
//!    of it is refused 404 `ResourceNotFoundException` and a listing no longer carries it.
//! 3. **A job that is not in a terminal status is not deleted, and is reported per job**: a
//!    batch naming a job that is still optimizing, winding down, or already being removed
//!    still answers 202, carries that job under `errors` by its ARN with the HTTP status of
//!    that failure and a sentence naming the status it is in and the statuses a deletion does
//!    admit, leaves it in that status — and
//!    deletes every OTHER job the batch names, because each job of a batch is decided on its
//!    own.
//! 4. **An identifier no stored job answers to is reported per job**: it deletes nothing, so
//!    the call still answers 202 and carries the ARN that identifier addresses — a bare id
//!    completed to the ARN of the account and Region the request addresses — under `errors`,
//!    with the HTTP status a read of the same identifier answers, while the deletable jobs in
//!    the same batch are accepted.
//! 4. **An identifier no stored job answers to is reported per job**: it deletes nothing, so
//!    the call still answers 202 and carries that identifier under `errors` with the error
//!    class and the sentence a read of the same identifier answers, while the deletable jobs
//!    in the same batch are accepted.
//! 5. **An ARN naming another Region names no job this endpoint serves**, so it is refused
//!    400 `ValidationException` with the ARN sentence this service's reads and stops answer,
//!    ahead of any lookup.

use serde_json::{json, Value};

use crate::support::{
    age_advanced_prompt_optimization_job, emulator, label, Emulator, Reply, ACCOUNT, REGION,
};

// ---------------------------------------------------------------------------------------
// Values the model admits, and the spans the handlers hold.
// ---------------------------------------------------------------------------------------

/// `AdvancedPromptOptimizationJobStatus` is `[InProgress, Completed, Failed,
/// PartiallyCompleted, Stopping, Stopped, Deleting]`
/// (`smithy_query(query="shape",shape="AdvancedPromptOptimizationJobStatus")`).
const IN_PROGRESS: &str = "InProgress";
const STOPPING: &str = "Stopping";
const STOPPED: &str = "Stopped";
const DELETING: &str = "Deleting";

/// The statuses a job may be deleted in, as the handler holds them.
const DELETABLE: [&str; 4] =
    service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::ADVANCED_PROMPT_OPTIMIZATION_JOB_DELETABLE_STATUSES;

/// How long after a stop the job's move to [`STOPPED`] is owed, as the handler holds it.
const STOP_SPAN: std::time::Duration =
    service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::ADVANCED_PROMPT_OPTIMIZATION_JOB_STOPPED_AFTER;

/// How long after a batch delete the accepted job's removal is owed, as the handler holds it.
const DELETE_SPAN: std::time::Duration =
    service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::ADVANCED_PROMPT_OPTIMIZATION_JOB_DELETED_AFTER;

/// How much past a span a record is aged, so a row that asserts what the clock owes reads it
/// strictly after the instant it was owed at.
const PAST_THE_DUE_INSTANT: std::time::Duration = std::time::Duration::from_millis(150);

/// What this service answers for an identifier it cannot read as a job's ARN — written out
/// here rather than read off the crate, so the sentence is pinned by this suite independently
/// of the constant that produces it.
const ARN_INVALID: &str = "The provided ARN is invalid.";

/// What a read answers for an identifier no stored job of this account answers to, written
/// out here for the same reason.
fn read_not_found_message(identifier: &str) -> String {
    format!("Cannot find advanced prompt optimization job {identifier}.")
}

/// What a batch answers as the per-job message for an identifier no stored job answers to:
/// fixed text around the ARN that identifier addresses — this operation's own sentence,
/// written out here rather than read off the crate.
fn job_not_found_message(job_arn: &str) -> String {
    format!("Job not found: {job_arn}")
}

/// What a batch answers for a job whose status does not admit a deletion: fixed text naming
/// what could not be done around the status the job is in, and the statuses a deletion does
/// admit — written out here rather than read off the crate, for the reason [`ARN_INVALID`] is.
fn not_deletable_message(status: &str) -> String {
    format!(
        "The job cannot be deleted because it is in {status} status. Only jobs in Completed, \
         Failed, PartiallyCompleted, Stopped status can be deleted."
    )
}

// ---------------------------------------------------------------------------------------
// Request helpers.
// ---------------------------------------------------------------------------------------

/// A `CreateAdvancedPromptOptimizationJob` body carrying the four `@required` members
/// (`smithy_query(query="operation",operation="CreateAdvancedPromptOptimizationJob")`).
fn create_body(job_name: &str) -> Value {
    json!({
        "jobName": job_name,
        "inputConfig": { "s3Uri": "s3://prompt-optimization-input/templates.jsonl" },
        "outputConfig": { "s3Uri": "s3://prompt-optimization-output/results/" },
        "modelConfigurations": [{ "modelId": "amazon.nova-lite-v1:0" }],
    })
}

async fn create_in_region(emu: &Emulator, region: &str, job_name: &str) -> Reply {
    emu.call_in_region(
        region,
        "POST",
        "/advanced-prompt-optimization-jobs",
        Some(create_body(job_name)),
    )
    .await
}

/// Create a job in `region` and hand back the `jobArn` the create minted.
async fn given_job(emu: &Emulator, region: &str, job_name: &str) -> String {
    let created = create_in_region(emu, region, job_name).await;
    assert_eq!(
        created.status, 200,
        "case {job_name:?}: the create that seeds this row must be accepted, got {} {:?}",
        created.status, created.body
    );
    created.text("jobArn")
}

async fn get_in_region(emu: &Emulator, region: &str, identifier: &str) -> Reply {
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

/// `StopAdvancedPromptOptimizationJob` is bound to
/// `POST /advanced-prompt-optimization-jobs/{jobIdentifier}/stop` and carries no member
/// beside that label, so the call sends no body.
async fn stop_in_region(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "POST",
        &format!(
            "/advanced-prompt-optimization-jobs/{}/stop",
            label(identifier)
        ),
        None,
    )
    .await
}

/// `BatchDeleteAdvancedPromptOptimizationJob` is bound to
/// `POST /advanced-prompt-optimization-job/batch-delete` and carries its `jobIdentifiers`
/// list in the body
/// (`smithy_query(query="operation",operation="BatchDeleteAdvancedPromptOptimizationJob")`).
async fn batch_delete_in_region(emu: &Emulator, region: &str, identifiers: &[String]) -> Reply {
    emu.call_in_region(
        region,
        "POST",
        "/advanced-prompt-optimization-job/batch-delete",
        Some(json!({ "jobIdentifiers": identifiers })),
    )
    .await
}

async fn batch_delete(emu: &Emulator, identifiers: &[String]) -> Reply {
    batch_delete_in_region(emu, REGION, identifiers).await
}

async fn list_in_region(emu: &Emulator, region: &str) -> Reply {
    emu.call_in_region(region, "GET", "/advanced-prompt-optimization-jobs", None)
        .await
}

/// Walk a job to the terminal [`STOPPED`] status: a caller stops it and the clock owes the
/// move. The only terminal status this emulator mints — reaching `Completed`,
/// `PartiallyCompleted` or `Failed` would mean the optimization itself ran.
///
/// The move the clock owes is reached by AGEING the stored record past the instant it was
/// owed at ([`age_advanced_prompt_optimization_job`]) rather than by waiting for that
/// instant: the job's own timeline is untouched and only how much of it has elapsed changes,
/// so what the read reports does not depend on how fast the host runs.
async fn given_stopped_job(emu: &Emulator, region: &str, job_name: &str) -> String {
    let arn = given_job(emu, region, job_name).await;
    let stopped = stop_in_region(emu, region, &arn).await;
    assert_eq!(
        stopped.status, 200,
        "case {job_name:?}: the stop that seeds this row must be accepted, got {} {:?}",
        stopped.status, stopped.body
    );
    age_advanced_prompt_optimization_job(emu, &arn, STOP_SPAN + PAST_THE_DUE_INSTANT);
    let read = get_in_region(emu, region, &arn).await;
    assert_eq!(
        read.get("jobStatus"),
        json!(STOPPED),
        "case {job_name:?}: the seeded job must be {STOPPED} once the stop span has passed, \
         got {:?}",
        read.body
    );
    arn
}

/// The bare minted id inside a job ARN — the OTHER spelling an
/// `AdvancedPromptOptimizationJobIdentifier` admits.
fn job_id_of(arn: &str) -> String {
    arn.rsplit('/')
        .next()
        .expect("a job ARN carries its minted id after the last slash")
        .to_string()
}

/// The `advancedPromptOptimizationJobs` list of a reply, as `(jobIdentifier, jobStatus)`
/// pairs in the order the response carries them.
fn accepted(reply: &Reply) -> Vec<(String, String)> {
    pairs(reply, "advancedPromptOptimizationJobs", "jobStatus")
}

/// The `errors` list of a reply, as `(jobIdentifier, code)` pairs.
fn reported_errors(reply: &Reply) -> Vec<(String, String)> {
    pairs(reply, "errors", "code")
}

fn pairs(reply: &Reply, list: &str, second: &str) -> Vec<(String, String)> {
    reply
        .get(list)
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|item| {
            (
                member(item, "jobIdentifier"),
                member(item, second),
            )
        })
        .collect()
}

fn member(item: &Value, name: &str) -> String {
    item.get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

// ---------------------------------------------------------------------------------------
// 1-2. A terminal job is accepted, reported Deleting by its bare id, and removed on the
// clock.
// ---------------------------------------------------------------------------------------

/// How a row names the jobs it deletes.
#[derive(Debug, Clone, Copy)]
enum Spelling {
    /// The job's own ARN.
    Arn,
    /// The bare minted id the identifier's pattern also admits.
    BareId,
}

#[tokio::test]
async fn a_batch_delete_accepts_every_job_in_a_terminal_status() {
    let emu = emulator();

    // The rows differ along what the rule generalises over: how many jobs one batch names
    // (the modelled `@length(1..25)` admits any of these), whether the same job is named
    // twice, which of the two identifier spellings names it, and the region the batch
    // addresses.
    let rows: Vec<(&str, &str, usize, bool, Spelling)> = vec![
        ("one job by its ARN", REGION, 1, false, Spelling::Arn),
        ("three jobs by their ARNs", REGION, 3, false, Spelling::Arn),
        (
            "one job by its bare id",
            REGION,
            1,
            false,
            Spelling::BareId,
        ),
        (
            "two jobs by their bare ids",
            REGION,
            2,
            false,
            Spelling::BareId,
        ),
        ("the same job named twice", REGION, 1, true, Spelling::Arn),
        (
            "two jobs in another region",
            "eu-central-1",
            2,
            false,
            Spelling::Arn,
        ),
    ];

    // What the batches deleted, carried past the loop so the removal the clock owes is
    // asserted once the span has passed.
    let mut deleted: Vec<(&str, &str, String)> = Vec::new();

    for (case, region, count, repeat, spelling) in rows {
        let mut arns: Vec<String> = Vec::new();
        for index in 0..count {
            let job_name = format!("{}-{index}", case.replace(' ', "-"));
            arns.push(given_stopped_job(&emu, region, &job_name).await);
        }

        let named: Vec<String> = arns
            .iter()
            .map(|arn| match spelling {
                Spelling::Arn => arn.clone(),
                Spelling::BareId => job_id_of(arn),
            })
            .collect();
        let sent: Vec<String> = if repeat {
            vec![named[0].clone(), named[0].clone()]
        } else {
            named.clone()
        };
        let reply = batch_delete_in_region(&emu, region, &sent).await;

        assert_eq!(
            reply.status, 202,
            "case {case:?}: BatchDeleteAdvancedPromptOptimizationJob is modelled \
             @http(code: 202), got {} {:?}",
            reply.status, reply.body
        );
        // Whichever spelling the request used, an accepted job is reported by the ARN it is
        // addressed by, once per job, in request order, with the status the delete moved it
        // to.
        let expected: Vec<(String, String)> = arns
            .iter()
            .map(|arn| (arn.clone(), DELETING.to_string()))
            .collect();
        assert_eq!(
            accepted(&reply),
            expected,
            "case {case:?}: every accepted job is reported by its ARN with the {DELETING} \
             status, got {:?}",
            reply.body
        );
        assert_eq!(
            reported_errors(&reply),
            Vec::new(),
            "case {case:?}: a batch of deletable jobs reports no per-job error, got {:?}",
            reply.body
        );

        for arn in &arns {
            // The reported ARN addresses the job the batch accepted, under both spellings of
            // the identifier it is read by.
            let id = job_id_of(arn);
            assert_eq!(
                id.len(),
                12,
                "case {case:?}: a job ARN ends in the 12-character id its pattern admits, got \
                 {id:?}"
            );
            for spelling in [arn.clone(), id.clone()] {
                // The response is what the store holds: a read reports the transient status,
                // so the removal span is not zero.
                let read = get_in_region(&emu, region, &spelling).await;
                assert_eq!(
                    read.get("jobStatus"),
                    json!(DELETING),
                    "case {case:?}: the stored job is {DELETING} from the delete onwards, read \
                     as {spelling:?}, got {:?}",
                    read.body
                );
            }
            deleted.push((case, region, arn.clone()));
        }
    }

    // 2. The removal is owed by the CLOCK: once the span has passed the job is gone, so an
    // identifier that named it names nothing. The record is aged past the instant the
    // removal was owed at rather than waited on, so the row does not depend on how fast the
    // host runs.
    for (_, _, arn) in &deleted {
        age_advanced_prompt_optimization_job(&emu, arn, DELETE_SPAN + PAST_THE_DUE_INSTANT);
    }
    for (case, region, arn) in &deleted {
        let read = get_in_region(&emu, region, arn).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a removed job names nothing, and ResourceNotFoundException is \
             modelled @httpError(404), got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: a removed job names nothing, got {:?} {:?}",
            read.error,
            read.body
        );
    }

    // And a listing no longer carries any of them: the removal is of the store, not of one
    // read's answer.
    for region in [REGION, "eu-central-1"] {
        let listed = list_in_region(&emu, region).await;
        assert_eq!(
            listed.status, 200,
            "case a listing after the removals: it must answer, got {} {:?}",
            listed.status, listed.body
        );
        let summaries = listed.get("jobSummaries");
        let carried = summaries.as_array().map_or(0, Vec::len);
        assert_eq!(
            carried, 0,
            "case a listing of {region:?} after the removals: every job of it was deleted, \
             got {summaries:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 3. A job that is not in a terminal status is not deleted, and is reported per job.
// ---------------------------------------------------------------------------------------

/// How a row's job is walked to the status its deletion is reported for.
#[derive(Debug, Clone, Copy)]
enum Walk {
    /// Created and left alone: the optimization is still in flight.
    Created,
    /// Stopped, and read before the stop span has passed: the job is winding down.
    Stopping,
    /// Stopped, settled and then deleted: the job is already being removed.
    Deleting,
}

#[tokio::test]
async fn a_job_that_is_not_in_a_terminal_status_is_reported_per_job() {
    let emu = emulator();

    // The rows differ along the NON-terminal status the job holds — every one this emulator
    // can reach, since the three statuses an optimization RUN ends in are terminal and
    // deletable.
    let rows: Vec<(&str, Walk, &str)> = vec![
        ("a job that is still optimizing", Walk::Created, IN_PROGRESS),
        ("a job that is winding down", Walk::Stopping, STOPPING),
        ("a job already being deleted", Walk::Deleting, DELETING),
    ];

    for (case, walk, status) in rows {
        let job_name = case.replace(' ', "-");
        // A second, deletable job rides in the same batch, so the row also shows that each
        // job of a batch is decided on its own.
        let bystander = given_stopped_job(&emu, REGION, &format!("bystander-{job_name}")).await;
        let arn = match walk {
            Walk::Created => given_job(&emu, REGION, &job_name).await,
            Walk::Stopping => {
                let arn = given_job(&emu, REGION, &job_name).await;
                let stopped = stop_in_region(&emu, REGION, &arn).await;
                assert_eq!(
                    stopped.status, 200,
                    "case {case:?}: the stop that seeds this row must be accepted, got {} {:?}",
                    stopped.status, stopped.body
                );
                arn
            }
            Walk::Deleting => {
                let arn = given_stopped_job(&emu, REGION, &job_name).await;
                let first = batch_delete(&emu, std::slice::from_ref(&arn)).await;
                assert_eq!(
                    first.status, 202,
                    "case {case:?}: the delete that seeds this row must be accepted, got {} {:?}",
                    first.status, first.body
                );
                arn
            }
        };

        let reply = batch_delete(&emu, &[arn.clone(), bystander.clone()]).await;

        assert_eq!(
            reply.status, 202,
            "case {case:?}: a job that cannot be deleted is reported per job, not refused, got \
             {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reported_errors(&reply),
            vec![(arn.clone(), "400".to_string())],
            "case {case:?}: the job in {status} is reported under errors by its ARN with the \
             HTTP status a refused transition answers, got {:?}",
            reply.body
        );
        // The per-job error names the status that is in the way and the statuses a deletion
        // does admit, so a caller is told what to wait for.
        let message = member(&reply.get("errors")[0], "message");
        assert_eq!(
            message,
            not_deletable_message(status),
            "case {case:?}: the per-job error names the status the job is in, got {message:?}"
        );
        for deletable in DELETABLE {
            assert!(
                message.contains(deletable),
                "case {case:?}: the per-job error names the {deletable} status a deletion \
                 admits, got {message:?}"
            );
        }
        assert!(
            !DELETABLE.contains(&status),
            "case {case:?}: {status} must not be a status a deletion admits, got {DELETABLE:?}"
        );

        // The job it reported is left exactly as it stood, and the OTHER job of the same
        // batch was deleted: one job that cannot be deleted leaves the rest alone.
        let unchanged = get_in_region(&emu, REGION, &arn).await;
        assert_eq!(
            unchanged.get("jobStatus"),
            json!(status),
            "case {case:?}: the job that could not be deleted stays in {status}, got {:?}",
            unchanged.body
        );
        assert_eq!(
            accepted(&reply),
            vec![(bystander.clone(), DELETING.to_string())],
            "case {case:?}: the deletable job of the same batch is accepted, got {:?}",
            reply.body
        );
        let deleted = get_in_region(&emu, REGION, &bystander).await;
        assert_eq!(
            deleted.get("jobStatus"),
            json!(DELETING),
            "case {case:?}: the deletable job of the same batch is {DELETING} from the delete \
             onwards, got {:?}",
            deleted.body
        );
    }
}

// ---------------------------------------------------------------------------------------
// 4. An identifier no stored job answers to is reported per job.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn an_identifier_no_stored_job_answers_to_is_reported_per_job() {
    let emu = emulator();

    let live = given_stopped_job(&emu, REGION, "deletable-job").await;
    let live_id = job_id_of(&live);

    // The rows a well-formed `AdvancedPromptOptimizationJobIdentifier` can name no stored job
    // through, each with the ARN it addresses: a bare id that was never minted (completed to
    // the ARN of the account and Region the request addresses), an ARN of this Region whose
    // id was never minted, the live id under another account, and the live id under another
    // partition.
    let unknown: Vec<(&str, String, String)> = vec![
        (
            "a bare id that was never minted",
            "bbbbbbbbbbbb".to_string(),
            format!(
                "arn:aws:bedrock:{REGION}:{ACCOUNT}:advanced-prompt-optimization-job/bbbbbbbbbbbb"
            ),
        ),
        {
            let arn = format!(
                "arn:aws:bedrock:{REGION}:{ACCOUNT}:advanced-prompt-optimization-job/cccccccccccc"
            );
            ("an ARN whose id was never minted", arn.clone(), arn)
        },
        {
            let arn = format!(
                "arn:aws:bedrock:{REGION}:999999999999:advanced-prompt-optimization-job/{live_id}"
            );
            ("the live id under another account", arn.clone(), arn)
        },
        {
            let arn = format!(
                "arn:aws-us-gov:bedrock:{REGION}:{ACCOUNT}:advanced-prompt-optimization-job/\
                 {live_id}"
            );
            ("the live id under another partition", arn.clone(), arn)
        },
    ];

    for (case, identifier, addressed) in &unknown {
        let reply = batch_delete(&emu, std::slice::from_ref(identifier)).await;
        assert_eq!(
            reply.status, 202,
            "case {case:?}: an identifier naming no job is reported per job, not refused, got \
             {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reported_errors(&reply),
            vec![(addressed.clone(), "404".to_string())],
            "case {case:?}: the per-job error names the ARN the identifier addresses and the \
             HTTP status a read of it answers, got {:?}",
            reply.body
        );
        assert_eq!(
            member(&reply.get("errors")[0], "message"),
            job_not_found_message(addressed),
            "case {case:?}: the per-job error names the job that is not there, got {:?}",
            reply.body
        );
        assert_eq!(
            accepted(&reply),
            Vec::new(),
            "case {case:?}: an identifier naming no job deletes nothing, got {:?}",
            reply.body
        );

        // And the same identifier is a 404 to a read, in that operation's own wording.
        let read = get_in_region(&emu, REGION, identifier).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: the failure this error reports is a 404 to a read too, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.get("message"),
            json!(read_not_found_message(identifier)),
            "case {case:?}: the read words it its own way, got {:?}",
            read.body
        );
    }

    // A batch mixing the unknown identifiers with the live job: the live job is accepted and
    // each unknown identifier is reported, so a per-job failure fails only its own job.
    let mut sent: Vec<String> = unknown
        .iter()
        .map(|(_, identifier, _)| identifier.clone())
        .collect();
    sent.push(live.clone());
    let mixed = batch_delete(&emu, &sent).await;
    assert_eq!(
        mixed.status, 202,
        "case a mixed batch: it is accepted, got {} {:?}",
        mixed.status, mixed.body
    );
    assert_eq!(
        accepted(&mixed),
        vec![(live.clone(), DELETING.to_string())],
        "case a mixed batch: the live job is accepted for deletion, got {:?}",
        mixed.body
    );
    assert_eq!(
        reported_errors(&mixed),
        unknown
            .iter()
            .map(|(_, _, addressed)| (addressed.clone(), "404".to_string()))
            .collect::<Vec<_>>(),
        "case a mixed batch: every identifier naming no job is reported under errors, got {:?}",
        mixed.body
    );
}

// ---------------------------------------------------------------------------------------
// 5. An ARN naming another Region names no job this endpoint serves.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn an_arn_of_another_region_is_refused_as_an_invalid_arn() {
    let emu = emulator();

    let live = given_stopped_job(&emu, REGION, "region-check-job").await;
    let live_id = job_id_of(&live);

    // The rows differ along the Region the ARN names and whether the batch also names a job
    // this endpoint does serve.
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "an ARN of another region",
            format!(
                "arn:aws:bedrock:eu-central-1:{ACCOUNT}:advanced-prompt-optimization-job/\
                 {live_id}"
            ),
            false,
        ),
        (
            "an ARN of a third region beside a deletable job",
            format!(
                "arn:aws:bedrock:ap-south-1:{ACCOUNT}:advanced-prompt-optimization-job/{live_id}"
            ),
            true,
        ),
    ];

    for (case, identifier, with_live) in rows {
        let mut sent = vec![identifier];
        if with_live {
            sent.push(live.clone());
        }
        let refused = batch_delete(&emu, &sent).await;

        assert_eq!(
            refused.status, 400,
            "case {case:?}: ValidationException is modelled @httpError(400), got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {case:?}: an ARN of another region names no job this endpoint serves, got \
             {:?} {:?}",
            refused.error,
            refused.body
        );
        assert_eq!(
            refused.get("message"),
            json!(ARN_INVALID),
            "case {case:?}: the refusal is the ARN sentence this service's reads answer, got \
             {:?}",
            refused.get("message")
        );
    }

    // Nothing was deleted: the job the second batch also named is still in the status it
    // held.
    let untouched = get_in_region(&emu, REGION, &live).await;
    assert_eq!(
        untouched.get("jobStatus"),
        json!(STOPPED),
        "a refused batch deletes none of the jobs it names, got {:?}",
        untouched.body
    );
}
