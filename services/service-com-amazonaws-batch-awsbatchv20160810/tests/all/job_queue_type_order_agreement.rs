// SPDX-License-Identifier: CC0-1.0

//! A job queue's stated `jobQueueType` and the kind of environment order it is created over
//! must AGREE, over the wire.
//!
//! `jobQueueType` is "the type of job queue. For service jobs that run on SageMaker
//! Training, this value is `SAGEMAKER_TRAINING`. For regular container jobs, this value is
//! `EKS`, `ECS`, or `ECS_FARGATE` depending on the compute environment"
//! (`smithy_query(query="operation", operation="CreateJobQueue")`), and a queue carries one
//! environment order or the other, never both ("A job queue can't have both a
//! `serviceEnvironmentOrder` and a `computeEnvironmentOrder` field"). So the type a create
//! STATES decides which order must be there: a type whose work runs through service
//! environments (`ServiceEnvironmentType`'s values) takes a `serviceEnvironmentOrder`, every
//! other modelled type a `computeEnvironmentOrder`.
//!
//! The rules under test, each over a table that spans the modelled `JobQueueType` values
//! (`smithy_query(query="shape", shape="JobQueueType")`: EKS, ECS, ECS_FARGATE,
//! SAGEMAKER_TRAINING, ECS_MANAGED_INSTANCES) crossed with the order kinds a create can
//! carry — the compute order alone, the service order alone, and neither:
//!
//! * a create whose stated type does not come with the order that type runs on is refused
//!   with the modelled `ClientException` (HTTP 400) inside Batch's frontend envelope — told
//!   which order its type takes where the two disagree, and told the order a queue carries
//!   unless it is a service queue where the create carries none — and leaves NO job queue
//!   behind ([`a_create_must_carry_the_environment_order_its_type_runs_on`]);
//! * the agreeing creates of the same table are accepted and read back
//!   ([`a_create_whose_type_and_order_agree_is_accepted`]);
//! * the cross-check is raised BEFORE anything else the create carries is looked at, so the
//!   same refusal answers a service-type create over a compute order whatever else that
//!   create states — the order naming its environment by name, by ARN, by a reference this
//!   endpoint holds nothing for or more than once, and the create also carrying a
//!   `jobStateTimeLimitActions` entry or a `schedulingPolicyArn` that would itself be
//!   refused — and a correctly shaped service queue created before them is left untouched
//!   ([`the_type_order_cross_check_is_raised_before_everything_else_the_create_carries`]).

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::ops::types::{
    JOB_QUEUE_TYPE_VALUES, SERVICE_ENVIRONMENT_TYPE_VALUES,
};
use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{
    arn, compute_environment, describe_job_queue, error_code, error_message, Batch,
};
use crate::refusal_contract::enveloped;
use crate::service_job_submission::{sagemaker_queue, service_environment};
use crate::the_clock_owes_every_transient_resource::until_queue_valid;

/// Which environment order a create carries.
#[derive(Clone, Copy, Debug)]
enum Order {
    /// A `computeEnvironmentOrder` naming the compute environment the suite created.
    Compute,
    /// A `serviceEnvironmentOrder` naming the service environment the suite created.
    Service,
    /// Neither order at all.
    Neither,
}

impl Order {
    /// The `CreateJobQueue` members this order contributes.
    fn members(self, compute: &str, service: &str) -> Value {
        match self {
            Self::Compute => {
                json!({"computeEnvironmentOrder": [{"order": 1, "computeEnvironment": compute}]})
            }
            Self::Service => {
                json!({"serviceEnvironmentOrder": [{"order": 1, "serviceEnvironment": service}]})
            }
            Self::Neither => json!({}),
        }
    }
}

/// The detail a create stating `job_queue_type` and carrying `order` must be refused with,
/// or `None` when the two agree and the create is accepted.
///
/// This is the rule itself, written out independently of the handler: the order a type runs
/// on must be there, a create whose stated type and carried order disagree is told which
/// order its type takes, a create carrying no order at all is told the member a queue
/// carries unless it is a service queue, and a create that states no type needs only one of
/// the two (whichever it carries decides the type it reports).
fn wanted_detail(job_queue_type: Option<&str>, order: Order) -> Option<String> {
    let takes_service = job_queue_type.is_some_and(|value| value == "SAGEMAKER_TRAINING");
    match (job_queue_type, takes_service, order) {
        (_, true, Order::Service) => None,
        (Some(stated), true, _) => Some(format!(
            "Job queues of type {stated} must have serviceEnvironmentOrder."
        )),
        (_, true, _) => unreachable!("only a stated type can take service environments"),
        (_, false, Order::Compute) => None,
        // A create that states no type is a service queue when it carries the service order.
        (None, false, Order::Service) => None,
        (Some(stated), false, Order::Service) => Some(format!(
            "Job queues of type {stated} must have computeEnvironmentOrder."
        )),
        (_, false, _) => Some("computeEnvironmentOrder is required.".to_string()),
    }
}

/// Every row of the table: each modelled `JobQueueType` plus the create that states none,
/// crossed with the three order kinds.
fn rows() -> Vec<(Option<&'static str>, Order)> {
    JOB_QUEUE_TYPE_VALUES
        .iter()
        .map(|value| Some(*value))
        .chain(std::iter::once(None))
        .flat_map(|value| {
            [Order::Compute, Order::Service, Order::Neither]
                .into_iter()
                .map(move |order| (value, order))
        })
        .collect()
}

/// The `CreateJobQueue` body for one row.
fn create_body(
    name: &str,
    job_queue_type: Option<&str>,
    order: Order,
    compute: &str,
    service: &str,
) -> Value {
    let mut body = order.members(compute, service);
    body["jobQueueName"] = json!(name);
    body["priority"] = json!(1);
    if let Some(value) = job_queue_type {
        body["jobQueueType"] = json!(value);
    }
    body
}

/// RULE: a `CreateJobQueue` whose stated `jobQueueType` does not come with the environment
/// order that type runs on is refused with `ClientException`/400 inside Batch's envelope,
/// naming the id of the refused call, and stores nothing — `DescribeJobQueues` for the name
/// answers an empty list afterwards.
#[tokio::test]
async fn a_create_must_carry_the_environment_order_its_type_runs_on() {
    let batch = Batch::new();
    let compute = compute_environment(&batch, "ce-agreement").await;
    let service = service_environment(&batch, "se-agreement").await;

    let mut request_ids: Vec<String> = Vec::new();
    for (index, (job_queue_type, order)) in rows().into_iter().enumerate() {
        let Some(detail) = wanted_detail(job_queue_type, order) else {
            continue;
        };
        let case = format!(
            "a create stating {} over {order:?}",
            job_queue_type.unwrap_or("<no jobQueueType>")
        );
        let name = format!("jq-disagree-{index}");
        let (status, body) = batch
            .call(
                "/v1/createjobqueue",
                create_body(&name, job_queue_type, order, &compute, &service),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ClientException",
            "case {case}: expected the modelled ClientException, got {body}"
        );
        let message = error_message(&body);
        let (reported, request_id) = enveloped(&case, &message);
        assert_eq!(
            reported, detail,
            "case {case}: expected the detail {detail:?}, got {message:?}"
        );
        request_ids.push(request_id);

        // A refused create writes nothing: the name names no queue afterwards.
        let described = batch
            .ok("/v1/describejobqueues", json!({"jobQueues": [&name]}))
            .await;
        assert_eq!(
            described["jobQueues"].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected no job queue behind the refusal, got {described}"
        );
    }

    assert!(
        request_ids.len() >= JOB_QUEUE_TYPE_VALUES.len(),
        "case the disagreement table: expected a refusal for every modelled JobQueueType \
         {JOB_QUEUE_TYPE_VALUES:?}, got {} refusals",
        request_ids.len()
    );
    let mut distinct = request_ids.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        request_ids.len(),
        "case every refusal of the table: expected one request id per call, got {request_ids:?}"
    );
}

/// RULE: the rows of the same table whose type and order AGREE are accepted, and the queue
/// each one creates reads back with the type it stated over the order it was given.
#[tokio::test]
async fn a_create_whose_type_and_order_agree_is_accepted() {
    let batch = Batch::new();
    let compute = compute_environment(&batch, "ce-agree").await;

    let mut accepted = 0usize;
    for (index, (job_queue_type, order)) in rows().into_iter().enumerate() {
        if wanted_detail(job_queue_type, order).is_some() {
            continue;
        }
        // A service environment serves ONE job queue, so every accepted row over a service
        // order names an environment of its own.
        let service = service_environment(&batch, &format!("se-agree-{index}")).await;
        let case = format!(
            "a create stating {} over {order:?}",
            job_queue_type.unwrap_or("<no jobQueueType>")
        );
        let name = format!("jq-agree-{index}");
        let created = batch
            .ok(
                "/v1/createjobqueue",
                create_body(&name, job_queue_type, order, &compute, &service),
            )
            .await;
        assert_eq!(
            created["jobQueueName"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the created queue's name, got {created}"
        );

        let described = batch
            .ok("/v1/describejobqueues", json!({"jobQueues": [&name]}))
            .await;
        let queue = &described["jobQueues"][0];
        assert_eq!(
            queue["jobQueueArn"].as_str(),
            created["jobQueueArn"].as_str(),
            "case {case}: expected the created queue to read back, got {described}"
        );
        // The order the create carried is the one the queue holds, and the type it stated
        // is the one it reports.
        let (carried, other) = match order {
            Order::Compute => ("computeEnvironmentOrder", "serviceEnvironmentOrder"),
            Order::Service => ("serviceEnvironmentOrder", "computeEnvironmentOrder"),
            Order::Neither => unreachable!("a create over neither order is never accepted"),
        };
        assert_eq!(
            queue[carried].as_array().map(Vec::len),
            Some(1),
            "case {case}: expected the {carried} the create carried, got {described}"
        );
        assert_eq!(
            queue[other].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected no {other}, got {described}"
        );
        if let Some(stated) = job_queue_type {
            assert_eq!(
                queue["jobQueueType"].as_str(),
                Some(stated),
                "case {case}: expected the stated jobQueueType, got {described}"
            );
        }
        accepted += 1;
    }

    assert_eq!(
        accepted,
        JOB_QUEUE_TYPE_VALUES.len() + 2,
        "case the agreement table: expected one accepted create per modelled JobQueueType \
         {JOB_QUEUE_TYPE_VALUES:?} plus the two a create stating none can carry, got {accepted}"
    );
}

/// What a create carries BESIDE the type and the compute order whose disagreement is the
/// refusal under test.
struct AlsoCarried {
    /// What this row varies; named in every assertion.
    label: &'static str,
    /// The members the create carries, the `computeEnvironmentOrder` among them.
    members: Value,
}

/// The rows of the precedence table: each one a `computeEnvironmentOrder` the create carries,
/// differing along the form of its entries and along what ELSE the create states.
///
/// Every row would be refused on a LATER ground if the cross-check did not come first — an
/// entry that resolves to nothing, an entry repeated, a `jobStateTimeLimitActions` action only
/// a queue over compute environments supports (`JobStateTimeLimitAction$action`: "for job
/// queues connected to a SAGEMAKER_TRAINING service environment, the only supported value is
/// TERMINATE"), a `schedulingPolicyArn` this endpoint holds no policy for — so each one pins
/// that the type-versus-order verdict is the one the caller is given.
fn also_carried(compute_arn: &str, compute_name: &str) -> Vec<AlsoCarried> {
    let by_arn = json!([{"order": 1, "computeEnvironment": compute_arn}]);
    vec![
        AlsoCarried {
            label: "an order naming the compute environment by ARN",
            members: json!({"computeEnvironmentOrder": by_arn}),
        },
        AlsoCarried {
            label: "an order naming the compute environment by name",
            members: json!({
                "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": compute_name}],
            }),
        },
        AlsoCarried {
            label: "an order naming a compute environment this endpoint holds nothing for",
            members: json!({
                "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": "ce-not-here"}],
            }),
        },
        AlsoCarried {
            label: "an order naming the same compute environment twice",
            members: json!({
                "computeEnvironmentOrder": [
                    {"order": 1, "computeEnvironment": compute_arn},
                    {"order": 2, "computeEnvironment": compute_name},
                ],
            }),
        },
        AlsoCarried {
            label: "an order plus a jobStateTimeLimitActions action only a compute queue takes",
            members: json!({
                "computeEnvironmentOrder": by_arn,
                "jobStateTimeLimitActions": [{
                    "reason": "MISCONFIGURATION:COMPUTE_ENVIRONMENT_MAX_RESOURCE",
                    "state": "RUNNABLE",
                    "maxTimeSeconds": 600,
                    "action": "CANCEL",
                }],
            }),
        },
        AlsoCarried {
            label: "an order plus a schedulingPolicyArn that resolves to nothing",
            members: json!({
                "computeEnvironmentOrder": by_arn,
                "schedulingPolicyArn": arn("scheduling-policy/sp-not-here"),
            }),
        },
        AlsoCarried {
            label: "an order plus a DISABLED state and a higher priority",
            members: json!({
                "computeEnvironmentOrder": by_arn,
                "state": "DISABLED",
                "priority": 10,
            }),
        },
    ]
}

/// The `CreateJobQueue` body for one precedence row.
fn precedence_body(name: &str, job_queue_type: &str, row: &AlsoCarried) -> Value {
    let mut body = row.members.clone();
    body["jobQueueName"] = json!(name);
    body["jobQueueType"] = json!(job_queue_type);
    if body.get("priority").is_none() {
        body["priority"] = json!(1);
    }
    body
}

/// RULE: the stated type and the carried order are cross-checked BEFORE anything else the
/// create carries, so a create whose type runs on service environments and whose only order is
/// a `computeEnvironmentOrder` is refused with that one sentence whatever else it states, and
/// a correctly shaped service queue created beforehand is untouched by the refusals.
#[tokio::test]
async fn the_type_order_cross_check_is_raised_before_everything_else_the_create_carries() {
    let batch = Batch::new();
    let compute_arn = compute_environment(&batch, "ce-precedence").await;
    let service_arn = service_environment(&batch, "se-precedence").await;

    // The positive control: a service queue shaped the way its type takes, settled before the
    // refusals so what they leave behind is read against a queue that really exists.
    let control = "jq-service-control";
    let control_arn = sagemaker_queue(&batch, control, &service_arn).await;
    let settled = until_queue_valid(&batch, "the positive control", control).await;
    assert_eq!(
        settled["jobQueueArn"].as_str(),
        Some(control_arn.as_str()),
        "case the positive control: expected the created queue to settle, got {settled}"
    );

    let mut refusals = 0usize;
    for (index, row) in also_carried(&compute_arn, "ce-precedence")
        .into_iter()
        .enumerate()
    {
        // Every `JobQueueType` whose work runs through service environments, so the rule holds
        // for each of them rather than for one named value.
        for queue_type in SERVICE_ENVIRONMENT_TYPE_VALUES.iter().copied() {
            let case = format!("a {queue_type} create carrying {}", row.label);
            let name = format!("jq-precedence-{index}-{queue_type}");
            let (status, body) = batch
                .call(
                    "/v1/createjobqueue",
                    precedence_body(&name, queue_type, &row),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected the modelled ClientException 400, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ClientException",
                "case {case}: expected the modelled ClientException, got {body}"
            );
            let message = error_message(&body);
            let (reported, _) = enveloped(&case, &message);
            let wanted =
                format!("Job queues of type {queue_type} must have serviceEnvironmentOrder.");
            assert_eq!(
                reported, wanted,
                "case {case}: expected the detail {wanted:?}, got {message:?}"
            );

            let described = batch
                .ok("/v1/describejobqueues", json!({"jobQueues": [&name]}))
                .await;
            assert_eq!(
                described["jobQueues"].as_array().map(Vec::len),
                Some(0),
                "case {case}: expected no job queue behind the refusal, got {described}"
            );
            refusals += 1;
        }
    }
    assert_eq!(
        refusals,
        also_carried(&compute_arn, "ce-precedence").len() * SERVICE_ENVIRONMENT_TYPE_VALUES.len(),
        "case the precedence table: expected every row refused for every service type \
         {SERVICE_ENVIRONMENT_TYPE_VALUES:?}, got {refusals}"
    );

    // None of the refusals disturbed the queue that was shaped correctly.
    let described = describe_job_queue(&batch, control).await;
    assert_eq!(
        described["status"].as_str(),
        Some(state::STATUS_VALID),
        "case the positive control after the refusals: expected it still settled, got {described}"
    );
    assert_eq!(
        described["jobQueueType"].as_str(),
        Some(state::JOB_QUEUE_TYPE_SAGEMAKER_TRAINING),
        "case the positive control after the refusals: expected its stated type, got {described}"
    );
    assert_eq!(
        described["serviceEnvironmentOrder"].as_array().map(Vec::len),
        Some(1),
        "case the positive control after the refusals: expected its one service environment, \
         got {described}"
    );
    assert_eq!(
        described["computeEnvironmentOrder"].as_array().map(Vec::len),
        Some(0),
        "case the positive control after the refusals: expected no computeEnvironmentOrder, \
         got {described}"
    );
}
