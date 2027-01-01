// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a workflow RUN really DOES: the objects its tasks' declared
//! command lines write into Amazon S3, and the terminal `RunState` those outcomes produce.
//!
//! THE RULE UNDER TEST: `StartWorkflowRun` "creates a workflow run that executes the tasks
//! defined in your workflow definition", so a run EXECUTES each task of the definition its
//! version snapshotted — the object commands of the AWS CLI in a task's command line are really
//! carried out against the account's own object store as the workflow's execution role, so what
//! such a task writes is readable through Amazon S3's own reads afterwards — and the run's
//! terminal state is derived from what those tasks did: the modelled `SUCCESS` with no
//! `ErrorMessage` when every task completed, and the modelled `FAILED` with an `ErrorMessage`
//! naming the task when one of them could not (its transfer was refused, its operator class
//! cannot be imported, or the connection it names carries no credential).
//!
//! Every test drives the real wire path through the same router the emulator boots, with the
//! Amazon S3 service mounted beside this one on ONE shared engine, because both the definition
//! the run executes and the object the run writes are objects of that service.
//!
//! The table spans what the rule generalises over: the FORM the command writes the object in
//! (an upload from the command's own standard input, an upload of a file the program wrote
//! first, the low-level `put-object` call), what becomes of a transfer the store refuses, and
//! each way a task can be unable to run at all (an operator no package provides, a connection
//! overridden without the Amazon Web Services type). A second test covers the INVARIANT that
//! successive runs of one definition are distinguishable: a command whose key is derived from
//! the run writes one object per run.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::run_execution_outcome::run_to_completion;
use crate::workflow_definition_snapshot::{
    call, create_bucket, create_workflow, definition_router, s3, stage, BUCKET,
};
use service_com_amazonaws_mwaaserverless_amazonmwaaserverless::state::{
    RUN_STATUS_FAILED, RUN_STATUS_SUCCESS, TASK_INSTANCE_STATUS_FAILED,
};

/// The `TaskInstanceStatus` a task that did not complete reports, read off this service's own
/// constants so the suite and the emulator cannot spell it differently.
const TASK_FAILED: &str = TASK_INSTANCE_STATUS_FAILED;

/// One row: a definition whose single task declares an object command, and what a run of it
/// must leave behind.
struct Row {
    case: &'static str,
    /// The definition staged in Amazon S3 — `{bucket}` stands for the bucket every object of
    /// this suite lives in, so the rows name no bucket of their own.
    definition: &'static str,
    /// The `RunState` the run must finish in.
    expected_state: &'static str,
    /// The key the task's command writes, and the bytes the object must then hold — `None`
    /// where the run must leave nothing at that key.
    key: &'static str,
    expected_object: Option<&'static str>,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "an upload from the command's own standard input",
        definition: "tasks:\n  - id: publish\n    \
                     operator: airflow.providers.standard.operators.bash.BashOperator\n    \
                     bash_command: echo produced-by-the-run | aws s3 cp - \
                     s3://{bucket}/out/stream.txt\n",
        expected_state: RUN_STATUS_SUCCESS,
        key: "out/stream.txt",
        expected_object: Some("produced-by-the-run\n"),
    },
    Row {
        case: "an upload of a file the program wrote first",
        definition: "tasks:\n  - id: publish\n    operator: BashOperator\n    \
                     bash_command: |\n      printf 'a,b\\n1,2\\n' > /tmp/report.csv\n      \
                     aws s3 cp /tmp/report.csv s3://{bucket}/out/report.csv\n",
        expected_state: RUN_STATUS_SUCCESS,
        key: "out/report.csv",
        expected_object: Some("a,b\n1,2\n"),
    },
    Row {
        case: "the low-level write of the same object",
        definition: "tasks:\n  - id: publish\n    operator: BashOperator\n    \
                     bash_command: |\n      printf '{\"ok\":true}' > /tmp/doc.json\n      \
                     aws s3api put-object --bucket {bucket} --key out/api.json --body \
                     /tmp/doc.json\n",
        expected_state: RUN_STATUS_SUCCESS,
        key: "out/api.json",
        expected_object: Some("{\"ok\":true}"),
    },
    Row {
        case: "a transfer into a bucket the store does not hold",
        definition: "tasks:\n  - id: publish\n    operator: BashOperator\n    \
                     bash_command: echo nowhere | aws s3 cp - \
                     s3://no-such-bucket-of-this-account/out/absent.txt\n",
        expected_state: RUN_STATUS_FAILED,
        key: "out/absent.txt",
        expected_object: None,
    },
    Row {
        case: "an operator class no installed package provides",
        definition: "tasks:\n  - id: publish\n    \
                     operator: my_company.dags.operators.GhostOperator\n    \
                     bash_command: echo never-ran | aws s3 cp - s3://{bucket}/out/ghost.txt\n",
        expected_state: RUN_STATUS_FAILED,
        key: "out/ghost.txt",
        expected_object: None,
    },
    Row {
        case: "an analytics statement that copies its result into the bucket",
        definition: "tasks:\n  - id: publish\n    \
                     operator: airflow.providers.duckdb.operators.duckdb.DuckDBExecuteQueryOperator\n    \
                     sql: COPY (SELECT 'marked' AS marker) TO 's3://{bucket}/out/marker.csv' \
                     (FORMAT CSV, HEADER)\n",
        expected_state: RUN_STATUS_SUCCESS,
        key: "out/marker.csv",
        expected_object: Some("marker\nmarked\n"),
    },
    Row {
        case: "an analytics statement the engine refuses",
        definition: "tasks:\n  - id: publish\n    \
                     operator: airflow.providers.duckdb.operators.duckdb.DuckDBExecuteQueryOperator\n    \
                     sql: COPY (SELECT * FROM no_such_table) TO 's3://{bucket}/out/absent.csv' \
                     (FORMAT CSV)\n",
        expected_state: RUN_STATUS_FAILED,
        key: "out/absent.csv",
        expected_object: None,
    },
    Row {
        case: "a connection the definition overrode without the aws type",
        definition: "connections:\n  duckdb_default:\n    conn_type: duckdb\ntasks:\n  \
                     - id: publish\n    operator: BashOperator\n    conn_id: duckdb_default\n    \
                     bash_command: echo unsigned | aws s3 cp - s3://{bucket}/out/unsigned.txt\n",
        expected_state: RUN_STATUS_FAILED,
        key: "out/unsigned.txt",
        expected_object: None,
    },
    Row {
        case: "a run whose own credential source the definition overrode",
        definition: "connections:\n  aws_default:\n    conn_type: http\ntasks:\n  \
                     - id: publish\n    operator: BashOperator\n    \
                     bash_command: echo unsigned | aws s3 cp - \
                     s3://{bucket}/out/credentialless.txt\n",
        expected_state: RUN_STATUS_FAILED,
        key: "out/credentialless.txt",
        expected_object: None,
    },
];

/// `definition` with the bucket every object of this suite lives in substituted in.
fn definition_for(definition: &str) -> String {
    definition.replace("{bucket}", BUCKET)
}

/// The object at `key`, as Amazon S3's own read answers it — `None` for a key it holds
/// nothing at.
async fn object(router: &MultiServiceRouter, key: &str) -> Option<String> {
    let (status, body) = s3(router, "GET", &format!("/{BUCKET}/{key}"), &[]).await;
    (status == 200).then(|| String::from_utf8_lossy(&body).to_string())
}

/// Start a run of `arn` and answer its `RunId`.
async fn start(router: &MultiServiceRouter, arn: &str, case: &str) -> String {
    let (status, started) = call(router, "StartWorkflowRun", json!({"WorkflowArn": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected StartWorkflowRun to succeed, got {status} {started:?}"
    );
    started["RunId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a started run has a RunId"))
        .to_string()
}

/// RULE: a run executes the object commands its tasks declare — so what a task writes is
/// readable through Amazon S3 afterwards — and the run's terminal state is the outcome of
/// those tasks.
#[tokio::test]
async fn a_run_performs_the_object_commands_its_tasks_declare() {
    let router = definition_router();
    create_bucket(&router).await;

    // Every run is started FIRST and polled afterwards, so the rows' executions overlap on
    // the one clock they all run on rather than being waited for one after another.
    let mut started = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let key = format!("dags/object-write-{index}.yaml");
        stage(&router, &key, definition_for(row.definition).as_bytes()).await;
        let arn = create_workflow(&router, &format!("objectWrite{index}"), &key).await;
        let run_id = start(&router, &arn, row.case).await;
        started.push((row, arn, run_id));
    }

    for (row, arn, run_id) in started {
        let case = row.case;
        let report = run_to_completion(&router, &arn, &run_id, case).await;
        let detail = &report["RunDetail"];
        assert_eq!(
            detail["RunState"].as_str(),
            Some(row.expected_state),
            "case {case:?}: expected RunState {:?}, got {:?}",
            row.expected_state,
            detail["RunState"]
        );
        // A run that failed names the task it failed on; one that completed reports no reason
        // at all — "this value is null if the run completed successfully".
        if row.expected_state == RUN_STATUS_FAILED {
            let reported = detail["ErrorMessage"].as_str().unwrap_or_default();
            assert!(
                reported.contains("publish"),
                "case {case:?}: the reason the run failed must name the task, got {reported:?}"
            );
        } else {
            assert!(
                detail["ErrorMessage"].is_null(),
                "case {case:?}: a run that completed reports no ErrorMessage, got {:?}",
                detail["ErrorMessage"]
            );
        }
        let held = object(&router, row.key).await;
        assert_eq!(
            held.as_deref(),
            row.expected_object,
            "case {case:?}: expected the object at {:?} to hold {:?}, got {held:?}",
            row.key,
            row.expected_object
        );
    }
}

/// RULE (the invariant): successive runs of ONE definition are distinguishable by what they
/// write, because a task's command is rendered with the run it executes in — so a command whose
/// key names the run adds exactly one object per run, and neither run overwrites the other's.
#[tokio::test]
async fn each_run_of_one_definition_writes_its_own_object() {
    let router = definition_router();
    create_bucket(&router).await;

    // The two spellings a definition names the run with: the template variable Apache
    // Airflow's templates reference publishes, and the environment value its `BashOperator`
    // exports into the task's own environment.
    let rows: &[(&str, &str)] = &[
        (
            "the run named by the template variable",
            "tasks:\n  - id: publish\n    operator: BashOperator\n    \
             bash_command: echo one-run | aws s3 cp - s3://{bucket}/out/{{ run_id }}.txt\n",
        ),
        (
            "the run named by the exported environment value",
            "tasks:\n  - id: publish\n    operator: BashOperator\n    \
             bash_command: echo one-run | aws s3 cp - \
             s3://{bucket}/out/ctx-$AIRFLOW_CTX_DAG_RUN_ID.txt\n",
        ),
    ];
    for (index, (case, definition)) in rows.iter().enumerate() {
        let key = format!("dags/per-run-{index}.yaml");
        stage(&router, &key, definition_for(definition).as_bytes()).await;
        let arn = create_workflow(&router, &format!("perRunOutput{index}"), &key).await;

        let mut run_ids = Vec::new();
        for _ in 0..2 {
            let run_id = start(&router, &arn, case).await;
            // A run started at the same instant as the last would carry the same identifier,
            // which is exactly what this test would then not be testing: the two runs are
            // started one after the other, so their minted identifiers differ.
            assert!(
                !run_ids.contains(&run_id),
                "case {case:?}: two runs of one workflow must have different identifiers, got \
                 {run_id:?} twice"
            );
            run_ids.push(run_id);
        }
        for run_id in &run_ids {
            let report = run_to_completion(&router, &arn, run_id, case).await;
            assert_eq!(
                report["RunDetail"]["RunState"].as_str(),
                Some(RUN_STATUS_SUCCESS),
                "case {case:?}: expected the run to complete, got {:?}",
                report["RunDetail"]
            );
        }
        for run_id in &run_ids {
            let written = match index {
                0 => format!("out/{run_id}.txt"),
                _ => format!("out/ctx-{run_id}.txt"),
            };
            let held = object(&router, &written).await;
            assert_eq!(
                held.as_deref(),
                Some("one-run\n"),
                "case {case:?}: expected run {run_id:?} to have written {written:?}, got \
                 {held:?}"
            );
        }
    }
}

/// RULE: a definition whose declared operator the execution environment cannot import is one no
/// worker can load, so NO task of it runs — every task instance fails, the run fails, and
/// nothing the definition's other tasks would have written is written.
#[tokio::test]
async fn a_definition_that_cannot_be_imported_runs_none_of_its_tasks() {
    let router = definition_router();
    create_bucket(&router).await;
    let definition = definition_for(
        "tasks:\n  - id: writes\n    \
         operator: airflow.providers.duckdb.operators.duckdb.DuckDBExecuteQueryOperator\n    \
         sql: COPY (SELECT 'never' AS marker) TO 's3://{bucket}/out/never.csv' (FORMAT CSV)\n  \
         - id: unimportable\n    operator: my_company.dags.operators.GhostOperator\n",
    );
    stage(&router, "dags/unimportable.yaml", definition.as_bytes()).await;
    let arn = create_workflow(&router, "unimportableDefinition", "dags/unimportable.yaml").await;
    let case = "a definition that cannot be imported";
    let run_id = start(&router, &arn, case).await;
    let report = run_to_completion(&router, &arn, &run_id, case).await;

    assert_eq!(
        report["RunDetail"]["RunState"].as_str(),
        Some(RUN_STATUS_FAILED),
        "expected the run to fail, got {:?}",
        report["RunDetail"]
    );
    let instances =
        crate::run_execution_outcome::instances_by_task(&router, &arn, &run_id, case).await;
    let mut states: Vec<(String, String)> = Vec::new();
    for (task_id, instance_id) in &instances {
        let read = crate::run_execution_outcome::read_task_instance(
            &router,
            &arn,
            &run_id,
            instance_id,
            case,
        )
        .await;
        states.push((
            task_id.clone(),
            read["Status"].as_str().unwrap_or_default().to_string(),
        ));
    }
    states.sort();
    assert_eq!(
        states,
        vec![
            ("unimportable".to_string(), TASK_FAILED.to_string()),
            ("writes".to_string(), TASK_FAILED.to_string()),
        ],
        "expected every task of an unimportable definition to fail, got {states:?}"
    );
    let never = object(&router, "out/never.csv").await;
    assert_eq!(
        never, None,
        "expected no task of an unimportable definition to have written anything, got {never:?}"
    );
}

/// RULE: a connection stored in the run's own environment overrides the one the execution
/// environment provides, so a task using a connection overridden to a type that carries no
/// Amazon Web Services credentials makes no call at all — and the same task succeeds once the
/// stored connection carries them again.
#[tokio::test]
async fn a_connection_stored_in_the_environment_decides_the_write() {
    let router = definition_router();
    create_bucket(&router).await;
    let definition = definition_for(
        "tasks:\n  - id: copy_to_s3\n    \
         operator: airflow.providers.duckdb.operators.duckdb.DuckDBExecuteQueryOperator\n    \
         sql: COPY (SELECT 'stored' AS marker) TO 's3://{bucket}/out/stored-{{ run_id }}.csv' \
         (FORMAT CSV)\n",
    );
    stage(&router, "dags/stored-connection.yaml", definition.as_bytes()).await;

    // (case, what the stored connection states, the state the run must reach, whether the
    //  object is written).
    let rows: &[(&str, &str, &str, bool)] = &[
        (
            "the connection the environment provides",
            "",
            RUN_STATUS_SUCCESS,
            true,
        ),
        (
            "a stored connection of the analytics type alone",
            "duckdb://",
            RUN_STATUS_FAILED,
            false,
        ),
        (
            "a stored connection that carries the execution role's credentials",
            "duckdb_aws://",
            RUN_STATUS_SUCCESS,
            true,
        ),
    ];
    for (index, (case, stored, expected_state, writes)) in rows.iter().enumerate() {
        let mut body = json!({
            "Name": format!("storedConnection{index}"),
            "DefinitionS3Location": {"Bucket": BUCKET, "ObjectKey": "dags/stored-connection.yaml"},
            "RoleArn": crate::workflow_lifecycle::role_arn(),
        });
        if !stored.is_empty() {
            body["Environment"] = json!({
                "Variables": {"AIRFLOW_CONN_DUCKDB_DEFAULT": stored},
            });
        }
        let (status, created) = call(&router, "CreateWorkflow", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the workflow must be created, got {status} {created:?}"
        );
        let arn = created["WorkflowArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a created workflow has an ARN"))
            .to_string();
        let run_id = start(&router, &arn, case).await;
        let report = run_to_completion(&router, &arn, &run_id, case).await;
        assert_eq!(
            report["RunDetail"]["RunState"].as_str(),
            Some(*expected_state),
            "case {case:?}: expected RunState {expected_state:?}, got {:?}",
            report["RunDetail"]
        );
        let held = object(&router, &format!("out/stored-{run_id}.csv")).await;
        assert_eq!(
            held.is_some(),
            *writes,
            "case {case:?}: expected the object written = {writes}, got {held:?}"
        );
    }
}

/// RULE: a transfer the object store REFUSES is work the task did not complete — the run fails
/// on the task that asked for it and nothing is written for it — while the task that ran before
/// it keeps what it wrote: a run that fails later does not undo its earlier tasks' effects.
///
/// The role here is one this emulator's IAM holds nothing about, which establishes NOTHING
/// about the call (the shared reading of that question refuses only what a document in force
/// withheld), so what is pinned here is that the
/// write a run makes goes through the object store's own front door, which is why a bucket it
/// does not hold refuses it.
#[tokio::test]
async fn a_refused_transfer_writes_nothing_and_fails_its_run() {
    let router = definition_router();
    create_bucket(&router).await;
    let definition = definition_for(
        "tasks:\n  - id: first\n    operator: BashOperator\n    \
         bash_command: echo landed | aws s3 cp - s3://{bucket}/out/landed.txt\n  \
         - id: second\n    operator: BashOperator\n    dependencies: [first]\n    \
         bash_command: echo refused | aws s3 cp - s3://no-such-bucket-here/out/refused.txt\n",
    );
    stage(&router, "dags/refused.yaml", definition.as_bytes()).await;
    let arn = create_workflow(&router, "refusedTransfer", "dags/refused.yaml").await;
    let run_id = start(&router, &arn, "a refused transfer").await;
    let report = run_to_completion(&router, &arn, &run_id, "a refused transfer").await;

    assert_eq!(
        report["RunDetail"]["RunState"].as_str(),
        Some(RUN_STATUS_FAILED),
        "expected the run to fail on the refused transfer, got {:?}",
        report["RunDetail"]
    );
    let reported = report["RunDetail"]["ErrorMessage"].as_str().unwrap_or_default();
    assert!(
        reported.contains("second"),
        "expected the reason to name the task whose transfer was refused, got {reported:?}"
    );
    // The task BEFORE it completed, so its own write is in the bucket: a run that fails later
    // does not undo what its earlier tasks did.
    let landed = object(&router, "out/landed.txt").await;
    assert_eq!(
        landed.as_deref(),
        Some("landed\n"),
        "expected the completed task's object to be in the bucket, got {landed:?}"
    );
    let refused = object(&router, "out/refused.txt").await;
    assert_eq!(
        refused, None,
        "expected nothing to be written for the refused transfer, got {refused:?}"
    );
}
