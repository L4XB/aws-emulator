// SPDX-License-Identifier: CC0-1.0

//! The SnapStart RESTORE PHASE of an execution environment of a published version: what an
//! invocation of that version is served by, what the after-restore runtime hooks do, and what
//! the run's report states about it.
//!
//! RULE: with `SnapStart.ApplyOn` `PublishedVersions`, the snapshot of an INITIALIZED execution
//! environment is taken when a version is published, and every invocation of that version is
//! served by RESTORING that snapshot rather than by initializing the deployment package again.
//! So, for a restored environment:
//!
//! * the state the snapshotted initialization left is the state the handler sees — including
//!   whatever the BEFORE-SNAPSHOT hooks did, which ran while the snapshot was being taken;
//! * every AFTER-RESTORE hook runs exactly once per restored environment, before the first
//!   invocation served in it, so what it did is visible to the handler and to every later
//!   invocation that environment serves;
//! * a value the initialization MINTED is identical in every environment restored from one
//!   snapshot, because that value is part of the state the snapshot holds, while a value an
//!   after-restore hook mints is the restored environment's own;
//! * the run's `REPORT` states `Restore Duration` and `Billed Restore Duration` in place of
//!   the `Init Duration` of a cold start, which is how a client tells a restore from one;
//! * and a restore that runs past the span one is allowed fails the invocation with the
//!   modelled `SnapStartTimeoutException` at HTTP 408, leaving the version `Active`.
//!
//! The unpublished version is snapshotted by nothing — `OptimizationStatus` reports `Off` for
//! it — so an invocation of `$LATEST` runs no hook of either kind and reports an
//! `Init Duration` instead.
//!
//! Every row drives real HTTP requests through the production router against a real deployment
//! package, so the hooks are registered by the package's own module-level code and really run.
//!
//! The rows differ along what the rule generalises over: the qualifier invoked (a published
//! version, the unpublished one), which hooks the package registers (both, only an
//! after-restore hook, none at all), whether the environment is being built or is already
//! standing, and how long the after-restore hook takes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, router_on, Answer};

/// Where the function operations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The execution role every function of this suite runs as.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime these functions run: a release SnapStart is supported on, and the one whose
/// runtime hooks are a Python module (`crate::state::snap_start`).
const RUNTIME: &str = "python3.12";

/// The handler every package of this suite ships, at the entry
/// [`crate::synchronous_invoke_run::package`] writes the source as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The variable the slow-hook package reads the span its after-restore hook holds for out of,
/// so ONE source serves the quick row and the row whose restore runs out of time.
const PAUSE_VARIABLE: &str = "HOOK_PAUSE_SECONDS";

/// The span the SLOW row's after-restore hook asks to hold for, in seconds: well past the span
/// an environment's own initialization — and so its restore — is allowed
/// (`crate::state::execution::INIT_PHASE_LIMIT`), so the restore cannot complete inside it.
const SLOW_HOOK_SECONDS: &str = "14";

/// The longest this suite waits for a version to leave `Pending`, and for a burst to answer.
///
/// A ceiling on PATIENCE, never a span anything here counts on: the settle is owed by the
/// clock, and the snapshot before it stands a real Python interpreter up, so every wait below
/// looks again until its CONDITION holds or this budget runs out.
const SETTLE_BUDGET: Duration = Duration::from_secs(120);

/// How long this suite waits between two readings while it waits for a condition.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The `State` a version reports while its snapshot is still being taken, and the one it
/// settles into once the snapshot was taken.
const PENDING: &str = "Pending";
/// See [`PENDING`].
const ACTIVE: &str = "Active";

/// What `SnapStartResponse$OptimizationStatus` reports for a published version of a function
/// that applies SnapStart.
const OPTIMIZATION_ON: &str = "On";

/// How many invocations the burst row fires at once, which is how many execution environments
/// of one version it asks for.
const BURST: usize = 3;

/// The value the handler reports for a restore that never ran, which is what the module itself
/// leaves in place of the hook's own.
const NO_RESTORE: &str = "no-restore-hook-ran";

/// The modelled status and wire code of an invocation whose restore ran out of time
/// (`smithy_query(query="shape", shape="SnapStartTimeoutException")`: a client error at HTTP
/// 408).
const TIMEOUT_STATUS: u16 = 408;
/// See [`TIMEOUT_STATUS`].
const TIMEOUT_CODE: &str = "SnapStartTimeoutException";

/// The sentence AWS words that refusal with — fixed text, no variable part.
const TIMEOUT_MESSAGE: &str = "Lambda couldn't restore the snapshot within the timeout limit.";

/// A package registering BOTH kinds of runtime hook, each of which increments a module-level
/// counter, and minting an id at import and another in the after-restore hook.
///
/// The handler reports both counters, the version it ran as, both ids and the execution
/// environment it ran in — which is the log stream the runtime reports
/// (`AWS_LAMBDA_LOG_STREAM_NAME`, one stream per environment).
const BOTH_HOOKS: &str = r#"
import os
import uuid

from snapshot_restore_py import register_after_restore, register_before_snapshot

STATE = {"before": 0, "after": 0, "restore_id": "no-restore-hook-ran"}
INIT_ID = uuid.uuid4().hex


@register_before_snapshot
def before_snapshot():
    STATE["before"] += 1


@register_after_restore
def after_restore():
    STATE["after"] += 1
    STATE["restore_id"] = uuid.uuid4().hex


def lambda_handler(event, context):
    return {
        "before": STATE["before"],
        "after": STATE["after"],
        "version": context.function_version,
        "init_id": INIT_ID,
        "restore_id": STATE["restore_id"],
        "environment": os.environ.get("AWS_LAMBDA_LOG_STREAM_NAME", ""),
    }
"#;

/// A package registering ONLY an after-restore hook, so the before-snapshot counter is the
/// module's own and the after-restore one is the hook's.
const ONLY_AFTER_RESTORE: &str = r#"
import os
import uuid

from snapshot_restore_py import register_after_restore

STATE = {"before": 0, "after": 0, "restore_id": "no-restore-hook-ran"}
INIT_ID = uuid.uuid4().hex


@register_after_restore
def after_restore():
    STATE["after"] += 1
    STATE["restore_id"] = uuid.uuid4().hex


def lambda_handler(event, context):
    return {
        "before": STATE["before"],
        "after": STATE["after"],
        "version": context.function_version,
        "init_id": INIT_ID,
        "restore_id": STATE["restore_id"],
        "environment": os.environ.get("AWS_LAMBDA_LOG_STREAM_NAME", ""),
    }
"#;

/// A package registering NO hook at all: the restore of its environment runs nothing of the
/// function's, and the handler reports the module's own state.
const NO_HOOK: &str = r#"
import os
import uuid

STATE = {"before": 0, "after": 0, "restore_id": "no-restore-hook-ran"}
INIT_ID = uuid.uuid4().hex


def lambda_handler(event, context):
    return {
        "before": STATE["before"],
        "after": STATE["after"],
        "version": context.function_version,
        "init_id": INIT_ID,
        "restore_id": STATE["restore_id"],
        "environment": os.environ.get("AWS_LAMBDA_LOG_STREAM_NAME", ""),
    }
"#;

/// A package whose after-restore hook HOLDS for the span its environment names, which is how
/// the row about a restore that runs out of time is driven. The before-snapshot hook holds for
/// nothing, so the snapshot of the version is taken at once.
const SLOW_AFTER_RESTORE: &str = r#"
import os
import time

from snapshot_restore_py import register_after_restore

STATE = {"hook_finished": False}


@register_after_restore
def after_restore():
    time.sleep(float(os.environ.get("HOOK_PAUSE_SECONDS", "0")))
    STATE["hook_finished"] = True


def lambda_handler(event, context):
    return {"hook_finished": STATE["hook_finished"], "ticket": event.get("ticket")}
"#;

/// Lambda alone, on its own engine: everything this suite drives is this service's own.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    router_on(&engine)
}

/// Create the function `name` running `source` with SnapStart applied, and wait out the
/// provisioning window the create documents.
async fn given_snap_start_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    source: &str,
    variables: Value,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 20,
            "MemorySize": 512,
            "SnapStart": { "ApplyOn": "PublishedVersions" },
            "Environment": { "Variables": variables },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(source)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// `PublishVersion` of `name`, waited until the version it created has LEFT `Pending`, and
/// answered as the label of that version.
///
/// The condition is what is waited for: the snapshot of a SnapStart version is taken before the
/// version settles, so a reading is taken again until the state is no longer the transitional
/// one or the budget runs out.
async fn given_published_version(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let published = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "case {case:?}: PublishVersion {name:?} must answer 201, got {} {}",
        published.status,
        published.text()
    );
    let version = published
        .string("Version")
        .unwrap_or_else(|| panic!("case {case:?}: no Version in {}", published.text()));
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = call(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration?Qualifier={version}"),
            &Value::Null,
        )
        .await;
        let state = read.string("State");
        if state.as_deref() != Some(PENDING) {
            assert_eq!(
                state.as_deref(),
                Some(ACTIVE),
                "case {case:?}: version {version} of {name:?} must settle {ACTIVE}, got {}",
                read.text()
            );
            let optimization = read
                .json()
                .get("SnapStart")
                .and_then(|snap| snap.get("OptimizationStatus"))
                .and_then(Value::as_str)
                .map(str::to_string);
            assert_eq!(
                optimization.as_deref(),
                Some(OPTIMIZATION_ON),
                "case {case:?}: a published version of a SnapStart function must report \
                 OptimizationStatus {OPTIMIZATION_ON}, got {}",
                read.text()
            );
            return version;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: version {version} of {name:?} must leave {PENDING}, last read {}",
            read.text()
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// `Invoke` of `name` at `qualifier`, asking for the log tail — which is where the run's own
/// `REPORT` line is read from.
async fn invoke(
    router: &MultiServiceRouter,
    name: &str,
    qualifier: Option<&str>,
    event: &Value,
) -> Answer {
    let uri = match qualifier {
        Some(qualifier) => format!("{FUNCTIONS_URI}/{name}/invocations?Qualifier={qualifier}"),
        None => format!("{FUNCTIONS_URI}/{name}/invocations"),
    };
    crate::event_source_mappings::call_signed_by(
        router,
        None,
        "POST",
        &uri,
        event,
        &[("x-amz-log-type", "Tail")],
    )
    .await
}

/// The `REPORT` line of the log tail an answer carries.
fn report_line(answered: &Answer) -> String {
    let encoded = answered
        .header("x-amz-log-result")
        .unwrap_or_else(|| panic!("the answer must carry a log tail, got {}", answered.text()));
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .unwrap_or_default();
    String::from_utf8_lossy(&decoded)
        .lines()
        .find(|line| line.starts_with("REPORT "))
        .unwrap_or_default()
        .to_string()
}

/// What one row expects of the invocation it makes.
struct Expected {
    /// What the before-snapshot hook left in the module's counter.
    before: i64,
    /// What the after-restore hook left in it.
    after: i64,
    /// Whether the after-restore hook minted an id of its own.
    minted_a_restore_id: bool,
    /// Whether the run's report states the spans of a RESTORE rather than an initialization.
    restored: bool,
}

/// RULE: an invocation of a published version of a SnapStart function is served by RESTORING
/// the snapshot taken when that version was published — the state the snapshotted
/// initialization left is the state the handler sees, every after-restore hook has run once,
/// and the report states the restore's own spans — while an invocation of the unpublished
/// version is snapshotted by nothing and runs no hook.
#[tokio::test]
async fn a_published_snap_start_version_is_served_by_restoring_its_snapshot() {
    let router = router();

    // (case, the package's source, the qualifier invoked, what the invocation reports)
    let rows: [(&str, &str, bool, Expected); 6] = [
        (
            "a restored version whose package registers both hooks",
            BOTH_HOOKS,
            true,
            Expected {
                before: 1,
                after: 1,
                minted_a_restore_id: true,
                restored: true,
            },
        ),
        (
            "the unpublished version of that same function",
            BOTH_HOOKS,
            false,
            Expected {
                before: 0,
                after: 0,
                minted_a_restore_id: false,
                restored: false,
            },
        ),
        (
            "a restored version whose package registers only an after-restore hook",
            ONLY_AFTER_RESTORE,
            true,
            Expected {
                before: 0,
                after: 1,
                minted_a_restore_id: true,
                restored: true,
            },
        ),
        (
            "the unpublished version of that same function",
            ONLY_AFTER_RESTORE,
            false,
            Expected {
                before: 0,
                after: 0,
                minted_a_restore_id: false,
                restored: false,
            },
        ),
        (
            "a restored version whose package registers no hook at all",
            NO_HOOK,
            true,
            Expected {
                before: 0,
                after: 0,
                minted_a_restore_id: false,
                restored: true,
            },
        ),
        (
            "the unpublished version of that same function",
            NO_HOOK,
            false,
            Expected {
                before: 0,
                after: 0,
                minted_a_restore_id: false,
                restored: false,
            },
        ),
    ];

    // One function per package, published once, and then invoked at both qualifiers.
    let mut published: BTreeMap<&str, (String, String)> = BTreeMap::new();
    for (index, (case, source, qualified, expected)) in rows.into_iter().enumerate() {
        let name = published
            .get(source)
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| format!("snapstart-restore-{index}"));
        if !published.contains_key(source) {
            given_snap_start_function(&router, case, &name, source, json!({})).await;
            let version = given_published_version(&router, case, &name).await;
            published.insert(source, (name.clone(), version));
        }
        let version = published
            .get(source)
            .map(|(_, version)| version.clone())
            .unwrap_or_default();
        let qualifier = qualified.then_some(version.as_str());
        let answered = invoke(&router, &name, qualifier, &json!({})).await;
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "case {case:?}: the invocation must be served, got {} {}",
            answered.status,
            answered.text()
        );
        let document = answered.json();
        let reported = |member: &str| -> String {
            document
                .get(member)
                .map(ToString::to_string)
                .unwrap_or_default()
        };
        assert_eq!(
            (reported("before"), reported("after")),
            (expected.before.to_string(), expected.after.to_string()),
            "case {case:?}: expected the handler to see before {} and after {}, got {}",
            expected.before,
            expected.after,
            answered.text()
        );
        assert_eq!(
            document.get("version").and_then(Value::as_str),
            Some(qualifier.unwrap_or("$LATEST")),
            "case {case:?}: expected the version the invocation resolved to, got {}",
            answered.text()
        );
        let restore_id = document
            .get("restore_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            restore_id != NO_RESTORE,
            expected.minted_a_restore_id,
            "case {case:?}: expected a restore-minted id {}, got {}",
            expected.minted_a_restore_id,
            answered.text()
        );
        // The REPORT states the spans of the phase the environment really went through: a
        // RESTORE for an environment restored from a snapshot, an initialization for one built
        // from the deployment package, and never both.
        let report = report_line(&answered);
        assert_eq!(
            (
                report.contains("Restore Duration:"),
                report.contains("Billed Restore Duration:"),
                report.contains("Init Duration:"),
            ),
            (expected.restored, expected.restored, !expected.restored),
            "case {case:?}: expected a report of a {} phase, got {report:?}",
            if expected.restored {
                "restore"
            } else {
                "cold start"
            }
        );
    }
}

/// RULE: a value the snapshotted initialization MINTED is part of the state the snapshot holds,
/// so it is identical in every environment restored from that one snapshot; a value an
/// after-restore hook mints belongs to the restored environment, so environments restored from
/// one snapshot each have their own.
#[tokio::test]
async fn one_snapshots_init_is_shared_while_each_restore_mints_its_own() {
    const CASE: &str = "a burst of invocations of one restored version";
    const FUNCTION: &str = "snapstart-restore-identity";

    let router = router();
    given_snap_start_function(&router, CASE, FUNCTION, BOTH_HOOKS, json!({})).await;
    let version = given_published_version(&router, CASE, FUNCTION).await;

    // The burst asks for as many environments of the one version as this process will build for
    // it; how many it really builds is the host's, so what is asserted below is read per
    // ENVIRONMENT rather than per invocation.
    let event = json!({});
    let mut firing = Vec::new();
    for _ in 0..BURST {
        firing.push(invoke(&router, FUNCTION, Some(&version), &event));
    }
    let answers = ::futures_util::future::join_all(firing).await;

    let mut inits: BTreeSet<String> = BTreeSet::new();
    let mut restores: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for answered in &answers {
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "case {CASE:?}: every invocation of the burst must be served, got {} {}",
            answered.status,
            answered.text()
        );
        let document = answered.json();
        let read = |member: &str| -> String {
            document
                .get(member)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let restore_id = read("restore_id");
        assert_ne!(
            restore_id, NO_RESTORE,
            "case {CASE:?}: every restored environment runs its after-restore hook, got {}",
            answered.text()
        );
        inits.insert(read("init_id"));
        restores
            .entry(read("environment"))
            .or_default()
            .insert(restore_id);
    }

    // ONE id across the whole burst: it was minted while the snapshot was being taken, so every
    // environment restored from that snapshot holds the same one.
    assert_eq!(
        inits.len(),
        1,
        "case {CASE:?}: expected one id minted by the snapshotted initialization across the \
         burst, got {inits:?}"
    );
    // And one id per ENVIRONMENT: the after-restore hook ran once in each, so an environment
    // holds exactly one and no two environments hold the same.
    let minted: Vec<&String> = restores.values().flatten().collect();
    let distinct: BTreeSet<&&String> = minted.iter().collect();
    assert_eq!(
        (restores.values().all(|held| held.len() == 1), distinct.len()),
        (true, restores.len()),
        "case {CASE:?}: expected one restore-minted id per execution environment and no two \
         alike, got {restores:?}"
    );
}

/// RULE: a restore that runs past the span one is allowed fails the invocation with the
/// modelled `SnapStartTimeoutException` at HTTP 408 and leaves the version `Active`, while a
/// version whose after-restore hook returns inside that span keeps answering.
#[tokio::test]
async fn a_restore_that_runs_out_of_time_refuses_the_invocation() {
    const CASE: &str = "a quick after-restore hook beside a slow one";
    const QUICK: &str = "snapstart-restore-quick";
    const SLOW: &str = "snapstart-restore-slow";

    let router = router();
    given_snap_start_function(
        &router,
        CASE,
        QUICK,
        SLOW_AFTER_RESTORE,
        json!({ PAUSE_VARIABLE: "0" }),
    )
    .await;
    given_snap_start_function(
        &router,
        CASE,
        SLOW,
        SLOW_AFTER_RESTORE,
        json!({ PAUSE_VARIABLE: SLOW_HOOK_SECONDS }),
    )
    .await;
    let quick_version = given_published_version(&router, CASE, QUICK).await;
    let slow_version = given_published_version(&router, CASE, SLOW).await;

    // The quick twin is the control: its hook returns inside the span, so the restore completes
    // and the handler reports it finished.
    let served = invoke(
        &router,
        QUICK,
        Some(&quick_version),
        &json!({ "ticket": "first" }),
    )
    .await;
    assert_eq!(
        (served.status, served.json()),
        (200, json!({ "hook_finished": true, "ticket": "first" })),
        "case {CASE:?}: the quick version must report its finished hook and echo the ticket, got \
         {} {}",
        served.status,
        served.text()
    );

    // The slow twin's restore cannot complete inside the span, so the invocation is refused.
    let refused = invoke(
        &router,
        SLOW,
        Some(&slow_version),
        &json!({ "ticket": "second" }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code().contains(TIMEOUT_CODE)),
        (TIMEOUT_STATUS, true),
        "case {CASE:?}: a restore that ran out of time must be refused {TIMEOUT_STATUS} \
         {TIMEOUT_CODE}, got {} {}",
        refused.status,
        refused.text()
    );
    assert_eq!(
        refused
            .string("Message")
            .or_else(|| refused.string("message")),
        Some(TIMEOUT_MESSAGE.to_string()),
        "case {CASE:?}: expected the sentence AWS words that refusal with, got {}",
        refused.text()
    );

    // The version is left ACTIVE: a restore that ran out of time says nothing about the
    // version, which was snapshotted successfully.
    let read = call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{SLOW}/configuration?Qualifier={slow_version}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.string("State").as_deref(),
        Some(ACTIVE),
        "case {CASE:?}: the version must stay {ACTIVE}, got {}",
        read.text()
    );

    // And the quick twin keeps answering, which is what says the refusal belongs to the one
    // version whose restore ran out of time.
    let again = invoke(
        &router,
        QUICK,
        Some(&quick_version),
        &json!({ "ticket": "third" }),
    )
    .await;
    assert_eq!(
        (again.status, again.json()),
        (200, json!({ "hook_finished": true, "ticket": "third" })),
        "case {CASE:?}: the quick version must keep answering, got {} {}",
        again.status,
        again.text()
    );
}
