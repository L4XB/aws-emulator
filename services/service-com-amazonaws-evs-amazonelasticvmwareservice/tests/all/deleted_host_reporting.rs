// SPDX-License-Identifier: CC0-1.0

//! What a kept host record reports once the host has reached the terminal `DELETED`
//! state.
//!
//! The rule under test: a member of a reported record that names a resource the record
//! HOLDS is reported only while it holds that resource. `networkInterfaces` is "The
//! elastic network interfaces that are attached to the host" and `ipAddress` is "The IP
//! address of the host" (`Host` shape docs), and a host that has reached `DELETED` holds
//! neither — its deletion terminated the Amazon EC2 bare metal instance an ESX host IS,
//! the account's own Amazon EC2 store removed the interfaces attached to that instance
//! with it, and every address the host occupied in the environment's `vmkManagement`
//! VLAN subnet is free for the next host. So a record Amazon EVS keeps only so a later
//! read still reports the deletion names no resource that is gone: no `eni-` id the
//! account holds no interface for, and no address another host may since have been
//! given.
//!
//! What such a record goes on reporting is what the host was built from and what still
//! exists: `hostName`, `hostState`, the stamps, the SSH key pair, the instance type, and
//! `ec2InstanceId` — the account's EC2 store keeps the terminated instance that id names,
//! so that id still resolves.
//!
//! What the rule generalises over, and so what the tables below span: the size of the
//! VLAN subnet block the hosts are addressed out of, how many hosts the environment
//! holds, WHICH of them the request deletes (the only one, the first, a middle one, the
//! last), and whether the record is read through `ListEnvironmentHosts` or through the
//! `@idempotent` repeat of `DeleteEnvironmentHost`. The host that is still being deleted
//! (`DELETING`) is the control at the other end: its interfaces and its address are still
//! its own, so they are still reported.
//!
//! Both services are mounted on ONE shared engine (the harness
//! `tests/all/host_network_interfaces.rs` owns) and every call goes over the wire the way
//! a client makes it — awsJson1_0 for Amazon EVS, ec2Query for Amazon EC2 — so what is
//! asserted is the cross-service fact: every interface id a listing reports is one the
//! account's EC2 store really holds.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use serde_json::{json, Value};

use crate::environment_lifecycle::{call, error_type, POLL_DEADLINE, POLL_INTERVAL};
use crate::host_network_interfaces::{
    instance_id_of, interface_ids_of, management_ip_of, Emulator,
};

/// The error code Amazon EC2 refuses an interface id it holds no record for with — what
/// makes "the account no longer holds this interface" an observation rather than a guess
/// (`tests/all/host_network_interfaces.rs` owns that rule).
const INTERFACE_NOT_FOUND: &str = "InvalidNetworkInterfaceID.NotFound";

/// The members a kept `DELETED` record goes on reporting, because each of them is a fact
/// about the host that outlives it or names a record that still exists.
const KEPT_MEMBERS: [&str; 6] = [
    "hostName",
    "hostState",
    "createdAt",
    "modifiedAt",
    "keyName",
    "instanceType",
];

/// Every host of one environment, as `ListEnvironmentHosts` reports them, keyed by
/// `hostName`.
async fn listed_hosts(
    emulator: &Emulator,
    case: &str,
    environment: &str,
) -> BTreeMap<String, Value> {
    let (status, body) = call(
        &emulator.router,
        "ListEnvironmentHosts",
        &json!({ "environmentId": environment }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironmentHosts expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["environmentHosts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentHosts in {body}"))
        .iter()
        .map(|host| {
            (
                host["hostName"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every listed host carries a name, got {host}")
                    })
                    .to_string(),
                host.clone(),
            )
        })
        .collect()
}

/// Whether a reported host carries `member` at all: a member the record does not report
/// is one the response does not serialise, which reads as absent here.
fn reports(host: &Value, member: &str) -> bool {
    !host.get(member).unwrap_or(&Value::Null).is_null()
}

/// Look at the environment's hosts again and again until the host `host_name` reports
/// `expected`, and answer that entry.
///
/// The move to `DELETED` is owed by the clock, so the test waits for the CONDITION with
/// [`POLL_DEADLINE`] of room rather than for a span a faster or busier host measures
/// differently.
async fn poll_host_state(
    emulator: &Emulator,
    case: &str,
    environment: &str,
    host_name: &str,
    expected: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let listed = listed_hosts(emulator, case, environment).await;
        let found = listed.get(host_name).cloned();
        let state = found
            .as_ref()
            .and_then(|host| host["hostState"].as_str().map(str::to_string));
        if state.as_deref() == Some(expected) {
            return found.expect("a host whose state was read is one the listing reported");
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: host {host_name} must reach {expected}; it reports {state:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the account's Amazon EC2 store holds NONE of `interface_ids` — each
/// id asked for on its own, so the loop cannot exit while one of them is still held.
async fn poll_interfaces_released(emulator: &Emulator, case: &str, interface_ids: &[String]) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let mut still_held: Vec<String> = Vec::new();
        let mut last = String::new();
        for interface_id in interface_ids {
            let (status, body) = emulator.describe_interfaces(&[interface_id.as_str()]).await;
            if !(status == 400 && body.contains(INTERFACE_NOT_FOUND)) {
                still_held.push(interface_id.clone());
                last = format!("{status} {body}");
            }
        }
        if still_held.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: a deleted host's ENIs must stop being held by the account; \
             {still_held:?} still resolve; last read {last}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert that every `networkInterfaceId` the listing reports, for whichever host
/// reports it, names an interface the account's own Amazon EC2 store holds.
async fn assert_every_listed_interface_resolves(
    emulator: &Emulator,
    case: &str,
    listed: &BTreeMap<String, Value>,
) {
    for (host_name, host) in listed {
        if !reports(host, "networkInterfaces") {
            continue;
        }
        for interface_id in interface_ids_of(host, case) {
            let (status, body) = emulator.describe_interfaces(&[interface_id.as_str()]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: host {host_name} reports {interface_id}, so the account must \
                 hold that interface; DescribeNetworkInterfaces answered {status} {body}"
            );
        }
    }
}

/// The `ipAddress` every listed host reports, for the hosts that report one.
fn reported_addresses(listed: &BTreeMap<String, Value>) -> Vec<(String, String)> {
    listed
        .iter()
        .filter(|(_, host)| reports(host, "ipAddress"))
        .map(|(host_name, host)| {
            (
                host_name.clone(),
                host["ipAddress"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_deleted_host_reports_no_interface_and_no_address_it_no_longer_holds() {
    // Each row differs in what the rule generalises over: the VLAN subnet block the hosts
    // are addressed out of (inside the `/28`…`/24` range Amazon EVS allows, `InitialVlans`
    // doc), how many hosts the environment holds, and which of them is deleted.
    let rows: [(&str, u8, usize, usize); 4] = [
        ("the only host of a 28 block", 28, 1, 0),
        ("the first of two in a 27 block", 27, 2, 0),
        ("a middle host of three in a 26 block", 26, 3, 1),
        ("the last of three in a 24 block", 24, 3, 2),
    ];

    for (case, prefix_len, host_count, target_index) in rows {
        let emulator = Emulator::new();
        let environment = emulator.deployed_environment(case, prefix_len).await;

        // Every host of the environment, with the resources the create reported for it.
        let mut created: Vec<(String, String, Vec<String>)> = Vec::new();
        for index in 1..=host_count {
            let host_name = format!("esx-{index}");
            let host = emulator.create_host(case, &environment, &host_name).await;
            let address = management_ip_of(&host, case);
            let interfaces = interface_ids_of(&host, case);
            assert_eq!(
                interfaces.len(),
                2,
                "case {case:?}: host {host_name} must report the two ENIs Amazon EVS \
                 provisions, got {interfaces:?}"
            );
            created.push((host_name, address, interfaces));
        }
        let (target_name, target_address, target_interfaces) = created[target_index].clone();
        let target_instance = {
            let listed = listed_hosts(&emulator, case, &environment).await;
            let entry = listed
                .get(&target_name)
                .unwrap_or_else(|| panic!("case {case:?}: {target_name} must be listed"));
            // The control: while the host holds them, both members are reported.
            assert_eq!(
                management_ip_of(entry, case),
                target_address,
                "case {case:?}: a live host reports the address it holds"
            );
            assert_eq!(
                interface_ids_of(entry, case),
                target_interfaces,
                "case {case:?}: a live host reports the interfaces attached to it"
            );
            instance_id_of(entry, case)
        };

        // The call that starts the removal reports the host as it stands at that instant:
        // DELETING, still holding its address and its interfaces, because the instance
        // they belong to has only begun shutting down.
        let started = emulator.delete_host(case, &environment, &target_name).await;
        assert_eq!(
            started["host"]["hostState"],
            json!("DELETING"),
            "case {case:?}: the delete reports the host on its way out, got {}",
            started["host"]
        );
        assert_eq!(
            management_ip_of(&started["host"], case),
            target_address,
            "case {case:?}: a DELETING host still holds its address"
        );
        assert_eq!(
            interface_ids_of(&started["host"], case),
            target_interfaces,
            "case {case:?}: a DELETING host still holds its interfaces"
        );

        // Past the terminal state the clock owes it, the record is kept and reports the
        // deletion — and reports neither of the two resources that deletion took away.
        let deleted = poll_host_state(&emulator, case, &environment, &target_name, "DELETED").await;
        assert!(
            !reports(&deleted, "networkInterfaces"),
            "case {case:?}: a DELETED host's interfaces went with the instance it was, so it \
             must report none, got {deleted}"
        );
        assert!(
            !reports(&deleted, "ipAddress"),
            "case {case:?}: a DELETED host holds no address of the vmkManagement subnet, so it \
             must report none, got {deleted}"
        );
        for member in KEPT_MEMBERS {
            assert!(
                reports(&deleted, member),
                "case {case:?}: a kept record still reports {member}, got {deleted}"
            );
        }
        // `ec2InstanceId` stays because it still names a record: Amazon EC2 keeps the
        // terminated instance the host ran on.
        assert_eq!(
            instance_id_of(&deleted, case),
            target_instance,
            "case {case:?}: a kept record names the instance the host ran on"
        );
        let described = emulator.describe_instance(case, &target_instance).await;
        assert!(
            described.contains(target_instance.as_str()),
            "case {case:?}: the terminated instance {target_instance} must still be held by the \
             account, got {described}"
        );

        // And the ids it used to report really are gone from the account, which is what
        // makes reporting them a defect.
        poll_interfaces_released(&emulator, case, &target_interfaces).await;
        let listed = listed_hosts(&emulator, case, &environment).await;
        assert_every_listed_interface_resolves(&emulator, case, &listed).await;

        // Every other host is untouched: it still reports its own address and its own
        // interfaces.
        for (host_name, address, interfaces) in &created {
            if host_name == &target_name {
                continue;
            }
            let entry = listed
                .get(host_name)
                .unwrap_or_else(|| panic!("case {case:?}: {host_name} must still be listed"));
            assert_eq!(
                management_ip_of(entry, case),
                *address,
                "case {case:?}: another host's delete must not change {host_name}"
            );
            assert_eq!(
                interface_ids_of(entry, case),
                *interfaces,
                "case {case:?}: another host's delete must not change {host_name}"
            );
        }

        // The `@idempotent` repeat reports that same kept record, so it reports neither
        // member either.
        let repeated = emulator.delete_host(case, &environment, &target_name).await;
        assert_eq!(
            repeated["host"]["hostState"],
            json!("DELETED"),
            "case {case:?}: a repeated delete reports the host as it stands, got {}",
            repeated["host"]
        );
        assert!(
            !reports(&repeated["host"], "networkInterfaces"),
            "case {case:?}: the repeat reports the same kept record, got {}",
            repeated["host"]
        );
        assert!(
            !reports(&repeated["host"], "ipAddress"),
            "case {case:?}: the repeat reports the same kept record, got {}",
            repeated["host"]
        );
    }
}

#[tokio::test]
async fn the_address_a_deleted_host_freed_is_reported_by_its_next_holder_alone() {
    // Each row differs in the subnet block and in which host of the environment frees its
    // address for the host added next.
    let rows: [(&str, u8, usize, usize); 3] = [
        ("the only host of a 28 block", 28, 1, 0),
        ("a middle host of three in a 27 block", 27, 3, 1),
        ("the last of two in a 24 block", 24, 2, 1),
    ];

    for (case, prefix_len, host_count, target_index) in rows {
        let emulator = Emulator::new();
        let environment = emulator.deployed_environment(case, prefix_len).await;
        let mut created: Vec<(String, String, Vec<String>)> = Vec::new();
        for index in 1..=host_count {
            let host_name = format!("esx-{index}");
            let host = emulator.create_host(case, &environment, &host_name).await;
            created.push((
                host_name,
                management_ip_of(&host, case),
                interface_ids_of(&host, case),
            ));
        }
        let (target_name, freed_address, freed_interfaces) = created[target_index].clone();

        let _ = emulator.delete_host(case, &environment, &target_name).await;
        poll_host_state(&emulator, case, &environment, &target_name, "DELETED").await;

        // The addresses of a host that is gone are free for the next one, which is why
        // the kept record may not report one: the next host is given that very address.
        let replacement = emulator.create_host(case, &environment, "esx-next").await;
        assert_eq!(
            management_ip_of(&replacement, case),
            freed_address,
            "case {case:?}: the address {freed_address} the deleted host freed goes to the next \
             host, got {replacement}"
        );
        let replacement_interfaces = interface_ids_of(&replacement, case);

        // So one page of the listing can never report one address twice.
        let listed = listed_hosts(&emulator, case, &environment).await;
        let addresses = reported_addresses(&listed);
        let distinct: BTreeSet<&String> = addresses.iter().map(|(_, address)| address).collect();
        assert_eq!(
            distinct.len(),
            addresses.len(),
            "case {case:?}: no two hosts of one listing may report the same ipAddress, got \
             {addresses:?}"
        );
        // The replacement is a new host: its interfaces are new records of the account,
        // and every id the listing reports resolves.
        for (host_name, host) in &listed {
            if host_name == &target_name {
                continue;
            }
            assert!(
                reports(host, "networkInterfaces"),
                "case {case:?}: the live host {host_name} reports its interfaces, got {host}"
            );
        }
        assert_every_listed_interface_resolves(&emulator, case, &listed).await;
        // A host added under a freed address is a NEW host: it gets interfaces of its own
        // rather than the records the deletion removed.
        for interface_id in &replacement_interfaces {
            assert!(
                !freed_interfaces.contains(interface_id),
                "case {case:?}: the next host's interfaces are fresh records, got \
                 {replacement_interfaces:?} against the deleted host's {freed_interfaces:?}"
            );
        }
    }
}
