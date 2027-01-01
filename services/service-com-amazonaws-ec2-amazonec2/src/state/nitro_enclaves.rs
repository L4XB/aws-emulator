// SPDX-License-Identifier: CC0-1.0

//! What a launch has to be for Amazon Web Services Nitro Enclaves to be enabled on it.
//!
//! "Indicates whether the instance is enabled for Amazon Web Services Nitro Enclaves"
//! (`RunInstancesRequest$EnclaveOptions`): an enclave is an isolated compute environment the
//! Nitro hypervisor carves out of the instance's OWN vCPUs and memory, so it exists only on an
//! instance type that offers one — which is the fact the catalog publishes per type as
//! `InstanceTypeInfo$NitroEnclavesSupport`. A launch that asks for an enclave on a type that
//! offers none is refused before anything is created, rather than booting an instance whose
//! advertised enclave capability does not exist.
//!
//! The ONE place that fact is read for a launch, the same arrangement as
//! [`super::hibernation_prerequisite_refusal`]: the type's answer comes from the catalog's own
//! projection ([`super::instance_type_info`]), so a launch and `DescribeInstanceTypes` cannot
//! disagree about whether a type offers an enclave.

use crate::scaffolded::Scaffolded;

use super::instance_type_info;

/// The `NitroEnclavesSupport` value a type that OFFERS an enclave reports — the `supported`
/// member of that catalog (`smithy_query(query="shape",shape="NitroEnclavesSupport")`), whose
/// other member is the `unsupported` every other type reports.
const NITRO_ENCLAVES_SUPPORT_SUPPORTED: &str = "supported";

/// Whether the instance type `instance_type` offers Nitro Enclaves, as the catalog publishes it.
///
/// An instance type this emulator publishes no facts for contributes no verdict of its own — the
/// refusal a launch is given is grounded in what the catalog HOLDS, exactly as the hibernation
/// prerequisites beside this are.
#[must_use]
pub fn instance_type_supports_nitro_enclaves(instance_type: &str) -> bool {
    instance_type_info(instance_type)
        .and_then(|info| info.nitro_enclaves_support)
        .is_none_or(|support| support == NITRO_ENCLAVES_SUPPORT_SUPPORTED)
}

/// Why an enclave cannot be enabled on a launch of `instance_type` — or `None` when the type
/// offers one, which is the launch Amazon EC2 performs.
///
/// The one reason a launch can be refused for here is the instance TYPE: the other rule the
/// member carries ("You can't enable Amazon Web Services Nitro Enclaves and hibernation on the
/// same instance") is about a SECOND member of the same request rather than about the type, and
/// belongs with the member it names. The sentence names the type the REQUEST asked for, in the
/// double quotes this service's own refusal of it uses, and closes by telling the caller what to
/// do about it.
#[must_use]
pub fn enclave_prerequisite_refusal<E>(instance_type: &str) -> Option<Scaffolded<E>> {
    (!instance_type_supports_nitro_enclaves(instance_type)).then(|| {
        Scaffolded::service_error(
            ENCLAVE_NOT_SUPPORTED_CODE,
            400,
            enclave_not_supported_message(instance_type),
        )
    })
}

/// The sentence a launch asking for an enclave on a type that offers none is refused with, as
/// this service words it: the type the request named in double quotes, and what to do about it.
///
/// Separate from the refusal so the one wording is reachable wherever the same cause has to be
/// reported, rather than being spelled a second time.
#[must_use]
pub fn enclave_not_supported_message(instance_type: &str) -> String {
    format!(
        "You cannot enable Nitro Enclaves for \"{instance_type}\" instance types. Specify a \
         supported instance type and try again."
    )
}

/// EC2's error code for a launch that asks for an enclave on a type that offers none: the
/// service's own code for a member whose value the rest of the request cannot be served with —
/// here the enclave the request asks for and the instance type it names.
pub const ENCLAVE_NOT_SUPPORTED_CODE: &str = "InvalidParameterValue";
