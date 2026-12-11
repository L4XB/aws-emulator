// SPDX-License-Identifier: CC0-1.0

//! `DescribeJobs` under OVERLAPPING readers, over the wire.
//!
//! The sibling suites poll a job's progress one call at a time, which cannot observe what a
//! client's own thread pool — or two clients watching one job — does: several describes of the
//! same jobs in flight at once, from the submit through to the terminal status. Every round of a
//! row below issues its reads as spawned tasks on a multi-thread runtime against ONE shared
//! emulator, so the calls genuinely overlap rather than interleaving at a single task's await
//! points, and asserts what the overlap must leave behind.
//!
//! RULE: `DescribeJobs` REPORTS, so every overlapping describe is ANSWERED — with the modelled
//! 200 and one `JobDetail` per KNOWN id it names, whatever order those ids arrive in, an id
//! repeated collapsing to the one job it names and an id nothing stored omitted rather than
//! failing the call — and no read changes what another reader sees: the status every answer
//! carries is the job's own forward-only progress on the clock, and a job that has reached a
//! terminal status is reported identically by every reader, read after read.
//!
//! The rows differ along what the rule generalises over: HOW MANY readers overlap (the baseline
//! of one, the smallest overlap there is, an odd count, and ten), WHICH ids one reader's request
//! names (every job of the row, the same ids reversed, one of them repeated, and one id nothing
//! stored named beside them — rotated per row, so the row of ONE reader reads a spelling of its
//! own rather than always the first) and WHERE in a job's life the reads fall (every round from
//! the submit to the terminal status, and the rounds after it).
//!
//! Sources: `smithy_query(query="operation",operation="DescribeJobs")` for the route and the
//! modelled 200; `smithy_query(query="shape",shape="JobStatus")` for the statuses and the order
//! AWS Batch moves a job through them; `smithy_query(query="shape",shape="JobDetail")` for the
//! members an answer carries.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::array_jobs_and_placement::managed_compute_environment;
use crate::job_lifecycle::{
    container_properties, job_definition, job_queue, poll_interval, status_rank, Batch,
};

/// `DescribeJobs`' route and the status it answers at
/// (`smithy_query(query="operation",operation="DescribeJobs")`: POST /v1/describejobs, 200).
const DESCRIBE_JOBS: &str = "/v1/describejobs";
const OK: u16 = 200;

/// `SubmitJob`'s route.
const SUBMIT_JOB: &str = "/v1/submitjob";

/// How many readers overlap, per row: the baseline of one, the smallest overlap there is, an
/// odd count and a larger one.
const READER_COUNTS: [usize; 4] = [1, 2, 5, 10];

/// How many jobs one row submits, so a reader's request names SEVERAL ids rather than one.
const JOBS_PER_ROW: usize = 2;

/// How many rounds are read after a row's jobs are terminal: a terminal job cannot move again,
/// so these rounds must report what the first terminal round did — more than one of them,
/// because a reading that changed the record would show up on the round after it.
const ROUNDS_AFTER_TERMINAL: usize = 2;

/// An id no submit of this suite minted: "an id nothing stored is omitted silently", so a
/// reader naming it is answered about the jobs that DO exist.
const UNKNOWN_JOB_ID: &str = "00000000-0000-0000-0000-000000000000";

/// The members of a described job that the SUBMIT decided and nothing afterwards may change
/// (`smithy_query(query="shape",shape="JobDetail")`), so every overlapping reader must report
/// the same values for them whatever status the job has reached.
const IDENTITY_MEMBERS: &[&str] = &[
    "jobId",
    "jobArn",
    "jobName",
    "createdAt",
    "jobDefinition",
    "jobQueue",
];

/// How long one row's jobs are given to reach a terminal status, polled for the CONDITION
/// rather than waited out: many times the spans this service owes them, so a loaded host
/// delays a row instead of breaking it.
const SETTLES_WITHIN: Duration = Duration::from_secs(60);

/// One reader's answer: its index, the HTTP status and the decoded body.
type Answer = (usize, u16, Value);

/// Stand one row's emulator up — a queue over a `MANAGED`, `ENABLED` compute environment, so
/// the scheduler has capacity to place on — and submit [`JOBS_PER_ROW`] jobs into it; answers
/// the ids in submit order.
async fn submitted_jobs(batch: &Batch, label: &str) -> Vec<String> {
    let environment = managed_compute_environment(batch, &format!("ce-{label}"), state::STATE_ENABLED)
        .await;
    let queue_arn = job_queue(batch, &format!("q-{label}"), &environment).await;
    let (definition, _) =
        job_definition(batch, &format!("jd-{label}"), container_properties()).await;
    let mut ids = Vec::with_capacity(JOBS_PER_ROW);
    for index in 0..JOBS_PER_ROW {
        let answered = batch
            .ok(
                SUBMIT_JOB,
                json!({
                    "jobName": format!("job-{label}-{index}"),
                    "jobQueue": &queue_arn,
                    "jobDefinition": &definition,
                }),
            )
            .await;
        ids.push(
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {label}: expected a jobId, got {answered}"))
                .to_string(),
        );
    }
    ids
}

/// The ids reader `index` of the row whose variants START at `offset` names, out of the row's
/// jobs `ids`: every one of them, the same ones reversed, one of them repeated, or one id
/// nothing stored named beside them. Every variant names every KNOWN job, so one answer is
/// expected of all of them, and the offset is what makes a row of ONE reader read a variant of
/// its own rather than always the first.
fn named_ids(index: usize, offset: usize, ids: &[String]) -> Vec<String> {
    let mut named: Vec<String> = ids.to_vec();
    match (index + offset) % 4 {
        1 => named.reverse(),
        2 => named.extend(ids.first().cloned()),
        3 => named.push(UNKNOWN_JOB_ID.to_string()),
        _ => {}
    }
    named
}

/// Describe the row's jobs from `readers` callers AT ONCE, and answer one [`Answer`] per
/// reader, ordered by reader index.
async fn overlapping_round(
    batch: &Arc<Batch>,
    readers: usize,
    offset: usize,
    ids: &[String],
) -> Vec<Answer> {
    let mut reads = tokio::task::JoinSet::new();
    for index in 0..readers {
        let batch = Arc::clone(batch);
        let named = named_ids(index, offset, ids);
        reads.spawn(async move {
            let (status, decoded) = batch.call(DESCRIBE_JOBS, json!({"jobs": named})).await;
            (index, status, decoded)
        });
    }
    let mut answers: Vec<Answer> = Vec::with_capacity(readers);
    while let Some(joined) = reads.join_next().await {
        answers.push(joined.expect("a reader task must not panic"));
    }
    answers.sort_by_key(|(index, _, _)| *index);
    answers
}

/// The one `JobDetail` this answer carries for each known id, with the modelled 200 and the
/// per-id rules checked: a repeated id is ONE job, an unknown id is omitted, and nothing is
/// reported that the reader named no known job of.
fn details_by_id(case: &str, answer: &Answer, ids: &[String]) -> BTreeMap<String, Value> {
    let (index, status, body) = answer;
    assert_eq!(
        *status, OK,
        "case {case}: reader {index} must be answered with the modelled {OK}, got {status} \
         {body}"
    );
    let reported = body["jobs"].as_array().cloned().unwrap_or_else(|| {
        panic!("case {case}: reader {index} answered no jobs list, got {body}")
    });
    let mut details: BTreeMap<String, Value> = BTreeMap::new();
    for detail in reported {
        let id = detail["jobId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case}: reader {index} answered a detail with no jobId: {detail}")
            })
            .to_string();
        assert!(
            ids.contains(&id),
            "case {case}: reader {index} answered a detail for {id:?}, which is none of the \
             jobs it named: {detail}"
        );
        let first = details.insert(id.clone(), detail);
        assert!(
            first.is_none(),
            "case {case}: reader {index} answered {id:?} twice — an id repeated in the request \
             names the one job, got {body}"
        );
    }
    assert_eq!(
        details.len(),
        ids.len(),
        "case {case}: reader {index} must be answered one detail per known id ({} of them), got \
         {body}",
        ids.len()
    );
    details
}

/// The members of `detail` the submit decided ([`IDENTITY_MEMBERS`]), as one document to
/// compare between readers.
fn identity_of(detail: &Value) -> Value {
    let members: serde_json::Map<String, Value> = IDENTITY_MEMBERS
        .iter()
        .map(|member| ((*member).to_string(), detail[*member].clone()))
        .collect();
    Value::Object(members)
}

/// The status `detail` reports.
fn status_of(case: &str, detail: &Value) -> String {
    detail["status"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a described job reports a status, got {detail}"))
        .to_string()
}

/// RULE: every overlapping describe is answered, each answer carries one detail per known id
/// with the identity the submit decided, the statuses only move forward, and a terminal job is
/// reported identically by every reader round after round.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overlapping_describes_are_all_answered_and_never_disagree() {
    for (row, readers) in READER_COUNTS.into_iter().enumerate() {
        let case = format!("{readers} overlapping readers");
        let label = format!("overlap-{readers}");
        let batch = Arc::new(Batch::new());
        let ids = submitted_jobs(&batch, &label).await;

        // What the submit decided, taken from the first answer that reported each job, and the
        // furthest status any round has seen it at.
        let mut identity: BTreeMap<String, Value> = BTreeMap::new();
        // Per job: the furthest status any round that has FINISHED saw it at, and its rank.
        let mut furthest: BTreeMap<String, (u8, String)> = BTreeMap::new();
        let deadline = Instant::now() + SETTLES_WITHIN;
        let settled = loop {
            let answers = overlapping_round(&batch, readers, row, &ids).await;

            // The furthest status THIS round saw per job, so the forward-only check compares a
            // reader against the rounds that finished before its own began — two readers of one
            // round overlap, so either may be the one that saw the next move first.
            let mut this_round: BTreeMap<String, (u8, String)> = BTreeMap::new();
            let mut all_terminal = true;
            for answer in &answers {
                for (id, detail) in details_by_id(&case, answer, &ids) {
                    let members = identity_of(&detail);
                    match identity.get(&id) {
                        None => {
                            identity.insert(id.clone(), members);
                        }
                        Some(decided) => assert_eq!(
                            &members, decided,
                            "case {case}: reader {} must report the members the submit decided \
                             for {id:?} ({decided}), got {members}",
                            answer.0
                        ),
                    }
                    let status = status_of(&case, &detail);
                    let rank = status_rank(&status);
                    if let Some((before, seen_as)) = furthest.get(&id) {
                        assert!(
                            rank >= *before,
                            "case {case}: a job's status only moves FORWARD, so reader {} must \
                             not report {id:?} at {status:?} after a round that finished \
                             before this one began saw it at {seen_as:?}, got {detail}",
                            answer.0
                        );
                    }
                    let seen = this_round
                        .entry(id)
                        .or_insert_with(|| (rank, status.clone()));
                    if rank >= seen.0 {
                        *seen = (rank, status.clone());
                    }
                    all_terminal &= state::is_terminal_status(&status);
                }
            }
            furthest = this_round;
            if all_terminal {
                break answers;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: every job of the row must reach a terminal status inside \
                 {SETTLES_WITHIN:?}, last {answers:?}"
            );
            tokio::time::sleep(poll_interval()).await;
        };

        // The settled document, as the first terminal round reported it: a job whose container
        // RAN reports the run, and the status that run exited with.
        let terminal = details_by_id(&case, &settled[0], &ids);
        for (id, detail) in &terminal {
            assert_eq!(
                status_of(&case, detail),
                state::JOB_SUCCEEDED,
                "case {case}: the container of {id:?} exits zero, so the job settles \
                 {}, got {detail}",
                state::JOB_SUCCEEDED
            );
            assert_eq!(
                detail["container"]["exitCode"].as_i64(),
                Some(0),
                "case {case}: {id:?} reports the status its container exited with, got {detail}"
            );
            assert!(
                detail["attempts"]
                    .as_array()
                    .is_some_and(|attempts| !attempts.is_empty()),
                "case {case}: a job that was placed reports the attempt of that placement, got \
                 {detail}"
            );
            for member in ["startedAt", "stoppedAt"] {
                assert!(
                    detail[member].as_i64().is_some(),
                    "case {case}: a job whose container ran reports {member}, got {detail}"
                );
            }
        }

        // READS CHANGE NOTHING: a terminal job cannot move again, so the rounds after it report
        // the same document to every reader.
        for round in 0..ROUNDS_AFTER_TERMINAL {
            for answer in &overlapping_round(&batch, readers, row + round, &ids).await {
                for (id, detail) in details_by_id(&case, answer, &ids) {
                    assert_eq!(
                        Some(&detail),
                        terminal.get(&id),
                        "case {case}: round {round} after the terminal status must report \
                         {id:?} exactly as the terminal round did, reader {} got {detail}",
                        answer.0
                    );
                }
            }
        }
    }
}
