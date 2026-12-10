// SPDX-License-Identifier: CC0-1.0

//! The variables AWS BATCH ITSELF SETS in the container of a job it runs, read from inside
//! that container, end to end over the wire.
//!
//! RULE under test: a job's container is run with the reserved variables the service sets over
//! and above the `environment` its definition declares — `ContainerProperties$environment`
//! reserves the prefix ("environment variables cannot start with `AWS_BATCH`. This naming
//! convention is reserved for variables that Batch sets") — and each of them carries a fact of
//! THAT job as the account holds it: the id of the job the container is running
//! (`JobDetail$jobId`, and for a child of an array job that child's own id), the 1-based number
//! of the attempt that is running, the NAME of the job queue the job was submitted to
//! (`JobDetail$jobQueue`) and the NAME of the compute environment whose capacity placed it
//! (`ComputeEnvironmentOrder$computeEnvironment`). A variable the job has no fact for is not
//! set at all, which is why a job that is not an array child reads an empty array index.
//!
//! The rows differ along what the rule generalises over: whether the job is a plain one or a
//! CHILD of an array job (so the id and the index differ from the parent's and from each
//! other's), and WHICH queue and compute environment of the account it was submitted to — two
//! pairs with names of their own, so each value is read off the job's own records rather than
//! off the only fixture there is.
//!
//! What the ARRAY INDEX then decides is `array_child_index_drives_its_own_run.rs`'s rule, and
//! what the ATTEMPT NUMBER decides is `retry_attempt_number_drives_each_attempt.rs`'s; what
//! this suite adds is that the other reserved variables reach the container at all, and carry
//! the job's own queue, environment and id.
//!
//! Sources: `smithy_query(query="shape",shape="ContainerProperties")` for the reserved prefix,
//! `smithy_query(query="shape",shape="JobDetail")` for `jobId`/`jobQueue`, and
//! `smithy_query(query="shape",shape="ComputeEnvironmentOrder")` for the environment a queue
//! places on.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::array_jobs_and_placement::managed_compute_environment;
use crate::job_lifecycle::{job_definition, job_queue, until_status, Batch};

/// The terminal `JobStatus` every row's work reaches, spelled out rather than imported so a
/// wrong constant in the implementation cannot make this suite pass.
const SUCCEEDED: &str = "SUCCEEDED";

/// The reserved variables the container reads, spelled out here for the same reason. Source:
/// the AWS Batch User Guide's reserved variables, under `ContainerProperties$environment`.
const JOB_ID_VARIABLE: &str = "AWS_BATCH_JOB_ID";
const JOB_ATTEMPT_VARIABLE: &str = "AWS_BATCH_JOB_ATTEMPT";
const JQ_NAME_VARIABLE: &str = "AWS_BATCH_JQ_NAME";
const CE_NAME_VARIABLE: &str = "AWS_BATCH_CE_NAME";
const JOB_ARRAY_INDEX_VARIABLE: &str = "AWS_BATCH_JOB_ARRAY_INDEX";

/// The log group the containers' `awslogs` configuration delivers to, and the stream prefix it
/// names.
const LOG_GROUP: &str = "/emulator/batch/reserved-variables";
const STREAM_PREFIX: &str = "reserved";

/// The two queue and compute-environment pairs the rows submit to: a value a container reads
/// has to be its own job's, so there is more than one of each to confuse it with.
const FIRST_ENVIRONMENT: &str = "ce-reserved-variables-one";
const FIRST_QUEUE: &str = "q-reserved-variables-one";
const SECOND_ENVIRONMENT: &str = "ce-reserved-variables-two";
const SECOND_QUEUE: &str = "q-reserved-variables-two";

/// How many times a poll looks before it gives up. Each clock-owed move falls due
/// `state::JOB_PHASE_MILLIS` after the one before it and a job makes a handful of them, so this
/// is many spans of headroom on a loaded host; only the loop's CONDITION ends it.
const POLLS: usize = 480;

/// How long one look waits before the next, well under one clock-owed span.
fn poll_interval() -> Duration {
    let span = u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500);
    Duration::from_millis((span / 10).max(5))
}

/// How many lines the program above prints, which is what a read of its stream waits for.
const VARIABLES: &[&str] = &[
    JOB_ID_VARIABLE,
    JOB_ATTEMPT_VARIABLE,
    JQ_NAME_VARIABLE,
    CE_NAME_VARIABLE,
    JOB_ARRAY_INDEX_VARIABLE,
];

/// The program every container runs: one `<name>=<value>` line per reserved variable, which is
/// how a program inside the container observes what the service set for it. A variable the
/// service did not set reads empty, so its line carries the name and nothing after the `=`.
fn program() -> String {
    VARIABLES
        .iter()
        .map(|variable| format!("echo {variable}=${variable}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// `containerProperties` running [`program`] under `sh -c`, delivering its output to
/// [`LOG_GROUP`] through the `awslogs` driver.
fn container() -> Value {
    json!({
        "image": "busybox",
        "command": ["sh", "-c", program()],
        "resourceRequirements": [
            {"type": "VCPU", "value": "1"},
            {"type": "MEMORY", "value": "512"},
        ],
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {
                "awslogs-group": LOG_GROUP,
                "awslogs-stream-prefix": STREAM_PREFIX,
            },
        },
    })
}

/// The messages CloudWatch Logs holds in `stream`, oldest first — and none at all for a stream
/// it does not hold yet.
async fn delivered(batch: &Batch, stream: &str) -> Vec<String> {
    let (status, body) = batch
        .logs(
            "GetLogEvents",
            json!({
                "logGroupName": LOG_GROUP,
                "logStreamName": stream,
                "startFromHead": true,
            }),
        )
        .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Poll until `stream` holds one line per variable the program printed, and answer them as a
/// `name -> value` table.
async fn variables_read_in(batch: &Batch, case: &str, stream: &str) -> BTreeMap<String, String> {
    let wanted = VARIABLES.len();
    for _ in 0..POLLS {
        let held = delivered(batch, stream).await;
        if held.len() >= wanted {
            return held
                .iter()
                .filter_map(|line| line.split_once('='))
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect();
        }
        tokio::time::sleep(poll_interval()).await;
    }
    panic!(
        "case {case}: expected {stream} to hold the {wanted} lines its container printed, got \
         {:?}",
        delivered(batch, stream).await
    );
}

/// One container the rule is asserted over: which job ran it, and what it must have read.
struct Expected {
    case: String,
    job_id: String,
    queue_name: &'static str,
    environment_name: &'static str,
    /// What `AWS_BATCH_JOB_ARRAY_INDEX` must carry — the child's own index, or nothing at all
    /// for a job that is not an array child.
    array_index: String,
}

/// Assert what the container of `expected.job_id` read, once that job has succeeded.
async fn assert_container_read(batch: &Batch, expected: &Expected) {
    let case = expected.case.as_str();
    let detail = until_status(batch, case, &expected.job_id, SUCCEEDED).await;
    let stream = detail["container"]["logStreamName"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case}: expected the container to name its log stream, got {detail}")
        })
        .to_string();
    let read = variables_read_in(batch, case, &stream).await;
    let value = |name: &str| read.get(name).cloned().unwrap_or_default();

    // The job the container is running is the job the API reports it as, which for an array
    // child is the CHILD's id and not the parent's.
    assert_eq!(
        value(JOB_ID_VARIABLE),
        expected.job_id,
        "case {case}: expected {JOB_ID_VARIABLE} to be the job's own id, got {read:?}"
    );
    assert_eq!(
        value(JOB_ATTEMPT_VARIABLE),
        "1",
        "case {case}: expected the first attempt to read 1, got {read:?}"
    );
    assert_eq!(
        value(JQ_NAME_VARIABLE),
        expected.queue_name,
        "case {case}: expected {JQ_NAME_VARIABLE} to name the queue the job was submitted to, \
         got {read:?}"
    );
    assert_eq!(
        value(CE_NAME_VARIABLE),
        expected.environment_name,
        "case {case}: expected {CE_NAME_VARIABLE} to name the compute environment that placed \
         the job, got {read:?}"
    );
    assert_eq!(
        value(JOB_ARRAY_INDEX_VARIABLE),
        expected.array_index,
        "case {case}: expected {JOB_ARRAY_INDEX_VARIABLE} to carry {:?}, got {read:?}",
        expected.array_index
    );
}

/// Submit one job and answer the id AWS Batch minted for it.
async fn submit(
    batch: &Batch,
    name: &str,
    queue: &str,
    definition: &str,
    array: Option<i32>,
) -> String {
    let mut request = json!({
        "jobName": name,
        "jobQueue": queue,
        "jobDefinition": definition,
    });
    if let Some(size) = array {
        request["arrayProperties"] = json!({"size": size});
    }
    let answered = batch.ok("/v1/submitjob", request).await;
    answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: expected a minted jobId, got {answered}"))
        .to_string()
}

/// The children of the array job `parent_id` as AWS BATCH itself reports them: the id it
/// minted for each one, keyed by the index it reports for that child
/// (`ArrayPropertiesDetail$index`), so nothing below derives a child's id itself.
///
/// A parent's children are spawned on the clock, so the listing is looked at again until it
/// reports `wanted` of them; only that CONDITION ends the loop.
async fn children_of(
    batch: &Batch,
    case: &str,
    parent_id: &str,
    wanted: usize,
) -> BTreeMap<i64, String> {
    let mut listed = Value::Null;
    for _ in 0..POLLS {
        listed = batch
            .ok("/v1/listjobs", json!({"arrayJobId": parent_id}))
            .await;
        let children: BTreeMap<i64, String> = listed["jobSummaryList"]
            .as_array()
            .map(|summaries| {
                summaries
                    .iter()
                    .filter_map(|summary| {
                        let index = summary["arrayProperties"]["index"].as_i64()?;
                        let id = summary["jobId"].as_str()?.to_string();
                        Some((index, id))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if children.len() >= wanted {
            return children;
        }
        tokio::time::sleep(poll_interval()).await;
    }
    panic!(
        "case {case}: expected AWS Batch to report {wanted} children of {parent_id}, got {listed}"
    );
}

/// RULE: the reserved variables a job's container is run with carry that job's own id, attempt,
/// queue and compute environment — and the array index only where the job has one.
#[tokio::test]
async fn a_jobs_container_reads_the_variables_batch_set_for_that_job() {
    let batch = Batch::new();
    let (status, body) = batch
        .logs("CreateLogGroup", json!({"logGroupName": LOG_GROUP}))
        .await;
    assert_eq!(
        status, 200,
        "setup: CreateLogGroup {LOG_GROUP:?} answered {status} {body}"
    );
    let first_environment =
        managed_compute_environment(&batch, FIRST_ENVIRONMENT, state::STATE_ENABLED).await;
    let first_queue = job_queue(&batch, FIRST_QUEUE, &first_environment).await;
    let second_environment =
        managed_compute_environment(&batch, SECOND_ENVIRONMENT, state::STATE_ENABLED).await;
    let second_queue = job_queue(&batch, SECOND_QUEUE, &second_environment).await;
    let (definition, _) = job_definition(&batch, "jd-reserved-variables", container()).await;

    let mut expected: Vec<Expected> = Vec::new();

    // A plain job on each pair: the queue and the environment a container reads are the ones
    // ITS job was submitted to and placed on, not the account's only ones.
    for (ordinal, (queue_arn, queue_name, environment_name)) in [
        (&first_queue, FIRST_QUEUE, FIRST_ENVIRONMENT),
        (&second_queue, SECOND_QUEUE, SECOND_ENVIRONMENT),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("plain-{ordinal}");
        let job_id = submit(&batch, &name, queue_arn, &definition, None).await;
        expected.push(Expected {
            case: format!("a plain job on {queue_name}"),
            job_id,
            queue_name,
            environment_name,
            array_index: String::new(),
        });
    }

    // ...and the children of an array job, each of which reads its OWN id and index while
    // sharing its parent's queue and environment.
    const CHILDREN: i32 = 2;
    let parent_id = submit(&batch, "shards", &first_queue, &definition, Some(CHILDREN)).await;
    let children = children_of(
        &batch,
        "the children of an array job",
        &parent_id,
        usize::try_from(CHILDREN).unwrap_or(0),
    )
    .await;
    for index in 0..CHILDREN {
        let job_id = children
            .get(&i64::from(index))
            .cloned()
            .unwrap_or_else(|| {
                panic!("expected AWS Batch to report a child at index {index}, got {children:?}")
            });
        expected.push(Expected {
            case: format!("the child {index} of an array job"),
            job_id,
            queue_name: FIRST_QUEUE,
            environment_name: FIRST_ENVIRONMENT,
            array_index: index.to_string(),
        });
    }

    for one in &expected {
        assert_container_read(&batch, one).await;
    }

    // Every container read an id of its own, which is what makes the id the JOB's rather than
    // the submission's.
    let mut ids: Vec<&str> = expected.iter().map(|one| one.job_id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(
        ids.len(),
        expected.len(),
        "the rows must cover distinct jobs, got {ids:?}"
    );
}
