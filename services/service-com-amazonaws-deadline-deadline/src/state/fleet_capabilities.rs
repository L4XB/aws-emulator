// SPDX-License-Identifier: CC0-1.0

//! What a fleet is capable of, derived from the configuration the fleet holds.
//!
//! A fleet's `capabilities` is the requirement set a scheduler matches a step's
//! `hostRequirements` against, and a worker reports its own host against the same names
//! (`smithy_query(query="shape", shape="WorkerCapabilities")`). So the set is DERIVED from
//! the fleet's own configuration — the vCPU and memory windows it requires, the root volume
//! its hosts are given, the accelerators it asks for, the operating system and architecture
//! it runs — plus the custom amounts and attributes the configuration names verbatim.
//! Nothing here is stored a second time: one configuration has one capability set, so
//! `GetFleet` reports the same set a `CreateFleet`/`UpdateFleet` of that configuration
//! implies.
//!
//! The reserved names below are the worker capability names this service fixes (the names a
//! worker advertises and a job's host requirements are written in); only the amounts and
//! attributes themselves come from the fleet. Each satisfies the modeled name pattern
//! (`smithy_query(query="shape", shape="FleetAmountCapability")`:
//! `^([a-zA-Z][a-zA-Z0-9]{0,63}:)?amount(\.[a-zA-Z][a-zA-Z0-9]{0,63})+$`, and the `attr`
//! form for an attribute), and the vocabulary is why a worker's own
//! `WorkerCapabilities.amounts`/`.attributes` are `len 2..17`: the processor and memory
//! amounts, and the operating-system and architecture attributes, are always among them.

use crate::ops::types::{
    Ec2EbsVolume, FleetAmountCapability, FleetAttributeCapability, FleetCapabilities,
    FleetConfiguration,
};

/// The amount capability naming a worker host's vCPU count.
pub const AMOUNT_WORKER_VCPU: &str = "amount.worker.vcpu";
/// The amount capability naming a worker host's memory, in MiB.
pub const AMOUNT_WORKER_MEMORY: &str = "amount.worker.memory";
/// The amount capability naming how many GPU accelerators a worker host has.
pub const AMOUNT_WORKER_GPU: &str = "amount.worker.gpu";
/// The amount capability naming a worker host's total accelerator memory, in MiB.
pub const AMOUNT_WORKER_GPU_MEMORY: &str = "amount.worker.gpu.memory";
/// The amount capability naming a worker host's root volume size, in GiB.
pub const AMOUNT_WORKER_ROOT_SIZE_GIB: &str = "amount.worker.storage.root.sizegib";
/// The amount capability naming a worker host's root volume IOPS.
pub const AMOUNT_WORKER_ROOT_IOPS: &str = "amount.worker.storage.root.iops";
/// The amount capability naming a worker host's root volume throughput, in MiB.
pub const AMOUNT_WORKER_ROOT_THROUGHPUT_MIB: &str = "amount.worker.storage.root.throughputmib";
/// The attribute capability naming a worker host's operating system family.
pub const ATTR_WORKER_OS_FAMILY: &str = "attr.worker.os.family";
/// The attribute capability naming a worker host's CPU architecture.
pub const ATTR_WORKER_CPU_ARCH: &str = "attr.worker.cpu.arch";

/// The `TagPropagationMode` a customer managed fleet carries when its create asked for no
/// propagation.
///
/// From `smithy_query(query="shape", shape="TagPropagationMode")`: `NO_PROPAGATION`,
/// `PROPAGATE_TAGS_TO_WORKERS_AT_LAUNCH`. The member is optional on the request, and a
/// fleet whose create left it out propagates nothing, so that is the value it holds and
/// every read of the fleet reports.
pub const TAG_PROPAGATION_MODE_NONE: &str = "NO_PROPAGATION";

/// The root EBS volume a service managed EC2 fleet's hosts are given when its configuration
/// names none.
///
/// Every member of `Ec2EbsVolume` declares its own `@default`
/// (`smithy_query(query="shape", shape="Ec2EbsVolume")`: `sizeGiB` 250, `iops` 3000,
/// `throughputMiB` 125), so a host of such a fleet has a root volume of that size whether
/// or not the request described one.
const DEFAULT_ROOT_EBS_VOLUME: Ec2EbsVolume = Ec2EbsVolume {
    size_gi_b: 250,
    iops: 3000,
    throughput_mi_b: 125,
};

/// The configuration a fleet is STORED with, from the one a request carried.
///
/// A member the request left out that the service decides for the fleet is filled in here,
/// so the fleet holds the configuration it is actually running under and every read of it —
/// `GetFleet`, `ListFleets` — reports the same one. Shared by the create and the update,
/// because a replacement configuration is settled exactly as the first one was.
pub fn stored_fleet_configuration(configuration: FleetConfiguration) -> FleetConfiguration {
    match configuration {
        FleetConfiguration::customerManaged(mut managed) => {
            // `tagPropagationMode` is optional on the request and decided for the fleet:
            // a fleet created without it propagates no tag to its workers.
            managed
                .tag_propagation_mode
                .get_or_insert_with(|| TAG_PROPAGATION_MODE_NONE.to_string());
            FleetConfiguration::customerManaged(managed)
        }
        // A service managed fleet's configuration carries no member the service decides
        // for it, so it is stored as the request described it.
        service_managed => service_managed,
    }
}

/// An amount capability of `name` over the window `min..max`.
///
/// The bounds are `Float` on the wire (`FleetAmountCapability`), while the windows a
/// configuration declares are integer counts, so each is widened here.
fn amount(name: &str, min: i32, max: Option<i32>) -> FleetAmountCapability {
    FleetAmountCapability {
        name: name.to_string(),
        min: min as f32,
        max: max.map(|max| max as f32),
    }
}

/// An amount capability of `name` with a lower bound only: a host is given exactly this
/// much of it, so there is nothing above it to report.
fn fixed_amount(name: &str, value: i32) -> FleetAmountCapability {
    amount(name, value, None)
}

/// An attribute capability of `name` with the single value `value`.
fn attribute(name: &str, value: &str) -> FleetAttributeCapability {
    FleetAttributeCapability {
        name: name.to_string(),
        values: vec![value.to_string()],
    }
}

/// The operating system family as an attribute capability VALUE.
///
/// The configuration names the family as a modeled enum (`LINUX`, `WINDOWS`, `MACOS`), and a
/// capability value is the lower-case form a worker matches on.
fn os_family_value(os_family: &str) -> String {
    os_family.to_lowercase()
}

/// What the fleet whose configuration is `configuration` is capable of.
///
/// Both union members require a vCPU window, a memory window, an operating system family
/// and a CPU architecture, so every fleet reports at least two amounts and two attributes:
/// the member is never left out. The custom amounts and attributes the configuration names
/// are appended as the fleet declared them.
pub fn fleet_capabilities(configuration: &FleetConfiguration) -> FleetCapabilities {
    let mut amounts: Vec<FleetAmountCapability> = Vec::new();
    let mut attributes: Vec<FleetAttributeCapability> = Vec::new();

    match configuration {
        FleetConfiguration::customerManaged(managed) => {
            let required = &managed.worker_capabilities;
            amounts.push(amount(
                AMOUNT_WORKER_VCPU,
                required.v_cpu_count.min,
                required.v_cpu_count.max,
            ));
            amounts.push(amount(
                AMOUNT_WORKER_MEMORY,
                required.memory_mi_b.min,
                required.memory_mi_b.max,
            ));
            if let Some(count) = &required.accelerator_count {
                amounts.push(amount(AMOUNT_WORKER_GPU, count.min, count.max));
            }
            if let Some(memory) = &required.accelerator_total_memory_mi_b {
                amounts.push(amount(AMOUNT_WORKER_GPU_MEMORY, memory.min, memory.max));
            }
            amounts.extend(required.custom_amounts.clone().unwrap_or_default());
            attributes.push(attribute(
                ATTR_WORKER_OS_FAMILY,
                &os_family_value(&required.os_family),
            ));
            attributes.push(attribute(
                ATTR_WORKER_CPU_ARCH,
                &required.cpu_architecture_type,
            ));
            attributes.extend(required.custom_attributes.clone().unwrap_or_default());
        }
        FleetConfiguration::serviceManagedEc2(managed) => {
            let required = &managed.instance_capabilities;
            amounts.push(amount(
                AMOUNT_WORKER_VCPU,
                required.v_cpu_count.min,
                required.v_cpu_count.max,
            ));
            amounts.push(amount(
                AMOUNT_WORKER_MEMORY,
                required.memory_mi_b.min,
                required.memory_mi_b.max,
            ));
            // The service gives every host of a service managed fleet a root volume, so its
            // size, IOPS and throughput are capabilities of the fleet: each is exactly what
            // the host is given, hence a lower bound with nothing above it.
            let root = required
                .root_ebs_volume
                .clone()
                .unwrap_or(DEFAULT_ROOT_EBS_VOLUME);
            amounts.push(fixed_amount(AMOUNT_WORKER_ROOT_SIZE_GIB, root.size_gi_b));
            amounts.push(fixed_amount(AMOUNT_WORKER_ROOT_IOPS, root.iops));
            amounts.push(fixed_amount(
                AMOUNT_WORKER_ROOT_THROUGHPUT_MIB,
                root.throughput_mi_b,
            ));
            if let Some(count) = required
                .accelerator_capabilities
                .as_ref()
                .and_then(|accelerators| accelerators.count.as_ref())
            {
                amounts.push(amount(AMOUNT_WORKER_GPU, count.min, count.max));
            }
            amounts.extend(required.custom_amounts.clone().unwrap_or_default());
            attributes.push(attribute(
                ATTR_WORKER_OS_FAMILY,
                &os_family_value(&required.os_family),
            ));
            attributes.push(attribute(
                ATTR_WORKER_CPU_ARCH,
                &required.cpu_architecture_type,
            ));
            attributes.extend(required.custom_attributes.clone().unwrap_or_default());
        }
    }

    FleetCapabilities {
        amounts: Some(amounts),
        attributes: Some(attributes),
    }
}

impl super::Fleet {
    /// What this fleet is capable of, as a read of the fleet reports it.
    ///
    /// Derived from the configuration the fleet holds ([`fleet_capabilities`]), so one fleet
    /// has one requirement set however it is read.
    pub fn capabilities(&self) -> FleetCapabilities {
        fleet_capabilities(&self.configuration)
    }
}
