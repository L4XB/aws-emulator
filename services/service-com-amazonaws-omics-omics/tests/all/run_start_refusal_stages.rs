// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the STAGES a `StartRun` is refused at, and the order they run
//! in.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns.
//!
//! The rules under test:
//!
//! * the SERVICE ROLE a request hands this API is authorized before the request's own
//!   members are validated: a `roleArn` the authorization layer cannot resolve to an IAM
//!   role authorizes nobody, so the call is refused by that layer — HTTP 401 with the fixed
//!   sentence `Unauthorized` — rather than by the modelled pattern on the member, whichever
//!   operation handed the role over;
//! * a run is an invocation OF a workflow, so `StartRun` resolves the WORKFLOW before every
//!   other resource the request references: a request naming both an unresolvable workflow
//!   and an unresolvable run group is refused for the workflow, so the resource the refusal
//!   names is the one the caller has to fix first;
//! * a run's parameters come from exactly one source, and a request naming both is refused
//!   with the rule's own two sentences — the rule itself and which member a caller whose
//!   parameters exceed the inline limit is to keep;
//! * what a run runs is named by its workflow or by the run it duplicates, so a request
//!   carrying neither is refused for both members.

use serde_json::{json, Map, Value};

use crate::private_workflow_runs::{
    call, created_id, emulator, error_code, start_run, start_run_body, workflow_for_runs,
};
use crate::run_groups::create_group;

/// The status the layer in front of this API refuses a caller it could not authorize with.
const UNAUTHORIZED_STATUS: u16 = 401;

/// The whole sentence that refusal states, with no member, value or limit in it.
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// What a request naming both forms of its run parameters is refused with: the rule itself
/// and which member a caller whose parameters exceed the inline limit is to keep — fixed
/// text, with nothing of the request in it.
const BOTH_PARAMETER_SOURCES_MESSAGE: &str = "Specify either parameters or parametersUri, \
    not both. Use parametersUri to supply run parameters that exceed the inline size limit.";

/// What a request naming neither the workflow to run nor the run to duplicate is refused
/// with: fixed text naming the two members, and no closing period.
const NO_RUN_TARGET_MESSAGE: &str = "Either a workflow id or a run id is required";

/// A role ARN naming an IAM role, which the authorization layer resolves.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmicsWorkflowRole";

/// A well-formed `WorkflowId` (`^[0-9]+$`, len 1..18) no workflow of this emulator carries.
const ABSENT_WORKFLOW_ID: &str = "9999999999";

/// A well-formed `RunGroupId` (`^[0-9]+$`, len 1..18) no run group of this emulator carries.
const ABSENT_RUN_GROUP_ID: &str = "1234567890";

/// A well-formed `RunCacheId` no run cache of this emulator carries.
const ABSENT_CACHE_ID: &str = "1234509876";

/// An S3 URI satisfying the modelled `RunParametersUri` pattern
/// (`^s3://[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]/.+$`).
const PARAMETERS_URI: &str = "s3://omics-emulator-bucket/params/run-parameters.json";

/// The values a request can hand this API as the role it is to assume, and whether the
/// authorization layer can resolve each one to an IAM role.
///
/// An IAM role is named by `arn:<partition>:iam::<account>:role/<name>`, so a value that is
/// not such an ARN names no role to authorize — whatever the modelled pattern on the member
/// would have made of it.
fn role_values() -> Vec<(&'static str, String, bool)> {
    vec![
        ("an IAM role of this account", ROLE_ARN.to_string(), true),
        (
            "an IAM role in another partition",
            "arn:aws-us-gov:iam::000000000000:role/OmicsWorkflowRole".to_string(),
            true,
        ),
        (
            "an IAM role under a path",
            "arn:aws:iam::000000000000:role/service-role/OmicsWorkflowRole".to_string(),
            true,
        ),
        (
            "a bare role reference",
            "role/sim-probe-omics-role".to_string(),
            false,
        ),
        ("a role name alone", "OmicsWorkflowRole".to_string(), false),
        (
            "an ARN of an IAM user",
            "arn:aws:iam::000000000000:user/Someone".to_string(),
            false,
        ),
        (
            "an ARN of another service's resource",
            "arn:aws:s3:::omics-emulator-bucket/params.json".to_string(),
            false,
        ),
        (
            "an ARN of the shortest form the member's pattern admits",
            "arn:x".to_string(),
            false,
        ),
    ]
}

/// Assert `response` is the authorization layer's own refusal: the status and the one fixed
/// sentence, and nothing of the request echoed into it.
fn assert_unauthorized(case: &str, status: u16, response: &Value, role: &str) {
    assert_eq!(
        status, UNAUTHORIZED_STATUS,
        "case {case:?}: expected {UNAUTHORIZED_STATUS} for a role nothing can authorize, \
         got {status} {response:?}"
    );
    assert_eq!(
        response.get("message").and_then(Value::as_str),
        Some(UNAUTHORIZED_MESSAGE),
        "case {case:?}: expected the layer's own sentence, got {response:?}"
    );
    let rendered = response.to_string();
    assert!(
        !rendered.contains(role),
        "case {case:?}: the refusal must echo nothing of the request, got {response:?}"
    );
}

#[tokio::test]
async fn a_role_that_authorizes_nobody_is_refused_before_the_requests_members_are_read() {
    let router = emulator();
    let workflow_id = workflow_for_runs(&router, "role-authorization").await;

    for (index, (case, role, resolvable)) in role_values().iter().enumerate() {
        let mut extra = Map::new();
        extra.insert("roleArn".to_string(), json!(role));
        let body = start_run_body(
            &workflow_id,
            &format!("role-case-{index}"),
            &Value::Object(extra),
        );
        let (status, response) = start_run(&router, &body).await;
        if !resolvable {
            assert_unauthorized(case, status, &response, role);
            continue;
        }
        assert_eq!(
            status, 201,
            "case {case:?}: a role the layer resolves is served, got {status} {response:?}"
        );
        created_id(case, status, &response);
    }
}

#[tokio::test]
async fn every_operation_handing_this_api_a_role_is_held_to_the_same_rule() {
    let router = emulator();
    let workflow_id = workflow_for_runs(&router, "role-per-operation").await;

    // The role a request hands this API is named by the request body, at the top level for
    // every start that takes one and inside the setting a batch shares between its runs.
    // Source: the `roleArn` member of `StartRunRequest`, `StartReadSetImportJobRequest`,
    // `StartReferenceImportJobRequest` and `DefaultRunSetting`.
    let unresolvable = "role/sim-probe-omics-role";
    let requests: Vec<(&str, &str, String, Value)> = vec![
        (
            "StartRun",
            "POST",
            "/run".to_string(),
            start_run_body(
                &workflow_id,
                "role-op-run",
                &json!({ "roleArn": unresolvable }),
            ),
        ),
        (
            "StartRunBatch, the role inside the shared setting",
            "POST",
            "/runBatch".to_string(),
            json!({
                "requestId": "role-op-batch",
                "defaultRunSetting": {
                    "workflowId": workflow_id,
                    "roleArn": unresolvable,
                },
                "batchRunSettings": { "s3UriSettings": "s3://omics-emulator-bucket/s.json" },
            }),
        ),
        (
            "StartReferenceImportJob",
            "POST",
            "/referencestore/1234567890/importjob".to_string(),
            json!({
                "roleArn": unresolvable,
                "sources": [{ "sourceFile": "s3://omics-emulator-bucket/genome.fasta",
                              "name": "a genome" }],
            }),
        ),
        (
            "StartReadSetImportJob",
            "POST",
            "/sequencestore/1234567890/importjob".to_string(),
            json!({
                "roleArn": unresolvable,
                "sources": [{
                    "sourceFiles": { "source1": "s3://omics-emulator-bucket/reads.fastq" },
                    "sourceFileType": "FASTQ",
                    "subjectId": "subject",
                    "sampleId": "sample",
                }],
            }),
        ),
    ];

    for (case, method, uri, body) in &requests {
        let (status, response) = call(&router, method, uri, Some(body)).await;
        assert_unauthorized(case, status, &response, unresolvable);
    }
}

/// One row of the resolution-order table: the references a `StartRun` names, and the
/// refusal it must answer.
struct ResolutionCase {
    case: &'static str,
    /// The `workflowId` the request names: `None` takes the live one.
    workflow_id: Option<&'static str>,
    /// The members the request adds beside the required three.
    extra: Value,
    /// The status and message the request must be answered with, or `None` for a request
    /// that must be served.
    refusal: Option<(u16, String)>,
}

/// The table: a request naming an unresolvable workflow is refused for the WORKFLOW
/// whatever else it names, and a request whose workflow resolves is refused for whichever
/// other reference does not.
fn resolution_cases(run_group_id: &str) -> Vec<ResolutionCase> {
    // Fixed text around the id the REQUEST carried, which is the only variable part of
    // either sentence.
    let workflow_missing = (404, format!("Workflow {ABSENT_WORKFLOW_ID} not found"));
    vec![
        ResolutionCase {
            case: "neither the workflow nor the run group resolves",
            workflow_id: Some(ABSENT_WORKFLOW_ID),
            extra: json!({ "runGroupId": ABSENT_RUN_GROUP_ID }),
            refusal: Some(workflow_missing.clone()),
        },
        ResolutionCase {
            case: "the workflow does not resolve and the run group does",
            workflow_id: Some(ABSENT_WORKFLOW_ID),
            extra: json!({ "runGroupId": run_group_id }),
            refusal: Some(workflow_missing.clone()),
        },
        ResolutionCase {
            case: "the workflow does not resolve and a cache is named",
            workflow_id: Some(ABSENT_WORKFLOW_ID),
            extra: json!({ "cacheId": ABSENT_CACHE_ID }),
            refusal: Some(workflow_missing.clone()),
        },
        ResolutionCase {
            case: "the workflow does not resolve and a configuration is named",
            workflow_id: Some(ABSENT_WORKFLOW_ID),
            extra: json!({ "configurationName": "a-configuration" }),
            refusal: Some(workflow_missing.clone()),
        },
        ResolutionCase {
            case: "the workflow does not resolve and nothing else is named",
            workflow_id: Some(ABSENT_WORKFLOW_ID),
            extra: json!({}),
            refusal: Some(workflow_missing),
        },
        ResolutionCase {
            case: "the workflow resolves and the run group does not",
            workflow_id: None,
            extra: json!({ "runGroupId": ABSENT_RUN_GROUP_ID }),
            refusal: Some((404, format!("Run group {ABSENT_RUN_GROUP_ID} not found"))),
        },
        ResolutionCase {
            case: "both resolve",
            workflow_id: None,
            extra: json!({ "runGroupId": run_group_id }),
            refusal: None,
        },
    ]
}

#[tokio::test]
async fn the_workflow_is_resolved_before_every_other_resource_a_run_references() {
    let router = emulator();
    let workflow_id = workflow_for_runs(&router, "resolution-order").await;
    let (status, group) = create_group(
        &router,
        &json!({ "requestId": "resolution-order-group", "name": "the group a run joins" }),
    )
    .await;
    let run_group_id = created_id("the group a run joins", status, &group);

    for (index, row) in resolution_cases(&run_group_id).iter().enumerate() {
        let named_workflow = row.workflow_id.unwrap_or(&workflow_id);
        let body = start_run_body(
            named_workflow,
            &format!("resolution-{index}"),
            &row.extra,
        );
        let (status, response) = start_run(&router, &body).await;
        let case = row.case;
        match &row.refusal {
            Some((expected_status, expected_message)) => {
                assert_eq!(
                    status, *expected_status,
                    "case {case:?}: expected {expected_status}, got {status} {response:?}"
                );
                assert_eq!(
                    error_code(&response),
                    "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException, got {response:?}"
                );
                assert_eq!(
                    response.get("message").and_then(Value::as_str),
                    Some(expected_message.as_str()),
                    "case {case:?}: expected the refusal to name the resource the caller \
                     has to fix first, got {response:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: every reference resolves, got {status} {response:?}"
                );
                created_id(case, status, &response);
            }
        }
    }
}

#[tokio::test]
async fn a_run_naming_neither_a_workflow_nor_a_run_to_duplicate_is_refused_for_both_members() {
    let router = emulator();

    // What a run runs is named by `workflowId` (a new run) or by `runId` (a duplicate), so
    // a request carrying neither names nothing to run — whatever else it carries.
    let rows: Vec<(&str, Value)> = vec![
        ("the required members alone", json!({})),
        (
            "a request naming a run group as well",
            json!({ "runGroupId": ABSENT_RUN_GROUP_ID }),
        ),
        (
            "a request naming its parameters as well",
            json!({ "parameters": { "sample": "a-sample" } }),
        ),
        (
            "a request naming a workflow type as well",
            json!({ "workflowType": "PRIVATE" }),
        ),
    ];
    for (index, (case, extra)) in rows.iter().enumerate() {
        let mut body = Map::new();
        body.insert("roleArn".to_string(), json!(ROLE_ARN));
        body.insert(
            "outputUri".to_string(),
            json!("s3://omics-emulator-bucket/runs"),
        );
        body.insert("requestId".to_string(), json!(format!("no-target-{index}")));
        for (member, value) in extra.as_object().expect("extra members are an object") {
            body.insert(member.clone(), value.clone());
        }
        let (status, response) = start_run(&router, &Value::Object(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
        assert_eq!(
            response.get("message").and_then(Value::as_str),
            Some(NO_RUN_TARGET_MESSAGE),
            "case {case:?}: expected the refusal to name both members, got {response:?}"
        );
    }
}

#[tokio::test]
async fn naming_both_parameter_sources_is_refused_with_the_rules_own_sentences() {
    let router = emulator();
    let workflow_id = workflow_for_runs(&router, "parameter-sources").await;

    // The rows differ along the shape of the inline document a request pairs with the file
    // URI, and along the file URI itself: the rule is about which MEMBERS the request set,
    // so the refusal is the same sentence whatever either carries.
    let rows: Vec<(&str, Value, &str)> = vec![
        ("an empty document", json!({}), PARAMETERS_URI),
        (
            "a document of one entry",
            json!({ "sample": "s3://omics-emulator-bucket/sample.fastq" }),
            PARAMETERS_URI,
        ),
        (
            "a nested document",
            json!({ "inputs": { "reads": ["r1", "r2"], "depth": 4 } }),
            "s3://omics-emulator-bucket/a/deeper/key.json",
        ),
        (
            "a document of several entries",
            json!({ "a": 1, "b": false, "c": Value::Null }),
            "s3://omics-emulator-bucket/p.json",
        ),
    ];

    for (index, (case, parameters, parameters_uri)) in rows.iter().enumerate() {
        let body = start_run_body(
            &workflow_id,
            &format!("both-parameter-sources-{index}"),
            &json!({ "parameters": parameters, "parametersUri": parameters_uri }),
        );
        let (status, response) = start_run(&router, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
        assert_eq!(
            response.get("message").and_then(Value::as_str),
            Some(BOTH_PARAMETER_SOURCES_MESSAGE),
            "case {case:?}: expected the rule's own sentences, got {response:?}"
        );
    }

    // Either member alone is served: the refusal is of the PAIR, not of either form.
    for (index, extra) in [
        json!({ "parameters": { "sample": "a-sample" } }),
        json!({ "parametersUri": PARAMETERS_URI }),
    ]
    .iter()
    .enumerate()
    {
        let body = start_run_body(
            &workflow_id,
            &format!("one-parameter-source-{index}"),
            extra,
        );
        let (status, response) = start_run(&router, &body).await;
        assert_eq!(
            status, 201,
            "case {extra:?}: one parameter source is served, got {status} {response:?}"
        );
    }
}
