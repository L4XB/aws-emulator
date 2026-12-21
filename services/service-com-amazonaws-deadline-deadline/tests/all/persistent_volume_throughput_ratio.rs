// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a fleet's persistent volume throughput-to-IOPS ratio.
//!
//! The rule under test: a service managed fleet's persistent volume is an EBS gp3 volume, so
//! it may carry at most a quarter of a MiB/s of throughput per provisioned IOPS. The members
//! `iops` and `throughputMiB` each satisfy their own modeled range on their own
//! (`smithy_query(query="shape", shape="PersistentVolumeConfiguration")`: `iops`
//! `range 100..80000`, `throughputMiB` `range 125..2000`), so the RELATION between them is
//! the service's own rule: a configuration above the bound is refused with the modeled
//! `ValidationException` (HTTP 400) stating the ratio the request asked for and the maximum,
//! each to six decimal places, and the fleet is left exactly as it was. A configuration at
//! exactly the bound is accepted and read back by `GetFleet`.
//!
//! Both the create and the update of a fleet are held to it, because a replacement
//! configuration has to hold together exactly as the first one did.
//!
//! The harness (`Emulator`) and the fleet helpers are the ones the `fleet` suite drives the
//! service with, so these tests go through routing, deserialization, constraint validation,
//! the handler and serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::fleet::{at, create_fleet_path, get_fleet_path, service_managed, ROLE_ARN};

/// Where a service managed fleet's persistent volume sits in a read of the fleet.
const VOLUME_PATH: &str = "configuration.serviceManagedEc2.persistentVolumeConfiguration";

/// A service managed EC2 configuration whose persistent volume provisions `iops` and
/// `throughput_mi_b`.
///
/// `mountPath` is the one member of `PersistentVolumeConfiguration` the model requires, so
/// every row carries it.
fn with_volume(iops: i64, throughput_mi_b: i64) -> Value {
    let mut configuration = service_managed("LINUX", "x86_64", "spot", json!({}));
    configuration["serviceManagedEc2"]["persistentVolumeConfiguration"] = json!({
        "sizeGiB": 250,
        "iops": iops,
        "throughputMiB": throughput_mi_b,
        "mountPath": "/mnt/scratch",
        "lastUsedTtlHours": 12,
    });
    configuration
}

/// The sentence this service refuses a volume above the bound with, for the ratio the
/// request asked for.
fn too_high_message(iops: i64, throughput_mi_b: i64) -> String {
    let ratio = throughput_mi_b as f64 / iops as f64;
    format!(
        "Invalid persistent volume configuration: Throughput (MiBps) to iops ratio of \
         {ratio:.6} is too high; maximum is 0.250000 MiBps per iops"
    )
}

/// `POST /2023-10-12/farms/{farmId}/fleets` carrying `configuration`.
async fn create_fleet_with(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    configuration: Value,
) -> (u16, Value) {
    emulator
        .post(
            &create_fleet_path(farm_id),
            json!({
                "displayName": display_name,
                "roleArn": ROLE_ARN,
                "maxWorkerCount": 4,
                "configuration": configuration,
            }),
        )
        .await
}

/// `PATCH /2023-10-12/farms/{farmId}/fleets/{fleetId}` carrying `configuration`.
async fn update_fleet_with(
    emulator: &Emulator,
    farm_id: &str,
    fleet_id: &str,
    configuration: Value,
) -> (u16, Value) {
    emulator
        .call(
            "PATCH",
            &get_fleet_path(farm_id, fleet_id),
            Some(json!({"configuration": configuration})),
            None,
        )
        .await
}

async fn read_fleet(emulator: &Emulator, farm_id: &str, fleet_id: &str) -> Value {
    let (status, body) = emulator.get(&get_fleet_path(farm_id, fleet_id)).await;
    assert_eq!(
        status, 200,
        "GetFleet {fleet_id}: expected 200, got {status} with {body}"
    );
    body
}

/// The rows every test here spans: `(case, iops, throughputMiB, accepted)`.
///
/// They differ along where the pair sits against the quarter-MiB/s-per-IOPS bound — at it
/// from both ends of each modeled range, just past it, and far either side of it.
fn ratio_cases() -> Vec<(&'static str, i64, i64, bool)> {
    vec![
        ("exactly a quarter of the IOPS", 3000, 750, true),
        ("one MiB/s past a quarter", 3000, 751, false),
        ("far below the bound", 80000, 125, true),
        ("the lowest IOPS at the lowest throughput", 500, 125, true),
        ("below the lowest IOPS for that throughput", 400, 125, false),
        ("the modeled maximum throughput at its bound", 8000, 2000, true),
        ("the modeled maximum throughput one IOPS short", 7999, 2000, false),
        ("the modeled minimum IOPS at the lowest throughput", 100, 125, false),
    ]
}

#[tokio::test]
async fn create_fleet_holds_a_persistent_volume_to_the_throughput_per_iops_bound() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Volume create farm").await;

    for (case, iops, throughput, accepted) in ratio_cases() {
        let (status, body) =
            create_fleet_with(&emulator, &farm_id, case, with_volume(iops, throughput)).await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected CreateFleet to answer 200, got {status} with {body}"
            );
            // The accepted volume is what a read of the fleet reports, so the pair is stored
            // rather than merely tolerated.
            let fleet = read_fleet(&emulator, &farm_id, &string_at(&body, "fleetId")).await;
            assert_eq!(
                (
                    at(&fleet, &format!("{VOLUME_PATH}.iops"))
                        .and_then(Value::as_i64),
                    at(&fleet, &format!("{VOLUME_PATH}.throughputMiB"))
                        .and_then(Value::as_i64),
                ),
                (Some(iops), Some(throughput)),
                "case {case:?}: expected the fleet to carry the volume it was created with, \
                 got {fleet}"
            );
        } else {
            let expected = too_high_message(iops, throughput);
            assert_eq!(
                (status, error_code(&body), string_at(&body, "message")),
                (400, "ValidationException".to_string(), expected.clone()),
                "case {case:?}: expected a 400 ValidationException saying {expected:?}, got \
                 {status} with {body}"
            );
        }
    }
}

#[tokio::test]
async fn update_fleet_holds_a_persistent_volume_to_the_throughput_per_iops_bound() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Volume update farm").await;
    let (status, created) = create_fleet_with(
        &emulator,
        &farm_id,
        "the updated fleet",
        with_volume(3000, 750),
    )
    .await;
    assert_eq!(
        status, 200,
        "the first create: expected 200, got {status} with {created}"
    );
    let fleet_id = string_at(&created, "fleetId");

    for (case, iops, throughput, accepted) in ratio_cases() {
        let before = read_fleet(&emulator, &farm_id, &fleet_id).await;
        let (status, body) =
            update_fleet_with(&emulator, &farm_id, &fleet_id, with_volume(iops, throughput)).await;
        let after = read_fleet(&emulator, &farm_id, &fleet_id).await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateFleet to answer 200, got {status} with {body}"
            );
            assert_eq!(
                (
                    at(&after, &format!("{VOLUME_PATH}.iops"))
                        .and_then(Value::as_i64),
                    at(&after, &format!("{VOLUME_PATH}.throughputMiB"))
                        .and_then(Value::as_i64),
                ),
                (Some(iops), Some(throughput)),
                "case {case:?}: expected the update to replace the volume, got {after}"
            );
        } else {
            let expected = too_high_message(iops, throughput);
            assert_eq!(
                (status, error_code(&body), string_at(&body, "message")),
                (400, "ValidationException".to_string(), expected.clone()),
                "case {case:?}: expected a 400 ValidationException saying {expected:?}, got \
                 {status} with {body}"
            );
            // The refusal applied nothing: the fleet carries the configuration it had, and
            // nothing recorded an update against it.
            assert_eq!(
                at(&after, VOLUME_PATH),
                at(&before, VOLUME_PATH),
                "case {case:?}: expected the refused update to leave the volume alone, got \
                 {after} against {before}"
            );
            assert_eq!(
                after.get("updatedAt"),
                before.get("updatedAt"),
                "case {case:?}: expected the refused update to write nothing, got {after}"
            );
        }
    }
}
