// SPDX-License-Identifier: CC0-1.0

//! The network-migration pipeline's reported state, end to end over HTTP: how this
//! service carries an INSTANT, which optional settings a read reports, what a mapping
//! run's PROGRESS says, and how an execution's status follows the work a `Start*` call
//! began.
//!
//! The rules under test, each asserted over the class it holds for rather than over one
//! recorded request:
//!
//! 1. Every `smithy.api#Timestamp` member this service answers is the epoch-seconds NUMBER
//!    restJson1 carries one as — the model declares no `@timestampFormat` on any of them —
//!    published at MILLISECOND granularity, never at the host clock's own finer resolution,
//!    so a client reads back exactly the instant the service reported. The rows span the
//!    surfaces that carry one: a definition's create and read, an execution listing and a
//!    mapping listing, and both the instant a record was created at and the instant work
//!    ended at.
//! 2. An optional enum member the service maintains no value of its own for is reported
//!    exactly as the request named it, and is ABSENT from every read when the request named
//!    none: a caller can tell "no deployment target chosen" from one it chose. The rows
//!    span the modelled `TargetDeployment` values and the absence.
//! 3. A mapping summary reports the run's `statusDetails` and its `progress`: the steps the
//!    run is made of, each with the status its share of the run's span gives it, and the
//!    segment counts on the step that translates them — counted from the source
//!    configurations the definition names. The rows span that count.
//! 4. An execution's status follows the work of the stage it is at: `PENDING` until
//!    something starts one, `STARTED` while that work is in flight, and `SUCCEEDED` once the
//!    clock reaches the instant it is due to have finished — and the stage and the activity
//!    are those of the run that was started, code generation included. The rows span the
//!    stages a `Start*` operation of the pipeline leaves.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the service's state
//! back through its own operations. The store is reached directly only to move the clock
//! past an instant a stored record owes — waiting for it would make the outcome depend on
//! how fast the host runs — and to prove a start recorded state rather than computing an
//! answer.
//!
//! The harness (`Mgn`, the account constants) is the one `application_lifecycle.rs`
//! defines; the definition and execution helpers are the ones
//! `network_migration_mapping_start.rs` defines.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};
use crate::network_migration_mapping_start::{
    execution_id_of, is_uuid_shaped, job_id_of, staged_execution, start_mapping, uuid_shaped,
    START_MAPPING_SUCCESS,
};

/// The modelled `http.uri` of each operation this suite drives, without the leading slash
/// the harness adds.
const CREATE_DEFINITION: &str = "network-migration/CreateNetworkMigrationDefinition";
const GET_DEFINITION: &str = "network-migration/GetNetworkMigrationDefinition";
const LIST_EXECUTIONS: &str = "network-migration/ListNetworkMigrationExecutions";
const LIST_MAPPINGS: &str = "network-migration/ListNetworkMigrationMappings";
const LIST_CODE_GENERATIONS: &str = "network-migration/ListNetworkMigrationCodeGenerations";
const START_CODE_GENERATION: &str = "network-migration/StartNetworkMigrationCodeGeneration";

/// The status `StartNetworkMigrationCodeGeneration` answers a success with: `201 Created`,
/// the status the service sends for the code-generation job the call creates, as the
/// mapping start answers for the job IT creates. The model's `@http` code for the operation
/// is 202, and what the service sends is the contract a client branching on the exact 2xx
/// reads.
const START_CODE_GENERATION_SUCCESS: u16 = 201;

/// The `ExecutionStatus` values this suite names. Source:
/// `smithy_query(query="shape",shape="ExecutionStatus")` → `values`.
const PENDING: &str = "PENDING";
const STARTED: &str = "STARTED";
const SUCCEEDED: &str = "SUCCEEDED";

/// The `ExecutionStage` / `ExecutionStageActivity` values this suite names, from the same
/// source (`ExecutionStage.values`, `ExecutionStageActivity.values`).
const STAGE_MAPPING: &str = "MAPPING";
const STAGE_CODE_GENERATION: &str = "CODE_GENERATION";

/// The `NetworkMigrationJobStatus` values a step of a run moves through. Source:
/// `smithy_query(query="shape",shape="NetworkMigrationJobStatus")` → `values`.
const JOB_STATUSES: [&str; 4] = ["PENDING", "STARTED", "SUCCEEDED", "FAILED"];

/// The steps a MAPPING run reports, in the order it runs them, and whether the segment
/// counters belong to each. Source: the progress this service answers a mapping listing
/// with (`crate::state::MAPPING_JOB_STEPS`), stated here from the wire side.
const MAPPING_STEPS: [(&str, bool); 5] = [
    ("Preparing", false),
    ("Translating", true),
    ("Linking Segments", false),
    ("Validating", false),
    ("Saving", false),
];

/// The steps a CODE-GENERATION run reports before the ones named after an output format,
/// likewise (`crate::state::code_generation_job_steps`).
const CODE_GENERATION_LEADING_STEPS: [(&str, bool); 3] = [
    ("Preparing", false),
    ("Loading Segments", true),
    ("Splitting Segments", false),
];

/// The three steps a code-generation run reports for the output format labelled `label`,
/// which is the modelled `CodeGenerationOutputFormatType` value with its underscores as
/// spaces (`CDK_L1` → `CDK L1`).
fn code_generation_format_steps(label: &str) -> Vec<(String, bool)> {
    vec![
        (format!("Generating {label}"), true),
        (format!("Synthesizing {label}"), true),
        (format!("Saving {label}"), false),
    ]
}

/// The whole step list a code-generation run of `labels` reports, in order.
fn code_generation_steps(labels: &[&str]) -> Vec<(String, bool)> {
    let mut steps: Vec<(String, bool)> = CODE_GENERATION_LEADING_STEPS
        .iter()
        .map(|(name, counted)| ((*name).to_string(), *counted))
        .collect();
    for label in labels {
        steps.extend(code_generation_format_steps(label));
    }
    steps
}

/// The step list a mapping run reports, in the same form.
fn mapping_steps() -> Vec<(String, bool)> {
    MAPPING_STEPS
        .iter()
        .map(|(name, counted)| ((*name).to_string(), *counted))
        .collect()
}

/// Assert that `item`'s `progress` is the one a run of `expected` steps working on
/// `segments` segments reports: as many steps as it says it has, the stage's own names in
/// order, and the segment counters on the steps that work on segments and on no others.
/// `finished` says whether the clock has reached the instant the run's work is due to have
/// finished, which every step of the run has succeeded by.
fn assert_progress(case: &str, item: &Value, expected: &[(String, bool)], segments: u64, finished: bool) {
    let progress = &item["progress"];
    assert_eq!(
        progress["totalStepCount"].as_u64(),
        Some(expected.len() as u64),
        "case {case:?}: totalStepCount must be the number of steps the run has, got {progress:?}"
    );
    let steps = progress["steps"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no steps array in {progress:?}"));
    assert_eq!(
        steps
            .iter()
            .map(|step| step["name"].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>(),
        expected
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>(),
        "case {case:?}: the steps must be the stage's own, in order, got {steps:?}"
    );
    for (step, (name, counted)) in steps.iter().zip(expected.iter()) {
        let status = step["status"].as_str().unwrap_or_default();
        assert!(
            JOB_STATUSES.contains(&status),
            "case {case:?}: step {name:?} must carry a modelled status, got {step:?}"
        );
        if finished {
            assert_eq!(
                status, SUCCEEDED,
                "case {case:?}: step {name:?} must have succeeded with the run, got {step:?}"
            );
        }
        assert_eq!(
            step["totalSegmentCount"].is_null(),
            !counted,
            "case {case:?}: the segment counters belong to the segment steps alone, and \
             {name:?} is {}one of them, got {step:?}",
            if *counted { "" } else { "not " }
        );
        if !counted {
            assert!(
                step["runningSegmentCount"].is_null()
                    && step["succeededSegmentCount"].is_null()
                    && step["failedSegmentCount"].is_null(),
                "case {case:?}: step {name:?} works on no segments, so it reports no counter \
                 at all, got {step:?}"
            );
            continue;
        }
        assert_eq!(
            (
                step["totalSegmentCount"].as_u64(),
                step["failedSegmentCount"].as_u64()
            ),
            (Some(segments), Some(0)),
            "case {case:?}: step {name:?} must count the run's segments, none of them failed, \
             got {step:?}"
        );
        let running = step["runningSegmentCount"].as_u64().unwrap_or_default();
        let succeeded = step["succeededSegmentCount"].as_u64().unwrap_or_default();
        if finished {
            assert_eq!(
                (running, succeeded),
                (0, segments),
                "case {case:?}: a finished run reports every segment of {name:?} as succeeded, \
                 got {step:?}"
            );
        } else {
            assert!(
                running + succeeded <= segments,
                "case {case:?}: no more segments may be running or done than step {name:?} \
                 works on, got {step:?}"
            );
        }
    }
}

/// The `statusDetails` a run that had nothing to report carries: the empty list of detail
/// entries.
const NO_STATUS_DETAILS: &str = "[]";

/// The `SourceEnvironment` values the rows below name, two of the catalog the model
/// declares (`smithy_query(query="shape",shape="SourceEnvironment")`: NSX | VSPHERE |
/// FORTIGATE_FIREWALL | PALO_ALTO_FIREWALL | CISCO_ACI | LOGICAL_MODEL | MODELIZE_IT |
/// AWS_DISCOVERY_COLLECTOR | MIGRATION_PLANNING_ARTIFACTS | F5_BIGIP).
const SOURCE_ENVIRONMENTS: [&str; 2] = ["NSX", "VSPHERE"];

/// A create request for a definition naming `sources` source configurations.
fn definition_request(name: &str, sources: usize) -> Value {
    let configurations: Vec<Value> = (0..sources)
        .map(|index| {
            json!({
                "sourceEnvironment": SOURCE_ENVIRONMENTS[index % SOURCE_ENVIRONMENTS.len()],
                "sourceS3Configuration": {
                    "s3Bucket": "source-exports",
                    "s3BucketOwner": EMULATOR_ACCOUNT,
                    "s3Key": format!("exports/source-{index}.json"),
                },
            })
        })
        .collect();
    let mut request = json!({
        "name": name,
        "targetS3Configuration": {
            "s3Bucket": "migration-artifacts",
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {
            "topology": "HUB_AND_SPOKE",
            "inboundCidr": "10.0.0.0/16",
            "outboundCidr": "100.64.2.0/24",
            "inspectionCidr": "100.64.1.0/24",
        },
    });
    if sources > 0 {
        request["sourceConfigurations"] = json!(configurations);
    }
    request
}

/// `CreateNetworkMigrationDefinition`, asserting the modelled 201 and answering the
/// created record.
async fn create_definition(mgn: &Mgn, case: &str, request: &Value) -> Value {
    let (status, created) = mgn.call(CREATE_DEFINITION, request).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateNetworkMigrationDefinition expected 201, got {status} with \
         {created:?}"
    );
    created
}

fn definition_id_of(case: &str, record: &Value) -> String {
    record["networkMigrationDefinitionID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no networkMigrationDefinitionID in {record:?}"))
        .to_string()
}

/// Every mapping job `ListNetworkMigrationMappings` reports for one execution.
async fn mappings(mgn: &Mgn, case: &str, definition_id: &str, execution_id: &str) -> Vec<Value> {
    let (status, listed) = mgn
        .call(
            LIST_MAPPINGS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationMappings expected 200, got {status} with {listed:?}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {listed:?}"))
        .clone()
}

/// Every code-generation job `ListNetworkMigrationCodeGenerations` reports for one
/// execution.
async fn code_generations(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
) -> Vec<Value> {
    let (status, listed) = mgn
        .call(
            LIST_CODE_GENERATIONS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationCodeGenerations expected 200, got {status} with \
         {listed:?}"
    );
    listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {listed:?}"))
        .clone()
}

/// Every job of ONE stage of the pipeline, as that stage's own listing reports it: the
/// code-generation jobs when `code_generation`, the mapping jobs otherwise.
async fn stage_jobs(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    code_generation: bool,
) -> Vec<Value> {
    if code_generation {
        code_generations(mgn, case, definition_id, execution_id).await
    } else {
        mappings(mgn, case, definition_id, execution_id).await
    }
}

/// Move the clock past the instant a mapping job's work is due to have finished, and past
/// the instant the execution it runs for owes its completion at, so a read reports the run
/// as done. Rewinding the stored instants is the only way there: waiting for them would
/// make the test's outcome depend on how fast the host runs.
fn finish_mapping_job(mgn: &Mgn, job_id: &str, execution_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let settled = SystemTime::now() - Duration::from_secs(1);
    let job = guard
        .network_migration_mapping_jobs
        .get_mut(job_id)
        .expect("the started mapping job is in the store");
    job.completes_at = settled;
    if let Some(execution) = guard.network_migration_executions.get_mut(execution_id) {
        execution.work_due_at = Some(settled);
    }
}

/// The same, for a code-generation run.
fn finish_code_generation_job(mgn: &Mgn, job_id: &str, execution_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let settled = SystemTime::now() - Duration::from_secs(1);
    let job = guard
        .network_migration_code_generation_jobs
        .get_mut(job_id)
        .expect("the started code-generation job is in the store");
    job.completes_at = settled;
    if let Some(execution) = guard.network_migration_executions.get_mut(execution_id) {
        execution.work_due_at = Some(settled);
    }
}

/// The slack allowed when a reported instant is checked for being a whole number of
/// milliseconds, in milliseconds. Far below the sub-millisecond digits a raw host-clock
/// reading carries, and far above the error of representing fractional epoch seconds as the
/// JSON number the wire carries — and nothing here measures the host.
const MILLISECOND_SLACK: f64 = 0.01;

/// Assert that `member` carries an instant the way this service answers one: the
/// epoch-seconds NUMBER restJson1 carries a `Timestamp` as, holding the millisecond the
/// instant fell in and nothing finer. Answers those seconds.
fn assert_reported_instant(case: &str, member: &str, value: &Value) -> f64 {
    let seconds = value.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be an epoch-seconds number, got {value:?}")
    });
    assert!(
        seconds > 0.0,
        "case {case:?}: {member} must name an instant after the epoch, got {seconds}"
    );
    let millis = seconds * 1_000.0;
    let whole = millis.round();
    assert!(
        (millis - whole).abs() <= MILLISECOND_SLACK,
        "case {case:?}: {member} must be published at millisecond granularity, got {seconds} \
         ({millis} ms, {excess} ms past a whole millisecond)",
        excess = millis - whole
    );
    seconds
}

/// RULE 1: every `Timestamp` member this service answers is an epoch-seconds number at
/// millisecond granularity, on every surface that carries one.
#[tokio::test]
async fn every_reported_instant_is_published_at_millisecond_granularity() {
    let mgn = Mgn::new();
    let case = "a definition, its execution and its mapping run";
    let created = create_definition(&mgn, case, &definition_request("instants-plan", 1)).await;
    let definition_id = definition_id_of(case, &created);

    for member in ["createdAt", "updatedAt"] {
        assert_reported_instant(&format!("{case} / the create"), member, &created[member]);
    }

    let (status, fetched) = mgn
        .call(
            GET_DEFINITION,
            &json!({"networkMigrationDefinitionID": definition_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetNetworkMigrationDefinition expected 200, got {status} with {fetched:?}"
    );
    for member in ["createdAt", "updatedAt"] {
        assert_reported_instant(&format!("{case} / the read"), member, &fetched[member]);
    }
    // The read answers the stored record: every member the create answered, plus the
    // deployment target the definition is maintained under, which the create itself states
    // only as the request stated it (see `a_target_deployment_is_echoed_by_the_create_and_
    // maintained_on_the_record` below, and `network_migration_definition_target_deployment.rs`
    // for the rule over its whole class).
    let mut stored = created.clone();
    stored["targetDeployment"] = json!("SINGLE_ACCOUNT");
    assert_eq!(
        fetched, stored,
        "case {case:?}: a read must answer the stored record, got {fetched:?}"
    );

    let staged = staged_execution(&mgn, case, &definition_id).await;
    let execution_id = execution_id_of(case, &staged);
    for member in ["createdAt", "updatedAt"] {
        assert_reported_instant(
            &format!("{case} / the execution listing"),
            member,
            &staged[member],
        );
    }

    let (status, started) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got \
         {status} with {started:?}"
    );
    let job_id = job_id_of(case, &started);

    // A run still in flight reports the instant it was created at and no end instant; one
    // the clock has carried to its due instant reports both.
    let running = mappings(&mgn, case, &definition_id, &execution_id).await;
    let item = running.first().expect("the started run is listed");
    let created_at = assert_reported_instant(
        &format!("{case} / the mapping listing, in flight"),
        "createdAt",
        &item["createdAt"],
    );
    assert!(
        item["endedAt"].is_null(),
        "case {case:?}: a run in flight has not ended, got {:?}",
        item["endedAt"]
    );

    finish_mapping_job(&mgn, &job_id, &execution_id);
    let settled = mappings(&mgn, case, &definition_id, &execution_id).await;
    let item = settled.first().expect("the finished run is listed");
    assert_reported_instant(
        &format!("{case} / the mapping listing, settled"),
        "endedAt",
        &item["endedAt"],
    );
    // The instant the run was created at does not move because the run ended.
    // (The two are not ordered here: the instant the run's completion is owed at was
    // rewound above, which is what makes it due at all.)
    let created_again = assert_reported_instant(
        &format!("{case} / the mapping listing, settled"),
        "createdAt",
        &item["createdAt"],
    );
    assert_eq!(
        created_again, created_at,
        "case {case:?}: the instant the run was created at must not move, got {created_again}"
    );
}

/// RULE 2: the CREATE reports `targetDeployment` exactly as the request named it — leaving
/// the member out where it named none — while the definition is maintained under a deployment
/// target either way, which every later read of it reports.
#[tokio::test]
async fn a_target_deployment_is_echoed_by_the_create_and_maintained_on_the_record() {
    // The modelled values plus the absence
    // (`smithy_query(query="shape",shape="TargetDeployment")`: SINGLE_ACCOUNT |
    // MULTI_ACCOUNT).
    for (case, named) in [
        ("the request named none", None),
        ("the request named SINGLE_ACCOUNT", Some("SINGLE_ACCOUNT")),
        ("the request named MULTI_ACCOUNT", Some("MULTI_ACCOUNT")),
    ] {
        // One emulator per row: the create is `@idempotent` with no token, so two rows
        // whose members agreed would share one record.
        let mgn = Mgn::new();
        let mut request = definition_request("deployment-plan", 0);
        if let Some(named) = named {
            request["targetDeployment"] = json!(named);
        }
        // The create states the member exactly as the request did, so a request that named
        // none is answered without it.
        let want = match named {
            Some(named) => json!(named),
            None => Value::Null,
        };
        // The definition is maintained under a deployment target whether or not the request
        // named one: a definition created without one is a single-account one, which is what
        // every later read of it reports.
        let maintained = json!(named.unwrap_or("SINGLE_ACCOUNT"));

        let created = create_definition(&mgn, case, &request).await;
        let definition_id = definition_id_of(case, &created);
        assert_eq!(
            created["targetDeployment"], want,
            "case {case:?}: the create must report targetDeployment as {want:?}, got {:?}",
            created["targetDeployment"]
        );

        let (status, fetched) = mgn
            .call(
                GET_DEFINITION,
                &json!({"networkMigrationDefinitionID": definition_id}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkMigrationDefinition expected 200, got {status} with \
             {fetched:?}"
        );
        assert_eq!(
            fetched["targetDeployment"], maintained,
            "case {case:?}: the read must report targetDeployment as {maintained:?}, got {:?}",
            fetched["targetDeployment"]
        );

        // The settings the service maintains are reported whether or not the request named
        // them, and an update that names none of them keeps every one.
        // (`ListNetworkMigrationDefinitions` is not asserted here: its
        // `NetworkMigrationDefinitionSummary` declares neither member —
        // `smithy_query(query="shape",shape="NetworkMigrationDefinitionSummary")`.)
        assert_eq!(
            created["vpcProvisioningStrategy"].as_str(),
            Some("CREATE_NEW"),
            "case {case:?}: the maintained provisioning strategy must be reported, got {:?}",
            created["vpcProvisioningStrategy"]
        );

        // A PARTIAL update — one naming only an unrelated member — leaves the deployment
        // target exactly as the create left it.
        let (status, updated) = mgn
            .call(
                "network-migration/UpdateNetworkMigrationDefinition",
                &json!({
                    "networkMigrationDefinitionID": definition_id,
                    "description": "a partial update that names nothing else",
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateNetworkMigrationDefinition expected 200, got {status} with \
             {updated:?}"
        );
        assert_eq!(
            updated["targetDeployment"], maintained,
            "case {case:?}: the partial update must report targetDeployment as {maintained:?}, \
             got {:?}",
            updated["targetDeployment"]
        );
    }
}

/// RULE 3: a job summary reports the run's `statusDetails` and the progress of the steps of
/// ITS OWN stage — the stage's step names in order, `totalStepCount` the number of steps
/// reported, and the segment counters on the steps that work on the run's segments and on
/// no others.
///
/// The rows span the stages a job of this pipeline belongs to, and what each stage's step
/// list follows: the number of source configurations the definition names, which the
/// segments are counted from, and the output formats a code-generation run was asked for,
/// which it names three of its steps after.
#[tokio::test]
async fn a_job_summary_reports_the_step_progress_of_its_own_stage() {
    for (case, sources, formats) in [
        (
            "a mapping run of a definition naming no source configuration",
            0usize,
            None,
        ),
        (
            "a mapping run of a definition naming two source configurations",
            2,
            None,
        ),
        (
            "a code-generation run of one output format",
            1,
            Some(vec!["CDK_L1"]),
        ),
        (
            "a code-generation run of two output formats",
            2,
            Some(vec!["CDK_L2", "TERRAFORM"]),
        ),
        (
            "a code-generation run of no output format",
            1,
            Some(Vec::new()),
        ),
    ] {
        let mgn = Mgn::new();
        let created =
            create_definition(&mgn, case, &definition_request("progress-plan", sources)).await;
        let definition_id = definition_id_of(case, &created);
        let execution_id = execution_id_of(
            case,
            &staged_execution(&mgn, case, &definition_id).await,
        );

        // A definition nothing has run reports no job at all: the progress below is the
        // run's, not something a read invents.
        assert!(
            mappings(&mgn, case, &definition_id, &execution_id)
                .await
                .is_empty()
                && code_generations(&mgn, case, &definition_id, &execution_id)
                    .await
                    .is_empty(),
            "case {case:?}: an execution nothing ran for must be listed no job"
        );

        let (status, started) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
        assert_eq!(
            status, START_MAPPING_SUCCESS,
            "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got \
             {status} with {started:?}"
        );
        let mapping_job = job_id_of(case, &started);
        assert!(
            is_uuid_shaped(&mapping_job),
            "case {case:?}: jobID must be in the modelled shape, got {mapping_job:?}"
        );

        // Which stage's job this row reads, the steps it must report, and how the run is
        // carried to its due instant.
        let code_generation = formats.is_some();
        let expected = match formats.as_ref() {
            None => mapping_steps(),
            Some(formats) => {
                // The code-generation stage runs on a mapped execution, so the mapping run
                // is carried to its due instant first.
                finish_mapping_job(&mgn, &mapping_job, &execution_id);
                let (status, generated) = mgn
                    .call(
                        START_CODE_GENERATION,
                        &json!({
                            "networkMigrationDefinitionID": definition_id,
                            "networkMigrationExecutionID": execution_id,
                            "codeGenerationOutputFormatTypes": formats,
                        }),
                    )
                    .await;
                assert_eq!(
                    status, START_CODE_GENERATION_SUCCESS,
                    "case {case:?}: StartNetworkMigrationCodeGeneration expected \
                     {START_CODE_GENERATION_SUCCESS}, got {status} with {generated:?}"
                );
                // The run records the formats it generates in one order, which is the
                // order it names the steps of each after.
                let mut recorded: Vec<&str> = formats.clone();
                recorded.sort_unstable();
                let labels: Vec<String> = recorded
                    .iter()
                    .map(|format| format.replace('_', " "))
                    .collect();
                code_generation_steps(&labels.iter().map(String::as_str).collect::<Vec<_>>())
            }
        };
        // One segment per source configuration the definition names, whatever a run
        // generates code in.
        let segments = sources as u64;
        let job_id = if code_generation {
            job_id_of(
                case,
                &stage_jobs(&mgn, case, &definition_id, &execution_id, code_generation)
                    .await
                    .first()
                    .cloned()
                    .unwrap_or(Value::Null),
            )
        } else {
            mapping_job.clone()
        };

        // While the run is in flight the steps carry the statuses their shares of the span
        // give them, each one a value the model declares.
        let item = stage_jobs(&mgn, case, &definition_id, &execution_id, code_generation)
            .await
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the started run must be listed"));
        assert_eq!(
            item["statusDetails"].as_str(),
            Some(NO_STATUS_DETAILS),
            "case {case:?}: statusDetails must report the run's detail entries, got {:?}",
            item["statusDetails"]
        );
        assert_progress(case, &item, &expected, segments, false);

        // Once the clock reaches the instant the run's work is due to have finished, every
        // step has succeeded and every segment it worked on is reported as succeeded.
        if code_generation {
            finish_code_generation_job(&mgn, &job_id, &execution_id);
        } else {
            finish_mapping_job(&mgn, &job_id, &execution_id);
        }
        let item = stage_jobs(&mgn, case, &definition_id, &execution_id, code_generation)
            .await
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the finished run must be listed"));
        assert_eq!(
            item["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: a run the clock carried to its due instant has succeeded, got \
             {item:?}"
        );
        assert_progress(case, &item, &expected, segments, true);

        // Reading changes nothing a later caller sees.
        let again = stage_jobs(&mgn, case, &definition_id, &execution_id, code_generation).await;
        assert_eq!(
            again.first().cloned().unwrap_or(Value::Null),
            item,
            "case {case:?}: a second listing must answer the same summary, got {again:?}"
        );
    }
}

/// RULE 4: the status an execution reports follows the work of the stage it is at, and the
/// stage and the activity are those of the run that was started — code generation
/// included.
#[tokio::test]
async fn an_executions_status_follows_the_work_of_the_stage_it_is_at() {
    let case = "a mapped execution, then a code-generation run";
    let mgn = Mgn::new();
    let created = create_definition(&mgn, case, &definition_request("pipeline-plan", 1)).await;
    let definition_id = definition_id_of(case, &created);
    let staged = staged_execution(&mgn, case, &definition_id).await;
    let execution_id = execution_id_of(case, &staged);

    // Nothing has started it: the staged execution waits at the pipeline's first stage.
    assert_eq!(
        (
            staged["status"].as_str(),
            staged["stage"].as_str(),
            staged["activity"].as_str()
        ),
        (Some(PENDING), Some(STAGE_MAPPING), Some(STAGE_MAPPING)),
        "case {case:?}: a staged execution waits at the first stage, got {staged:?}"
    );

    // The mapping run: in flight, then carried to its due instant.
    let (_, started) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
    let mapping_job = job_id_of(case, &started);
    let running = staged_execution(&mgn, case, &definition_id).await;
    assert_eq!(
        (
            running["status"].as_str(),
            running["stage"].as_str(),
            running["activity"].as_str()
        ),
        (Some(STARTED), Some(STAGE_MAPPING), Some(STAGE_MAPPING)),
        "case {case:?}: a run in flight reports STARTED at its stage, got {running:?}"
    );
    finish_mapping_job(&mgn, &mapping_job, &execution_id);
    let mapped = staged_execution(&mgn, case, &definition_id).await;
    assert_eq!(
        (
            mapped["status"].as_str(),
            mapped["stage"].as_str(),
            mapped["activity"].as_str()
        ),
        (Some(SUCCEEDED), Some(STAGE_MAPPING), Some(STAGE_MAPPING)),
        "case {case:?}: a run the clock carried to its due instant has succeeded, got {mapped:?}"
    );

    // The code-generation run of that mapped execution.
    let request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
        "codeGenerationOutputFormatTypes": ["CDK_L2"],
    });
    let (status, generated) = mgn.call(START_CODE_GENERATION, &request).await;
    assert_eq!(
        status, START_CODE_GENERATION_SUCCESS,
        "case {case:?}: StartNetworkMigrationCodeGeneration expected \
         {START_CODE_GENERATION_SUCCESS}, got {status} with {generated:?}"
    );
    let code_generation_job = job_id_of(case, &generated);
    assert!(
        is_uuid_shaped(&code_generation_job),
        "case {case:?}: jobID must be in the modelled shape, got {code_generation_job:?}"
    );

    // The run is state, not a value computed for the answer: it is stored under the
    // execution it runs, with the formats the request named, and its work is owed at a
    // later instant.
    {
        let store = mgn.store();
        let guard = store.lock();
        let jobs = guard.network_migration_code_generation_jobs_of(
            EMULATOR_ACCOUNT,
            &definition_id,
            &execution_id,
        );
        assert_eq!(
            jobs.len(),
            1,
            "case {case:?}: exactly one code-generation job must be recorded, got {jobs:?}"
        );
        let job = jobs[0];
        assert_eq!(
            job.job_id, code_generation_job,
            "case {case:?}: the stored job must be the one the answer named, got {:?}",
            job.job_id
        );
        assert_eq!(
            job.output_format_types,
            vec!["CDK_L2".to_string()],
            "case {case:?}: the stored formats must be the request's, got {:?}",
            job.output_format_types
        );
        assert!(
            job.completes_at > job.created_at && job.is_running(job.created_at),
            "case {case:?}: the work must take a non-zero span, got {:?} to {:?}",
            job.created_at,
            job.completes_at
        );
    }

    // `@idempotent` with no token: the same request again, while that job runs, answers
    // the job it started.
    let (status, retried) = mgn.call(START_CODE_GENERATION, &request).await;
    assert_eq!(
        (status, job_id_of(case, &retried)),
        (START_CODE_GENERATION_SUCCESS, code_generation_job.clone()),
        "case {case:?}: a retry must answer the job the first call started, got {retried:?}"
    );

    // Round trip: the run is reported by its own reader, as the job the start answered,
    // in flight and then as the generated formats once the clock carried it to its due
    // instant.
    let listed = code_generations(&mgn, case, &definition_id, &execution_id).await;
    assert_eq!(
        listed
            .iter()
            .map(|item| item["jobID"].as_str().unwrap_or_default())
            .collect::<Vec<_>>(),
        vec![code_generation_job.as_str()],
        "case {case:?}: the listing must report the started run, got {listed:?}"
    );
    let item = &listed[0];
    assert_eq!(
        (
            item["networkMigrationExecutionID"].as_str(),
            item["networkMigrationDefinitionID"].as_str(),
            item["status"].as_str(),
            item["statusDetails"].as_str(),
        ),
        (
            Some(execution_id.as_str()),
            Some(definition_id.as_str()),
            Some(STARTED),
            Some(NO_STATUS_DETAILS),
        ),
        "case {case:?}: the run in flight must report its ids and its status, got {item:?}"
    );
    assert!(
        item["endedAt"].is_null() && item["codeGenerationOutputFormatStatusDetailsMap"].is_null(),
        "case {case:?}: a run in flight has generated nothing and has not ended, got {item:?}"
    );

    let generating = staged_execution(&mgn, case, &definition_id).await;
    assert_eq!(
        (
            generating["status"].as_str(),
            generating["stage"].as_str(),
            generating["activity"].as_str()
        ),
        (
            Some(STARTED),
            Some(STAGE_CODE_GENERATION),
            Some(STAGE_CODE_GENERATION)
        ),
        "case {case:?}: the execution must report the code-generation stage it is at, got \
         {generating:?}"
    );

    finish_code_generation_job(&mgn, &code_generation_job, &execution_id);
    let done = staged_execution(&mgn, case, &definition_id).await;
    assert_eq!(
        (
            done["status"].as_str(),
            done["stage"].as_str(),
            done["activity"].as_str()
        ),
        (
            Some(SUCCEEDED),
            Some(STAGE_CODE_GENERATION),
            Some(STAGE_CODE_GENERATION)
        ),
        "case {case:?}: a finished code-generation run leaves the execution SUCCEEDED at that \
         stage, got {done:?}"
    );

    // And its own reader reports the run as having generated the format the request named.
    let listed = code_generations(&mgn, case, &definition_id, &execution_id).await;
    let item = &listed[0];
    assert_eq!(
        (
            item["status"].as_str(),
            item["codeGenerationOutputFormatStatusDetailsMap"]["CDK_L2"]["status"].as_str(),
        ),
        (Some(SUCCEEDED), Some(SUCCEEDED)),
        "case {case:?}: a finished run reports the format it generated, got {item:?}"
    );
    assert_reported_instant(case, "endedAt", &item["endedAt"]);

    // A read changes nothing a later caller sees, and the status filter selects on the
    // status a read reports.
    let again = staged_execution(&mgn, case, &definition_id).await;
    assert_eq!(
        again, done,
        "case {case:?}: a second read must answer the same execution, got {again:?}"
    );
    let (status, filtered) = mgn
        .call(
            LIST_EXECUTIONS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "filters": {"networkMigrationExecutionStatuses": [SUCCEEDED]},
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationExecutions expected 200, got {status} with \
         {filtered:?}"
    );
    assert_eq!(
        filtered["items"].as_array().map(Vec::len),
        Some(1),
        "case {case:?}: the SUCCEEDED filter must select the finished execution, got {filtered:?}"
    );
}

/// RULE 5: the subnets the SERVICE creates for a target network — its `outboundCidr` and
/// its `inspectionCidr` — are blocks handed out of the space the service provisions from,
/// the lowest free one first, so no two definitions of one account hold the same block;
/// a member the caller named is reported exactly as it named it, and the `inboundCidr`, the
/// caller's own addressing, is never chosen for it.
///
/// The rows span which of the two the request names: neither, one, the other, and both
/// beside an inbound plan of another range.
#[tokio::test]
async fn the_service_provisions_the_target_subnets_the_create_names_none_for() {
    // The space the service provisions those subnets from, stated from the spec side:
    // 100.64.0.0/10, the range reserved for addressing a provider assigns (RFC 6598),
    // carved into /24 blocks — `100.64.0.0` through `100.127.255.0`.
    fn provisioned_block(cidr: &str) -> Option<u32> {
        let (address, prefix) = cidr.split_once('/')?;
        if prefix != "24" {
            return None;
        }
        let octets: Vec<u32> = address
            .split('.')
            .map(|octet| octet.parse::<u32>().unwrap_or(u32::MAX))
            .collect();
        match octets.as_slice() {
            [100, second, third, 0] if (64..=127).contains(second) => {
                Some((second - 64) * 256 + third)
            }
            _ => None,
        }
    }

    for (case, named) in [
        ("neither subnet named", json!({})),
        (
            "only the outbound subnet named",
            json!({"outboundCidr": "10.96.8.0/24"}),
        ),
        (
            "only the inspection subnet named",
            json!({"inspectionCidr": "172.16.4.0/22"}),
        ),
        (
            "both named, beside an inbound plan of another range",
            json!({"outboundCidr": "10.87.1.0/24", "inspectionCidr": "10.87.2.0/24"}),
        ),
    ] {
        let mgn = Mgn::new();
        let mut request = definition_request("target-cidr-plan", 1);
        // `definition_request` carries all three CIDRs; the rows decide which of the two
        // the service provisions are named, while the inbound plan stays the caller's.
        let target_network = request["targetNetwork"]
            .as_object_mut()
            .expect("an object target network");
        target_network.remove("outboundCidr");
        target_network.remove("inspectionCidr");
        for (member, value) in named.as_object().expect("an object of named members") {
            request["targetNetwork"][member] = value.clone();
        }

        let created = create_definition(&mgn, case, &request).await;
        let reported = created["targetNetwork"].clone();
        assert_eq!(
            (
                reported["topology"].clone(),
                reported["inboundCidr"].clone()
            ),
            (
                request["targetNetwork"]["topology"].clone(),
                request["targetNetwork"]["inboundCidr"].clone()
            ),
            "case {case:?}: the caller's own plan must be reported as it named it, got \
             {reported:?}"
        );
        for member in ["outboundCidr", "inspectionCidr"] {
            let answered = reported[member].as_str().unwrap_or_default();
            match named[member].as_str() {
                // A subnet the caller named is its own, whatever range it is in.
                Some(carried) => assert_eq!(
                    answered, carried,
                    "case {case:?}: {member} must be the block the request named, got \
                     {answered:?}"
                ),
                // One it named none for is a block of the space the service provisions
                // from — not a value the caller supplied anywhere in the request.
                None => assert!(
                    provisioned_block(answered).is_some(),
                    "case {case:?}: {member} must be a block of the provisioned space, got \
                     {answered:?}"
                ),
            }
        }
        // The two subnets are never one block, however many of them were provisioned.
        assert_ne!(
            reported["outboundCidr"], reported["inspectionCidr"],
            "case {case:?}: the two subnets must be distinct blocks, got {reported:?}"
        );

        // Round trip: the stored record is what a read answers, so the provisioned blocks
        // are state rather than a value computed for the one answer.
        let definition_id = definition_id_of(case, &created);
        let (status, fetched) = mgn
            .call(
                GET_DEFINITION,
                &json!({"networkMigrationDefinitionID": definition_id}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetNetworkMigrationDefinition expected 200, got {status} with \
             {fetched:?}"
        );
        assert_eq!(
            fetched["targetNetwork"], reported,
            "case {case:?}: the read must report the same target network, got {:?}",
            fetched["targetNetwork"]
        );

        // A second definition of the same account is provisioned OTHER blocks: the space
        // is handed out, not defaulted, so two definitions never share a subnet.
        let mut second = request.clone();
        second["name"] = json!("target-cidr-plan-2");
        let other = create_definition(&mgn, case, &second).await;
        for member in ["outboundCidr", "inspectionCidr"] {
            if named[member].is_null() {
                let first_block = provisioned_block(reported[member].as_str().unwrap_or_default());
                let next_block =
                    provisioned_block(other["targetNetwork"][member].as_str().unwrap_or_default());
                assert!(
                    next_block.is_some() && next_block != first_block,
                    "case {case:?}: a second definition must be provisioned another \
                     {member}, got {:?} against {:?}",
                    other["targetNetwork"][member],
                    reported[member]
                );
            }
        }
        // Every block the account now holds is held once.
        let mut blocks: Vec<u32> = [&reported, &other["targetNetwork"]]
            .into_iter()
            .flat_map(|network| {
                ["outboundCidr", "inspectionCidr"]
                    .into_iter()
                    .filter_map(|member| provisioned_block(network[member].as_str()?))
                    .collect::<Vec<_>>()
            })
            .collect();
        let held = blocks.len();
        blocks.sort_unstable();
        blocks.dedup();
        assert_eq!(
            blocks.len(),
            held,
            "case {case:?}: no block of the provisioned space may be handed out twice, got \
             {blocks:?}"
        );

        // `@idempotent` with no token: the same request again answers the definition it
        // created, rather than minting a second one because the service provisioned it a
        // block the request never named.
        let replayed = create_definition(&mgn, case, &request).await;
        assert_eq!(
            replayed, created,
            "case {case:?}: a repeat of the create must answer the stored definition, got \
             {replayed:?}"
        );
    }
}

/// RULE 4, the other half: a code-generation run has nothing to generate from until the
/// execution's stage has completed successfully, so a start before then is refused with the
/// modelled 409 `ConflictException` and records nothing.
///
/// The rows span the states an execution is in before that: nothing started (`PENDING`) and
/// a mapping run still in flight (`STARTED`) — the second of which is also work in flight,
/// which the service words as the conflict it is.
#[tokio::test]
async fn a_code_generation_start_before_the_stage_completed_is_refused() {
    for (case, map_first) in [
        ("nothing has run for the execution", false),
        ("the mapping run is still in flight", true),
    ] {
        let mgn = Mgn::new();
        let created =
            create_definition(&mgn, case, &definition_request("premature-plan", 1)).await;
        let definition_id = definition_id_of(case, &created);
        let execution_id =
            execution_id_of(case, &staged_execution(&mgn, case, &definition_id).await);
        if map_first {
            let (status, started) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
            assert_eq!(
                status, START_MAPPING_SUCCESS,
                "case {case:?}: the mapping start expected {START_MAPPING_SUCCESS}, got {status} \
                 with {started:?}"
            );
        }

        let (status, refused) = mgn
            .call(
                START_CODE_GENERATION,
                &json!({
                    "networkMigrationDefinitionID": definition_id,
                    "networkMigrationExecutionID": execution_id,
                }),
            )
            .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409 while the stage has not completed, got {status} with \
             {refused:?}"
        );
        assert_eq!(
            crate::application_lifecycle::error_code(&refused),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {refused:?}"
        );
        assert_eq!(
            refused["resourceId"].as_str(),
            Some(execution_id.as_str()),
            "case {case:?}: resourceId must name the execution the request addressed, got {:?}",
            refused["resourceId"]
        );
        let message = refused["message"].as_str().unwrap_or_default();
        let expected = if map_first {
            // Work in flight: the service answers the condition the running job IS.
            "A job cannot be started because another job for this execution is currently in \
             progress."
        } else {
            "The previous stage did not complete successfully; unable to start a new job."
        };
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );

        // A refused start records nothing.
        assert!(
            mgn.store()
                .lock()
                .network_migration_code_generation_jobs
                .is_empty(),
            "case {case:?}: a refused start must record no code-generation job"
        );
    }
}

/// The code-generation listing's own contract: it reports the runs of ONE execution of ONE
/// definition of the caller's account, pages them without repeating or dropping one, and
/// refuses what it cannot answer — a definition or an execution the account holds no record
/// of with the modelled 404, a `nextToken` it never issued with the modelled 400.
///
/// The rows span what the cursor generalises over: a page smaller than the selection, the
/// page the token resumes, and the ids a request can name that the account does not hold.
#[tokio::test]
async fn the_code_generation_listing_pages_its_runs_and_refuses_what_it_cannot_answer() {
    let case = "two code-generation runs of one execution";
    let mgn = Mgn::new();
    let created = create_definition(&mgn, case, &definition_request("paged-plan", 1)).await;
    let definition_id = definition_id_of(case, &created);
    let execution_id = execution_id_of(case, &staged_execution(&mgn, case, &definition_id).await);

    // Two runs of the same execution: a stage can be run again once the previous run has
    // finished, so each start follows the one before it being carried to its due instant.
    let (_, mapped) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
    finish_mapping_job(&mgn, &job_id_of(case, &mapped), &execution_id);
    let mut jobs = Vec::new();
    for round in 0..2 {
        let (status, started) = mgn
            .call(
                START_CODE_GENERATION,
                &json!({
                    "networkMigrationDefinitionID": definition_id,
                    "networkMigrationExecutionID": execution_id,
                    // A different format set each round, so the second start is a start
                    // rather than the first one's `@idempotent` retry.
                    "codeGenerationOutputFormatTypes": if round == 0 {
                        vec!["CDK_L2"]
                    } else {
                        vec!["TERRAFORM", "LZA"]
                    },
                }),
            )
            .await;
        assert_eq!(
            status, START_CODE_GENERATION_SUCCESS,
            "case {case:?}: run {round} expected {START_CODE_GENERATION_SUCCESS}, got {status} \
             with {started:?}"
        );
        let job_id = job_id_of(case, &started);
        finish_code_generation_job(&mgn, &job_id, &execution_id);
        jobs.push(job_id);
    }

    // The whole selection, in the order the runs were started.
    let listed = code_generations(&mgn, case, &definition_id, &execution_id).await;
    assert_eq!(
        listed
            .iter()
            .map(|item| item["jobID"].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>(),
        jobs,
        "case {case:?}: the runs must be listed in the order they were started, got {listed:?}"
    );

    // One run per page, following the token to the end: every run exactly once.
    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..jobs.len() {
        let mut request = json!({
            "networkMigrationDefinitionID": definition_id,
            "networkMigrationExecutionID": execution_id,
            "maxResults": 1,
        });
        if let Some(token) = token.as_deref() {
            request["nextToken"] = json!(token);
        }
        let (status, body) = mgn.call(LIST_CODE_GENERATIONS, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: page {page} expected 200, got {status} with {body:?}"
        );
        let items = body["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: page {page} must carry the one run maxResults asked for, got {body:?}"
        );
        paged.push(
            items[0]["jobID"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
        token = body["nextToken"].as_str().map(str::to_string);
        assert_eq!(
            token.is_some(),
            page + 1 < jobs.len(),
            "case {case:?}: page {page} must carry a token exactly while runs remain, got \
             {body:?}"
        );
    }
    assert_eq!(
        paged, jobs,
        "case {case:?}: following the token must report every run exactly once, got {paged:?}"
    );

    // A token this service never issued is no cursor.
    let (status, refused) = mgn
        .call(
            LIST_CODE_GENERATIONS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
                "nextToken": "not-a-token-this-service-issued",
            }),
        )
        .await;
    assert_eq!(
        (status, crate::application_lifecycle::error_code(&refused)),
        (400, "ValidationException"),
        "case {case:?}: an unissued token must be refused, got {status} with {refused:?}"
    );

    // The runs are an execution's, and the execution is a definition's: an id the account
    // holds no record of is a refusal rather than an empty page.
    for (row, definition, execution, resource_type, resource_id) in [
        (
            "a definition no account holds",
            "nmd-zzzzzzzzzzzzzzzzz".to_string(),
            execution_id.clone(),
            "NetworkMigrationDefinition",
            "nmd-zzzzzzzzzzzzzzzzz".to_string(),
        ),
        (
            "an execution the definition does not hold",
            definition_id.clone(),
            uuid_shaped(0xfeed),
            "NetworkMigrationExecution",
            uuid_shaped(0xfeed),
        ),
    ] {
        let (status, body) = mgn
            .call(
                LIST_CODE_GENERATIONS,
                &json!({
                    "networkMigrationDefinitionID": definition,
                    "networkMigrationExecutionID": execution,
                }),
            )
            .await;
        assert_eq!(
            (
                status,
                crate::application_lifecycle::error_code(&body),
                body["resourceType"].as_str().unwrap_or_default().to_string(),
                body["resourceId"].as_str().unwrap_or_default().to_string(),
            ),
            (
                404,
                "ResourceNotFoundException",
                resource_type.to_string(),
                resource_id.clone()
            ),
            "case {row:?}: expected a 404 naming the missing resource, got {status} with {body:?}"
        );
    }
}
