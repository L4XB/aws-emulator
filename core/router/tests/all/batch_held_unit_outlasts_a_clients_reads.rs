// SPDX-License-Identifier: CC0-1.0

//! A consumable resource's unit is held across the READS a client judges the hold by, driven end
//! to end across the services that own the facts: Batch, Amazon ECS, Amazon VPC and CloudWatch
//! Logs on one engine.
//!
//! The RULE under test: **a job holds the `quantity` its
//! `consumableResourceProperties.consumableResourceList` claims for as long as its container's
//! program declares work to do — the seconds a program names are seconds its container is still
//! there, compressed under this emulator's own ceiling but never into less than the window a
//! client judges a hold over — so `DescribeConsumableResource` reports that quantity in use
//! ("the amount of the consumable resource that is currently in use") with that much less
//! available across SEVERAL of that client's reads, and every other claimant of it is reported
//! where a job waits to be placed for all of them.** A hold that ran out inside that window
//! would report an idle resource and two admitted claimants to a client that was still watching
//! one of them hold the single unit.
//!
//! Sources: `smithy_query(query="operation",operation="DescribeConsumableResource")` for the
//! quantity triple; `smithy_query(query="shape",shape="ConsumableResourceRequirement")` for
//! `consumableResource`/`quantity`; `smithy_query(query="shape",shape="JobStatus")` for the
//! ladder a job walks and the status it waits to be placed in. POSIX states what a program's
//! `sleep` means for the program ("suspend execution for at least the integral number of seconds
//! specified by the `time` operand"), which is the work it declares; the span this emulator
//! spends on one such wait is the Amazon ECS crate's own reading of it (`state::wait_ceiling`),
//! because the container of a Batch job placed on Fargate capacity is a container of that
//! service's task.
//!
//! Only the assembled services can pin this: each claimant's container RUNS AS an Amazon ECS
//! task of the compute environment's cluster, in the subnets Amazon VPC holds, so how long the
//! job is live past its queue — and therefore how long the quantity it claimed is in use — is
//! decided by that task's own run.
//!
//! The rows differ along what the rule generalises over: HOW MANY seconds the program declares
//! and HOW the wait is spelled (the container's whole program, and a wait the program reaches
//! after a step of its own), so neither row's verdict comes from one recorded command.
//!
//! Nothing here is asserted on the wall clock: the sampling loop looks again for the CONDITION
//! that every claimant has settled, what each row judges is the NUMBER of its own reads that
//! found the unit held, and the interval it judges beside them is the one the job itself REPORTS
//! (`stoppedAt` less `startedAt`).

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::wait_ceiling;

// The wire plumbing an assembled-emulator Batch suite needs is this test tree's, declared once
// beside the suite that first needed it: the router mounting Batch, Amazon ECS, Amazon EC2 and
// CloudWatch Logs over one engine, the signed Batch call, the network built through Amazon EC2's
// own API, and the public gallery image those tasks run.
use crate::batch_job_dependency_gate::{
    batch, network_of, router, IMAGE, PENDING, POLL_INTERVAL, SUCCEEDED,
};

/// The account this emulator mints its ARNs under, which the execution role is named in.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The `CEStatus`/`JQStatus` a compute environment and a job queue come to rest in.
const VALID: &str = "VALID";

/// The `JobStatus` members this suite judges by beside the two it imports, spelled out rather
/// than imported from the service crate so a wrong constant in the implementation cannot make
/// the suite pass. Source: `smithy_query(query="shape",shape="JobStatus")`.
const SUBMITTED: &str = "SUBMITTED";
const RUNNABLE: &str = "RUNNABLE";
const STARTING: &str = "STARTING";
const RUNNING: &str = "RUNNING";

/// The statuses of a job that is LIVE PAST ITS QUEUE: admitted onto capacity and not finished
/// with it, so holding whatever quantity it claimed.
const LIVE_PAST_THE_QUEUE: [&str; 2] = [STARTING, RUNNING];

/// The statuses of a job that is still BEFORE the queue's gate: accepted, and waiting to be
/// placed, so holding nothing.
const BEFORE_THE_QUEUE: [&str; 3] = [SUBMITTED, PENDING, RUNNABLE];

/// How many reads a client takes of a hold before it judges it, and how long it waits between
/// them.
///
/// This is the CLIENT's cadence, not this emulator's: a client that models a scarce resource as
/// a consumable resource reads the quantity in use again every second or so and decides from
/// several of those reads, because one read cannot tell a hold from a coincidence. Their product
/// is the window the rule above is about.
const CLIENT_READS: usize = 6;
const CLIENT_READ_GAP: Duration = Duration::from_secs(1);

/// How long every claimant of a row is given to settle, polled for the CONDITION rather than
/// waited out: far above the runs the rows declare and the spans Batch, Amazon ECS and Amazon
/// VPC owe a placed job's task, so a loaded machine delays a row instead of breaking it.
const DEADLINE: Duration = Duration::from_secs(300);

/// One row: the program each claimant's container runs, and how much work it declares.
struct Row {
    case: &'static str,
    /// The `command` each claimant's container runs.
    command: &'static [&'static str],
    /// The seconds that program's own waits add up to — read off the row's program text, which
    /// is the only place the figure comes from.
    declares_seconds: u64,
}

/// The rows: one unit, two claimants of it each time, differing in the seconds the program
/// declares and the shape it declares them in.
const ROWS: [Row; 2] = [
    Row {
        // The wait is the container's WHOLE program.
        case: "a wait of thirty seconds that is the whole program",
        command: &["sh", "-c", "sleep 30"],
        declares_seconds: 30,
    },
    Row {
        // A wait the program reaches after a step of its own, and more of them.
        case: "a wait of forty-two seconds after a step of its own",
        command: &["sh", "-c", "echo holding; sleep 42"],
        declares_seconds: 42,
    },
];

/// How much of this emulator's wall clock one claimant of `row` is live for at least: the span
/// the service that runs its container spends on the wait that container's program declares.
fn holds_for(row: &Row) -> Duration {
    wait_ceiling(Duration::from_secs(row.declares_seconds))
}

/// What one row left in the store.
struct Built {
    resource: String,
    queue: String,
    definition: String,
}

/// Create the row's consumable resource of ONE unit, its Fargate job definition claiming that
/// unit, its compute environment and the queue in front of it, and observe both come to rest in
/// `VALID`.
async fn fixture(
    router: &MultiServiceRouter,
    row: &Row,
    index: usize,
    network: &(String, String),
) -> Built {
    let resource = format!("batch-held-unit-{index}");
    batch(
        router,
        row.case,
        "/v1/createconsumableresource",
        &json!({
            "consumableResourceName": &resource,
            "resourceType": "REPLENISHABLE",
            "totalQuantity": 1,
        }),
    )
    .await;
    let definition = format!("batch-held-unit-definition-{index}");
    batch(
        router,
        row.case,
        "/v1/registerjobdefinition",
        &json!({
            "jobDefinitionName": &definition,
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": {
                "image": IMAGE,
                "command": row.command,
                "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/batchExecutionRole"),
                "resourceRequirements": [
                    {"type": "VCPU", "value": "0.25"},
                    {"type": "MEMORY", "value": "512"},
                ],
                "networkConfiguration": {"assignPublicIp": "ENABLED"},
            },
            "consumableResourceProperties": {
                "consumableResourceList": [
                    {"consumableResource": &resource, "quantity": 1},
                ],
            },
        }),
    )
    .await;
    let environment = format!("batch-held-unit-ce-{index}");
    let queue = format!("batch-held-unit-queue-{index}");
    batch(
        router,
        row.case,
        "/v1/createcomputeenvironment",
        &json!({
            "computeEnvironmentName": &environment,
            "type": "MANAGED",
            "computeResources": {
                "type": "FARGATE",
                // Far above the claimants' combined vCPU, so the consumable resource's single
                // unit is the only bound in play.
                "maxvCpus": 16,
                "subnets": [&network.0],
                "securityGroupIds": [&network.1],
            },
        }),
    )
    .await;
    batch(
        router,
        row.case,
        "/v1/createjobqueue",
        &json!({
            "jobQueueName": &queue,
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
        }),
    )
    .await;
    until_valid(
        router,
        row.case,
        "/v1/describecomputeenvironments",
        &json!({"computeEnvironments": [&environment]}),
        "computeEnvironments",
    )
    .await;
    until_valid(
        router,
        row.case,
        "/v1/describejobqueues",
        &json!({"jobQueues": [&queue]}),
        "jobQueues",
    )
    .await;
    Built {
        resource,
        queue,
        definition,
    }
}

/// Look again until the one resource `request` describes reports `VALID`.
async fn until_valid(
    router: &MultiServiceRouter,
    case: &str,
    uri: &str,
    request: &Value,
    member: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(router, case, uri, request).await;
        if body[member][0]["status"].as_str() == Some(VALID) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {uri} never reported {VALID}, last {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `DescribeConsumableResource` for `name`.
async fn describe_resource(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    batch(
        router,
        case,
        "/v1/describeconsumableresource",
        &json!({"consumableResource": name}),
    )
    .await
}

/// The `JobDetail`s `DescribeJobs` reports for `ids`, in the order asked for.
async fn describe_jobs(router: &MultiServiceRouter, case: &str, ids: &[String]) -> Vec<Value> {
    let body = batch(router, case, "/v1/describejobs", &json!({"jobs": ids})).await;
    let jobs = body["jobs"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        jobs.len(),
        ids.len(),
        "case {case:?}: expected one described job per id, got {body}"
    );
    jobs
}

/// Submit one job through `definition` on `queue` and answer its id.
async fn submit(
    router: &MultiServiceRouter,
    case: &str,
    queue: &str,
    definition: &str,
    name: &str,
) -> String {
    let answered = batch(
        router,
        case,
        "/v1/submitjob",
        &json!({"jobName": name, "jobQueue": queue, "jobDefinition": definition}),
    )
    .await;
    answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a jobId, got {answered}"))
        .to_string()
}

/// One row being watched: what it left in the store and what this client's reads have shown.
struct Watched<'row> {
    row: &'row Row,
    built: Built,
    /// The claimants, in the order they were submitted.
    ids: Vec<String>,
    /// How many of this client's reads found the single unit held by exactly one live claimant
    /// while the other was still waiting to be placed.
    reads_that_found_the_hold: usize,
    /// The `JobDetail`s of the read that found every claimant terminal.
    finals: Option<Vec<Value>>,
}

/// RULE: the single unit of a consumable resource stays held — in use, none available, and the
/// other claimant waiting to be placed — across several reads of a client sampling at its own
/// cadence, because the holder is running the work its container's program declares; every
/// claimant is then admitted in turn and the unit comes back.
#[tokio::test]
async fn a_held_unit_stays_held_across_the_reads_a_client_judges_it_by() {
    // The rule the end-to-end rows depend on, stated first as what it is: a pure reading of the
    // seconds a program declares. One wait in the band a batch workload is written in is spent
    // over a window WIDER than the one a client judges a hold over, while a wait shorter than
    // that window costs exactly what it names — the reading is a ceiling, never a stretch.
    let window = CLIENT_READ_GAP * u32::try_from(CLIENT_READS).unwrap_or(u32::MAX);
    for seconds in [20_u64, 30, 40, 42, 45, 60, 90, 300, 3_600] {
        let stated = Duration::from_secs(seconds);
        let spends = wait_ceiling(stated);
        assert!(
            spends > window,
            "case a declared wait of {seconds}s: a hold must outlast the {window:?} a client \
             judges it over, got {spends:?}"
        );
        assert!(
            spends <= stated,
            "case a declared wait of {seconds}s: a wait may never spend more than it names, got \
             {spends:?}"
        );
    }
    for seconds in [0_u64, 1, 2, 5] {
        let stated = Duration::from_secs(seconds);
        assert_eq!(
            wait_ceiling(stated),
            stated,
            "case a declared wait of {seconds}s: a wait under the window costs what it names"
        );
    }

    let router = router();
    let network = network_of(&router).await;

    // Both rows are built and SUBMITTED up front, so they contend beside one another in the one
    // emulator and this client watches them together. Each row has its own resource, queue and
    // compute environment, so no row is a claimant on another's unit.
    let mut rows: Vec<Watched> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let built = fixture(&router, row, index, &network).await;
        let before = describe_resource(&router, case, &built.resource).await;
        assert_eq!(
            (
                before["totalQuantity"].as_i64(),
                before["inUseQuantity"].as_i64(),
                before["availableQuantity"].as_i64(),
            ),
            (Some(1), Some(0), Some(1)),
            "case {case:?}: a resource nothing claims holds its whole total, got {before}"
        );
        let mut ids = Vec::new();
        for claimant in 0..2 {
            ids.push(
                submit(
                    &router,
                    case,
                    &built.queue,
                    &built.definition,
                    &format!("batch-held-unit-job-{index}-{claimant}"),
                )
                .await,
            );
        }
        rows.push(Watched {
            row,
            built,
            ids,
            reads_that_found_the_hold: 0,
            finals: None,
        });
    }

    // The CLIENT's reads: each pass reads both claimants and the resource beside them, at this
    // client's own cadence, and counts the passes that found the unit held by one live claimant
    // while the other waited. The loop ends on the condition that every claimant has settled.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut all_settled = true;
        for watched in &mut rows {
            if watched.finals.is_some() {
                continue;
            }
            let case = watched.row.case;
            let details = describe_jobs(&router, case, &watched.ids).await;
            let resource = describe_resource(&router, case, &watched.built.resource).await;
            let live: Vec<&str> = details
                .iter()
                .map(|detail| detail["status"].as_str().unwrap_or_default())
                .filter(|status| LIVE_PAST_THE_QUEUE.contains(status))
                .collect();
            let waiting: Vec<&str> = details
                .iter()
                .map(|detail| detail["status"].as_str().unwrap_or_default())
                .filter(|status| BEFORE_THE_QUEUE.contains(status))
                .collect();
            let total = resource["totalQuantity"].as_i64().unwrap_or_default();
            let in_use = resource["inUseQuantity"].as_i64().unwrap_or_default();
            let available = resource["availableQuantity"].as_i64().unwrap_or_default();
            assert_eq!(
                total, 1,
                "case {case:?}: the jobs that consume a resource never change its total, got \
                 {resource}"
            );
            assert!(
                (0..=total).contains(&in_use),
                "case {case:?}: the quantity in use stays inside the total, got {resource}"
            );
            assert_eq!(
                available,
                total - in_use,
                "case {case:?}: the available quantity is the total less what is in use, got \
                 {resource}"
            );
            assert!(
                live.len() <= 1,
                "case {case:?}: one unit admits one claimant at a time, got {live:?} live in \
                 {details:?}"
            );
            if live.len() == 1 && in_use == 1 && waiting.len() == 1 {
                watched.reads_that_found_the_hold += 1;
            }
            if details
                .iter()
                .all(|detail| detail["status"].as_str() == Some(SUCCEEDED))
            {
                watched.finals = Some(details);
            } else {
                all_settled = false;
            }
        }
        if all_settled {
            break;
        }
        let unsettled: Vec<&str> = rows
            .iter()
            .filter(|watched| watched.finals.is_none())
            .map(|watched| watched.row.case)
            .collect();
        assert!(
            Instant::now() < deadline,
            "the claimants of {unsettled:?} never all reached {SUCCEEDED}"
        );
        tokio::time::sleep(CLIENT_READ_GAP).await;
    }

    for watched in &rows {
        let row = watched.row;
        let case = row.case;
        assert!(
            watched.reads_that_found_the_hold >= CLIENT_READS,
            "case {case:?}: the single unit must read as held by one live claimant — with the \
             other waiting to be placed — in at least {CLIENT_READS} of this client's reads, got \
             {} (the holder runs the {:?} its program declares)",
            watched.reads_that_found_the_hold,
            holds_for(row)
        );
        let finals = watched
            .finals
            .as_ref()
            .unwrap_or_else(|| panic!("case {case:?}: every row settled before this point"));

        // Each claimant really ran the work its program declared: the interval the job REPORTS
        // between entering and leaving `RUNNING` is at least the span the service that ran its
        // container spends on that wait.
        let occupies = i64::try_from(holds_for(row).as_millis()).unwrap_or(i64::MAX);
        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(finals.len());
        for detail in finals {
            let started = detail["startedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {case:?}: a job that ran reports an integral startedAt, got {detail}")
            });
            let stopped = detail["stoppedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {case:?}: a job that ran reports an integral stoppedAt, got {detail}")
            });
            assert!(
                stopped - started >= occupies,
                "case {case:?}: a claimant must run the work its program declares, which is \
                 {occupies} ms of this emulator's clock, got {} ms between {started} and \
                 {stopped}",
                stopped - started
            );
            windows.push((started, stopped));
        }
        // And the two runs never overlapped: the later claimant started at or after the earlier
        // one stopped, which is what holding the single unit means.
        windows.sort_unstable();
        for pair in windows.windows(2) {
            let (_, earlier_stopped) = pair[0];
            let (later_started, _) = pair[1];
            assert!(
                later_started >= earlier_stopped,
                "case {case:?}: a claimant of the single unit runs only once the other has given \
                 it back, got the windows {windows:?}"
            );
        }

        // The release: a REPLENISHABLE resource offers its whole total again.
        let after = describe_resource(&router, case, &watched.built.resource).await;
        assert_eq!(
            (
                after["totalQuantity"].as_i64(),
                after["inUseQuantity"].as_i64(),
                after["availableQuantity"].as_i64(),
            ),
            (Some(1), Some(0), Some(1)),
            "case {case:?}: once every claimant is terminal the whole total is offered again, \
             got {after}"
        );
    }
}
