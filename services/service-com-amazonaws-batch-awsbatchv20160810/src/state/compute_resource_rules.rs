// SPDX-License-Identifier: CC0-1.0

//! The rules AWS Batch holds the `computeResources` of a compute-environment create to
//! BEFORE it provisions anything: which members apply to the compute type the request
//! names, and which Kubernetes version the AMI selection it carries may ask for.//!
//! Both are boundaries in front of the provisioning a create would otherwise start — the
//! capacity provider it would configure, and the Amazon EKS cluster it would look up — so a
//! request outside either is refused and NO environment is stored. The sentences are
//! recorded behaviour, not model text: each constant below says what it was observed on,
//! and neither carries a value of one call that is not read out of the request.

use super::*;

/// `CRType$ECS_MANAGED_INSTANCES`, the compute type whose capacity the Amazon ECS Managed
/// Instances provider owns (`smithy_query(query="shape", shape="CRType")`).
pub const CR_TYPE_ECS_MANAGED_INSTANCES: &str = "ECS_MANAGED_INSTANCES";

/// `ComputeResource$minvCpus`, as the API spells it.
pub const MINV_CPUS_MEMBER: &str = "minvCpus";

/// How AWS Batch states that a `computeResources` member does not apply to the compute type
/// the request names: the member as the API spells it, then that type.
///
/// Recorded for `CreateComputeEnvironment` naming [`MINV_CPUS_MEMBER`] on a
/// [`CR_TYPE_ECS_MANAGED_INSTANCES`] environment; the member and the type are both read out
/// of the request, so the sentence carries no value of any one call.
pub fn inapplicable_compute_resource_message(member: &str, compute_type: &str) -> String {
    format!("{member} is not applicable for {compute_type}.")
}

/// The detail a create whose `computeResources` names a member that does not apply to its
/// own compute type is refused with, and `None` when every member it names applies.
///
/// `minvCpus` is "the minimum number of vCPUs that a compute environment should maintain" —
/// capacity the environment holds ITSELF. On an `ECS_MANAGED_INSTANCES` environment that
/// capacity belongs to the Managed Instances capacity provider instead
/// (`ComputeResource$managedInstancesProvider`: "the configuration for the Amazon ECS Managed
/// Instances capacity provider … required when `computeResources.type` is
/// `ECS_MANAGED_INSTANCES`"), so the member does not apply and a request naming it is refused
/// for naming it at all, whatever it holds — the same reading as the other member-presence
/// refusal of this service ([`super::NETWORK_CONFIGURATION_NOT_FOR_EC2`]). The pairs below are
/// the ones a refusal is recorded for; a member no refusal is recorded for is accepted, so
/// nothing is refused on a guess.
pub fn inapplicable_compute_resource_detail(resources: &ComputeResource) -> Option<String> {
    if resources.r#type != CR_TYPE_ECS_MANAGED_INSTANCES {
        return None;
    }
    let named = [(MINV_CPUS_MEMBER, resources.minv_cpus.is_some())];
    named
        .into_iter()
        .find_map(|(member, stated)| stated.then_some(member))
        .map(|member| inapplicable_compute_resource_message(member, &resources.r#type))
}

/// The Kubernetes MAJOR version every version Batch supports is of.
///
/// `Ec2Configuration$imageKubernetesVersion` is "the Kubernetes version for the compute
/// environment. If you don't specify a value, the latest version that Batch supports is
/// used" and targets a plain `KubernetesVersion` string (`@length(1, 256)`, no enum), so the
/// set of versions is not in the model: it is the window Batch publishes for Batch on Amazon
/// EKS, which is a `<major>.<minor>` pair of the one Kubernetes major line.
const KUBERNETES_MAJOR_VERSION: u32 = 1;

/// The oldest Kubernetes MINOR version Batch supports on Amazon EKS, and
/// [`MAX_KUBERNETES_MINOR_VERSION`] the newest — the published support window for Batch on
/// Amazon EKS compute environments (see [`KUBERNETES_MAJOR_VERSION`] for why the window is
/// not read from the model).
const MIN_KUBERNETES_MINOR_VERSION: u32 = 23;

/// The newest Kubernetes minor version Batch supports; see
/// [`MIN_KUBERNETES_MINOR_VERSION`].
const MAX_KUBERNETES_MINOR_VERSION: u32 = 34;

/// What AWS Batch answers a create whose `ec2Configuration` asks for a Kubernetes version it
/// does not support.
///
/// The sentence names the member and the structure it arrived on and nothing of the value,
/// so one caller naming a version below the window and another above it read the same one.
/// Recorded for `CreateComputeEnvironment`, answered BEFORE the Amazon EKS cluster the
/// request names is resolved — a request whose version Batch supports gets past this check
/// and is refused for the cluster instead.
pub const UNSUPPORTED_IMAGE_KUBERNETES_VERSION: &str =
    "At least one imageKubernetesVersion in EC2Configuration is not supported.";

/// Whether `version` is a Kubernetes version Batch supports: the one major line, and a minor
/// version inside the published window ([`MIN_KUBERNETES_MINOR_VERSION`]).
///
/// Anything that is not a `<major>.<minor>` pair of decimal numbers is no Kubernetes version
/// at all, so it is not one Batch supports either.
pub fn is_supported_image_kubernetes_version(version: &str) -> bool {
    let Some((major, minor)) = version.split_once('.') else {
        return false;
    };
    let (Ok(major), Ok(minor)) = (major.parse::<u32>(), minor.parse::<u32>()) else {
        return false;
    };
    major == KUBERNETES_MAJOR_VERSION
        && (MIN_KUBERNETES_MINOR_VERSION..=MAX_KUBERNETES_MINOR_VERSION).contains(&minor)
}

/// The detail a create whose `computeResources.ec2Configuration` asks for a Kubernetes
/// version Batch does not support is refused with, and `None` when every entry that states
/// one asks for a version it supports.
///
/// An entry that states NO version asks for none: "if you don't specify a value, the latest
/// version that Batch supports is used", so it cannot be unsupported.
pub fn unsupported_image_kubernetes_version_detail(
    resources: &ComputeResource,
) -> Option<&'static str> {
    resources
        .ec2_configuration
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|configuration| configuration.image_kubernetes_version.as_deref())
        .any(|version| !is_supported_image_kubernetes_version(version))
        .then_some(UNSUPPORTED_IMAGE_KUBERNETES_VERSION)
}

#[cfg(test)]
mod tests {
    use crate::ops::types::Ec2Configuration;

    use super::*;

    /// The compute resources a create carries, with nothing else stated.
    fn resources(compute_type: &str) -> ComputeResource {
        ComputeResource {
            r#type: compute_type.to_string(),
            maxv_cpus: 16,
            ..ComputeResource::default()
        }
    }

    /// One row of the applicability table: the case, the compute type, the `minvCpus` and
    /// `desiredvCpus` the create states, and the member the refusal must name.
    struct Row {
        case: &'static str,
        compute_type: &'static str,
        minv_cpus: Option<i32>,
        desiredv_cpus: Option<i32>,
        member: Option<&'static str>,
    }

    /// RULE: the vCPU count a compute environment maintains itself does not apply to an
    /// environment whose capacity the Managed Instances provider owns, and a create naming it
    /// is refused naming that member and the type; the same member on every other compute
    /// type, and a member no such refusal is recorded for, are accepted.
    #[test]
    fn the_vcpu_counts_do_not_apply_to_managed_instances() {
        let rows: &[Row] = &[
            Row {
                case: "minvCpus on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: Some(0),
                desiredv_cpus: None,
                member: Some(MINV_CPUS_MEMBER),
            },
            Row {
                case: "a non-zero minvCpus on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: Some(4),
                desiredv_cpus: None,
                member: Some(MINV_CPUS_MEMBER),
            },
            Row {
                case: "minvCpus beside a desiredvCpus on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: Some(1),
                desiredv_cpus: Some(2),
                member: Some(MINV_CPUS_MEMBER),
            },
            Row {
                case: "neither on managed instances",
                compute_type: CR_TYPE_ECS_MANAGED_INSTANCES,
                minv_cpus: None,
                desiredv_cpus: None,
                member: None,
            },
            Row {
                case: "minvCpus on EC2",
                compute_type: "EC2",
                minv_cpus: Some(0),
                desiredv_cpus: Some(0),
                member: None,
            },
            Row {
                case: "minvCpus on SPOT",
                compute_type: "SPOT",
                minv_cpus: Some(1),
                desiredv_cpus: None,
                member: None,
            },
            Row {
                case: "minvCpus on Fargate",
                compute_type: "FARGATE",
                minv_cpus: Some(0),
                desiredv_cpus: None,
                member: None,
            },
        ];

        for row in rows {
            let built = inapplicable_compute_resource_detail(&ComputeResource {
                minv_cpus: row.minv_cpus,
                desiredv_cpus: row.desiredv_cpus,
                ..resources(row.compute_type)
            });
            let expected = row
                .member
                .map(|member| inapplicable_compute_resource_message(member, row.compute_type));
            assert_eq!(
                built, expected,
                "case {}: expected {expected:?}, got {built:?}",
                row.case
            );
        }
    }

    /// RULE: an `imageKubernetesVersion` outside the versions Batch supports is refused,
    /// whichever side of the window it falls and whatever shape it has, while a version
    /// inside it — including each published bound — is accepted.
    #[test]
    fn only_a_kubernetes_version_batch_supports_is_accepted() {
        let inside = format!("{KUBERNETES_MAJOR_VERSION}.{MIN_KUBERNETES_MINOR_VERSION}");
        let newest = format!("{KUBERNETES_MAJOR_VERSION}.{MAX_KUBERNETES_MINOR_VERSION}");
        let below = format!("{KUBERNETES_MAJOR_VERSION}.{}", MIN_KUBERNETES_MINOR_VERSION - 1);
        let above = format!("{KUBERNETES_MAJOR_VERSION}.{}", MAX_KUBERNETES_MINOR_VERSION + 1);

        // (case, the version, whether Batch supports it)
        let rows: Vec<(&str, String, bool)> = vec![
            ("the oldest supported minor", inside.clone(), true),
            ("the newest supported minor", newest, true),
            ("one minor below the window", below, false),
            ("one minor above the window", above, false),
            ("another major line", "2.30".to_string(), false),
            ("a major-only version", "1".to_string(), false),
            ("a patch version", "1.30.4".to_string(), false),
            ("not a version at all", "latest".to_string(), false),
            ("the empty string", String::new(), false),
        ];

        for (case, version, supported) in rows {
            let built = is_supported_image_kubernetes_version(&version);
            assert_eq!(
                built, supported,
                "case {case}: expected supported: {supported} for {version:?}, got {built}"
            );
            let detail = unsupported_image_kubernetes_version_detail(&ComputeResource {
                ec2_configuration: Some(vec![Ec2Configuration {
                    image_type: "EKS_AL2023".to_string(),
                    image_kubernetes_version: Some(version.clone()),
                    ..Ec2Configuration::default()
                }]),
                ..resources("EC2")
            });
            assert_eq!(
                detail.is_none(),
                supported,
                "case {case}: expected the create to be refused: {}, got {detail:?}",
                !supported
            );
        }

        // An entry that states no version asks for none, so it is never unsupported.
        let stated_none = unsupported_image_kubernetes_version_detail(&ComputeResource {
            ec2_configuration: Some(vec![Ec2Configuration {
                image_type: "EKS_AL2023".to_string(),
                ..Ec2Configuration::default()
            }]),
            ..resources("EC2")
        });
        assert_eq!(
            stated_none, None,
            "case an entry stating no version: expected no refusal, got {stated_none:?}"
        );
    }
}
