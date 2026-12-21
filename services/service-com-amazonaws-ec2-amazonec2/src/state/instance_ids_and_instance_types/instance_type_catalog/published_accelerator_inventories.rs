// SPDX-License-Identifier: CC0-1.0

//! The accelerator inventories a published catalog row carries: the FPGA, Inference, Neuron,
//! media and GPU devices of one instance type, each as the count, the device and the memory AWS
//! publishes for it, and each able to report itself as the modelled shape `DescribeInstanceTypes`
//! serves.
//!
//! One concern, held apart from the rows that reference them and from the table that reads those
//! rows: the devices of one instance are identical, so every inventory here is one device
//! description and a count, and the total memory is that device's memory times the count.
//!
//! Each inventory is written once in a row, copied out of it and projected into the modelled
//! shape, so it carries `Copy` alone of the derivable traits: nothing formats or compares one, and
//! an impl nothing reads is still compiled code every binary linking this crate carries.

use super::*;

/// The FPGA accelerators of one instance type — "the FPGA accelerator settings for the
/// instance type" (`InstanceTypeInfo$FpgaInfo`).
///
/// The devices of one instance are identical, so the whole inventory is one device
/// description and a count, and the total memory is that device's memory times the count.
#[derive(Clone, Copy)]
pub struct PublishedFpgaDevices {
    /// How many accelerators the instance carries.
    pub count: i32,
    /// The accelerator's name, as `FpgaDeviceInfo$Name` publishes it.
    pub name: &'static str,
    /// Who makes it (`FpgaDeviceInfo$Manufacturer`).
    pub manufacturer: &'static str,
    /// The memory of ONE accelerator, in MiB.
    pub memory_mib_each: i32,
}

impl PublishedFpgaDevices {
    /// This inventory as the modelled `FpgaInfo`.
    pub fn to_fpga_info(self) -> FpgaInfo {
        FpgaInfo {
            fpgas: Some(vec![FpgaDeviceInfo {
                name: Some(self.name.to_string()),
                manufacturer: Some(self.manufacturer.to_string()),
                count: Some(self.count),
                memory_info: Some(FpgaDeviceMemoryInfo {
                    size_in_mi_b: Some(self.memory_mib_each),
                }),
            }]),
            total_fpga_memory_in_mi_b: Some(self.memory_mib_each.saturating_mul(self.count)),
        }
    }
}

/// The Inference accelerators of one instance type — "the Inference accelerators for the
/// instance type" (`InstanceTypeInfo$InferenceAcceleratorInfo`).
///
/// Like the FPGA inventory above, the devices of one instance are identical, so the whole
/// inventory is one device description and a count, and the total memory is that device's
/// memory times the count.
#[derive(Clone, Copy)]
pub struct PublishedInferenceDevices {
    /// How many accelerators the instance carries.
    pub count: i32,
    /// The accelerator's name, as `InferenceDeviceInfo$Name` publishes it.
    pub name: &'static str,
    /// Who makes it (`InferenceDeviceInfo$Manufacturer`).
    pub manufacturer: &'static str,
    /// The memory of ONE accelerator, in MiB.
    pub memory_mib_each: i32,
}

impl PublishedInferenceDevices {
    /// This inventory as the modelled `InferenceAcceleratorInfo`.
    pub fn to_inference_accelerator_info(self) -> InferenceAcceleratorInfo {
        InferenceAcceleratorInfo {
            accelerators: Some(vec![InferenceDeviceInfo {
                count: Some(self.count),
                name: Some(self.name.to_string()),
                manufacturer: Some(self.manufacturer.to_string()),
                memory_info: Some(InferenceDeviceMemoryInfo {
                    size_in_mi_b: Some(self.memory_mib_each),
                }),
            }]),
            total_inference_memory_in_mi_b: Some(self.memory_mib_each.saturating_mul(self.count)),
        }
    }
}

/// The Neuron devices of one instance type — "describes the Neuron accelerator settings for
/// the instance type" (`InstanceTypeInfo$NeuronInfo`).
///
/// Like the inventories above, the devices of one instance are identical, so the whole
/// inventory is one device description and a count. What a Neuron device publishes BESIDE its
/// memory is the NeuronCores it carries and which version of the core those are
/// (`NeuronDeviceCoreInfo`), which is the half of the fact an Inference accelerator inventory
/// does not carry; the total device memory is one device's memory times the count.
#[derive(Clone, Copy)]
pub struct PublishedNeuronDevices {
    /// How many Neuron devices the instance carries.
    pub count: i32,
    /// The device's name, as `NeuronDeviceInfo$Name` publishes it.
    pub name: &'static str,
    /// The NeuronCores ONE device carries (`NeuronDeviceCoreInfo$Count`).
    pub cores_each: i32,
    /// The version of those cores (`NeuronDeviceCoreInfo$Version`).
    pub core_version: i32,
    /// The memory of ONE device, in MiB.
    pub memory_mib_each: i32,
}

impl PublishedNeuronDevices {
    /// This inventory as the modelled `NeuronInfo`.
    pub fn to_neuron_info(self) -> NeuronInfo {
        NeuronInfo {
            neuron_devices: Some(vec![NeuronDeviceInfo {
                count: Some(self.count),
                name: Some(self.name.to_string()),
                core_info: Some(NeuronDeviceCoreInfo {
                    count: Some(self.cores_each),
                    version: Some(self.core_version),
                }),
                memory_info: Some(NeuronDeviceMemoryInfo {
                    size_in_mi_b: Some(self.memory_mib_each),
                }),
            }]),
            total_neuron_device_memory_in_mi_b: Some(
                self.memory_mib_each.saturating_mul(self.count),
            ),
        }
    }
}

/// The media accelerators of one instance type — "describes the media accelerators for the
/// instance type" (`InstanceTypeInfo$MediaAcceleratorInfo`).
///
/// Like the inventories above, the accelerators of one instance are identical, so the whole
/// inventory is one device description and a count, and the total media memory
/// (`MediaAcceleratorInfo$TotalMediaMemoryInMiB`) is that device's memory times the count.
#[derive(Clone, Copy)]
pub struct PublishedMediaDevices {
    /// How many accelerators the instance carries (`MediaDeviceInfo$Count`).
    pub count: i32,
    /// The accelerator's name, as `MediaDeviceInfo$Name` publishes it.
    pub name: &'static str,
    /// Who makes it (`MediaDeviceInfo$Manufacturer`).
    pub manufacturer: &'static str,
    /// The memory of ONE accelerator, in MiB (`MediaDeviceMemoryInfo$SizeInMiB`).
    pub memory_mib_each: i32,
}

impl PublishedMediaDevices {
    /// This inventory as the modelled `MediaAcceleratorInfo`.
    pub fn to_media_accelerator_info(self) -> MediaAcceleratorInfo {
        MediaAcceleratorInfo {
            accelerators: Some(vec![MediaDeviceInfo {
                count: Some(self.count),
                name: Some(self.name.to_string()),
                manufacturer: Some(self.manufacturer.to_string()),
                memory_info: Some(MediaDeviceMemoryInfo {
                    size_in_mi_b: Some(self.memory_mib_each),
                }),
            }]),
            total_media_memory_in_mi_b: Some(self.memory_mib_each.saturating_mul(self.count)),
        }
    }
}

/// The GPU accelerators of one instance type — "the GPU accelerator settings for the
/// instance type" (`InstanceTypeInfo$GpuInfo`).
///
/// The accelerators of one instance are identical, so the whole inventory is one device
/// description and a count, and the total memory is that device's memory times the devices the
/// instance holds. `partition_size` is "the size of each GPU as a fraction of a full GPU"
/// (`GpuDeviceInfo$GpuPartitionSize`), which is [`WHOLE_GPU_PARTITION`] where the instance
/// holds whole devices, and `logical_count` is "the total number of GPU devices of this
/// type" (`$LogicalGpuCount`).
///
/// An instance that holds a FRACTION of a device holds no whole one: its `count` is zero while
/// `logical_count` is the devices it is presented, `partition_size` is the fraction of a device
/// each of those is and `memory_mib_each` is the memory of that fraction.
#[derive(Clone, Copy)]
pub struct PublishedGpuDevices {
    /// How many accelerators the instance carries (`GpuDeviceInfo$Count`).
    pub count: i32,
    /// How many devices of this type the instance holds (`$LogicalGpuCount`).
    pub logical_count: i32,
    /// The accelerator's name, as `GpuDeviceInfo$Name` publishes it.
    pub name: &'static str,
    /// Who makes it (`$Manufacturer`).
    pub manufacturer: &'static str,
    /// The memory of ONE accelerator, in MiB.
    pub memory_mib_each: i32,
    /// The fraction of a full GPU each one is (`$GpuPartitionSize`).
    pub partition_size: f64,
    /// "A list of workload types this GPU supports" (`$Workloads`).
    pub workloads: &'static [&'static str],
}

impl PublishedGpuDevices {
    /// This inventory as the modelled `GpuInfo`.
    pub fn to_gpu_info(self) -> GpuInfo {
        GpuInfo {
            gpus: Some(vec![GpuDeviceInfo {
                name: Some(self.name.to_string()),
                manufacturer: Some(self.manufacturer.to_string()),
                count: Some(self.count),
                logical_gpu_count: Some(self.logical_count),
                gpu_partition_size: Some(self.partition_size),
                workloads: Some(
                    self.workloads
                        .iter()
                        .map(|workload| (*workload).to_string())
                        .collect(),
                ),
                memory_info: Some(GpuDeviceMemoryInfo {
                    size_in_mi_b: Some(self.memory_mib_each),
                }),
            }]),
            // The memory of the devices the instance HOLDS: as many as its logical count, which
            // is its `count` for a type that holds whole devices and the devices presented to a
            // type that holds a fraction of one — a type whose whole-device count is zero still
            // has the memory of the fraction it holds.
            total_gpu_memory_in_mi_b: Some(
                self.memory_mib_each.saturating_mul(self.logical_count),
            ),
        }
    }
}
