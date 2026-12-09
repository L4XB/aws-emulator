// SPDX-License-Identifier: CC0-1.0

//! The metadata FORM a data-lineage node carries, as a read of that node reports it.
//!
//! The rule under test: a JOB RUN node carries one metadata form — an instance of the form
//! type the service defines for it, reporting the run the node stands for: the `runId` the
//! event named it by, the `OpenLineageRunState` the latest event stated for it (smithy_query
//! shape="OpenLineageRunState"), the alternate id the node is addressed by, and the job the
//! run is one execution of, named by that job's own alternate id. A DATASET node and a JOB
//! node carry none: a run event states no metadata about the data it names or about the job.
//!
//! The rows differ along what the rule generalises over: every member of
//! `OpenLineageRunState`, each stated for a run of its own, plus a run two events report in
//! turn, whose form follows the LATEST of them.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::Emulator;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// A GENEROUS deadline for the graph the clock owes a posted event: far longer than the spans
/// the service gives the steps of processing one, so a loaded host still reaches it. The wait
/// is for the CONDITION; this only bounds how long it is looked for.
const GRAPH_DEADLINE: Duration = Duration::from_secs(90);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The node types a run event's nodes carry, and the type the form of a run node is an
/// instance of.
const JOB_RUN_NODE_TYPE: &str = "amazon.datazone.JobRunLineageNodeType";
const JOB_RUN_FORM_NAME: &str = "JobRunForm";
const JOB_RUN_FORM_TYPE: &str = "amazon.datazone.JobRunFormType";

/// The job every event in this suite belongs to, and the datasets its runs read and wrote.
const JOB_NAMESPACE: &str = "sales-etl";
const JOB_NAME: &str = "hourly-rollup";
const INPUT_DATASET: &str = "orders_in";
const OUTPUT_DATASET: &str = "orders_out";

/// Every member of `OpenLineageRunState` (smithy_query shape="OpenLineageRunState"): the
/// states an event may state for the run it reports.
const RUN_STATES: [&str; 6] = ["ABORT", "COMPLETE", "FAIL", "OTHER", "RUNNING", "START"];

/// The alternate id of this suite's job: a job's namespace and name joined with a dot.
fn job_identifier() -> String {
    format!("{JOB_NAMESPACE}.{JOB_NAME}")
}

/// The alternate id of one run of it: the job's identifier, then the `runId`.
fn run_identifier(run_id: &str) -> String {
    format!("{}/{run_id}", job_identifier())
}

/// A `runId` built from `index`, in the UUID shape OpenLineage requires of one.
fn run_id(index: usize) -> String {
    format!("{index:08x}-0000-4000-8000-000000000000")
}

fn events_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/lineage/events")
}

/// The path one node's history is addressed at (smithy_query
/// operation="ListLineageNodeHistory").
fn history_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}/history",
        urlencode(identifier)
    )
}

/// Read one node of the graph (smithy_query operation="GetLineageNode"), with the identifier
/// percent-encoded as a client puts a `@httpLabel` on the wire.
fn node_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}",
        urlencode(identifier)
    )
}

/// One OpenLineage run event, as a producer sends it.
fn run_event(run: &str, state: &str, event_time: &str) -> Vec<u8> {
    let event = json!({
        "eventTime": event_time,
        "producer": "https://github.com/OpenLineage/OpenLineage/tree/1.9.0/integration/airflow",
        "schemaURL": "https://openlineage.io/spec/1-0-5/OpenLineage.json#/definitions/RunEvent",
        "eventType": state,
        "run": { "runId": run },
        "job": { "namespace": JOB_NAMESPACE, "name": JOB_NAME },
        "inputs": [{ "namespace": JOB_NAMESPACE, "name": INPUT_DATASET }],
        "outputs": [{ "namespace": JOB_NAMESPACE, "name": OUTPUT_DATASET }],
    });
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

async fn post_event(dz: &Emulator, domain: &str, case: &str, payload: &[u8]) {
    let posted = dz
        .call_payload("POST", &events_path(domain), payload, &[])
        .await;
    assert_eq!(
        posted.status, 200,
        "case {case:?}: posting a run event: expected 200, got {} {:?}",
        posted.status, posted.body
    );
}

/// The forms a read of one node reported, each as (formName, typeName, typeRevision, the
/// content parsed as a document).
fn forms_of(body: &Value) -> Vec<(String, String, String, Value)> {
    body.get("formsOutput")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|form| {
            let text = |name: &str| -> String {
                form.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string()
            };
            let content = form
                .get("content")
                .and_then(Value::as_str)
                .and_then(|content| serde_json::from_str::<Value>(content).ok())
                .unwrap_or(Value::Null);
            (
                text("formName"),
                text("typeName"),
                text("typeRevision"),
                content,
            )
        })
        .collect()
}

/// Look again until a read of `identifier` reports a form whose `status` is `state`, or a
/// generous deadline passes: the graph is built by the CLOCK, so the wait is for that
/// condition and never for a fixed time. Answers the forms the read then reported.
async fn await_run_state(
    dz: &Emulator,
    domain: &str,
    case: &str,
    identifier: &str,
    state: &str,
) -> Vec<(String, String, String, Value)> {
    let started = Instant::now();
    loop {
        let read = dz.call("GET", &node_path(domain, identifier), None).await;
        let forms = forms_of(&read.body);
        if read.status == 200
            && forms
                .iter()
                .any(|(_, _, _, content)| content.get("status") == Some(&json!(state)))
        {
            return forms;
        }
        assert!(
            started.elapsed() < GRAPH_DEADLINE,
            "case {case:?}: node {identifier:?} never reported the run in {state:?}: last \
             answer {} {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The one form a run node in `state` under `run` must report.
fn expected_form(run: &str, state: &str) -> Vec<(String, String, String, Value)> {
    vec![(
        JOB_RUN_FORM_NAME.to_string(),
        JOB_RUN_FORM_TYPE.to_string(),
        "1".to_string(),
        json!({
            "jobRunId": run,
            "status": state,
            "jobRunSourceIdentifier": run_identifier(run),
            "job": { "id": job_identifier() },
        }),
    )]
}

#[tokio::test]
async fn a_job_run_node_reports_the_run_it_stands_for() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage job run forms").await;

    // One run per member of `OpenLineageRunState`, each reported by an event of its own.
    for (index, state) in RUN_STATES.iter().enumerate() {
        post_event(
            &dz,
            &domain,
            state,
            &run_event(&run_id(index), state, "2026-03-04T05:06:07Z"),
        )
        .await;
    }

    for (index, state) in RUN_STATES.iter().enumerate() {
        let run = run_id(index);
        let identifier = run_identifier(&run);
        let forms = await_run_state(&dz, &domain, state, &identifier, state).await;
        assert_eq!(
            forms,
            expected_form(&run, state),
            "case {state:?}: expected the run node's own form, got {forms:?}"
        );
        // The node the form belongs to is the run node, addressed by the identifier the
        // form itself reports.
        let read = dz.call("GET", &node_path(&domain, &identifier), None).await;
        assert_eq!(
            (read.s("typeName"), read.s("sourceIdentifier")),
            (JOB_RUN_NODE_TYPE.to_string(), identifier.clone()),
            "case {state:?}: expected the run node, got {:?}",
            read.body
        );
    }

    // The JOB and the DATASET nodes of those same events carry no form: an event states no
    // metadata about the data it names or about the job.
    for (kind, identifier) in [
        ("the job", job_identifier()),
        (
            "the dataset the run read",
            format!("{JOB_NAMESPACE}/{INPUT_DATASET}"),
        ),
        (
            "the dataset the run wrote",
            format!("{JOB_NAMESPACE}/{OUTPUT_DATASET}"),
        ),
    ] {
        let read = dz.call("GET", &node_path(&domain, &identifier), None).await;
        assert_eq!(
            (read.status, forms_of(&read.body)),
            (200, Vec::new()),
            "case {kind:?}: expected a node carrying no form, got {} {:?}",
            read.status,
            read.body
        );
    }
}

#[tokio::test]
async fn the_form_follows_the_latest_event_about_the_run() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage job run form states").await;
    let run = run_id(0x5a);
    let identifier = run_identifier(&run);

    // The run starts, and the form says so.
    post_event(
        &dz,
        &domain,
        "the start",
        &run_event(&run, "START", "2026-03-04T05:06:07Z"),
    )
    .await;
    let started = await_run_state(&dz, &domain, "the start", &identifier, "START").await;
    assert_eq!(
        started,
        expected_form(&run, "START"),
        "the started run's form must report it, got {started:?}"
    );

    // A later event about the SAME run moves it, and the read reports the latest state.
    post_event(
        &dz,
        &domain,
        "the abort",
        &run_event(&run, "ABORT", "2026-03-04T05:16:07Z"),
    )
    .await;
    let aborted = await_run_state(&dz, &domain, "the abort", &identifier, "ABORT").await;
    assert_eq!(
        aborted,
        expected_form(&run, "ABORT"),
        "the aborted run's form must report it, got {aborted:?}"
    );

    // And the EARLIER version of the node is still what a read asking for that instant
    // reports: a later event adds a version, it does not replace the node.
    let at_start = dz
        .call(
            "GET",
            &format!(
                "{}?timestamp={}",
                node_path(&domain, &identifier),
                urlencode("2026-03-04T05:06:07Z")
            ),
            None,
        )
        .await;
    assert_eq!(
        (at_start.status, forms_of(&at_start.body)),
        (200, expected_form(&run, "START")),
        "a read at the first event's instant must report the run as it stood then, got {} {:?}",
        at_start.status,
        at_start.body
    );
}

#[tokio::test]
async fn a_node_stands_at_one_version_per_instant() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage node one version").await;
    let run = run_id(0xb1);
    let identifier = run_identifier(&run);
    // ONE instant, reported twice: a `LineageNodeReference` names a version of a node by the
    // node's id and that instant (smithy_query shape="LineageNodeReference"), so the second
    // report is a further report ABOUT that instant and the node still stands at one version
    // there.
    let instant = "2026-03-04T05:06:07Z";
    let instant_seconds = "1772600767";

    post_event(
        &dz,
        &domain,
        "the first report",
        &run_event(&run, "RUNNING", instant),
    )
    .await;
    await_run_state(&dz, &domain, "the first report", &identifier, "RUNNING").await;

    post_event(
        &dz,
        &domain,
        "the second report",
        &run_event(&run, "COMPLETE", instant),
    )
    .await;
    let latest = await_run_state(&dz, &domain, "the second report", &identifier, "COMPLETE").await;
    assert_eq!(
        latest,
        expected_form(&run, "COMPLETE"),
        "the later report about that instant is what the node reports, got {latest:?}"
    );

    let history = dz
        .call("GET", &history_path(&domain, &identifier), None)
        .await;
    let versions: Vec<(String, String)> = history
        .body
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|node| {
            (
                node.get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string(),
                node.get("eventTimestamp")
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "<absent>".to_string()),
            )
        })
        .collect();
    assert_eq!(
        versions.len(),
        1,
        "two reports about one instant leave the node at one version, got {versions:?}"
    );
    assert_eq!(
        versions
            .first()
            .map(|(_, at)| at.as_str())
            .unwrap_or("<absent>"),
        instant_seconds,
        "that version stands at the instant both reports stated, got {versions:?}"
    );
}
