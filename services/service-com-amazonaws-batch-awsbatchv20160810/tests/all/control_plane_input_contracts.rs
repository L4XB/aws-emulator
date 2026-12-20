// SPDX-License-Identifier: CC0-1.0

//! What AWS Batch's own frontend ACCEPTS and REFUSES about the values a request carries,
//! where its behaviour is not what the constraints the model declares would produce.
//!
//! Every case drives a real restJson1 request through the router the emulator mounts, so what
//! is asserted is the answer a `batch` client reads, and every test asserts a RULE over a
//! table of inputs rather than one request.
//!
//! The rules under test:
//!
//! * the tag map is an OPTIONAL member of every operation of Batch's own control plane
//!   (`smithy_query(query="operation", operation="CreateComputeEnvironment")` — `tags` is
//!   `@required` only on the tagging endpoint's own write), so a request carrying it EMPTY is
//!   a request that supplies no tags: it is accepted, the resource is created with no tags,
//!   and both tag surfaces report an empty map for it;
//! * a `tags` map past the maximum `TagrisTagsMap` declares is refused by the layer that owns
//!   the tag map — under that layer's own code, in its one fixed sentence naming the maximum —
//!   and nothing is created; a map AT the maximum is accepted and round-trips on both tag
//!   surfaces;
//! * a value outside the published range of `UpdatePolicy$jobExecutionTimeoutMinutes`
//!   (`@range(min: 1, max: 7200)`) is refused, at either end, with the modelled
//!   `ClientException` carrying that member's own BARE sentence, and the stored update policy
//!   is left as it was; each bound itself is accepted and stored, and a policy that states no
//!   timeout — the member absent, or the zero an unset integer carries — is accepted and
//!   stored holding the timeout the member's doc defaults it to;
//! * a service environment is CREATED enabled: a create that states any other state is
//!   refused with the modelled `ClientException` and the enveloped sentence stating the rule,
//!   and stores nothing, while the enabled state — stated or defaulted — is accepted;
//! * `networkConfiguration` is a Fargate parameter ("jobs that are running on Amazon EC2
//!   resources must not specify this parameter"), so a multi-node node range's container is
//!   refused for CARRYING the member, whatever it holds, and no revision is registered; the
//!   same node range without it registers;
//! * a listing's `jobStatus` selects the same jobs in any case — every declared status in
//!   several spellings answers the page the declared spelling answers — while a status that is
//!   no declared value in any case is refused with the sentence naming the status it rejected
//!   and the statuses the member admits.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::ops::types::shared_types;
use service_com_amazonaws_batch_awsbatchv20160810::state::{self, limits};

use crate::job_lifecycle::{
    batch_service_role, compute_environment, container_properties, error_code, error_message,
    job_definition, job_queue, Batch,
};
use crate::refusal_contract::enveloped;
use crate::resource_tags::listed;

/// The modelled error code every client refusal of this service's own operations carries.
/// Source: `smithy_query(query="operation", …)` — every Batch operation declares exactly
/// `ClientException` (HTTP 400) and `ServerException` (HTTP 500), so no other code is a
/// response one of them can produce.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The only `ServiceEnvironmentType` the model declares
/// (`smithy_query(query="shape", shape="ServiceEnvironmentType")`).
const ENVIRONMENT_TYPE: &str = "SAGEMAKER_TRAINING";

/// `count` distinct tags, as the `tags` member of a request.
fn tags(count: usize) -> Value {
    json!((0..count)
        .map(|index| (format!("key-{index}"), json!(format!("value-{index}"))))
        .collect::<serde_json::Map<String, Value>>())
}

/// Assert a refusal is the modelled `ClientException` (400) whose message is `detail` inside
/// Batch's frontend envelope.
fn assert_enveloped(case: &str, status: u16, body: &Value, detail: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        CLIENT_EXCEPTION,
        "case {case:?}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
    );
    let (stated, _request_id) = enveloped(case, &error_message(body));
    assert_eq!(
        stated, detail,
        "case {case:?}: expected the envelope to state {detail:?}, got {stated:?}"
    );
}

/// The one `ComputeEnvironmentDetail` for `name`.
async fn described_environment(batch: &Batch, name: &str) -> Option<Value> {
    let body = batch
        .ok(
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [name]}),
        )
        .await;
    body["computeEnvironments"]
        .as_array()
        .and_then(|found| found.first().cloned())
}

/// RULE: `tags` arrives on Batch's own control plane as an optional member, so an EMPTY map
/// is a request that supplies no tags — it is accepted, and both tag surfaces then report an
/// empty map for the resource it created.
///
/// The rows differ along WHICH operation carries the map, which is what the rule generalises
/// over; the compute environment is read back through both surfaces because it is the one
/// resource kind every tag reader of this service reports.
#[tokio::test]
async fn an_empty_tag_map_creates_a_resource_with_no_tags() {
    let batch = Batch::new();
    let environment = compute_environment(&batch, "empty-tags-env").await;

    // (case, the operation's URI, the request carrying the empty map, the member its answer
    // names the created resource's ARN in)
    let creates: Vec<(&str, &str, Value, &str)> = vec![
        (
            "CreateComputeEnvironment",
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": "empty-tags-created",
                "type": "UNMANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "tags": {},
            }),
            "computeEnvironmentArn",
        ),
        (
            "CreateJobQueue",
            "/v1/createjobqueue",
            json!({
                "jobQueueName": "empty-tags-queue",
                "priority": 1,
                "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
                "tags": {},
            }),
            "jobQueueArn",
        ),
        (
            "RegisterJobDefinition",
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": "empty-tags-def",
                "type": "container",
                "containerProperties": {"image": "busybox"},
                "tags": {},
            }),
            "jobDefinitionArn",
        ),
        (
            "CreateConsumableResource",
            "/v1/createconsumableresource",
            json!({
                "consumableResourceName": "empty-tags-resource",
                "totalQuantity": 1,
                "tags": {},
            }),
            "consumableResourceArn",
        ),
        (
            "CreateServiceEnvironment",
            "/v1/createserviceenvironment",
            json!({
                "serviceEnvironmentName": "empty-tags-service-env",
                "serviceEnvironmentType": ENVIRONMENT_TYPE,
                "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
                "tags": {},
            }),
            "serviceEnvironmentArn",
        ),
    ];

    for (case, uri, request, arn_member) in creates {
        let (status, answered) = batch.call(uri, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an empty tag map must be accepted, got {status} {answered}"
        );
        let arn = answered[arn_member].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: expected the created {arn_member}, got {answered}")
        });
        let stored = listed(&batch, case, arn).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: a create carrying an empty tag map must store no tag, got {stored:?}"
        );
    }

    // The resource kind whose own reader also reports a tag map: it reports the map present
    // and empty, never a missing member.
    let detail = described_environment(&batch, "empty-tags-created")
        .await
        .expect("the environment the create answered 200 for");
    assert_eq!(
        detail["tags"],
        json!({}),
        "case the described environment: expected an empty map, got {detail}"
    );
}

/// RULE: a `tags` map past the maximum `TagrisTagsMap` declares is refused with the modelled
/// `ClientException` the operation carrying it declares, stating the count rule Batch's own
/// frontend words inside that frontend's envelope — and nothing is created; a map AT that
/// maximum is accepted and round-trips on both surfaces.
///
/// The rows differ along how far past the maximum the request goes and, at the bound, along
/// nothing but the count — which is what the rule is about.
#[tokio::test]
async fn a_tag_map_past_the_maximum_is_refused_and_creates_nothing() {
    let batch = Batch::new();
    let sentence = state::tag_count_message();

    for count in [
        limits::MAX_TAGS_PER_RESOURCE + 1,
        limits::MAX_TAGS_PER_RESOURCE + 2,
        limits::MAX_TAGS_PER_RESOURCE * 2,
    ] {
        let case = format!("a create carrying {count} tags");
        let name = format!("tag-count-{count}");
        let (status, refused) = batch
            .call(
                "/v1/createcomputeenvironment",
                json!({
                    "computeEnvironmentName": &name,
                    "type": "UNMANAGED",
                    "state": "ENABLED",
                    "serviceRole": batch_service_role(),
                    "tags": tags(count),
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            CLIENT_EXCEPTION,
            "case {case:?}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
        );
        let stated = error_message(&refused);
        let (detail, _request_id) = enveloped(&case, &stated);
        assert_eq!(
            detail, sentence,
            "case {case:?}: expected the envelope to state {sentence:?}, got {stated:?}"
        );
        assert!(
            described_environment(&batch, &name).await.is_none(),
            "case {case:?}: a refused create must store nothing, got a described environment"
        );
    }

    // At the maximum: accepted, and every one of those tags reads back on both surfaces.
    let at_maximum = tags(limits::MAX_TAGS_PER_RESOURCE);
    let created = batch
        .ok(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": "tag-count-at-maximum",
                "type": "UNMANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "tags": at_maximum,
            }),
        )
        .await;
    let arn = created["computeEnvironmentArn"].as_str().unwrap_or_default();
    let stored = listed(&batch, "at the maximum", arn).await;
    assert_eq!(
        stored.len(),
        limits::MAX_TAGS_PER_RESOURCE,
        "case at the maximum: expected {} stored tags, got {stored:?}",
        limits::MAX_TAGS_PER_RESOURCE
    );
    let detail = described_environment(&batch, "tag-count-at-maximum")
        .await
        .expect("the environment the create answered 200 for");
    assert_eq!(
        detail["tags"], at_maximum,
        "case at the maximum: expected the submitted tags back, got {detail}"
    );
}

/// RULE: a `jobExecutionTimeoutMinutes` outside the range the model publishes is refused with
/// that member's own BARE sentence (no frontend envelope at all) and the stored update policy
/// is left as it was; each published bound itself is accepted and stored.
///
/// The rows differ along which END of the range the value is past and how far past it,
/// including the bounds themselves and one past each.
#[tokio::test]
async fn a_job_execution_timeout_outside_its_range_is_refused_and_stores_nothing() {
    let batch = Batch::new();
    let name = "timeout-env";
    batch
        .ok(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": name,
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": {
                    "type": "EC2",
                    "maxvCpus": 4,
                    "subnets": ["subnet-11111111"],
                    "instanceRole": "ecsInstanceRole",
                    "instanceTypes": ["optimal"],
                },
            }),
        )
        .await;
    let expected = state::job_execution_timeout_range_message();

    /// The `updatePolicy.jobExecutionTimeoutMinutes` the environment holds, or `None` when
    /// it holds no update policy at all.
    async fn stored_timeout(batch: &Batch, name: &str) -> Option<i64> {
        described_environment(batch, name)
            .await?
            .get("updatePolicy")?
            .get("jobExecutionTimeoutMinutes")?
            .as_i64()
    }

    // Accepted first, so the refusals below have a stored value to leave untouched: each
    // published bound, and the value the member documents as its default.
    for minutes in [
        state::MIN_JOB_EXECUTION_TIMEOUT_MINUTES,
        30,
        state::MAX_JOB_EXECUTION_TIMEOUT_MINUTES,
    ] {
        let (status, answered) = batch
            .call(
                "/v1/updatecomputeenvironment",
                json!({
                    "computeEnvironment": name,
                    "updatePolicy": {"jobExecutionTimeoutMinutes": minutes},
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {minutes} minutes: a value inside the published range must be accepted, got \
             {status} {answered}"
        );
        assert_eq!(
            stored_timeout(&batch, name).await,
            Some(minutes),
            "case {minutes} minutes: expected the accepted timeout stored"
        );
    }

    // A policy that states NO timeout — the member absent, and the zero an unset integer
    // carries — is accepted and stored holding the timeout the member's doc defaults it to.
    for (case, policy) in [
        (
            "no timeout stated",
            json!({"terminateJobsOnUpdate": true}),
        ),
        (
            "a zero timeout",
            json!({"jobExecutionTimeoutMinutes": 0, "terminateJobsOnUpdate": false}),
        ),
    ] {
        let (status, answered) = batch
            .call(
                "/v1/updatecomputeenvironment",
                json!({"computeEnvironment": name, "updatePolicy": policy}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a policy stating no timeout must be accepted, got {status} \
             {answered}"
        );
        assert_eq!(
            stored_timeout(&batch, name).await,
            Some(state::DEFAULT_JOB_EXECUTION_TIMEOUT_MINUTES),
            "case {case:?}: expected the documented default stored"
        );
    }

    let held = stored_timeout(&batch, name).await;
    for minutes in [
        state::MAX_JOB_EXECUTION_TIMEOUT_MINUTES + 1,
        state::MAX_JOB_EXECUTION_TIMEOUT_MINUTES * 2,
        -1,
        state::MIN_JOB_EXECUTION_TIMEOUT_MINUTES - 100,
    ] {
        let case = format!("{minutes} minutes");
        let (status, refused) = batch
            .call(
                "/v1/updatecomputeenvironment",
                json!({
                    "computeEnvironment": name,
                    "updatePolicy": {"jobExecutionTimeoutMinutes": minutes},
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case}: expected the bare sentence {expected:?}, got {refused}"
        );
        assert_eq!(
            stored_timeout(&batch, name).await,
            held,
            "case {case}: a refused update must leave the stored timeout as it was"
        );
    }
}

/// RULE: a service environment is created ENABLED — a create naming any other state is
/// refused with the enveloped sentence stating the rule and stores nothing — while a create
/// that states the enabled state, or none at all, is accepted.
///
/// The rows differ along how the state is spelled and whether it is stated at all; the
/// refused value is the other state the model's own enum declares, which is the one a caller
/// provisioning an environment to enable later would send.
#[tokio::test]
async fn a_service_environment_is_created_in_the_enabled_state_only() {
    let batch = Batch::new();

    for (case, stated) in [
        ("the state the model's enum declares beside ENABLED", "DISABLED"),
    ] {
        let name = "se-initial-state";
        let (status, refused) = batch
            .call(
                "/v1/createserviceenvironment",
                json!({
                    "serviceEnvironmentName": name,
                    "serviceEnvironmentType": ENVIRONMENT_TYPE,
                    "state": stated,
                    "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
                    "tags": {"team": "batch"},
                }),
            )
            .await;
        assert_enveloped(
            case,
            status,
            &refused,
            state::SERVICE_ENVIRONMENT_CREATED_ENABLED,
        );
        let described = batch
            .ok(
                "/v1/describeserviceenvironments",
                json!({"serviceEnvironments": [name]}),
            )
            .await;
        assert_eq!(
            described["serviceEnvironments"],
            json!([]),
            "case {case:?}: a refused create must store nothing, got {described}"
        );
    }

    // Accepted: the enabled state stated, and the member left out so the documented default
    // applies. Both are created, and each reports that state.
    for (case, stated) in [
        ("the enabled state stated", Some("ENABLED")),
        ("no state at all", None),
    ] {
        let name = format!(
            "se-created-{}",
            stated.unwrap_or("default").to_lowercase()
        );
        let mut request = json!({
            "serviceEnvironmentName": &name,
            "serviceEnvironmentType": ENVIRONMENT_TYPE,
            "capacityLimits": [{"maxCapacity": 1, "capacityUnit": "NUM_INSTANCES"}],
        });
        if let Some(stated) = stated {
            request["state"] = json!(stated);
        }
        let (status, created) = batch.call("/v1/createserviceenvironment", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be accepted, got {status} {created}"
        );
        let described = batch
            .ok(
                "/v1/describeserviceenvironments",
                json!({"serviceEnvironments": [&name]}),
            )
            .await;
        assert_eq!(
            described["serviceEnvironments"][0]["state"].as_str(),
            Some("ENABLED"),
            "case {case:?}: expected the created environment ENABLED, got {described}"
        );
    }
}

/// RULE: a multi-node node range's container may not carry `networkConfiguration` at all —
/// the member is refused for its PRESENCE, in one sentence, whatever it holds — and no
/// revision is registered; the same node range without it registers as revision 1, `ACTIVE`.
///
/// The rows differ along WHAT the member holds: each value `AssignPublicIp` declares, a value
/// outside that enum, the member carrying no `assignPublicIp` at all, and a configuration
/// carrying another of the structure's members — so the refusal cannot be a check of the
/// value.
#[tokio::test]
async fn a_node_ranges_network_configuration_is_refused_for_being_there() {
    let batch = Batch::new();

    /// A multi-node registration whose node range's container carries `configuration`, and
    /// none when it is `None`.
    fn registration(name: &str, configuration: Option<Value>) -> Value {
        let mut container = json!({
            "image": "public.ecr.aws/amazonlinux/amazonlinux:2023",
            "command": ["true"],
            "resourceRequirements": [
                {"type": "VCPU", "value": "1"},
                {"type": "MEMORY", "value": "512"},
            ],
        });
        if let Some(configuration) = configuration {
            container["networkConfiguration"] = configuration;
        }
        json!({
            "jobDefinitionName": name,
            "type": "multinode",
            "nodeProperties": {
                "numNodes": 2,
                "mainNode": 0,
                "nodeRangeProperties": [{"targetNodes": "0:1", "container": container}],
            },
        })
    }

    let mut carried: Vec<(String, Value)> = vec![
        (
            "a value outside AssignPublicIp".to_string(),
            json!({"assignPublicIp": "PUBLIC"}),
        ),
        (
            "no assignPublicIp at all".to_string(),
            json!({}),
        ),
        (
            "another member of the structure".to_string(),
            json!({"interfaceConfigurations": [{"interfaceName": "eth0"}]}),
        ),
    ];
    // Every value the member's own enum declares, so a legal value is refused exactly as an
    // illegal one is. Source: `com.amazonaws.batch#AssignPublicIp`.
    carried.extend(shared_types::ASSIGN_PUBLIC_IP_VALUES.iter().map(|value| {
        (
            format!("the declared value {value}"),
            json!({"assignPublicIp": value}),
        )
    }));

    for (index, (case, configuration)) in carried.into_iter().enumerate() {
        let name = format!("jd-node-network-{index}");
        let (status, refused) = batch
            .call(
                "/v1/registerjobdefinition",
                registration(&name, Some(configuration)),
            )
            .await;
        assert_enveloped(
            &case,
            status,
            &refused,
            state::NETWORK_CONFIGURATION_NOT_FOR_EC2,
        );
        let described = batch
            .ok(
                "/v1/describejobdefinitions",
                json!({"jobDefinitionName": &name}),
            )
            .await;
        assert_eq!(
            described["jobDefinitions"],
            json!([]),
            "case {case:?}: a refused registration must store no revision, got {described}"
        );
    }

    // The same node range WITHOUT the member: registered, revision 1, ACTIVE.
    let registered = batch
        .ok(
            "/v1/registerjobdefinition",
            registration("jd-node-network-none", None),
        )
        .await;
    assert_eq!(
        registered["revision"].as_i64(),
        Some(1),
        "case the node range without the member: expected revision 1, got {registered}"
    );
    let described = batch
        .ok(
            "/v1/describejobdefinitions",
            json!({"jobDefinitionName": "jd-node-network-none"}),
        )
        .await;
    assert_eq!(
        described["jobDefinitions"][0]["status"].as_str(),
        Some("ACTIVE"),
        "case the node range without the member: expected an ACTIVE revision, got {described}"
    );
}

/// RULE: a listing's `jobStatus` selects the same jobs in any case — the page the declared
/// spelling answers — and a status that is no declared value in ANY case is refused with the
/// sentence naming the status it rejected and the statuses the member admits, inside the
/// frontend envelope on the plane that is recorded wrapping it.
///
/// The rows differ along the status (every value each listing's own enum declares), its
/// SPELLING (lower, upper and capitalised), and the listing that carries it — `ListJobs` and
/// `ListServiceJobs`, whose members target different enums. A queue holding a job in a known
/// terminal status is listed last, so what is asserted is the SELECTION each spelling makes
/// and not only that the call was accepted.
#[tokio::test]
async fn a_listings_job_status_selects_in_any_case() {
    let batch = Batch::new();
    let environment = compute_environment(&batch, "status-case-env").await;
    let queue = job_queue(&batch, "status-case-queue", &environment).await;

    // (the listing's URI, the value set its `jobStatus` member's enum declares, whether the
    // refusal of a status outside it is answered inside Batch's frontend envelope — the job
    // plane's listing is recorded wrapping it and the service-job plane's own listing is
    // recorded answering the sentence alone)
    let listings: [(&str, &[&str], bool); 2] = [
        ("/v1/listjobs", shared_types::JOB_STATUS_VALUES, true),
        (
            "/v1/listservicejobs",
            shared_types::SERVICE_JOB_STATUS_VALUES,
            false,
        ),
    ];

    for (uri, declared, enveloped_refusal) in listings {
        for status in declared {
            for spelled in [
                status.to_lowercase(),
                status.to_uppercase(),
                capitalised(status),
            ] {
                let case = format!("{uri} with {spelled:?}");
                let (status_code, body) = batch
                    .call(uri, json!({"jobQueue": &queue, "jobStatus": &spelled}))
                    .await;
                assert_eq!(
                    status_code, 200,
                    "case {case}: a declared status in any case must be accepted, got \
                     {status_code} {body}"
                );
                assert_eq!(
                    body["jobSummaryList"],
                    json!([]),
                    "case {case}: expected the empty page of a queue with no jobs, got {body}"
                );
            }
        }

        // No declared value in any case: refused, naming the status it rejected and the set
        // the member admits.
        for rejected in ["COMPLETED", "completed", "RUNNIN", "RUNNING_"] {
            let case = format!("{uri} with {rejected:?}");
            let (status_code, refused) = batch
                .call(uri, json!({"jobQueue": &queue, "jobStatus": rejected}))
                .await;
            assert_eq!(
                status_code, 400,
                "case {case}: expected HTTP 400, got {status_code} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                CLIENT_EXCEPTION,
                "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {refused}"
            );
            let message = error_message(&refused);
            let stated = if enveloped_refusal {
                enveloped(&case, &message).0
            } else {
                message.clone()
            };
            assert!(
                stated.starts_with(&format!("Invalid job status {rejected}. Valid statuses are [")),
                "case {case}: expected the sentence to name the rejected status, got {stated:?}"
            );
            for value in declared {
                assert!(
                    stated.contains(value),
                    "case {case}: expected the sentence to list {value}, got {stated:?}"
                );
            }
        }
    }

    // A queue that HOLDS a job: every spelling of the status that job is in selects it, and a
    // spelling of another status selects nothing — so what each spelling does is a selection
    // and not just an accepted call. The job is driven to a TERMINAL status, which no later
    // clock-owed move can change, so the listings below cannot race it.
    let (definition, _revision) =
        job_definition(&batch, "status-case-def", container_properties()).await;
    let submitted = batch
        .ok(
            "/v1/submitjob",
            json!({
                "jobName": "status-case-job",
                "jobQueue": &queue,
                "jobDefinition": &definition,
            }),
        )
        .await;
    let job_id = submitted["jobId"].as_str().unwrap_or_default().to_string();
    batch
        .ok(
            "/v1/terminatejob",
            json!({"jobId": &job_id, "reason": "list it by status"}),
        )
        .await;
    let described = batch
        .ok("/v1/describejobs", json!({"jobs": [&job_id]}))
        .await;
    let held = described["jobs"][0]["status"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        held,
        state::JOB_FAILED,
        "case the terminated job: expected a terminal status to list by, got {described}"
    );

    for spelled in [
        held.to_lowercase(),
        held.to_uppercase(),
        capitalised(&held),
    ] {
        let case = format!("the queue's {spelled:?} jobs");
        let listed = batch
            .ok("/v1/listjobs", json!({"jobQueue": &queue, "jobStatus": &spelled}))
            .await;
        let ids: Vec<&str> = listed["jobSummaryList"]
            .as_array()
            .map(|summaries| {
                summaries
                    .iter()
                    .filter_map(|summary| summary["jobId"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            ids,
            vec![job_id.as_str()],
            "case {case}: expected the job that is in that status, got {listed}"
        );
    }
    // Another status, in any case, selects nothing — the folding resolves a status, it does
    // not widen the selection.
    for spelled in [
        state::JOB_SUCCEEDED.to_lowercase(),
        state::JOB_SUCCEEDED.to_string(),
    ] {
        let listed = batch
            .ok("/v1/listjobs", json!({"jobQueue": &queue, "jobStatus": &spelled}))
            .await;
        assert_eq!(
            listed["jobSummaryList"],
            json!([]),
            "case the queue's {spelled:?} jobs: expected no job of another status, got {listed}"
        );
    }
}

/// `value` with its first character upper-cased and the rest lower-cased — a spelling no enum
/// of this model declares, so it exercises the case-folding and nothing else.
fn capitalised(value: &str) -> String {
    let mut spelled = value.to_lowercase();
    spelled.replace_range(..1, &value[..1].to_uppercase());
    spelled
}
