// SPDX-License-Identifier: CC0-1.0

//! The step queue's LIVENESS: every step a cluster accepts settles, whatever its work is.
//!
//! THE RULE under test: a step `AddJobFlowSteps` put on a cluster that is up is always carried
//! to a terminal `StepState` — the model declares `PENDING | CANCEL_PENDING | RUNNING |
//! COMPLETED | CANCELLED | FAILED | INTERRUPTED` (`com.amazonaws.emr#StepState`), of which
//! `COMPLETED`, `CANCELLED`, `FAILED` and `INTERRUPTED` are the ones a step never leaves — and
//! `DescribeStep`/`ListSteps` report that state with the run's `Status.Timeline` and, when the
//! work was not performed, the driver's own error in `Status.FailureDetails` ("the details for
//! the step failure including reason, message, and log file path where the root cause was
//! identified", `StepStatus$FailureDetails`). So NO step form leaves a caller polling for ever:
//! work this emulator performs ends `COMPLETED` with the change it made really made, and work
//! nothing performs ends in the modelled failure saying so — never a success for work nothing
//! performed, and never a run still in flight. That is what makes a positive path
//! distinguishable from a negative one: both answer, and they answer differently.
//!
//! The sibling suites each assert the OUTCOME one family of work produces
//! (`crate::glue_metastore_steps` for a statement against the cluster's metastore,
//! `crate::step_command_object_transfers` for an object-store command line,
//! `crate::spark_step_application` for a submitted application). This one asserts the property
//! that holds over the whole surface: the rows are the CROSS PRODUCT of the two members a step's
//! work is stated in — the `HadoopJarStep$Jar` it names (the cluster's command runner, a jar of
//! the step's own the object store holds nothing at, and one it does hold bytes at that are no
//! runnable application) and the `HadoopJarStep$Args` it carries (none at all, one word, a SQL
//! client with a statement, a whole shell line that uploads what it wrote, and a program the
//! cluster has none of) — and EVERY combination, including the ones no suite fixes an outcome
//! for, has to settle with a well-formed timeline.
//!
//! Every case drives the real HTTP path — `POST /` with an `awsJson1_1` body — through the
//! router's `dispatch`, against one emulator carrying Amazon EMR, the Glue Data Catalog and
//! Amazon S3 over one shared engine, and reads every outcome back through `DescribeStep`,
//! `ListSteps`, `DescribeCluster` and Amazon S3's own `GetObject`, so nothing here is evidence
//! of anything but the persisted state. Nothing waits a fixed time: a step is waited for through
//! the shared poll of `crate::glue_metastore_steps`, which looks again until the step is terminal
//! and checks on each look that the state it reports is a value `StepState` declares, and the
//! cluster's own wait here looks again until the generous [`DEADLINE`] passes. No assertion reads
//! elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::glue_metastore_steps::{
    command_step, instant, Pairing, DATABASE, DATA_BUCKET, REGISTERED_TABLE,
};
use crate::job_flow_lifecycle::at;

/// How long a wait for a condition the clock owes may take before the case gives up. Far above
/// every span this service owes a cluster coming up, a step's run and the command a step
/// submits, so a loaded or slow host delays a wait rather than failing it, while a condition
/// that really never holds fails the case promptly.
const DEADLINE: Duration = Duration::from_secs(90);

/// How long a wait sleeps between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A jar object the store DOES hold, whose bytes are no runnable application.
const PRESENT_JAR: &str = "jars/present.jar";

/// A jar key the store holds nothing at.
const ABSENT_JAR: &str = "jars/absent.jar";

/// Where the shell row's command line uploads the file it wrote, and what that file holds.
const UPLOAD_KEY: &str = "out/uploaded.txt";
const UPLOADED: &str = "settled\n";

/// What a row's terminal state has to be.
#[derive(Clone, Copy)]
enum Expect {
    /// The work is one this emulator performs: the step completes.
    Completed,
    /// The work is one nothing performs: the step reaches the modelled failure state, whose
    /// details say why.
    Failed,
    /// Which terminal state this form reaches is not fixed by this suite — only that it reaches
    /// one, and that it is no success, because nothing performed its work.
    NotCompleted,
}

/// One row: a step form and what it has to settle as.
struct Form {
    label: String,
    step: Value,
    expect: Expect,
    /// `(key, contents)` the object store has to hold once this step has settled.
    writes: Option<(&'static str, &'static str)>,
}

/// One Amazon S3 request on the pairing's own router that has to be served.
async fn s3_ok(pairing: &Pairing, case: &str, method: &str, uri: &str, body: &[u8]) {
    let (status, answered) =
        crate::spark_step_application::s3(pairing.router(), method, uri, body).await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: {method} {uri} must be served, got {status} with {:?}",
        String::from_utf8_lossy(&answered)
    );
}

/// The object at `key` of [`DATA_BUCKET`], or `None` when the store holds none.
async fn object(pairing: &Pairing, key: &str) -> Option<String> {
    crate::spark_step_application::object_in(pairing.router(), DATA_BUCKET, key).await
}

/// Everything a cluster of this suite resolves its work against: the catalog entry a statement
/// names with the table's own data behind it, which the shared helper prepares, and the one jar
/// object only this suite needs.
async fn seed(pairing: &Pairing) {
    pairing.register_catalog().await;
    s3_ok(
        pairing,
        "seed",
        "PUT",
        &format!("/{DATA_BUCKET}/{PRESENT_JAR}"),
        b"these bytes are no application",
    )
    .await;
}

/// The statement a SQL client row submits: a read of the table the catalog holds.
fn statement() -> String {
    format!("SELECT id FROM {DATABASE}.{REGISTERED_TABLE}")
}

/// The command line the shell row submits: it writes a file and uploads it, so a `COMPLETED`
/// for it is backed by an object the store really holds.
fn upload_line() -> String {
    format!(
        "echo settled > /tmp/settled.txt && \
         aws s3 cp /tmp/settled.txt s3://{DATA_BUCKET}/{UPLOAD_KEY}"
    )
}

/// The rows: the cross product of the jar a step names and the arguments it carries.
///
/// The arguments of a `command-runner.jar` step ARE the command the cluster runs, so that jar's
/// rows span what such a command can be; the same arguments under a jar of the step's own are
/// that application's arguments, and this emulator runs no application of the caller's, so
/// those rows can only settle as work nothing performed.
fn forms() -> Vec<Form> {
    let commands = commands();
    let jars = jars();

    let mut forms = Vec::new();
    for jar in &jars {
        for command in &commands {
            let (jar_label, args_label) = (jar.label, command.label);
            let label = format!("{jar_label}, {args_label}");
            let mut hadoop = json!({ "Jar": &jar.jar });
            if let Some(args) = &command.args {
                hadoop["Args"] = args.clone();
            }
            // Nothing of the command is run under a jar of the step's own, so nothing it would
            // have written is written either.
            let (expect, writes) = if jar.runs_commands {
                (command.expect, command.writes)
            } else {
                (jar.expect, None)
            };
            forms.push(Form {
                step: json!({
                    "Name": label.clone(),
                    // The failure of one row must not take the cluster, and with it the other
                    // rows' queue, away: "CONTINUE — Continues to the next step in the queue"
                    // (`StepConfig$ActionOnFailure`).
                    "ActionOnFailure": "CONTINUE",
                    "HadoopJarStep": hadoop,
                }),
                label,
                expect,
                writes,
            });
        }
    }
    forms
}

/// One argument form a step can carry.
struct Command {
    /// How the arguments read, which is half of a row's label.
    label: &'static str,
    /// The `HadoopJarStep$Args` member, absent where the form carries none.
    args: Option<Value>,
    /// What the cluster's own command runner settles such a command as.
    expect: Expect,
    /// `(key, contents)` that run leaves in the object store.
    writes: Option<(&'static str, &'static str)>,
}

/// The argument forms: none at all, one word, a SQL client with a statement, a whole shell
/// line, and a program the cluster has none of.
fn commands() -> Vec<Command> {
    vec![
        Command {
            label: "no arguments at all",
            args: None,
            expect: Expect::NotCompleted,
            writes: None,
        },
        Command {
            // A command of the cluster that submits no statement: which terminal state it
            // reaches is not this suite's to fix — only that it reaches one, and that it is no
            // success while nothing performs it.
            label: "one word, a command of the cluster that submits no statement",
            args: Some(json!(["state-pusher-script"])),
            expect: Expect::NotCompleted,
            writes: None,
        },
        Command {
            label: "a SQL client given a statement over a registered table",
            args: Some(json!(["spark-sql", "-e", statement()])),
            expect: Expect::Completed,
            writes: None,
        },
        Command {
            label: "a whole shell line that uploads the file it wrote",
            args: Some(json!(["bash", "-c", upload_line()])),
            expect: Expect::Completed,
            writes: Some((UPLOAD_KEY, UPLOADED)),
        },
        Command {
            label: "a program the cluster has none of",
            args: Some(json!(["definitely-not-a-program", "--help"])),
            expect: Expect::Failed,
            writes: None,
        },
    ]
}

/// One jar a step can name.
struct Jar {
    /// How the jar reads, which is the other half of a row's label.
    label: &'static str,
    /// The `HadoopJarStep$Jar` member.
    jar: String,
    /// Whether this jar's arguments are a command the cluster runs.
    runs_commands: bool,
    /// What a step naming this jar settles as when they are not.
    expect: Expect,
}

/// The jars: the cluster's command runner, and a jar of the step's own the store holds nothing
/// at and one it holds no application at.
fn jars() -> Vec<Jar> {
    vec![
        Jar {
            label: "the cluster's command runner",
            jar: "command-runner.jar".to_string(),
            runs_commands: true,
            expect: Expect::NotCompleted,
        },
        Jar {
            label: "a jar of the step's own the store holds nothing at",
            jar: format!("s3://{DATA_BUCKET}/{ABSENT_JAR}"),
            runs_commands: false,
            expect: Expect::Failed,
        },
        Jar {
            label: "a jar of the step's own the store holds no application at",
            jar: format!("s3://{DATA_BUCKET}/{PRESENT_JAR}"),
            runs_commands: false,
            expect: Expect::NotCompleted,
        },
    ]
}

/// Poll `DescribeCluster` until the cluster reports `state`, answering what it last reported.
async fn cluster_reaches(pairing: &Pairing, case: &str, cluster_id: &str, state: &str) -> Value {
    let started = Instant::now();
    loop {
        let cluster = pairing
            .emr("DescribeCluster", json!({ "ClusterId": cluster_id }))
            .await["Cluster"]
            .clone();
        let seen = at(&cluster, &["Status", "State"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        if seen == state {
            return cluster;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {case:?}: expected the cluster to reach {state:?}, last saw {seen:?} in \
             {cluster}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Everything the rule says about one settled step, whatever its work was.
async fn assert_settled(pairing: &Pairing, form: &Form, cluster_id: &str, step_id: &str) {
    let case = form.label.as_str();
    let step = pairing.await_terminal_step(case, cluster_id, step_id).await;
    let state = at(&step, &["Status", "State"])
        .as_str()
        .unwrap_or_default()
        .to_string();

    // The run has a timeline: it was created, it started after that, and it ended after it
    // started — the three instants of `com.amazonaws.emr#StepTimeline`.
    let created = instant(&step, "CreationDateTime")
        .unwrap_or_else(|| panic!("case {case:?}: a step records its creation, got {step}"));
    let begun = instant(&step, "StartDateTime")
        .unwrap_or_else(|| panic!("case {case:?}: a settled run records its start, got {step}"));
    let ended = instant(&step, "EndDateTime")
        .unwrap_or_else(|| panic!("case {case:?}: a settled run records its end, got {step}"));
    assert!(
        created <= begun && begun <= ended,
        "case {case:?}: expected CreationDateTime <= StartDateTime <= EndDateTime, got \
         {created} / {begun} / {ended}"
    );

    match form.expect {
        Expect::Completed => assert_eq!(
            state, "COMPLETED",
            "case {case:?}: work this emulator performs completes its step, got {state:?} in \
             {step}"
        ),
        Expect::Failed => assert_eq!(
            state, "FAILED",
            "case {case:?}: work nothing performs fails its step, got {state:?} in {step}"
        ),
        Expect::NotCompleted => assert_ne!(
            state, "COMPLETED",
            "case {case:?}: a step whose work nothing performed reports no success, got {step}"
        ),
    }

    // A success details no failure; a failure says what went wrong.
    if state == "COMPLETED" {
        assert!(
            at(&step, &["Status", "FailureDetails"]).is_null(),
            "case {case:?}: a completed step details no failure, got {step}"
        );
    } else {
        let message = at(&step, &["Status", "FailureDetails", "Message"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !message.trim().is_empty(),
            "case {case:?}: a step that did not complete details why, got {step}"
        );
    }

    // The same step read through the other reader agrees, so the state is the stored one and
    // not something one operation made up.
    let listed = pairing
        .emr(
            "ListSteps",
            json!({ "ClusterId": cluster_id, "StepIds": [step_id] }),
        )
        .await;
    assert_eq!(
        listed["Steps"][0]["Id"].as_str(),
        Some(step_id),
        "case {case:?}: ListSteps must answer the step asked for, got {listed}"
    );
    assert_eq!(
        listed["Steps"][0]["Status"], step["Status"],
        "case {case:?}: the ListSteps status must agree with DescribeStep, got {listed}"
    );

    // What a completed run claims to have done is really in the store.
    if let Some((key, contents)) = form.writes {
        let held = object(pairing, key).await;
        assert_eq!(
            held.as_deref(),
            Some(contents),
            "case {case:?}: the store must hold {contents:?} at {key}, got {held:?}"
        );
    }
}

/// THE RULE over the whole cross product: every step form settles, with a timeline, and its
/// terminal state is what its work was.
#[tokio::test]
async fn every_step_form_a_cluster_accepts_settles() {
    let pairing = Pairing::new();
    seed(&pairing).await;
    // Room for every row to run at once: what this suite asserts is that each one ENDS, not how
    // the queue is paced (`crate::glue_metastore_steps` asserts the pacing).
    let cluster_id = pairing.glue_metastore_cluster("step settlement", 25).await;

    let forms = forms();
    let step_ids = pairing
        .add_steps(
            &cluster_id,
            forms.iter().map(|form| form.step.clone()).collect(),
        )
        .await;
    assert_eq!(
        step_ids.len(),
        forms.len(),
        "AddJobFlowSteps must answer one id per submitted step, got {step_ids:?}"
    );

    for (form, step_id) in forms.iter().zip(&step_ids) {
        assert_settled(&pairing, form, &cluster_id, step_id).await;
    }

    // The queue ran to the end: a cluster asked to stay up rests once it has no steps left —
    // "the cluster transitions to the WAITING state rather than shutting down after the steps
    // have completed" (`RunJobFlow` doc) — and it still runs a step submitted after that, so
    // none of the forms above wedged the runner.
    cluster_reaches(&pairing, "the drained queue", &cluster_id, "WAITING").await;
    let afterwards = pairing
        .add_steps(
            &cluster_id,
            vec![command_step(
                "after the queue drained",
                json!(["spark-sql", "-e", statement()]),
            )],
        )
        .await;
    let step = pairing
        .await_terminal_step(
            "a step submitted after the queue drained",
            &cluster_id,
            &afterwards[0],
        )
        .await;
    assert_eq!(
        at(&step, &["Status", "State"]).as_str(),
        Some("COMPLETED"),
        "a cluster that ran its queue still runs the next step, got {step}"
    );
}

/// The same rule where it matters most to a caller: a step whose work nothing performs does not
/// hold up the steps behind it. At one step at a time, the ones queued after an unrunnable step
/// still reach their own terminal state, and the runnable ones among them still do their work.
#[tokio::test]
async fn an_unrunnable_step_does_not_hold_up_the_queue_behind_it() {
    let pairing = Pairing::new();
    seed(&pairing).await;
    // The documented default of one step at a time, so every row behind the unrunnable one is
    // really waiting on it.
    let cluster_id = pairing.glue_metastore_cluster("queue after a failure", 1).await;

    let statement = statement();
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "an application the store holds nothing at, first in the queue",
            json!({
                "Name": "absent application",
                "ActionOnFailure": "CONTINUE",
                "HadoopJarStep": {
                    "Jar": format!("s3://{DATA_BUCKET}/{ABSENT_JAR}"),
                    "MainClass": "com.example.Analytics",
                },
            }),
            "FAILED",
        ),
        (
            "a statement over a registered table, behind it",
            command_step("read the table", json!(["spark-sql", "-e", &statement])),
            "COMPLETED",
        ),
        (
            "a program the cluster has none of, behind that",
            command_step("absent program", json!(["definitely-not-a-program"])),
            "FAILED",
        ),
        (
            "a shell line that uploads what it wrote, last",
            command_step("upload", json!(["bash", "-c", upload_line()])),
            "COMPLETED",
        ),
    ];

    let step_ids = pairing
        .add_steps(
            &cluster_id,
            cases.iter().map(|(_, step, _)| step.clone()).collect(),
        )
        .await;

    for ((case, _, expected), step_id) in cases.iter().zip(&step_ids) {
        let step = pairing.await_terminal_step(case, &cluster_id, step_id).await;
        let state = at(&step, &["Status", "State"]).as_str().unwrap_or_default();
        assert_eq!(
            state, *expected,
            "case {case:?}: expected {expected}, got {state:?} in {step}"
        );
    }

    // The last row's work really happened, behind two failures.
    let held = object(&pairing, UPLOAD_KEY).await;
    assert_eq!(
        held.as_deref(),
        Some(UPLOADED),
        "the step behind the failures uploaded its file, so the store holds it, got {held:?}"
    );
}
