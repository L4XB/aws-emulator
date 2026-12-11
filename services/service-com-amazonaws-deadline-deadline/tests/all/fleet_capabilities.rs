// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the capability set a fleet reports, and for the members of a
//! fleet a read reports whether or not the create named them.
//!
//! The rules under test:
//!
//! * a fleet's `capabilities` is the requirement set its own configuration declares,
//!   expressed with this service's reserved worker capability names: the vCPU and memory
//!   windows, the root volume a service managed host is given, the accelerators the fleet
//!   asks for, the operating system family and the CPU architecture, followed by the custom
//!   amounts and attributes the configuration names verbatim;
//! * a customer managed fleet whose create named no `tagPropagationMode` holds — and
//!   reports — `NO_PROPAGATION`, and one that named a mode keeps it;
//! * `description` is `len 0..100`, so a fleet created without one reports the empty
//!   string rather than leaving the member out.
//!
//! The harness (`Emulator`) and the fleet helpers are the ones the `fleet` suite drives the
//! service with, so these tests go through routing, deserialization, constraint validation,
//! the handler and serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};
use crate::fleet::{
    create_fleet_path, customer_managed, get_fleet_path, service_managed, ROLE_ARN,
};

/// One amount capability, as `(name, min, max)`.
///
/// The bounds are compared as numbers rather than as JSON, so an integer a request wrote
/// and the float the response reports it as are one value.
pub(crate) type Amount = (String, Option<f64>, Option<f64>);

/// One attribute capability, as `(name, values)`.
pub(crate) type Attribute = (String, Vec<String>);

/// The reserved worker capability names this service fixes: the names a worker advertises
/// its own host with and a step's host requirements are written in. Only the amounts and
/// attributes themselves come from the fleet's configuration. Each satisfies the modeled
/// name pattern (`smithy_query(query="shape", shape="FleetAmountCapability")`).
const AMOUNT_VCPU: &str = "amount.worker.vcpu";
const AMOUNT_MEMORY: &str = "amount.worker.memory";
const AMOUNT_GPU: &str = "amount.worker.gpu";
const AMOUNT_GPU_MEMORY: &str = "amount.worker.gpu.memory";
const AMOUNT_ROOT_SIZE_GIB: &str = "amount.worker.storage.root.sizegib";
const AMOUNT_ROOT_IOPS: &str = "amount.worker.storage.root.iops";
const AMOUNT_ROOT_THROUGHPUT_MIB: &str = "amount.worker.storage.root.throughputmib";
const ATTR_OS_FAMILY: &str = "attr.worker.os.family";
const ATTR_CPU_ARCH: &str = "attr.worker.cpu.arch";

/// The root volume a service managed host is given when the configuration names none, or
/// names one without this member: every member of `Ec2EbsVolume` declares its own
/// `@default` (`smithy_query(query="shape", shape="Ec2EbsVolume")`).
const DEFAULT_ROOT_SIZE_GIB: f64 = 250.0;
const DEFAULT_ROOT_IOPS: f64 = 3000.0;
const DEFAULT_ROOT_THROUGHPUT_MIB: f64 = 125.0;

/// The amount capabilities a response reports, in the order it reports them.
pub(crate) fn reported_amounts(fleet: &Value) -> Vec<Amount> {
    fleet
        .get("capabilities")
        .and_then(|capabilities| capabilities.get("amounts"))
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        string_at(entry, "name"),
                        entry.get("min").and_then(Value::as_f64),
                        entry.get("max").and_then(Value::as_f64),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The attribute capabilities a response reports, in the order it reports them.
pub(crate) fn reported_attributes(fleet: &Value) -> Vec<Attribute> {
    fleet
        .get("capabilities")
        .and_then(|capabilities| capabilities.get("attributes"))
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let values = entry
                        .get("values")
                        .and_then(Value::as_array)
                        .map(|values| {
                            values
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    (string_at(entry, "name"), values)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Where a configuration's worker capabilities sit, per the union member it uses.
fn declared(configuration: &Value) -> (&Value, bool) {
    if let Some(managed) = configuration.get("customerManaged") {
        (
            managed
                .get("workerCapabilities")
                .expect("workerCapabilities is required on a customer managed configuration"),
            false,
        )
    } else {
        (
            configuration
                .get("serviceManagedEc2")
                .and_then(|managed| managed.get("instanceCapabilities"))
                .expect("instanceCapabilities is required on a service managed configuration"),
            true,
        )
    }
}

/// The amount a declared `min`/`max` window is reported as.
fn window(name: &str, range: &Value) -> Amount {
    (
        name.to_string(),
        range.get("min").and_then(Value::as_f64),
        range.get("max").and_then(Value::as_f64),
    )
}

/// An amount a host is given exactly: a lower bound with nothing above it.
fn fixed(name: &str, value: f64) -> Amount {
    (name.to_string(), Some(value), None)
}

/// A custom amount the configuration named, as the response must report it back.
fn custom_amounts(capabilities: &Value) -> Vec<Amount> {
    capabilities
        .get("customAmounts")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        string_at(entry, "name"),
                        entry.get("min").and_then(Value::as_f64),
                        entry.get("max").and_then(Value::as_f64),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A custom attribute the configuration named, as the response must report it back.
fn custom_attributes(capabilities: &Value) -> Vec<Attribute> {
    capabilities
        .get("customAttributes")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let values = entry
                        .get("values")
                        .and_then(Value::as_array)
                        .map(|values| {
                            values
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    (string_at(entry, "name"), values)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The amount capabilities the fleet of `configuration` must report.
pub(crate) fn expected_amounts(configuration: &Value) -> Vec<Amount> {
    let (capabilities, service_managed) = declared(configuration);
    let mut amounts = vec![
        window(
            AMOUNT_VCPU,
            capabilities
                .get("vCpuCount")
                .expect("vCpuCount is required"),
        ),
        window(
            AMOUNT_MEMORY,
            capabilities
                .get("memoryMiB")
                .expect("memoryMiB is required"),
        ),
    ];
    if service_managed {
        // A service managed host is given a root volume whether or not the request
        // described one, so its three amounts are always reported.
        let root = capabilities.get("rootEbsVolume");
        let member = |name: &str, fallback: f64| {
            root.and_then(|root| root.get(name))
                .and_then(Value::as_f64)
                .unwrap_or(fallback)
        };
        amounts.push(fixed(
            AMOUNT_ROOT_SIZE_GIB,
            member("sizeGiB", DEFAULT_ROOT_SIZE_GIB),
        ));
        amounts.push(fixed(AMOUNT_ROOT_IOPS, member("iops", DEFAULT_ROOT_IOPS)));
        amounts.push(fixed(
            AMOUNT_ROOT_THROUGHPUT_MIB,
            member("throughputMiB", DEFAULT_ROOT_THROUGHPUT_MIB),
        ));
        if let Some(count) = capabilities
            .get("acceleratorCapabilities")
            .and_then(|accelerators| accelerators.get("count"))
        {
            amounts.push(window(AMOUNT_GPU, count));
        }
    } else {
        if let Some(count) = capabilities.get("acceleratorCount") {
            amounts.push(window(AMOUNT_GPU, count));
        }
        if let Some(memory) = capabilities.get("acceleratorTotalMemoryMiB") {
            amounts.push(window(AMOUNT_GPU_MEMORY, memory));
        }
    }
    amounts.extend(custom_amounts(capabilities));
    amounts
}

/// The attribute capabilities the fleet of `configuration` must report.
pub(crate) fn expected_attributes(configuration: &Value) -> Vec<Attribute> {
    let (capabilities, _) = declared(configuration);
    // A capability value is the lower-case form a worker matches on, while the
    // configuration names the family as the modeled enum (`LINUX`, `WINDOWS`, `MACOS`).
    let os_family = string_at(capabilities, "osFamily").to_lowercase();
    let mut attributes = vec![
        (ATTR_OS_FAMILY.to_string(), vec![os_family]),
        (
            ATTR_CPU_ARCH.to_string(),
            vec![string_at(capabilities, "cpuArchitectureType")],
        ),
    ];
    attributes.extend(custom_attributes(capabilities));
    attributes
}

/// Assert that `fleet` reports the capability set `configuration` declares.
///
/// `pub(crate)` so a suite that creates or replaces a configuration checks the fleet's
/// capabilities the one way rather than keeping its own copy of the expectation.
pub(crate) fn assert_capabilities(fleet: &Value, configuration: &Value, case: &str) {
    let expected = expected_amounts(configuration);
    let actual = reported_amounts(fleet);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the amount capabilities {expected:?}, got {actual:?} in {fleet}"
    );
    let expected = expected_attributes(configuration);
    let actual = reported_attributes(fleet);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the attribute capabilities {expected:?}, got {actual:?} in \
         {fleet}"
    );
}

/// Create a fleet from `request` under `farm_id` and read it back, failing the test if
/// either call is not served.
async fn created_fleet(emulator: &Emulator, farm_id: &str, request: &Value, case: &str) -> Value {
    let (status, created) = emulator
        .post(&create_fleet_path(farm_id), request.clone())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateFleet to answer 200, got {status} with {created}"
    );
    let fleet_id = string_at(&created, "fleetId");
    let (status, fleet) = emulator.get(&get_fleet_path(farm_id, &fleet_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetFleet to answer 200, got {status} with {fleet}"
    );
    fleet
}

/// A `CreateFleet` request carrying `configuration` and nothing optional.
fn create_request(display_name: &str, configuration: Value) -> Value {
    json!({
        "displayName": display_name,
        "roleArn": ROLE_ARN,
        "maxWorkerCount": 4,
        "configuration": configuration,
    })
}

#[tokio::test]
async fn get_fleet_reports_the_capabilities_its_configuration_declares() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("capability sets").await;

    // The rule: the capability set is derived from the configuration the fleet holds. The
    // rows differ along the configuration union member, the operating system family and the
    // architecture, whether a window has an upper bound, whether the fleet asks for
    // accelerators, whether a service managed configuration describes its hosts' root
    // volume (not at all, in part, in full), and the custom amounts and attributes it names.
    let rows: Vec<(&str, Value)> = vec![
        (
            "customer managed, the smallest configuration the model accepts",
            customer_managed("LINUX", "x86_64", json!({})),
        ),
        (
            "customer managed on Windows, asking for accelerators",
            customer_managed(
                "WINDOWS",
                "x86_64",
                json!({
                    "acceleratorTypes": ["gpu"],
                    "acceleratorCount": {"min": 1, "max": 2},
                }),
            ),
        ),
        (
            "customer managed on macOS, with open-ended accelerator memory and customs",
            customer_managed(
                "MACOS",
                "arm64",
                json!({
                    "acceleratorTypes": ["gpu"],
                    "acceleratorCount": {"min": 2},
                    "acceleratorTotalMemoryMiB": {"min": 1024, "max": 8192},
                    "customAmounts": [{"name": "amount.custom.pixels", "min": 1.0, "max": 4.0}],
                    "customAttributes": [
                        {"name": "attr.custom.renderer", "values": ["blender", "maya"]},
                    ],
                }),
            ),
        ),
        (
            "service managed, with no root volume described",
            service_managed("LINUX", "x86_64", "spot", json!({})),
        ),
        (
            "service managed, with a root volume of its own values",
            service_managed(
                "WINDOWS",
                "x86_64",
                "on-demand",
                json!({
                    "rootEbsVolume": {"sizeGiB": 500, "iops": 6000, "throughputMiB": 250},
                }),
            ),
        ),
        (
            "service managed, with a root volume naming only its size",
            service_managed(
                "LINUX",
                "arm64",
                "spot",
                json!({"rootEbsVolume": {"sizeGiB": 1000}}),
            ),
        ),
        (
            "service managed, with accelerators and a custom amount",
            service_managed(
                "LINUX",
                "x86_64",
                "on-demand",
                json!({
                    "acceleratorCapabilities": {
                        "selections": [{"name": "l4", "runtime": "latest"}],
                        "count": {"min": 1, "max": 4},
                    },
                    "customAmounts": [{"name": "amount.custom.licenses", "min": 2.0}],
                }),
            ),
        ),
    ];

    for (case, configuration) in rows {
        let fleet = created_fleet(
            &emulator,
            &farm_id,
            &create_request("capable", configuration.clone()),
            case,
        )
        .await;
        assert_capabilities(&fleet, &configuration, case);
        // A read does not change what the next reader sees.
        let again = created_fleet(
            &emulator,
            &farm_id,
            &create_request("capable again", configuration.clone()),
            case,
        )
        .await;
        assert_eq!(
            reported_amounts(&again),
            reported_amounts(&fleet),
            "case {case:?}: two fleets of one configuration reported different amounts: \
             {fleet} then {again}"
        );
    }
}

#[tokio::test]
async fn get_fleet_reports_the_tag_propagation_mode_the_fleet_holds() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("tag propagation").await;

    // The rule: `tagPropagationMode` is optional on the request and decided for the fleet,
    // so a customer managed fleet created without one propagates nothing, and one created
    // with a mode keeps it. The rows walk every value the enum declares
    // (`smithy_query(query="shape", shape="TagPropagationMode")`) plus the absent member.
    let rows: Vec<(&str, Option<&str>, &str)> = vec![
        ("no mode asked for", None, "NO_PROPAGATION"),
        (
            "no propagation asked for",
            Some("NO_PROPAGATION"),
            "NO_PROPAGATION",
        ),
        (
            "propagation to workers at launch",
            Some("PROPAGATE_TAGS_TO_WORKERS_AT_LAUNCH"),
            "PROPAGATE_TAGS_TO_WORKERS_AT_LAUNCH",
        ),
    ];

    for (case, asked, expected) in rows {
        let mut configuration = customer_managed("LINUX", "x86_64", json!({}));
        if let Some(asked) = asked {
            configuration["customerManaged"]["tagPropagationMode"] = json!(asked);
        }
        let fleet = created_fleet(
            &emulator,
            &farm_id,
            &create_request("tagged", configuration),
            case,
        )
        .await;
        let reported = fleet
            .get("configuration")
            .and_then(|configuration| configuration.get("customerManaged"))
            .and_then(|managed| managed.get("tagPropagationMode"))
            .and_then(Value::as_str);
        assert_eq!(
            reported,
            Some(expected),
            "case {case:?}: expected tagPropagationMode {expected}, got {fleet}"
        );
    }
}

#[tokio::test]
async fn get_fleet_reports_the_description_the_fleet_holds() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("descriptions").await;

    // The rule: `Description` is `len 0..100`, so the empty string is a value the member
    // holds and a fleet created without a description reports it empty. The rows walk the
    // absent member, the empty string, one sentence and the modeled maximum length.
    let rows: Vec<(&str, Option<String>, String)> = vec![
        ("no description asked for", None, String::new()),
        (
            "the empty description the model allows",
            Some(String::new()),
            String::new(),
        ),
        (
            "a described fleet",
            Some("the fleet that renders".to_string()),
            "the fleet that renders".to_string(),
        ),
        (
            "a description at the modeled maximum length",
            Some("d".repeat(100)),
            "d".repeat(100),
        ),
    ];

    for (case, asked, expected) in rows {
        let mut request =
            create_request("described", customer_managed("LINUX", "x86_64", json!({})));
        if let Some(asked) = asked {
            request["description"] = json!(asked);
        }
        let fleet = created_fleet(&emulator, &farm_id, &request, case).await;
        assert_eq!(
            fleet.get("description").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected description {expected:?}, got {fleet}"
        );
    }
}
