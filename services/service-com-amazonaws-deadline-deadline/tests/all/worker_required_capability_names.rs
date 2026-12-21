// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the capability names a worker must declare when it starts.
//!
//! The rule under test: a worker reporting itself `STARTED` is registering as available to
//! the scheduler, which sizes a host by the capability names every fleet of this service
//! declares for its hosts — the processor and memory amounts, and the operating-system and
//! architecture attributes (`smithy_query(query="shape", shape="WorkerCapabilities")`:
//! `amounts` and `attributes` are each `len 2..17`, which those four names fill). A start
//! report whose capabilities satisfy the modeled list lengths but leave any of those names
//! out is refused with the modeled `ValidationException` (HTTP 400) whose `reason` is
//! `FIELD_VALIDATION_FAILED` and whose message names what is missing, and the worker stays
//! `CREATED`. A report declaring all of them is accepted, answers the worker's log
//! destination and leaves the worker `STARTED`.
//!
//! The harness (`Emulator`) and the fleet and worker helpers are the ones the `fleet` and
//! `worker` suites drive the service with, so these tests go through routing,
//! deserialization, constraint validation, the handler and serialization, exactly as the
//! router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::worker::{create_fleet_with_max, create_worker, get_worker_path};

/// The amount capability naming a worker host's vCPU count.
const AMOUNT_VCPU: &str = "amount.worker.vcpu";
/// The amount capability naming a worker host's memory, in MiB.
const AMOUNT_MEMORY: &str = "amount.worker.memory";
/// The attribute capability naming a worker host's operating system family.
const ATTR_OS_FAMILY: &str = "attr.worker.os.family";
/// The attribute capability naming a worker host's CPU architecture.
const ATTR_CPU_ARCH: &str = "attr.worker.cpu.arch";

/// An amount capability a fleet may declare beside the required ones, so a row can fill the
/// modeled minimum list length without declaring a required name.
const AMOUNT_GPU: &str = "amount.worker.gpu";
/// An attribute capability a fleet may declare beside the required ones, for the same reason.
const ATTR_RENDERER: &str = "attr.worker.renderer";

/// A capabilities report declaring exactly the amount and attribute names given.
fn report(amounts: &[&str], attributes: &[&str]) -> Value {
    json!({
        "amounts": amounts
            .iter()
            .map(|name| json!({"name": name, "value": 8.0}))
            .collect::<Vec<Value>>(),
        "attributes": attributes
            .iter()
            .map(|name| json!({"name": name, "values": ["linux"]}))
            .collect::<Vec<Value>>(),
    })
}

/// Register one worker under a fresh fleet of a fresh farm, and return
/// `(farm_id, fleet_id, worker_id)`.
async fn one_worker(emulator: &Emulator, name: &str) -> (String, String, String) {
    let farm_id = emulator.farm(name).await;
    let fleet_id = create_fleet_with_max(emulator, &farm_id, name, 8).await;
    let (status, created) = create_worker(emulator, &farm_id, &fleet_id, json!({}), None).await;
    assert_eq!(
        status, 200,
        "CreateWorker {name}: expected 200, got {status} with {created}"
    );
    (farm_id, fleet_id, string_at(&created, "workerId"))
}

/// Report `worker_id` STARTED with `capabilities`.
async fn report_started(
    emulator: &Emulator,
    farm_id: &str,
    fleet_id: &str,
    worker_id: &str,
    capabilities: Value,
) -> (u16, Value) {
    emulator
        .call(
            "PATCH",
            &get_worker_path(farm_id, fleet_id, worker_id),
            Some(json!({"status": "STARTED", "capabilities": capabilities})),
            None,
        )
        .await
}

/// The status `GetWorker` reports for the worker.
async fn worker_status(emulator: &Emulator, farm_id: &str, fleet_id: &str, worker_id: &str) -> String {
    let (status, worker) = emulator
        .get(&get_worker_path(farm_id, fleet_id, worker_id))
        .await;
    assert_eq!(
        status, 200,
        "GetWorker {worker_id}: expected 200, got {status} with {worker}"
    );
    string_at(&worker, "status")
}

/// One row of the start-report table: the names a report declares, and the required names it
/// therefore leaves out.
struct Report {
    case: &'static str,
    amounts: Vec<&'static str>,
    attributes: Vec<&'static str>,
    missing: Vec<&'static str>,
}

#[tokio::test]
async fn a_start_report_must_declare_every_required_capability_name() {
    let emulator = Emulator::new();

    // The rows differ along WHICH required names the report leaves out: each one on its own,
    // one of each kind at once, and none at all. Every row satisfies the modeled minimum list
    // length, so what is under test is the names and not the lengths.
    let cases: Vec<Report> = vec![
        Report {
            case: "no vCPU amount",
            amounts: vec![AMOUNT_MEMORY, AMOUNT_GPU],
            attributes: vec![ATTR_OS_FAMILY, ATTR_CPU_ARCH],
            missing: vec![AMOUNT_VCPU],
        },
        Report {
            case: "no memory amount",
            amounts: vec![AMOUNT_VCPU, AMOUNT_GPU],
            attributes: vec![ATTR_OS_FAMILY, ATTR_CPU_ARCH],
            missing: vec![AMOUNT_MEMORY],
        },
        Report {
            case: "no operating system attribute",
            amounts: vec![AMOUNT_VCPU, AMOUNT_MEMORY],
            attributes: vec![ATTR_CPU_ARCH, ATTR_RENDERER],
            missing: vec![ATTR_OS_FAMILY],
        },
        Report {
            case: "no architecture attribute",
            amounts: vec![AMOUNT_VCPU, AMOUNT_MEMORY],
            attributes: vec![ATTR_OS_FAMILY, ATTR_RENDERER],
            missing: vec![ATTR_CPU_ARCH],
        },
        Report {
            case: "neither the vCPU amount nor the architecture",
            amounts: vec![AMOUNT_MEMORY, AMOUNT_GPU],
            attributes: vec![ATTR_OS_FAMILY, ATTR_RENDERER],
            missing: vec![AMOUNT_VCPU, ATTR_CPU_ARCH],
        },
        Report {
            case: "none of them",
            amounts: vec![AMOUNT_GPU, "amount.worker.gpu.memory"],
            attributes: vec![ATTR_RENDERER, "attr.worker.vendor"],
            missing: vec![AMOUNT_VCPU, AMOUNT_MEMORY, ATTR_OS_FAMILY, ATTR_CPU_ARCH],
        },
        Report {
            case: "every required name declared",
            amounts: vec![AMOUNT_VCPU, AMOUNT_MEMORY, AMOUNT_GPU],
            attributes: vec![ATTR_OS_FAMILY, ATTR_CPU_ARCH, ATTR_RENDERER],
            missing: vec![],
        },
    ];

    for row in &cases {
        let case = row.case;
        let (farm_id, fleet_id, worker_id) = one_worker(&emulator, case).await;
        let (status, body) = report_started(
            &emulator,
            &farm_id,
            &fleet_id,
            &worker_id,
            report(&row.amounts, &row.attributes),
        )
        .await;

        if row.missing.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: expected a complete report to answer 200, got {status} with {body}"
            );
            assert!(
                body.get("log").is_some(),
                "case {case:?}: expected the accepted start to answer the worker's log \
                 destination, got {body}"
            );
            assert_eq!(
                worker_status(&emulator, &farm_id, &fleet_id, &worker_id).await,
                "STARTED",
                "case {case:?}: expected the accepted report to start the worker"
            );
            continue;
        }

        let expected = format!(
            "Missing required capability names: {}",
            row.missing.join(", ")
        );
        assert_eq!(
            (
                status,
                error_code(&body),
                string_at(&body, "message"),
                string_at(&body, "reason"),
            ),
            (
                400,
                "ValidationException".to_string(),
                expected.clone(),
                "FIELD_VALIDATION_FAILED".to_string(),
            ),
            "case {case:?}: expected a 400 ValidationException saying {expected:?}, got {status} \
             with {body}"
        );
        assert!(
            body.get("log").is_none(),
            "case {case:?}: expected the refusal to hand back no log destination, got {body}"
        );
        assert_eq!(
            worker_status(&emulator, &farm_id, &fleet_id, &worker_id).await,
            "CREATED",
            "case {case:?}: expected the refused report to leave the worker CREATED"
        );
    }
}

#[tokio::test]
async fn the_required_names_are_asked_of_a_start_report_alone() {
    let emulator = Emulator::new();

    // The requirement is about a worker reporting itself available to the scheduler, so a
    // report of any other status carries whatever capabilities the agent has: the rows are
    // the remaining values of `UpdatedWorkerStatus` (`smithy_query(query="shape",
    // shape="UpdatedWorkerStatus")`: STARTED, STOPPING, STOPPED), each reported from a
    // started worker, plus a report that carries no status at all.
    let incomplete = report(&[AMOUNT_GPU, AMOUNT_MEMORY], &[ATTR_OS_FAMILY, ATTR_CPU_ARCH]);
    for (case, status_member) in [
        ("winding down", Some("STOPPING")),
        ("stopped", Some("STOPPED")),
        ("no status at all", None),
    ] {
        let (farm_id, fleet_id, worker_id) = one_worker(&emulator, case).await;
        // The worker has to be started first for a wind-down report to be valid at all, and
        // that start declares every required name.
        let (code, body) = report_started(
            &emulator,
            &farm_id,
            &fleet_id,
            &worker_id,
            report(
                &[AMOUNT_VCPU, AMOUNT_MEMORY],
                &[ATTR_OS_FAMILY, ATTR_CPU_ARCH],
            ),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the start to answer 200, got {code} with {body}"
        );

        let mut request = json!({"capabilities": incomplete.clone()});
        if let Some(reported) = status_member {
            request["status"] = json!(reported);
        }
        let (code, body) = emulator
            .call(
                "PATCH",
                &get_worker_path(&farm_id, &fleet_id, &worker_id),
                Some(request),
                None,
            )
            .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected a report that is not a start to answer 200, got {code} with \
             {body}"
        );
        assert_eq!(
            worker_status(&emulator, &farm_id, &fleet_id, &worker_id).await,
            status_member.unwrap_or("STARTED"),
            "case {case:?}: expected the worker to carry the status the report named"
        );
    }
}
