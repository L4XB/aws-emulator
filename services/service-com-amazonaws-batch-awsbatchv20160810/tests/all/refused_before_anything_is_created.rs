// SPDX-License-Identifier: CC0-1.0

//! What AWS Batch REFUSES before it creates, registers or submits anything — end to end over
//! the wire, with the resource the refused call would have left behind read back to prove
//! nothing was written.
//!
//! Every case drives a real restJson1 request through the router the emulator mounts, so what
//! is asserted is the status, code and message a `batch` client branches on, and each test
//! asserts a RULE over a table of inputs rather than the one request an issue recorded.
//!
//! The rules under test:
//!
//! * an entry of a bulk job call's `jobs` list that names NOTHING makes the whole request
//!   malformed: the call is refused naming that entry's zero-based position and no job it
//!   names is cancelled or terminated;
//! * a `computeResources` member that does not apply to the compute type the request names —
//!   the vCPU counts Batch itself maintains, where the Amazon ECS Managed Instances provider
//!   owns the capacity — is refused for being named at all, and no environment is created;
//! * an `ec2Configuration` asking for a Kubernetes version Batch does not support is refused
//!   before the Amazon EKS cluster the request names is resolved, and no environment is
//!   created;
//! * every Amazon ECS task a job definition describes must declare at least one essential
//!   container ("all jobs must have at least one essential container"), wherever in the
//!   definition that task arrived, and a definition whose task declares none registers no
//!   revision;
//! * a service environment serves ONE quota-management job queue: a create attaching a second
//!   to the same environment is refused naming the environment and the queue already holding
//!   it, and creates no queue;
//! * a submit whose job definition asks for a platform capability none of the queue's compute
//!   environments can place is refused naming that capability, whatever state those
//!   environments are in, and creates no job;
//! * a MANAGED_INSTANCES job definition carrying `containerProperties` is refused in Batch's
//!   own sentence for that combination;
//! * each END of `ArrayProperties$size`'s documented range is stated in its own sentence, so
//!   a caller below the minimum and one above the maximum can tell which bound they broke.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{
    batch_service_role, compute_environment, container_properties, describe_job, error_code,
    error_message, job_definition, job_queue, Batch,
};
use crate::refusal_contract::enveloped;
use crate::service_job_submission::{sagemaker_queue, service_environment};

/// The only client error this service's model declares, so the only code a refusal of one of
/// its operations can carry (`smithy_query(query="operation", …)`).
const CLIENT_EXCEPTION: &str = "ClientException";

/// An execution-role ARN a definition that runs on Fargate names ("for jobs that run on
/// Fargate resources, you must provide an execution role", `executionRoleArn`).
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/ecsTaskExecutionRole";

/// Assert the call was refused with the modelled `ClientException` (HTTP 400) whose message
/// is `detail` inside Batch's frontend envelope.
fn assert_enveloped(case: &str, status: u16, body: &Value, detail: &str) {
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        CLIENT_EXCEPTION,
        "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
    );
    let (stated, _request_id) = enveloped(case, &error_message(body));
    assert_eq!(
        stated, detail,
        "case {case}: expected the envelope to state {detail:?}, got {stated:?}"
    );
}

/// Assert the call was refused with the modelled `ClientException` (HTTP 400) whose message
/// is `detail` ALONE — the refusals Batch states with no frontend envelope around them.
fn assert_bare(case: &str, status: u16, body: &Value, detail: &str) {
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        CLIENT_EXCEPTION,
        "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
    );
    assert_eq!(
        error_message(body),
        detail,
        "case {case}: expected the message {detail:?}, got {body}"
    );
}

/// How many compute environments `DescribeComputeEnvironments` reports for `name`.
async fn described_environments(batch: &Batch, name: &str) -> usize {
    let body = batch
        .ok(
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [name]}),
        )
        .await;
    body["computeEnvironments"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// How many revisions `DescribeJobDefinitions` reports for `name`.
async fn described_revisions(batch: &Batch, name: &str) -> usize {
    let body = batch
        .ok(
            "/v1/describejobdefinitions",
            json!({"jobDefinitionName": name}),
        )
        .await;
    body["jobDefinitions"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// RULE: an entry of a bulk job call's `jobs` list that names nothing makes the REQUEST
/// malformed, so the whole call is refused — naming the first blank entry's zero-based
/// position — and no job it names is acted on.
///
/// Rows vary along what the rule generalises over: which bulk operation carries the list,
/// WHERE in the list the blank entry sits, and what makes it blank (empty, spaces, a tab).
#[tokio::test]
async fn a_blank_job_entry_refuses_the_whole_bulk_call() {
    let batch = Batch::new();
    let environment = compute_environment(&batch, "ce-blank-entry").await;
    let queue = job_queue(&batch, "q-blank-entry", &environment).await;
    let (definition, _revision) =
        job_definition(&batch, "jd-blank-entry", container_properties()).await;

    // (case, the blank entry, the position it is sent at)
    let blanks: &[(&str, &str, usize)] = &[
        ("an empty entry first", "", 0),
        ("an empty entry second", "", 1),
        ("spaces", "   ", 1),
        ("a tab", "\t", 2),
    ];
    // Each bulk operation of the job plane that takes a `jobs` list.
    let operations: &[(&str, &str)] = &[
        ("CancelJobs", "/v1/canceljobs"),
        ("TerminateJobs", "/v1/terminatejobs"),
    ];

    for (operation, uri) in operations {
        for (label, blank, position) in blanks {
            let submitted = batch
                .ok(
                    "/v1/submitjob",
                    json!({
                        "jobName": format!("blank-{operation}-{position}-{}", blank.len()),
                        "jobQueue": &queue,
                        "jobDefinition": &definition,
                    }),
                )
                .await;
            let job_id = submitted["jobId"].as_str().unwrap_or_default().to_string();

            // The list holds the real job and the blank one, with the blank at `position`.
            let mut jobs: Vec<String> = vec![job_id.clone(); *position];
            jobs.push((*blank).to_string());
            jobs.push(job_id.clone());

            let case = format!("{operation} with {label}");
            let (status, refused) = batch
                .call(uri, json!({"jobs": jobs, "reason": "a test"}))
                .await;
            assert_enveloped(
                &case,
                status,
                &refused,
                &state::blank_bulk_job_entry_message(*position),
            );

            // Nothing in the call was acted on: the job it also named carries no terminal
            // status and no reason from this call.
            let detail = describe_job(&batch, &job_id).await;
            assert_ne!(
                detail["status"].as_str(),
                Some("FAILED"),
                "case {case}: the refused call cancels nothing, got {detail}"
            );
            assert_ne!(
                detail["statusReason"].as_str(),
                Some("a test"),
                "case {case}: the refused call records no reason, got {detail}"
            );
        }
    }
}

/// RULE: a `computeResources` member that does not apply to the compute type the request
/// names is refused for being named at all — naming that member and that type — and no
/// environment is created; the same member on a type it DOES apply to is accepted.
///
/// Rows vary along the member named and the compute type it is named on, including a value
/// (zero) that breaks no bound of its own, so what is refused is the member's presence.
#[tokio::test]
async fn a_compute_resource_member_outside_its_type_is_refused() {
    let batch = Batch::new();

    // (case, the compute type, the member, the value it carries, whether it is refused)
    let rows: &[(&str, &str, &str, i64, bool)] = &[
        (
            "minvCpus zero on managed instances",
            "ECS_MANAGED_INSTANCES",
            "minvCpus",
            0,
            true,
        ),
        (
            "minvCpus on managed instances",
            "ECS_MANAGED_INSTANCES",
            "minvCpus",
            4,
            true,
        ),
        ("minvCpus on EC2", "EC2", "minvCpus", 0, false),
        ("desiredvCpus on EC2", "EC2", "desiredvCpus", 2, false),
        ("minvCpus on SPOT", "SPOT", "minvCpus", 1, false),
        (
            "minvCpus on FARGATE",
            "FARGATE",
            "minvCpus",
            0,
            false,
        ),
    ];

    for (index, (case, compute_type, member, value, refused)) in rows.iter().enumerate() {
        let name = format!("ce-applicability-{index}");
        let mut resources = json!({"type": compute_type, "maxvCpus": 16});
        if *compute_type != "ECS_MANAGED_INSTANCES" {
            // Compute resources launched into subnets must name one, so each row is judged
            // only on the member it is about.
            resources["subnets"] = json!(["subnet-applicability"]);
            resources["securityGroupIds"] = json!(["sg-applicability"]);
        }
        resources[*member] = json!(value);
        let (status, answered) = batch
            .call(
                "/v1/createcomputeenvironment",
                json!({
                    "computeEnvironmentName": &name,
                    "type": "MANAGED",
                    "state": "ENABLED",
                    "serviceRole": batch_service_role(),
                    "computeResources": resources,
                }),
            )
            .await;

        if !*refused {
            assert_eq!(
                status, 200,
                "case {case}: expected the create to be accepted, got {status} with {answered}"
            );
            continue;
        }
        assert_enveloped(
            case,
            status,
            &answered,
            &state::inapplicable_compute_resource_message(member, compute_type),
        );
        assert_eq!(
            described_environments(&batch, &name).await,
            0,
            "case {case}: a refused create stores no compute environment"
        );
    }
}

/// RULE: an `ec2Configuration` entry asking for a Kubernetes version Batch does not support
/// is refused with the sentence naming that member, and no environment is created; a version
/// inside the supported window — and an entry asking for none — is accepted.
///
/// Rows vary along the version asked for: inside the window, each shape that is no version at
/// all, and values outside it on both sides.
#[tokio::test]
async fn an_unsupported_image_kubernetes_version_is_refused() {
    let batch = Batch::new();

    // (case, the version the entry asks for, or None for an entry asking for none)
    let rows: &[(&str, Option<&str>)] = &[
        ("no version at all", None),
        ("a version inside the window", Some("1.30")),
        ("a version far below the window", Some("1.9")),
        ("a version far above the window", Some("1.99")),
        ("another major line", Some("2.30")),
        ("not a version at all", Some("latest")),
    ];

    for (index, (case, version)) in rows.iter().enumerate() {
        let name = format!("ce-kubernetes-{index}");
        let mut configuration = json!({"imageType": "EKS_AL2023"});
        if let Some(version) = version {
            configuration["imageKubernetesVersion"] = json!(version);
        }
        let (status, answered) = batch
            .call(
                "/v1/createcomputeenvironment",
                json!({
                    "computeEnvironmentName": &name,
                    "type": "MANAGED",
                    "state": "ENABLED",
                    "serviceRole": batch_service_role(),
                    "eksConfiguration": {
                        "eksClusterArn": format!(
                            "arn:aws:eks:us-east-1:{}:cluster/batch-cluster",
                            engine::EMULATOR_ACCOUNT_ID
                        ),
                        "kubernetesNamespace": "batch-jobs",
                    },
                    "computeResources": {
                        "type": "EC2",
                        "maxvCpus": 16,
                        "subnets": ["subnet-kubernetes"],
                        "securityGroupIds": ["sg-kubernetes"],
                        "ec2Configuration": [configuration],
                    },
                }),
            )
            .await;

        let supported = (*version).is_none_or(state::is_supported_image_kubernetes_version);
        if supported {
            assert_eq!(
                status, 200,
                "case {case}: expected the create to get past the version check, got {status} \
                 with {answered}"
            );
            continue;
        }
        assert_enveloped(
            case,
            status,
            &answered,
            state::UNSUPPORTED_IMAGE_KUBERNETES_VERSION,
        );
        assert_eq!(
            described_environments(&batch, &name).await,
            0,
            "case {case}: a refused create stores no compute environment"
        );
    }
}

/// One task's containers, each stating `essential` as the row says.
fn task(containers: &[Option<bool>]) -> Value {
    let containers: Vec<Value> = containers
        .iter()
        .enumerate()
        .map(|(index, essential)| {
            let mut container = json!({
                "name": format!("c{index}"),
                "image": "busybox",
                "resourceRequirements": [
                    {"type": "VCPU", "value": "1"},
                    {"type": "MEMORY", "value": "512"},
                ],
            });
            if let Some(essential) = essential {
                container["essential"] = json!(essential);
            }
            container
        })
        .collect();
    json!({"containers": containers})
}

/// RULE: every Amazon ECS task a job definition describes must declare at least one essential
/// container — a container that omits the member is one — so a definition whose task declares
/// none is refused and registers no revision, while the same definition with one essential
/// container registers and reads back.
///
/// Rows vary along what each container states, how many containers the task has, whether the
/// definition asks for the MANAGED_INSTANCES capability, and whether the task arrived on the
/// definition's own `ecsProperties` or on a node range's.
#[tokio::test]
async fn an_ecs_task_without_an_essential_container_registers_nothing() {
    let batch = Batch::new();

    // (case, what each container states, whether the task declares an essential one)
    let rows: &[(&str, &[Option<bool>], bool)] = &[
        ("the only container is non-essential", &[Some(false)], false),
        (
            "both containers are non-essential",
            &[Some(false), Some(false)],
            false,
        ),
        (
            "the second container is essential",
            &[Some(false), Some(true)],
            true,
        ),
        (
            "one container omits the member",
            &[Some(false), None],
            true,
        ),
        ("the only container is essential", &[Some(true)], true),
    ];

    for (index, (case, containers, declares_essential)) in rows.iter().enumerate() {
        // The definition's own `ecsProperties`, asking for the MANAGED_INSTANCES capability
        // and then for none at all, and a multi-node range's `ecsProperties`.
        let definitions: Vec<(&str, String, Value)> = vec![
            (
                "a MANAGED_INSTANCES definition",
                format!("jd-essential-mi-{index}"),
                json!({
                    "type": "container",
                    "platformCapabilities": ["MANAGED_INSTANCES"],
                    "ecsProperties": {"taskProperties": [task(containers)]},
                }),
            ),
            (
                "an EC2 ecsProperties definition",
                format!("jd-essential-ec2-{index}"),
                json!({
                    "type": "container",
                    "ecsProperties": {"taskProperties": [task(containers)]},
                }),
            ),
            (
                "a node range's ecsProperties",
                format!("jd-essential-node-{index}"),
                json!({
                    "type": "multinode",
                    "nodeProperties": {
                        "numNodes": 1,
                        "mainNode": 0,
                        "nodeRangeProperties": [{
                            "targetNodes": "0:0",
                            "ecsProperties": {"taskProperties": [task(containers)]},
                        }],
                    },
                }),
            ),
        ];

        for (shape, name, mut body) in definitions {
            body["jobDefinitionName"] = json!(&name);
            let case = format!("{case} on {shape}");
            let (status, answered) = batch.call("/v1/registerjobdefinition", body).await;

            if *declares_essential {
                assert_eq!(
                    status, 200,
                    "case {case}: expected the registration to be accepted, got {status} with \
                     {answered}"
                );
                assert_eq!(
                    described_revisions(&batch, &name).await,
                    1,
                    "case {case}: an accepted registration stores its revision"
                );
                continue;
            }
            assert_enveloped(
                &case,
                status,
                &answered,
                state::ESSENTIAL_CONTAINER_REQUIRED,
            );
            assert_eq!(
                described_revisions(&batch, &name).await,
                0,
                "case {case}: a refused registration stores no revision"
            );
        }
    }
}

/// RULE: a service environment serves ONE quota-management job queue, so a create that
/// attaches a second queue to an environment another queue already holds is refused — naming
/// the environment and the queue holding it — and no queue is created; another environment
/// takes its own queue.
///
/// Rows vary along how the second create NAMES the attached environment (by name and by ARN)
/// and whether the environment is attached at all.
#[tokio::test]
async fn a_service_environment_serves_one_quota_management_queue() {
    let batch = Batch::new();
    let attached = service_environment(&batch, "se-attached").await;
    let free = service_environment(&batch, "se-free").await;
    let free_by_arn = service_environment(&batch, "se-free-by-arn").await;
    let holder = sagemaker_queue(&batch, "q-attached", "se-attached").await;

    // (case, the environment the second create names, the queue already holding it)
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        (
            "the attached environment by name",
            "se-attached",
            Some(holder.as_str()),
        ),
        (
            "the attached environment by ARN",
            attached.as_str(),
            Some(holder.as_str()),
        ),
        ("an environment nothing holds, by name", "se-free", None),
        (
            "another environment nothing holds, by ARN",
            free_by_arn.as_str(),
            None,
        ),
    ];
    assert_ne!(
        free, free_by_arn,
        "the two unattached environments are distinct, got {free:?} twice"
    );

    for (index, (case, reference, held_by)) in rows.iter().enumerate() {
        let name = format!("q-second-{index}");
        let (status, answered) = batch
            .call(
                "/v1/createjobqueue",
                json!({
                    "jobQueueName": &name,
                    "priority": 1,
                    "jobQueueType": state::JOB_QUEUE_TYPE_SAGEMAKER_TRAINING,
                    "serviceEnvironmentOrder": [
                        {"order": 1, "serviceEnvironment": reference},
                    ],
                }),
            )
            .await;

        let Some(holder) = held_by else {
            assert_eq!(
                status, 200,
                "case {case}: expected the create to be accepted, got {status} with {answered}"
            );
            continue;
        };
        assert_bare(
            case,
            status,
            &answered,
            &state::service_environment_already_attached_message(&attached, holder),
        );
        let described = batch
            .ok("/v1/describejobqueues", json!({"jobQueues": [&name]}))
            .await;
        assert_eq!(
            described["jobQueues"].as_array().map(Vec::len),
            Some(0),
            "case {case}: a refused create stores no job queue, got {described}"
        );
    }
}

/// RULE: Amazon ECS Managed Instances capacity runs only jobs with the MANAGED_INSTANCES
/// platform capability, so a submit pairing a queue attached to such an environment with a
/// definition of another capability is refused naming that capability and creates no job,
/// whatever state that capacity is in; a queue over other capacity admits the same definition.
///
/// Rows vary along the capability the definition asks for, the capacity behind the queue, the
/// state that capacity is in, and whether the submit carries `containerOverrides`.
#[tokio::test]
async fn a_managed_instances_queue_refuses_a_definition_it_cannot_place() {
    let batch = Batch::new();

    // A queue over Amazon ECS Managed Instances capacity, one over Amazon EC2 capacity, and
    // one over managed-instances capacity that is DISABLED.
    for (index, (case, compute_resources, state_of_capacity)) in [
        (
            "managed instances",
            json!({"type": "ECS_MANAGED_INSTANCES", "maxvCpus": 16}),
            "ENABLED",
        ),
        (
            "managed instances, disabled",
            json!({"type": "ECS_MANAGED_INSTANCES", "maxvCpus": 16}),
            "DISABLED",
        ),
        (
            "Amazon EC2 capacity",
            json!({
                "type": "EC2",
                "maxvCpus": 16,
                "subnets": ["subnet-capability"],
                "securityGroupIds": ["sg-capability"],
            }),
            "ENABLED",
        ),
    ]
    .iter()
    .enumerate()
    {
        let environment = format!("ce-capability-{index}");
        batch
            .ok(
                "/v1/createcomputeenvironment",
                json!({
                    "computeEnvironmentName": &environment,
                    "type": "MANAGED",
                    "state": state_of_capacity,
                    "serviceRole": batch_service_role(),
                    "computeResources": compute_resources,
                }),
            )
            .await;
        let queue = job_queue(&batch, &format!("q-capability-{index}"), &environment).await;
        let places_managed_instances = compute_resources["type"] == json!("ECS_MANAGED_INSTANCES");

        // (case, the capability the definition asks for, the properties it carries)
        let definitions: Vec<(&str, &str, Value)> = vec![
            (
                "an EC2 definition",
                "EC2",
                json!({
                    "type": "container",
                    "containerProperties": container_properties(),
                }),
            ),
            (
                "a FARGATE definition",
                "FARGATE",
                json!({
                    "type": "container",
                    "platformCapabilities": ["FARGATE"],
                    "containerProperties": {
                        "image": "busybox",
                        "executionRoleArn": EXECUTION_ROLE,
                        "resourceRequirements": [
                            {"type": "VCPU", "value": "1"},
                            {"type": "MEMORY", "value": "2048"},
                        ],
                    },
                }),
            ),
        ];

        for (shape, capability, mut body) in definitions {
            let name = format!("jd-capability-{index}-{capability}");
            body["jobDefinitionName"] = json!(&name);
            batch.ok("/v1/registerjobdefinition", body).await;

            // Each submit, with and without the overrides a caller may send.
            for (form, overrides) in [
                ("no overrides", Value::Null),
                (
                    "containerOverrides",
                    json!({"command": ["echo", "override"]}),
                ),
            ] {
                let mut submit = json!({
                    "jobName": format!("j-capability-{index}-{capability}"),
                    "jobQueue": &queue,
                    "jobDefinition": &name,
                });
                if !overrides.is_null() {
                    submit["containerOverrides"] = overrides;
                }
                let case = format!("{shape} on a queue over {case} with {form}");
                let (status, answered) = batch.call("/v1/submitjob", submit).await;

                // Amazon ECS Managed Instances capacity places only MANAGED_INSTANCES jobs,
                // so a definition asking for any other capability can never be placed on a
                // queue attached to it.
                if !places_managed_instances {
                    assert_eq!(
                        status, 200,
                        "case {case}: expected the submit to be admitted, got {status} with \
                         {answered}"
                    );
                    assert!(
                        answered["jobId"].as_str().is_some(),
                        "case {case}: an admitted submit answers a job id, got {answered}"
                    );
                    continue;
                }
                assert_bare(
                    &case,
                    status,
                    &answered,
                    &state::queue_cannot_run_capability_message(capability),
                );
                let listed = batch
                    .ok(
                        "/v1/listjobs",
                        json!({"jobQueue": &queue, "jobStatus": "SUBMITTED"}),
                    )
                    .await;
                let names: Vec<&str> = listed["jobSummaryList"]
                    .as_array()
                    .map(|jobs| {
                        jobs.iter()
                            .filter_map(|job| job["jobName"].as_str())
                            .collect()
                    })
                    .unwrap_or_default();
                assert!(
                    !names.contains(&format!("j-capability-{index}-{capability}").as_str()),
                    "case {case}: a refused submit creates no job, got {listed}"
                );
            }
        }
    }
}

/// RULE: a job definition asking for the MANAGED_INSTANCES capability may not carry
/// `containerProperties` at all, and the refusal is Batch's own sentence for that
/// combination; the same definition carrying `ecsProperties` registers.
///
/// Rows vary along what the `containerProperties` object holds — including the task execution
/// role a caller reaches for — since what is refused is the member's presence.
#[tokio::test]
async fn managed_instances_definitions_may_not_carry_container_properties() {
    let batch = Batch::new();
    let detail = "Cannot use ECS containerProperties for MANAGED_INSTANCES";

    // (case, the containerProperties the definition carries)
    let rows: Vec<(&str, Value)> = vec![
        ("the smallest container", container_properties()),
        (
            "a container naming an execution role",
            json!({
                "image": "busybox",
                "executionRoleArn": EXECUTION_ROLE,
                "resourceRequirements": [
                    {"type": "VCPU", "value": "1"},
                    {"type": "MEMORY", "value": "512"},
                ],
            }),
        ),
        ("a container naming only an image", json!({"image": "busybox"})),
    ];

    for (index, (case, properties)) in rows.into_iter().enumerate() {
        let name = format!("jd-managed-instances-{index}");
        let (status, answered) = batch
            .call(
                "/v1/registerjobdefinition",
                json!({
                    "jobDefinitionName": &name,
                    "type": "container",
                    "platformCapabilities": ["MANAGED_INSTANCES"],
                    "containerProperties": properties,
                }),
            )
            .await;
        assert_enveloped(case, status, &answered, detail);
        assert_eq!(
            described_revisions(&batch, &name).await,
            0,
            "case {case}: a refused registration stores no revision"
        );
    }

    // The definition the capability DOES take registers.
    let (status, answered) = batch
        .call(
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": "jd-managed-instances-ok",
                "type": "container",
                "platformCapabilities": ["MANAGED_INSTANCES"],
                "ecsProperties": {"taskProperties": [task(&[Some(true)])]},
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case an ecsProperties definition: expected it to register, got {status} with {answered}"
    );
}

/// RULE: each end of `ArrayProperties$size`'s documented range is stated in its OWN sentence,
/// so a caller below the minimum and one above the maximum can tell which bound they broke,
/// and neither submit creates a job.
///
/// Rows cover each side of the range, at the bound and far past it.
#[tokio::test]
async fn each_array_size_bound_is_stated_in_its_own_sentence() {
    let batch = Batch::new();
    let environment = compute_environment(&batch, "ce-array-bounds").await;
    let queue = job_queue(&batch, "q-array-bounds", &environment).await;
    let (definition, _revision) =
        job_definition(&batch, "jd-array-bounds", container_properties()).await;

    let below = state::array_size_below_minimum_refusal();
    let above = state::array_size_above_maximum_refusal();
    assert_ne!(
        below, above,
        "the two bounds of the range are stated in two sentences, got {below:?} twice"
    );

    // (case, the size, the sentence it earns)
    let rows: Vec<(&str, i32, &String)> = vec![
        ("one below the minimum", state::MIN_ARRAY_SIZE - 1, &below),
        ("zero", 0, &below),
        ("negative", -7, &below),
        ("one above the maximum", state::MAX_ARRAY_SIZE + 1, &above),
        ("far above the maximum", state::MAX_ARRAY_SIZE * 2, &above),
    ];

    for (case, size, expected) in rows {
        let (status, answered) = batch
            .call(
                "/v1/submitjob",
                json!({
                    "jobName": format!("j-array-{size}"),
                    "jobQueue": &queue,
                    "jobDefinition": &definition,
                    "arrayProperties": {"size": size},
                }),
            )
            .await;
        assert_enveloped(case, status, &answered, expected);
    }
}
