// SPDX-License-Identifier: CC0-1.0

//! The task clock keeps driving a placed task AFTER the call that ran it.
//!
//! The RULE under test: **every transition this store's clock owes a task falls due whether or
//! not anybody asks — `Task$lastStatus` walks `PROVISIONING`/`PENDING` to `RUNNING` and on to
//! `STOPPED` once its essential container has exited — so a client that runs a task and then
//! watches it from somewhere else (its queue, its log group, another service's API) still sees
//! it get there.** The one in-process pump that waits for a store's due instants is therefore
//! never stopped by a caller's own bookkeeping: a call that hands its pump's task handle over
//! AFTER that pump has already stood down must leave the pump now driving the store alone,
//! because an aborted pump releases nothing — its claim would be held for good, and from then on
//! every owed transition would fall to whoever happened to call next.
//!
//! The waiting below makes NO Amazon ECS request: it reads the stored record the handlers read,
//! so the only thing that can move the task while it waits is the clock itself.
//!
//! Sources: `smithy_query(query="shape",shape="com.amazonaws.ecs#Task")` for `lastStatus`, and
//! the Amazon ECS Developer Guide's task lifecycle for the statuses a placed task walks.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::{state, EmulatedService};

use crate::ecs_wire::{cluster_with_capacity, list, ok, string};

/// The cluster this suite's task runs in, and the family it runs.
const CLUSTER: &str = "clockpump";
const FAMILY: &str = "clockpumpfamily";

/// The statuses a placed task walks, spelled out rather than imported so a wrong constant in
/// the implementation cannot make this suite pass.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// How long the task is given to get there on the clock alone: many times the spans this store
/// owes it, so a loaded machine delays the suite instead of breaking it. Every wait looks again
/// for the CONDITION.
const SETTLES_WITHIN: Duration = Duration::from_secs(120);

/// How long one look waits before the next.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// Amazon ECS alone over one engine, with the engine handed back so the waiting below can read
/// the stored record instead of calling the service.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// The `lastStatus` the STORE holds for `task_arn`, read the way a handler reads it — so
/// observing costs no Amazon ECS call and moves nothing.
fn stored_status(engine: &Arc<engine::InMemoryEngine>, task_arn: &str) -> String {
    state::service_state(&**engine)
        .expect("the Amazon ECS store is reachable")
        .lock()
        .tasks
        .get(task_arn)
        .map(|task| task.last_status.clone())
        .unwrap_or_default()
}

/// Look again until the store reports `wanted` for `task_arn`, with no call to the service.
async fn until_stored(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    task_arn: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let held = stored_status(engine, task_arn);
        if held == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {task_arn} to reach {wanted} on the clock alone, with no \
             further call; it is {held:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: the clock finishes what a `RunTask` started with no further call — the task reaches
/// `RUNNING` and then `STOPPED` while a stale caller hands its already-ended pump's handle over
/// behind it.
#[tokio::test]
async fn the_task_clock_finishes_what_a_run_started_with_no_further_call() {
    let case = "a task left to the clock";
    let (router, engine) = emulator();
    cluster_with_capacity(&router, CLUSTER, case).await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "containerDefinitions": [{
                "name": "app",
                "image": "busybox:latest",
                "memory": 128,
                // A program that writes a line and exits, so the task's essential container
                // produces the exit status its stop follows.
                "command": ["sh", "-c", "echo done"],
            }],
        }),
        case,
    )
    .await;

    // The claim a pump of this store takes, taken and given back here so the generation is one
    // that has ENDED: this is what a caller holds when its own pump stood down while a later one
    // took over. Looked for in a loop, because the calls above leave this store owed transitions
    // of their own and the pump driving them holds the claim until it is done.
    let store = state::service_state(&*engine).expect("the Amazon ECS store is reachable");
    let stale = {
        let deadline = Instant::now() + SETTLES_WITHIN;
        loop {
            if let Some(generation) = store.lock().start_task_clock_pump() {
                break generation;
            }
            assert!(
                Instant::now() < deadline,
                "setup: the store's task clock pump never stood down after the setup calls"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    };
    store.lock().release_task_clock_pump(stale);

    let run = ok(
        &router,
        "RunTask",
        json!({"cluster": CLUSTER, "taskDefinition": FAMILY, "count": 1}),
        case,
    )
    .await;
    let task_arn = string(&list(&run, "tasks", case)[0], "taskArn", case);

    // The stale hand-over: a claim that has already been released, arriving with its task handle
    // AFTER the run above started the pump now driving this store. It must not stop that pump —
    // every assertion below depends on the clock alone from here on.
    let ended = tokio::spawn(async {});
    store.lock().set_task_clock_pump(stale, ended);

    until_stored(&engine, case, &task_arn, RUNNING).await;
    until_stored(&engine, case, &task_arn, STOPPED).await;
}
