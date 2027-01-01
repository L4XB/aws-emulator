// SPDX-License-Identifier: CC0-1.0

//! The HOST a job's body DEMANDS, against what the capacity behind its queue can launch — driven
//! end to end over the wire against the services that own the facts (Batch holds the environment
//! and the job, Amazon ECS the cluster behind the environment, Amazon EC2 the subnet and the
//! machines).
//!
//! # The rule under test
//!
//! > A job is placed on capacity that can hold it — `JobStatus$RUNNABLE` is where "the job is
//! > ready to be scheduled to a host" — and a job's body can DEMAND which host:
//! > `NodeRangeProperty$instanceTypes` is "the instance types of the underlying host
//! > infrastructure of a multi-node parallel job" and `ContainerProperties$instanceType` is "the
//! > instance type to use for a multi-node parallel job". What a managed Amazon EC2 compute
//! > environment can put under a job is `ComputeResource$instanceTypes`, "the instances types that
//! > can be launched … instance families to launch any instance type within those families (for
//! > example, `c5` or `p3`) … or specific sizes within a family (such as `c5.8xlarge`)". So a job
//! > demanding a host none of the compute environments behind its queue can launch is NEVER
//! > placed: it waits in `RUNNABLE`, reporting the misconfiguration its requirements are, and no
//! > capacity is launched for it — while a job whose demand those same types cover is placed on
//! > that environment, runs the program its main node's range declares and settles on its exit.
//!
//! Sources: `smithy_query(query="doc",shape="NodeRangeProperty",member="instanceTypes")`,
//! `smithy_query(query="doc",shape="ContainerProperties",member="instanceType")`,
//! `smithy_query(query="doc",shape="ComputeResource",member="instanceTypes")` and
//! `smithy_query(query="shape",shape="JobStatus")`.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: WHICH member of the body states the
//! demand (a node range's `instanceTypes`, a container's own `instanceType`), and how the demand
//! stands to the types the environment offers (the very size it offers, the family that size
//! belongs to, another size of that family, and a size of a family it does not offer at all).
//! Every row runs on ONE environment, so what divides them is the demand and nothing else.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, ec2, element, router, DEADLINE, IMAGE, POLL_INTERVAL, REGION, SUCCEEDED, VALID,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "hostdemand";

/// The one size the environment below offers, and the family it belongs to.
const OFFERED_SIZE: &str = "c6i.large";
const OFFERED_FAMILY: &str = "c6i";

/// The `/16` this suite's VPC is carved out of, and the `/24` its one subnet takes.
const VPC_CIDR: &str = "10.93.0.0/16";
const SUBNET_CIDR: &str = "10.93.1.0/24";

/// `JobStatus$RUNNABLE`, where a job waits to be scheduled to a host.
const RUNNABLE: &str = "RUNNABLE";

/// One row: where the demand is stated, what it names, and whether the environment can launch it.
struct Row {
    case: &'static str,
    /// The instance type the row's body demands.
    demanded: &'static str,
    /// Whether the demand is stated on the node range (`true`) or on the container itself.
    on_the_node_range: bool,
    /// Whether the environment's own `instanceTypes` can launch it.
    launchable: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a node range demanding the very size the environment offers",
        demanded: OFFERED_SIZE,
        on_the_node_range: true,
        launchable: true,
    },
    Row {
        case: "a node range demanding the family that size belongs to",
        demanded: OFFERED_FAMILY,
        on_the_node_range: true,
        launchable: true,
    },
    Row {
        case: "a node range demanding another size of the offered family",
        demanded: "c6i.xlarge",
        on_the_node_range: true,
        launchable: false,
    },
    Row {
        case: "a node range demanding a size of a family the environment does not offer",
        demanded: "m5.large",
        on_the_node_range: true,
        launchable: false,
    },
    Row {
        case: "a container demanding the size the environment offers",
        demanded: OFFERED_SIZE,
        on_the_node_range: false,
        launchable: true,
    },
    Row {
        case: "a container demanding a type the environment cannot launch",
        demanded: "r6i.large",
        on_the_node_range: false,
        launchable: false,
    },
];

/// The subnet this suite's environment launches its machines into, built through Amazon EC2's own
/// API so the id is one that service minted and holds.
async fn subnet(router: &MultiServiceRouter) -> String {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    )
}

/// The managed Amazon EC2 compute environment every row's job is submitted behind, and the queue
/// over it: it offers ONE instance size, which is what the rows' demands are judged against.
/// Answers the queue's ARN once the environment reports `VALID`.
async fn queue_over_one_offered_size(router: &MultiServiceRouter) -> String {
    let subnet_id = subnet(router).await;
    let environment = format!("{PREFIX}-ce");
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": environment,
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": {
                "type": "EC2",
                "minvCpus": 0,
                "maxvCpus": 16,
                "instanceTypes": [OFFERED_SIZE],
                "subnets": [subnet_id],
            },
        }),
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({ "computeEnvironments": [environment] }),
        )
        .await;
        let detail = described["computeEnvironments"][0].clone();
        if detail["status"].as_str() == Some(VALID) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the compute environment never reached {VALID}, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let answered = batch(
        router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": format!("{PREFIX}-queue"),
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": environment}],
        }),
    )
    .await;
    answered["jobQueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected the queue's ARN, got {answered}"))
        .to_string()
}

/// The program every row's container runs: one that exits as soon as it has written its line, so
/// a placed row settles on its container's exit.
fn container(row: &Row) -> Value {
    let mut properties = json!({
        "image": IMAGE,
        "command": ["sh", "-c", "echo placed"],
        "resourceRequirements": [
            {"type": "VCPU", "value": "1"},
            {"type": "MEMORY", "value": "1024"},
        ],
    });
    if !row.on_the_node_range {
        properties["instanceType"] = json!(row.demanded);
    }
    properties
}

/// Register `row`'s one-node multi-node definition and submit a job of it onto `queue`; answers
/// the job's id.
async fn submit(router: &MultiServiceRouter, row: &Row, index: usize, queue: &str) -> String {
    let name = format!("{PREFIX}-jd-{index}");
    let mut range = json!({
        "targetNodes": "0:0",
        "container": container(row),
    });
    if row.on_the_node_range {
        range["instanceTypes"] = json!([row.demanded]);
    }
    batch(
        router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": name,
            "type": "multinode",
            "nodeProperties": {
                "numNodes": 1,
                "mainNode": 0,
                "nodeRangeProperties": [range],
            },
        }),
    )
    .await;
    let answered = batch(
        router,
        "/v1/submitjob",
        json!({
            "jobName": format!("{PREFIX}-job-{index}"),
            "jobQueue": queue,
            "jobDefinition": name,
        }),
    )
    .await;
    answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {}: expected a jobId, got {answered}", row.case))
        .to_string()
}

/// The one `JobDetail` for `job_id`, or `None` when this service holds no job under that id.
async fn described_or_none(router: &MultiServiceRouter, job_id: &str) -> Option<Value> {
    let answered = batch(router, "/v1/describejobs", json!({ "jobs": [job_id] })).await;
    answered["jobs"]
        .as_array()
        .and_then(|jobs| jobs.first().cloned())
}

/// The one `JobDetail` for `job_id`.
async fn described(router: &MultiServiceRouter, case: &str, job_id: &str) -> Value {
    let answered = batch(router, "/v1/describejobs", json!({ "jobs": [job_id] })).await;
    let jobs = answered["jobs"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        jobs.len(),
        1,
        "case {case}: expected exactly one JobDetail for {job_id}, got {answered}"
    );
    jobs[0].clone()
}

/// Poll `job_id` until `ready` holds of its detail, and answer that detail. Driven off the
/// OBSERVED state rather than a fixed wait, so a loaded host delays a case instead of breaking it.
async fn until(
    router: &MultiServiceRouter,
    case: &str,
    job_id: &str,
    what: &str,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let detail = described(router, case, job_id).await;
        if ready(&detail) {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: timed out waiting for {what}, last read {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The instance ids Amazon EC2 holds of `instance_type`, read through that service's own
/// `DescribeInstances` filtered on the type.
async fn launched_of_type(router: &MultiServiceRouter, instance_type: &str) -> Vec<String> {
    let described = ec2(
        router,
        "DescribeInstances",
        &[
            ("Filter.1.Name", "instance-type"),
            ("Filter.1.Value.1", instance_type),
        ],
    )
    .await;
    described
        .match_indices("<instanceId>")
        .map(|(at, open)| {
            let rest = &described[at + open.len()..];
            let to = rest
                .find("</instanceId>")
                .unwrap_or_else(|| panic!("expected a closing instanceId in {described}"));
            rest[..to].to_string()
        })
        .collect()
}

/// RULE: a job whose body demands a host the capacity behind its queue cannot launch waits in
/// `RUNNABLE` reporting that misconfiguration, and nothing of the type it asked for is ever
/// launched; a job whose demand that capacity covers is placed on it and settles on its
/// container's exit.
#[tokio::test]
async fn a_job_waits_for_a_host_its_queues_capacity_cannot_launch() {
    let router = router();
    let queue = queue_over_one_offered_size(&router).await;

    // Every row's job is submitted onto the one queue first, so each of them is judged against the
    // same capacity and the waiting ones wait while the placed ones run.
    let mut submitted: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        submitted.push((row, submit(&router, row, index, &queue).await));
    }

    // The placed rows first: each of them runs the program its main node's range declares and
    // settles on its exit, which is also what makes the clock pass for the waiting rows below.
    for (row, job_id) in submitted.iter().filter(|(row, _)| row.launchable) {
        let detail = until(&router, row.case, job_id, "the job to settle", |detail| {
            matches!(detail["status"].as_str(), Some(SUCCEEDED) | Some("FAILED"))
        })
        .await;
        assert_eq!(
            detail["status"].as_str(),
            Some(SUCCEEDED),
            "case {}: expected the job to be placed and succeed, got {detail}",
            row.case
        );
        assert_ne!(
            detail["statusReason"].as_str(),
            Some(state::JOB_RESOURCE_REQUIREMENT_REASON),
            "case {}: a job that ran reports no misconfiguration, got {detail}",
            row.case
        );
        // The work was done by the job's NODE, which is a job of its own: it is described under
        // the job's id with its index after a `#`, reports which node it is, and ran the program
        // its own range declares.
        let node_id = state::node_child_job_id(job_id, 0);
        let node = described(&router, row.case, &node_id).await;
        assert_eq!(
            node["status"].as_str(),
            Some(SUCCEEDED),
            "case {}: expected the node to have run and succeeded, got {node}",
            row.case
        );
        assert_eq!(
            node["nodeDetails"]["nodeIndex"].as_i64(),
            Some(0),
            "case {}: expected the node to report its index, got {node}",
            row.case
        );
        assert_eq!(
            node["nodeDetails"]["isMainNode"].as_bool(),
            Some(true),
            "case {}: the one node of a one-node job is its main node, got {node}",
            row.case
        );
        assert_eq!(
            node["container"]["exitCode"].as_i64(),
            Some(0),
            "case {}: expected the node's container to report its exit, got {node}",
            row.case
        );
        // And `ListJobs` lists it under the job it belongs to — "lists all nodes that are
        // associated with the specified job".
        let listed = batch(
            &router,
            "/v1/listjobs",
            json!({ "multiNodeJobId": job_id, "jobStatus": SUCCEEDED }),
        )
        .await;
        let nodes: Vec<String> = listed["jobSummaryList"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|summary| summary["jobId"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            nodes,
            vec![node_id.clone()],
            "case {}: expected the job's nodes to be listed, got {listed}",
            row.case
        );
    }

    // And the rows demanding a host this environment cannot launch are still waiting, each
    // reporting what it is waiting on and carrying nothing of a run.
    for (row, job_id) in submitted.iter().filter(|(row, _)| !row.launchable) {
        let detail = described(&router, row.case, job_id).await;
        assert_eq!(
            detail["status"].as_str(),
            Some(RUNNABLE),
            "case {}: expected the job to wait in {RUNNABLE}, got {detail}",
            row.case
        );
        assert_eq!(
            detail["statusReason"].as_str(),
            Some(state::JOB_RESOURCE_REQUIREMENT_REASON),
            "case {}: expected the misconfiguration the job waits on, got {detail}",
            row.case
        );
        assert_eq!(
            detail["startedAt"],
            Value::Null,
            "case {}: a job nothing placed reports no startedAt, got {detail}",
            row.case
        );
        assert_eq!(
            detail["attempts"].as_array().map(Vec::len),
            Some(0),
            "case {}: a job nothing placed has had no attempt, got {detail}",
            row.case
        );
        // Nothing of the type it asked for was ever launched: the demand the environment cannot
        // meet raises no capacity of its own.
        let launched = launched_of_type(&router, row.demanded).await;
        assert!(
            launched.is_empty(),
            "case {}: expected no machine of {} to be launched, got {launched:?}",
            row.case,
            row.demanded
        );
        // And the job has no node anywhere: the nodes of a multi-node job come into existence
        // when it is scheduled to a host, and this one never was.
        let node = described_or_none(&router, &state::node_child_job_id(job_id, 0)).await;
        assert!(
            node.is_none(),
            "case {}: a job that was never placed has no node, got {node:?}",
            row.case
        );
    }

    // The capacity the placed rows DID raise is the environment's own offered size, so the rule
    // is about the demand and not about the environment launching nothing at all.
    let offered = launched_of_type(&router, OFFERED_SIZE).await;
    assert!(
        !offered.is_empty(),
        "case the offered size: expected the environment to have launched a machine of \
         {OFFERED_SIZE}, got {offered:?}"
    );
}
