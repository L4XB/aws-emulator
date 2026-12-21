// SPDX-License-Identifier: CC0-1.0

//! What an instance read PROJECTS of one stored instance: the IOPS its system
//! volume provides, the text its IPv6 addresses are written in, the metadata
//! configuration Lightsail creates it with, and every modelled member of each
//! firewall rule — read back through `GetInstance` and `GetInstancePortStates`,
//! driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the handlers and the serializer
//! are exercised rather than bypassed.
//!
//! The rule under test: a read serves every member the model defines for what it
//! reports, with the value the store holds for it — a LIST member empty rather
//! than left out, a string member the service holds no value for as the empty
//! string, each enumerated value and fixed phrase spelled as this service's own
//! responses spell it, a volume's `iops` derived from the kind of volume it was
//! provisioned as and the size it has, an IPv6 address written in its canonical
//! text form, and a new instance's metadata service reported with the
//! configuration it is created with.
//!
//! Each case is a TABLE whose rows differ along what the rule generalises over:
//! the plan (and so the system volume's size, from the smallest in the catalog
//! to the largest), the platform (and so which management port the default
//! firewall opens), the address families the instance has (and so which address
//! list of a rule carries nothing), and — for the IOPS — how the system volume
//! was provisioned: new with the instance, or restored from a snapshot.

use serde_json::{json, Value};

// The harness and the settle poll this test target already publishes: a sibling
// suite drives the service through the same front door rather than standing up a
// second one.
use crate::instance_lifecycle::{is_canonical_ipv6, wait_for_state, Emulator};

/// The zone every instance in this suite is created in; nothing under test here
/// is zonal, so one zone serves every case.
const ZONE: &str = "us-east-1a";

/// The IOPS a Lightsail instance's NEWLY provisioned system volume provides: the
/// flat baseline of the current general purpose SSD generation, which it reports
/// whatever plan the instance runs on.
///
/// SOURCE: recorded behaviour — a created instance reports this figure where the
/// per-GB baseline of the previous generation would give its plan's SSD size a
/// figure of its own (see [`restored_volume_iops`]).
const CREATED_SYSTEM_VOLUME_IOPS: i64 = 3_000;

/// The IOPS a volume of the PREVIOUS general purpose SSD generation provides at
/// `size_in_gb`: 3 per GB, never below 100 and never above 16,000 — the
/// published baseline of that volume type, which is what a system volume
/// restored from a snapshot and a block storage disk each report.
fn restored_volume_iops(size_in_gb: i64) -> i64 {
    (size_in_gb * 3).clamp(100, 16_000)
}

/// The metadata configuration Lightsail creates an instance's metadata service
/// with: a signed token required of a metadata request, the endpoint serving, and
/// the as-created hop limit — one more than the single hop that reaches the
/// instance itself.
///
/// SOURCE: recorded behaviour. The modelled `httpTokens` documents only what an
/// UPDATE naming no value means (`optional`), which is not what a new instance
/// reports.
const CREATED_HTTP_TOKENS: &str = "required";
/// See [`CREATED_HTTP_TOKENS`].
const CREATED_HTTP_ENDPOINT: &str = "enabled";
/// See [`CREATED_HTTP_TOKENS`].
const CREATED_HOP_LIMIT: i64 = 2;

/// The stored instance `name`, as `GetInstance` reports it.
async fn instance(emulator: &Emulator, name: &str) -> Value {
    emulator
        .ok("GetInstance", json!({"instanceName": name}))
        .await["instance"]
        .clone()
}

/// The `portStates` `GetInstancePortStates` reports for `name`.
async fn port_states(emulator: &Emulator, name: &str) -> Vec<Value> {
    let body = emulator
        .ok("GetInstancePortStates", json!({"instanceName": name}))
        .await;
    body["portStates"]
        .as_array()
        .unwrap_or_else(|| panic!("case {name}: expected a portStates array, got {body:?}"))
        .clone()
}

/// The `networking.ports` `GetInstance` reports for `name`.
fn networking_ports(case: &str, instance: &Value) -> Vec<Value> {
    instance["networking"]["ports"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a ports array, got {instance:?}"))
        .clone()
}

/// The system volume of the instance `instance` describes: `hardware.disks[0]`,
/// the one volume every instance has.
fn system_disk(case: &str, instance: &Value) -> Value {
    let disks = instance["hardware"]["disks"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a disks array, got {instance:?}"));
    let first = disks
        .first()
        .unwrap_or_else(|| panic!("case {case}: expected the system volume, got {disks:?}"));
    assert_eq!(
        first["isSystemDisk"].as_bool(),
        Some(true),
        "case {case}: expected the system volume first, got {first:?}"
    );
    first.clone()
}

/// Create the instance `name` and wait until the clock has it `running`, so the
/// record read back is a settled one.
async fn running_instance(
    emulator: &Emulator,
    name: &str,
    blueprint_id: &str,
    bundle_id: &str,
    ip_address_type: Option<&str>,
) {
    let mut body = json!({
        "instanceNames": [name],
        "availabilityZone": ZONE,
        "blueprintId": blueprint_id,
        "bundleId": bundle_id,
    });
    if let Some(ip_address_type) = ip_address_type {
        body["ipAddressType"] = json!(ip_address_type);
    }
    emulator.ok("CreateInstances", body).await;
    wait_for_state(emulator, name, "running").await;
}

// ---------------------------------------------------------------------------
// The created-instance table
// ---------------------------------------------------------------------------

/// One instance this suite creates, and what its plan and platform decide about
/// the record a read must then project.
struct CreatedRow {
    case: &'static str,
    /// A blueprint id this service publishes (`GetBlueprints`).
    blueprint_id: &'static str,
    /// A bundle id this service publishes (`GetBundles`).
    bundle_id: &'static str,
    /// What the create names, or `None` to send none (the modelled `dualstack`
    /// default).
    ip_address_type: Option<&'static str>,
    /// The effective address type, which decides which address families the
    /// instance — and so each of its default firewall rules — has.
    effective_ip_address_type: &'static str,
    /// The SSD size that plan publishes for that platform, in GB.
    disk_size_in_gb: i64,
    /// The management port the platform's default firewall opens beside HTTP:
    /// SSH for a Linux/Unix blueprint, RDP for a Windows one.
    management_port: i64,
}

/// The table. The rows span the catalog from its smallest plan to its largest —
/// so the per-GB baseline would give five different figures — both platforms,
/// and all three address types.
const CREATED_ROWS: &[CreatedRow] = &[
    CreatedRow {
        case: "Linux on the smallest plan, the default dual-stack addressing",
        blueprint_id: "amazon_linux_2023",
        bundle_id: "nano_3_0",
        ip_address_type: None,
        effective_ip_address_type: "dualstack",
        disk_size_in_gb: 20,
        management_port: 22,
    },
    CreatedRow {
        case: "Linux on a mid plan, IPv4 only",
        blueprint_id: "amazon_linux_2023",
        bundle_id: "medium_3_0",
        ip_address_type: Some("ipv4"),
        effective_ip_address_type: "ipv4",
        disk_size_in_gb: 80,
        management_port: 22,
    },
    CreatedRow {
        case: "an application blueprint, IPv6 only",
        blueprint_id: "wordpress",
        bundle_id: "small_3_0",
        ip_address_type: Some("ipv6"),
        effective_ip_address_type: "ipv6",
        disk_size_in_gb: 60,
        management_port: 22,
    },
    CreatedRow {
        case: "Windows, whose default firewall opens RDP",
        blueprint_id: "windows_server_2022",
        bundle_id: "large_3_0",
        ip_address_type: Some("dualstack"),
        effective_ip_address_type: "dualstack",
        disk_size_in_gb: 160,
        management_port: 3389,
    },
    CreatedRow {
        case: "the largest plan in the catalog",
        blueprint_id: "amazon_linux_2023",
        bundle_id: "4xlarge_3_0",
        ip_address_type: Some("dualstack"),
        effective_ip_address_type: "dualstack",
        disk_size_in_gb: 1_280,
        management_port: 22,
    },
];

/// The whole-address blocks a rule of an instance with `ip_address_type` admits:
/// each family's block present exactly when that address type gives the instance
/// an address of the family.
fn anywhere_cidrs(ip_address_type: &str) -> (Value, Value) {
    let ipv4 = matches!(ip_address_type, "ipv4" | "dualstack");
    let ipv6 = matches!(ip_address_type, "ipv6" | "dualstack");
    (
        if ipv4 { json!(["0.0.0.0/0"]) } else { json!([]) },
        if ipv6 { json!(["::/0"]) } else { json!([]) },
    )
}

/// The `accessFrom` of a rule open to every address an instance with
/// `ip_address_type` has: the phrase names the whole ranges it admits, both of
/// them where the instance has both families.
fn anywhere_access_from(ip_address_type: &str) -> &'static str {
    match ip_address_type {
        "dualstack" => "Anywhere (0.0.0.0/0 and ::/0)",
        "ipv6" => "Anywhere (::/0)",
        _ => "Anywhere (0.0.0.0/0)",
    }
}

/// Every member the modelled `InstancePortState` defines, for the default rule on
/// `port` of an instance with `ip_address_type`.
fn want_port_state(port: i64, ip_address_type: &str) -> Value {
    let (cidrs, ipv6_cidrs) = anywhere_cidrs(ip_address_type);
    json!({
        "fromPort": port,
        "toPort": port,
        "protocol": "tcp",
        "state": "open",
        "cidrs": cidrs,
        "ipv6Cidrs": ipv6_cidrs,
        "cidrListAliases": [],
    })
}

/// Every member the modelled `InstancePortInfo` defines, for the same rule.
fn want_port_info(port: i64, ip_address_type: &str) -> Value {
    let (cidrs, ipv6_cidrs) = anywhere_cidrs(ip_address_type);
    json!({
        "fromPort": port,
        "toPort": port,
        "protocol": "tcp",
        "accessDirection": "inbound",
        "accessFrom": anywhere_access_from(ip_address_type),
        "accessType": "public",
        "commonName": "",
        "cidrs": cidrs,
        "ipv6Cidrs": ipv6_cidrs,
        "cidrListAliases": [],
    })
}

/// RULE: a created instance reads back with every modelled member of its system
/// volume, its addresses, its metadata configuration and its firewall served —
/// each list member EMPTY rather than absent where the instance holds nothing of
/// that kind, each enumerated value and fixed phrase spelled as this service
/// spells it, and the volume's IOPS the flat baseline a newly provisioned system
/// volume provides whatever its size.
#[tokio::test]
async fn a_created_instance_projects_its_volume_addresses_metadata_and_firewall() {
    let emulator = Emulator::new();

    for (index, row) in CREATED_ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("projection-{index}");
        running_instance(
            &emulator,
            &name,
            row.blueprint_id,
            row.bundle_id,
            row.ip_address_type,
        )
        .await;
        let instance = instance(&emulator, &name).await;

        // The system volume: the plan's SSD, reporting the IOPS a newly
        // provisioned volume provides — the same figure at every size, where the
        // per-GB baseline would give this plan one of its own.
        let disk = system_disk(case, &instance);
        assert_eq!(
            disk["sizeInGb"].as_i64(),
            Some(row.disk_size_in_gb),
            "case {case}: expected the plan's SSD size, got {disk:?}"
        );
        assert_eq!(
            disk["iops"].as_i64(),
            Some(CREATED_SYSTEM_VOLUME_IOPS),
            "case {case}: expected a newly provisioned system volume to report \
             {CREATED_SYSTEM_VOLUME_IOPS} IOPS, got {disk:?}"
        );

        // The addresses: one IPv6 address exactly when the address type gives the
        // instance the family, each written the way an IPv6 address is written.
        let ipv6 = instance["ipv6Addresses"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected an ipv6Addresses array, got {instance:?}"))
            .clone();
        assert_eq!(
            ipv6.len(),
            usize::from(matches!(row.effective_ip_address_type, "ipv6" | "dualstack")),
            "case {case}: expected the addresses the type gives the instance, got {ipv6:?}"
        );
        for address in &ipv6 {
            let address = address.as_str().unwrap_or_default();
            assert!(
                is_canonical_ipv6(address),
                "case {case}: expected the canonical text form of an IPv6 address, got \
                 {address:?}"
            );
        }

        // The metadata configuration an instance is created with.
        let options = instance["metadataOptions"].clone();
        assert_eq!(
            (
                options["state"].as_str(),
                options["httpTokens"].as_str(),
                options["httpEndpoint"].as_str(),
                options["httpPutResponseHopLimit"].as_i64(),
            ),
            (
                Some("applied"),
                Some(CREATED_HTTP_TOKENS),
                Some(CREATED_HTTP_ENDPOINT),
                Some(CREATED_HOP_LIMIT),
            ),
            "case {case}: expected the as-created metadata configuration, got {options:?}"
        );

        // The firewall, through both reads: the same two rules, with every
        // modelled member of each served — highest port range first through the
        // instance read, and lowest first through the firewall read.
        let mut ports = [row.management_port, 80];
        ports.sort_unstable();
        let want_states: Vec<Value> = ports
            .iter()
            .map(|port| want_port_state(*port, row.effective_ip_address_type))
            .collect();
        let want_infos: Vec<Value> = ports
            .iter()
            .rev()
            .map(|port| want_port_info(*port, row.effective_ip_address_type))
            .collect();
        assert_eq!(
            Value::Array(port_states(&emulator, &name).await),
            Value::Array(want_states.clone()),
            "case {case}: expected GetInstancePortStates to serve {want_states:?}"
        );
        assert_eq!(
            Value::Array(networking_ports(case, &instance)),
            Value::Array(want_infos.clone()),
            "case {case}: expected networking.ports to serve {want_infos:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The restored-instance table
// ---------------------------------------------------------------------------

/// One restore of the one snapshot below: the plan it is restored onto, and the
/// SSD size that plan publishes.
///
/// The rows differ along the restored volume's size, which is what its IOPS
/// follow: one small enough that the per-GB baseline falls under the floor, and
/// two above it.
struct RestoredRow {
    case: &'static str,
    bundle_id: &'static str,
    disk_size_in_gb: i64,
}

/// The table.
const RESTORED_ROWS: &[RestoredRow] = &[
    RestoredRow {
        case: "restored onto the snapshot's own plan, under the per-GB floor",
        bundle_id: "nano_3_0",
        disk_size_in_gb: 20,
    },
    RestoredRow {
        case: "restored onto the next plan up",
        bundle_id: "micro_3_0",
        disk_size_in_gb: 40,
    },
    RestoredRow {
        case: "restored onto a mid plan",
        bundle_id: "medium_3_0",
        disk_size_in_gb: 80,
    },
];

/// RULE: a system volume restored from a snapshot is not newly provisioned, so
/// the IOPS it provides are the figure its SIZE earns under the per-GB baseline
/// of the generation it was captured as — which is what the instance it was
/// restored into reports, where a directly created instance reports the flat
/// baseline.
#[tokio::test]
async fn a_restored_system_volume_reports_the_iops_its_size_earns() {
    let emulator = Emulator::new();

    // The source: a created instance, whose own system volume was provisioned
    // new — the contrast every row below is read against.
    running_instance(&emulator, "restore-source", "amazon_linux_2023", "nano_3_0", None).await;
    let source = instance(&emulator, "restore-source").await;
    assert_eq!(
        system_disk("the created source instance", &source)["iops"].as_i64(),
        Some(CREATED_SYSTEM_VOLUME_IOPS),
        "case the created source instance: expected the flat baseline of a newly provisioned \
         system volume, got {source:?}"
    );

    emulator
        .ok(
            "CreateInstanceSnapshot",
            json!({
                "instanceName": "restore-source",
                "instanceSnapshotName": "restore-source-snapshot",
            }),
        )
        .await;
    wait_for_snapshot(&emulator, "restore-source-snapshot").await;

    for (index, row) in RESTORED_ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("restored-{index}");
        emulator
            .ok(
                "CreateInstancesFromSnapshot",
                json!({
                    "instanceNames": [&name],
                    "availabilityZone": ZONE,
                    "bundleId": row.bundle_id,
                    "instanceSnapshotName": "restore-source-snapshot",
                }),
            )
            .await;
        wait_for_state(&emulator, &name, "running").await;

        let restored = instance(&emulator, &name).await;
        let disk = system_disk(case, &restored);
        assert_eq!(
            disk["sizeInGb"].as_i64(),
            Some(row.disk_size_in_gb),
            "case {case}: expected the restore plan's SSD size, got {disk:?}"
        );
        assert_eq!(
            disk["iops"].as_i64(),
            Some(restored_volume_iops(row.disk_size_in_gb)),
            "case {case}: expected the IOPS a restored volume of {} GB earns, got {disk:?}",
            row.disk_size_in_gb
        );
    }
}

/// Poll the account's instance snapshots until `name` is `available`, so it can
/// be restored.
///
/// The transition is owed by the clock, not by the poll: it arrives without
/// anyone asking more than once.
async fn wait_for_snapshot(emulator: &Emulator, name: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let body = emulator.ok("GetInstanceSnapshots", json!({})).await;
        let state = body["instanceSnapshots"]
            .as_array()
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| entry["name"].as_str() == Some(name))
                    .and_then(|entry| entry["state"].as_str().map(str::to_string))
            })
            .unwrap_or_default();
        if state == "available" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case waiting for snapshot {name}: expected it available, got {state:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}
