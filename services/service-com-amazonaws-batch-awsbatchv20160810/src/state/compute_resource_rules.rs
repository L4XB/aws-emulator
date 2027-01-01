// SPDX-License-Identifier: CC0-1.0

//! The rules AWS Batch holds the `computeResources` of a compute-environment create to
//! BEFORE it provisions anything: which members apply to the compute type the request names.
//!
//! It is a boundary in front of the provisioning a create would otherwise start — the capacity
//! provider it would configure — so a request outside it is refused and NO environment is
//! stored. The sentences are recorded behaviour, not model text: each constant below says what
//! it was observed on, and none carries a value of one call that is not read out of the
//! request. The other boundary the same create is held to, the Kubernetes version its AMI
//! selection may ask for, lives in [`super::kubernetes_versions`]; the launch template the
//! resources REFERENCE is resolved against the service that holds it
//! ([`super::launch_templates`]).
//!
//! Four rules are stated over the whole object rather than over one member
//! ([`compute_resource_request_detail`], the one call a create makes):
//!
//! 1. a member that belongs to Amazon EC2 capacity alone does not apply to Fargate capacity
//!    ([`fargate_inapplicable_compute_resource_detail`]);
//! 2. a launch template is named by ONE of its two keys, never by both
//!    ([`ambiguous_launch_template_reference_detail`]);
//! 3. a launch template override may target only what the resources' own `instanceTypes`
//!    covers ([`launch_template_override_targets_detail`]);
//! 4. and two overrides may not target overlapping types once families are expanded
//!    ([`overlapping_launch_template_overrides_detail`]).
//!
//! The LENGTH bounds those values are held to are the model's own, so they are applied by the
//! validating walk in front of the handler and only WORDED by this service
//! ([`super::length_bound_message`]).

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

/// How AWS Batch NAMES Fargate capacity in the sentence refusing a member that does not apply
/// to it: the capacity's own name, not the `CRType` value the request stated.
///
/// The same spelling every Fargate-applicability refusal of this service uses — the one the
/// container-properties rule states ([`super::fargate_unsupported_member_refusal`]) — so the
/// two halves of one rule read alike wherever a caller meets them.
pub const FARGATE_CAPACITY: &str = "Fargate";

/// The `computeResources` members a CREATE is held to on Fargate capacity, paired with whether
/// `resources` states each one, in the order AWS Batch lists them.
///
/// They are the members of the set this service holds an UPDATE to
/// ([`super::FARGATE_UNUPDATABLE_PARAMETERS`], minus the three members of that list which are
/// not `computeResources` members of a create at all) that a create is recorded REFUSING: each
/// one's own doc carries the note "this parameter isn't applicable to jobs that are running on
/// Fargate resources. Don't specify it." (`smithy_query(query="shape",
/// shape="ComputeResource")`), so the create's set is a subset of the update's and the unit
/// test below pins that.
///
/// The AMI SELECTION is NOT one of them. `ec2Configuration` carries the same doc note — and the
/// update refuses it — but a note is guidance and not a modelled constraint, and a create
/// stating it on Fargate capacity is recorded being ACCEPTED: the environment settles and reads
/// the entries back verbatim, so this service stores the list it was sent on every compute type
/// rather than refusing it on two of them ([`super::described_compute_resource`]). Nothing acts
/// on it for Fargate capacity, which launches no machine of this environment's own
/// ([`super::managed_instances`]).
///
/// A member is STATED when it is present and carries something: an empty list, an empty map
/// and an empty string name no EC2 resource, so they state nothing for Fargate to reject.
fn ec2_only_members(resources: &ComputeResource) -> [(&'static str, bool); 9] {
    let stated_text = |value: &Option<String>| {
        value
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    };
    [
        (
            "allocationStrategy",
            stated_text(&resources.allocation_strategy),
        ),
        ("bidPercentage", resources.bid_percentage.is_some()),
        ("ec2KeyPair", stated_text(&resources.ec2_key_pair)),
        ("imageId", stated_text(&resources.image_id)),
        ("instanceRole", stated_text(&resources.instance_role)),
        (
            "instanceTypes",
            resources
                .instance_types
                .as_ref()
                .is_some_and(|types| !types.is_empty()),
        ),
        ("launchTemplate", resources.launch_template.is_some()),
        ("placementGroup", stated_text(&resources.placement_group)),
        (
            "tags",
            resources.tags.as_ref().is_some_and(|tags| !tags.is_empty()),
        ),
    ]
}

/// The detail a create whose compute resources run on FARGATE and state a member that belongs
/// to Amazon EC2 capacity alone is refused with, and `None` when it states none of them.
///
/// Recorded for `CreateComputeEnvironment` over `computeResources.tags` on a `FARGATE`
/// environment, whose `tags` is documented as applying to the "Amazon EC2 resources that are
/// launched in the compute environment" and carries the note that it "isn't applicable to jobs
/// that are running on Fargate resources. Don't specify it."
/// (`smithy_query(query="doc", shape="ComputeResource", member="tags")`). The rule is the
/// member SET, not the one member: the refusal names whichever member of [`ec2_only_members`]
/// the request stated, in that set's order, so one request draws one deterministic refusal
/// however many it states — and it binds to BOTH Fargate `CRType` values
/// ([`super::FARGATE_COMPUTE_TYPES`]), the member being inapplicable to the capacity rather
/// than to one spelling of it.
pub fn fargate_inapplicable_compute_resource_detail(resources: &ComputeResource) -> Option<String> {
    if !is_fargate_compute_type(&resources.r#type) {
        return None;
    }
    ec2_only_members(resources)
        .into_iter()
        .find_map(|(member, stated)| stated.then_some(member))
        .map(|member| inapplicable_compute_resource_message(member, FARGATE_CAPACITY))
}

/// How AWS Batch states that a launch template override targets instance types the compute
/// resources do not offer: the offending targets, then the rule they broke.
///
/// The targets are read out of the request and are the sentence's only variable part; several
/// are named in the one sentence, in the order the request listed them, because the rule is
/// about the override SET rather than about one entry of it.
pub fn target_instance_types_outside_message(targets: &[String]) -> String {
    format!(
        "LaunchTemplate.overrides:[{}] have targetInstanceTypes that do not exist in \
         computeResource.InstanceTypes.",
        targets.join(", ")
    )
}

/// How AWS Batch states that two launch template overrides target overlapping instance types:
/// the overlapping pair, the more specific target first.
///
/// Both values are read out of the request. The pair is stated as the TYPE and then the family
/// it falls inside, which is the relation that makes two targets overlap once families are
/// expanded; two overrides targeting the very same value state that value twice.
pub fn overlapping_target_instance_types_message(specific: &str, wider: &str) -> String {
    format!(
        "LaunchTemplate.overrides have overrides with overlapping targetInstanceTypes/expanded \
         families: ([{specific}],[{wider}])"
    )
}

/// The family an `instanceTypes` entry names, which is the entry itself for a FAMILY and the
/// part before the dot for a SIZE of one.
///
/// "You can specify instance families to launch any instance type within those families (for
/// example, `c5` or `p3`), or you can specify specific sizes within a family (such as
/// `c5.8xlarge`)" (`smithy_query(query="doc", shape="ComputeResource",
/// member="instanceTypes")`), so the dot is what separates the two forms.
fn instance_type_family(entry: &str) -> &str {
    entry.split_once('.').map_or(entry, |(family, _)| family)
}

/// Whether `target` is covered by the `instanceTypes` entry `offered`: the entry itself, or a
/// family the target sits inside.
///
/// `targetInstanceTypes` "can target only instance types and families that are included within
/// the `ComputeResource.instanceTypes` set … if `ComputeResource.instanceTypes` includes
/// `[m5, g5]`, `targetInstanceTypes` can include `[m5.2xlarge]` and `[m5.large]` but not
/// `[c5.large]`" (`smithy_query(query="doc", shape="LaunchTemplateSpecificationOverride",
/// member="targetInstanceTypes")`). So a size is covered by its own family, while a family is
/// covered only by itself: an entry naming one size does not offer the whole family.
fn instance_type_covers(offered: &str, target: &str) -> bool {
    offered.eq_ignore_ascii_case(target)
        || offered.eq_ignore_ascii_case(instance_type_family(target))
}

/// The most `launchTemplate.overrides` entries a compute environment may carry, as the member
/// publishes it: "you can specify up to ten (10) launch template overrides that are associated
/// to unique instance types or families for each compute environment"
/// (`smithy_query(query="doc", shape="LaunchTemplateSpecification", member="overrides")`). The
/// list carries no `@length` trait, so it bounds the per-override work this crate does for a
/// create — the pairwise comparison below, and the resolution of each override's own template
/// against the service that holds it ([`super::launch_templates`]).
pub const MAX_LAUNCH_TEMPLATE_OVERRIDES: usize = 10;

/// What AWS Batch answers a compute environment whose launch template reference names the
/// template by its id AND by its name.
///
/// Recorded for `CreateComputeEnvironment` whose `computeResources.launchTemplate` carries both
/// `launchTemplateId` and `launchTemplateName`, where the identical request naming the template
/// by its id alone is accepted; the sentence states the rule and carries nothing of the request,
/// and Batch's frontend wraps it in the envelope it words its own refusals in
/// ([`super::client_exception_enveloped`]).
pub const AMBIGUOUS_LAUNCH_TEMPLATE_REFERENCE: &str =
    "One of LaunchTemplateId and LaunchTemplateName or LaunchTemplate.Overrides is required.";

/// How many targets between those overrides, and how many `instanceTypes` entries, the rules
/// below weigh.
///
/// This emulator's OWN bounds on caller-filled lists the model bounds nowhere: the overlap rule
/// compares every PAIR of targets and the coverage rule weighs each target against the whole
/// set, so the product of the two is what one request could otherwise choose. Both ceilings are
/// far above what the members are for — ten overrides of a handful of targets each, against a
/// set of instance types no larger than the candidate ceiling the launch of a machine reads
/// that member under ([`super::managed_instances`]).
const MAX_WEIGHED_OVERRIDE_TARGETS: usize = 100;
const MAX_WEIGHED_INSTANCE_TYPES: usize = 256;

/// Every `targetInstanceTypes` entry of every override `resources` carries, in the order the
/// request listed them, paired with the index of the override that carried it — bounded by
/// [`MAX_LAUNCH_TEMPLATE_OVERRIDES`] and [`MAX_WEIGHED_OVERRIDE_TARGETS`].
fn stated_override_targets(resources: &ComputeResource) -> Vec<(usize, &str)> {
    resources
        .launch_template
        .as_ref()
        .and_then(|template| template.overrides.as_deref())
        .unwrap_or_default()
        .iter()
        .take(MAX_LAUNCH_TEMPLATE_OVERRIDES)
        .enumerate()
        .flat_map(|(index, override_entry)| {
            override_entry
                .target_instance_types
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(move |target| (index, target.as_str()))
        })
        .filter(|(_, target)| !target.is_empty())
        .take(MAX_WEIGHED_OVERRIDE_TARGETS)
        .collect()
}

/// The detail a create whose launch template overrides target instance types outside
/// `computeResources.instanceTypes` is refused with, and `None` when every target is covered.
///
/// The rule is the member's own documentation ([`instance_type_covers`]), applied to every
/// target of every override the resources carry rather than to the first one: a request naming
/// several uncovered targets is told about all of them
/// ([`target_instance_types_outside_message`]). Recorded for `CreateComputeEnvironment` whose
/// one override targets a size of a family the resources do not offer, where the same request
/// targeting a listed type is accepted and reads its overrides back.
pub fn launch_template_override_targets_detail(resources: &ComputeResource) -> Option<String> {
    let offered = resources.instance_types.as_deref().unwrap_or_default();
    let mut outside: Vec<String> = Vec::new();
    for (_, target) in stated_override_targets(resources) {
        let covered = offered
            .iter()
            .take(MAX_WEIGHED_INSTANCE_TYPES)
            .any(|entry| instance_type_covers(entry.trim(), target));
        if !covered && !outside.iter().any(|named| named == target) {
            outside.push(target.to_string());
        }
    }
    (!outside.is_empty()).then(|| target_instance_types_outside_message(&outside))
}

/// The detail a create whose launch template overrides target OVERLAPPING instance types is
/// refused with, and `None` when no two targets overlap.
///
/// "`targetInstanceTypes` included within the same launch template override or across launch
/// template overrides can't overlap for the same compute environment. For example, you can't
/// define one launch template override to target an instance family and another define an
/// instance type within this same family" (that member's own doc). Two targets overlap when
/// they name the same thing, or when one names a family and the other a size inside it — so
/// the comparison is made over every PAIR of targets the resources carry, within one override
/// as well as across two, and the first overlapping pair found in the request's own order is
/// the one the refusal names ([`overlapping_target_instance_types_message`]).
pub fn overlapping_launch_template_overrides_detail(
    resources: &ComputeResource,
) -> Option<String> {
    let targets = stated_override_targets(resources);
    for (position, (_, target)) in targets.iter().enumerate() {
        for (_, earlier) in targets.iter().take(position) {
            if !instance_type_covers(earlier, target) && !instance_type_covers(target, earlier) {
                continue;
            }
            // The pair is stated with the SIZE first and the family it sits inside second; two
            // targets that name the same thing state it twice, whichever of them was reached
            // first.
            let (specific, wider) = if instance_type_family(earlier) == *earlier
                && instance_type_family(target) != *target
            {
                (*target, *earlier)
            } else {
                (*earlier, *target)
            };
            return Some(overlapping_target_instance_types_message(specific, wider));
        }
    }
    None
}

/// The detail a create whose launch template reference names the template by BOTH of its keys
/// is refused with, and `None` when every reference it carries names it by at most one.
///
/// `LaunchTemplateSpecification` is "an object that represents a launch template that's
/// associated with a compute resource. You must specify either the launch template ID or launch
/// template name in the request, but not both", and `LaunchTemplateSpecificationOverride` states
/// the same of itself — "if you specify the `launchTemplateId` you can't specify the
/// `launchTemplateName` as well" (`smithy_query(query="shape",
/// shape="LaunchTemplateSpecification,LaunchTemplateSpecificationOverride")`). A reference
/// naming both keys names two templates, so the capacity it describes could be launched from
/// either and Batch resolves neither: the create is refused
/// ([`AMBIGUOUS_LAUNCH_TEMPLATE_REFERENCE`]) before the reference is resolved against the
/// service that holds it ([`super::launch_templates`]) and nothing is stored.
///
/// Held over EVERY reference the resources carry — their own `launchTemplate` and the template
/// each override names, bounded by [`MAX_LAUNCH_TEMPLATE_OVERRIDES`] — because the rule is the
/// reference's rather than that one member's.
pub fn ambiguous_launch_template_reference_detail(
    resources: &ComputeResource,
) -> Option<&'static str> {
    let template = resources.launch_template.as_ref()?;
    let named = |id: Option<&String>, name: Option<&String>| {
        let stated = |value: Option<&String>| value.is_some_and(|value| !value.trim().is_empty());
        stated(id) && stated(name)
    };
    let ambiguous = named(
        template.launch_template_id.as_ref(),
        template.launch_template_name.as_ref(),
    ) || template
        .overrides
        .as_deref()
        .unwrap_or_default()
        .iter()
        .take(MAX_LAUNCH_TEMPLATE_OVERRIDES)
        .any(|stated| {
            named(
                stated.launch_template_id.as_ref(),
                stated.launch_template_name.as_ref(),
            )
        });
    ambiguous.then_some(AMBIGUOUS_LAUNCH_TEMPLATE_REFERENCE)
}

/// The detail a create whose `computeResources` breaks one of this module's whole-object rules
/// is refused with, and `None` when it breaks none.
///
/// The rules are applied in the order AWS Batch is recorded applying them: what the capacity
/// the request names may state at all, then the launch template overrides the values it stated
/// are judged against. Every one of them is a refusal of the REQUEST, so the create answers
/// them before it resolves anything the request named — the launch template included
/// ([`super::launch_templates`]) — and stores nothing.
pub fn compute_resource_request_detail(resources: &ComputeResource) -> Option<String> {
    fargate_inapplicable_compute_resource_detail(resources)
        .or_else(|| {
            ambiguous_launch_template_reference_detail(resources).map(str::to_string)
        })
        .or_else(|| launch_template_override_targets_detail(resources))
        .or_else(|| overlapping_launch_template_overrides_detail(resources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        Ec2Configuration, LaunchTemplateSpecification, LaunchTemplateSpecificationOverride,
    };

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

    /// An `ec2Configuration` entry carrying `image_id_override`.
    fn selection(image_id_override: Option<&str>) -> Ec2Configuration {
        Ec2Configuration {
            image_type: "ECS_AL2023".to_string(),
            image_id_override: image_id_override.map(str::to_string),
            ..Ec2Configuration::default()
        }
    }

    /// A launch template whose overrides target `targets`, one override per entry.
    fn overrides(targets: &[&[&str]]) -> LaunchTemplateSpecification {
        LaunchTemplateSpecification {
            launch_template_name: Some("lt-rules".to_string()),
            overrides: Some(
                targets
                    .iter()
                    .map(|targeted| LaunchTemplateSpecificationOverride {
                        launch_template_name: Some("lt-override".to_string()),
                        target_instance_types: Some(
                            targeted.iter().map(|target| (*target).to_string()).collect(),
                        ),
                        ..LaunchTemplateSpecificationOverride::default()
                    })
                    .collect(),
            ),
            ..LaunchTemplateSpecification::default()
        }
    }

    /// The members the Fargate rule holds a create to are the ones this service already holds
    /// an UPDATE to, so a create and an update read one member set rather than two lists that
    /// can drift.
    #[test]
    fn the_ec2_only_members_are_the_set_the_update_rule_names() {
        for (member, _) in ec2_only_members(&ComputeResource::default()) {
            assert!(
                FARGATE_UNUPDATABLE_PARAMETERS.contains(&member),
                "case {member:?}: expected the member to be one of the EC2-only set \
                 {FARGATE_UNUPDATABLE_PARAMETERS:?}"
            );
        }
    }

    /// RULE: a create whose compute resources run on Fargate and state a member that belongs to
    /// Amazon EC2 capacity alone is refused naming that member and Fargate; the same member on
    /// a compute type it applies to, and a member that applies to Fargate, are accepted.
    ///
    /// The rows vary along the member stated (every form it takes: a scalar, a number, a list,
    /// a map, a structure), the compute type it is stated on (both Fargate spellings and the
    /// types the member applies to), and the EMPTY form of each collection, which names no
    /// Amazon EC2 resource at all. The AMI selection is in the table on the ACCEPT side: it is
    /// no member of the set a create is held to, on either Fargate spelling, and a request
    /// carrying it beside one that IS draws the refusal of that other member.
    #[test]
    fn a_member_amazon_ec2_capacity_owns_does_not_apply_to_fargate() {
        // (case, the compute type, the compute resources, the member the refusal must name)
        let rows: Vec<(&str, &str, ComputeResource, Option<&str>)> = vec![
            (
                "tags on FARGATE, the recorded member",
                "FARGATE",
                ComputeResource {
                    tags: Some(HashMap::from([("Name".to_string(), "batch".to_string())])),
                    ..resources("FARGATE")
                },
                Some("tags"),
            ),
            (
                "tags on FARGATE_SPOT, the other Fargate type",
                "FARGATE_SPOT",
                ComputeResource {
                    tags: Some(HashMap::from([("Name".to_string(), "batch".to_string())])),
                    ..resources("FARGATE_SPOT")
                },
                Some("tags"),
            ),
            (
                "an empty tags map on FARGATE names no Amazon EC2 resource",
                "FARGATE",
                ComputeResource {
                    tags: Some(HashMap::new()),
                    ..resources("FARGATE")
                },
                None,
            ),
            (
                "tags on EC2, the capacity they apply to",
                "EC2",
                ComputeResource {
                    tags: Some(HashMap::from([("Name".to_string(), "batch".to_string())])),
                    ..resources("EC2")
                },
                None,
            ),
            (
                "instanceTypes on FARGATE",
                "FARGATE",
                ComputeResource {
                    instance_types: Some(vec!["m5.large".to_string()]),
                    ..resources("FARGATE")
                },
                Some("instanceTypes"),
            ),
            (
                "an empty instanceTypes on FARGATE",
                "FARGATE",
                ComputeResource {
                    instance_types: Some(Vec::new()),
                    ..resources("FARGATE")
                },
                None,
            ),
            (
                "imageId on FARGATE",
                "FARGATE",
                ComputeResource {
                    image_id: Some("ami-0123456789abcdef0".to_string()),
                    ..resources("FARGATE")
                },
                Some("imageId"),
            ),
            (
                "bidPercentage on FARGATE_SPOT",
                "FARGATE_SPOT",
                ComputeResource {
                    bid_percentage: Some(50),
                    ..resources("FARGATE_SPOT")
                },
                Some("bidPercentage"),
            ),
            (
                "a launchTemplate on FARGATE",
                "FARGATE",
                ComputeResource {
                    launch_template: Some(LaunchTemplateSpecification::default()),
                    ..resources("FARGATE")
                },
                Some("launchTemplate"),
            ),
            (
                "an ec2Configuration on FARGATE, the AMI selection a create may state anywhere",
                "FARGATE",
                ComputeResource {
                    ec2_configuration: Some(vec![selection(None)]),
                    ..resources("FARGATE")
                },
                None,
            ),
            (
                "an ec2Configuration on FARGATE_SPOT, the other Fargate type",
                "FARGATE_SPOT",
                ComputeResource {
                    ec2_configuration: Some(vec![selection(Some("ami-0123456789abcdef0"))]),
                    ..resources("FARGATE_SPOT")
                },
                None,
            ),
            (
                "an ec2Configuration beside a member Fargate does refuse",
                "FARGATE",
                ComputeResource {
                    ec2_configuration: Some(vec![selection(None)]),
                    image_id: Some("ami-0123456789abcdef0".to_string()),
                    ..resources("FARGATE")
                },
                Some("imageId"),
            ),
            (
                "two EC2-only members on FARGATE draw the first of the set",
                "FARGATE",
                ComputeResource {
                    placement_group: Some("pg".to_string()),
                    allocation_strategy: Some("BEST_FIT".to_string()),
                    ..resources("FARGATE")
                },
                Some("allocationStrategy"),
            ),
            (
                "the members Fargate takes, on FARGATE",
                "FARGATE",
                ComputeResource {
                    subnets: Some(vec!["subnet-1111".to_string()]),
                    security_group_ids: Some(vec!["sg-1111".to_string()]),
                    ..resources("FARGATE")
                },
                None,
            ),
            (
                "an ec2Configuration on ECS_MANAGED_INSTANCES",
                CR_TYPE_ECS_MANAGED_INSTANCES,
                ComputeResource {
                    ec2_configuration: Some(vec![selection(None)]),
                    ..resources(CR_TYPE_ECS_MANAGED_INSTANCES)
                },
                None,
            ),
        ];

        for (case, compute_type, stated, member) in rows {
            let built = fargate_inapplicable_compute_resource_detail(&stated);
            let expected = member
                .map(|member| inapplicable_compute_resource_message(member, FARGATE_CAPACITY));
            assert_eq!(
                built, expected,
                "case {case:?} on {compute_type}: expected {expected:?}, got {built:?}"
            );
        }
    }

    /// One row of the override-target table: the case, the `instanceTypes` the resources state,
    /// the targets of each override, and the targets the refusal must name.
    struct TargetRow {
        case: &'static str,
        instance_types: &'static [&'static str],
        targeted: &'static [&'static [&'static str]],
        outside: &'static [&'static str],
    }

    /// RULE: a launch template override may target only instance types and families the
    /// resources' own `instanceTypes` covers — a size is covered by its own family, a family
    /// only by itself — and a create targeting anything else is refused naming every target
    /// outside that set.
    ///
    /// The rows vary along the form of the targets and of the set (a size, a family, several of
    /// each), how many overrides carry them, and how many of them are outside.
    #[test]
    fn an_override_targets_only_what_the_instance_types_cover() {
        // (case, the instanceTypes stated, the targets per override, the targets refused)
        let rows: &[TargetRow] = &[
            TargetRow {
                case: "a size outside a set naming one size, the recorded arrangement",
                instance_types: &["m5.large"],
                targeted: &[&["c5.large"]],
                outside: &["c5.large"],
            },
            TargetRow {
                case: "the very size the set names",
                instance_types: &["m5.large"],
                targeted: &[&["m5.large"]],
                outside: &[],
            },
            TargetRow {
                case: "a size inside a family the set names",
                instance_types: &["c5", "g5"],
                targeted: &[&["c5.2xlarge"]],
                outside: &[],
            },
            TargetRow {
                case: "a family wider than the size the set names",
                instance_types: &["m5.large"],
                targeted: &[&["m5"]],
                outside: &["m5"],
            },
            TargetRow {
                case: "two overrides, each inside a named family",
                instance_types: &["m5", "c5"],
                targeted: &[&["m5.large"], &["c5.9xlarge"]],
                outside: &[],
            },
            TargetRow {
                case: "several targets outside, named in the order they were listed",
                instance_types: &["m5"],
                targeted: &[&["c5.large", "m5.large"], &["g5.xlarge"]],
                outside: &["c5.large", "g5.xlarge"],
            },
            TargetRow {
                case: "an override targeting nothing at all",
                instance_types: &["m5"],
                targeted: &[&[]],
                outside: &[],
            },
            TargetRow {
                case: "a set this create states none of",
                instance_types: &[],
                targeted: &[&["m5.large"]],
                outside: &["m5.large"],
            },
        ];

        for TargetRow {
            case,
            instance_types,
            targeted,
            outside,
        } in rows
        {
            let built = launch_template_override_targets_detail(&ComputeResource {
                instance_types: Some(
                    instance_types
                        .iter()
                        .map(|entry| (*entry).to_string())
                        .collect(),
                ),
                launch_template: Some(overrides(targeted)),
                ..resources("EC2")
            });
            let expected = (!outside.is_empty()).then(|| {
                let named: Vec<String> =
                    outside.iter().map(|target| (*target).to_string()).collect();
                target_instance_types_outside_message(&named)
            });
            assert_eq!(
                built, expected,
                "case {case:?}: expected {expected:?}, got {built:?}"
            );
        }
    }

    /// RULE: two launch template overrides may not target overlapping instance types once
    /// families are expanded — one targeting a family and another a size inside it overlap, and
    /// so do two naming the same thing — and such a create is refused naming the overlapping
    /// pair, the size first; disjoint targets are accepted.
    ///
    /// The rows vary along where the overlap sits (across two overrides, inside one), which
    /// side names the family, and the disjoint arrangements of the same forms.
    #[test]
    fn two_overrides_may_not_target_overlapping_instance_types() {
        /// One row of the overlap table: the case, the targets of each override, and the
        /// overlapping pair the refusal must name.
        struct OverlapRow {
            case: &'static str,
            targeted: &'static [&'static [&'static str]],
            overlapping: Option<(&'static str, &'static str)>,
        }

        let rows: &[OverlapRow] = &[
            OverlapRow {
                case: "a family and a size inside it, the recorded arrangement",
                targeted: &[&["c5"], &["c5.large"]],
                overlapping: Some(("c5.large", "c5")),
            },
            OverlapRow {
                case: "the size first and the family second",
                targeted: &[&["c5.large"], &["c5"]],
                overlapping: Some(("c5.large", "c5")),
            },
            OverlapRow {
                case: "the same size twice",
                targeted: &[&["c5.large"], &["c5.large"]],
                overlapping: Some(("c5.large", "c5.large")),
            },
            OverlapRow {
                case: "the same family twice",
                targeted: &[&["c5"], &["c5"]],
                overlapping: Some(("c5", "c5")),
            },
            OverlapRow {
                case: "an overlap inside one override",
                targeted: &[&["c5", "c5.large"]],
                overlapping: Some(("c5.large", "c5")),
            },
            OverlapRow {
                case: "two disjoint sizes of one family",
                targeted: &[&["c5.large"], &["c5.xlarge"]],
                overlapping: None,
            },
            OverlapRow {
                case: "two disjoint families",
                targeted: &[&["c5"], &["m5"]],
                overlapping: None,
            },
            OverlapRow {
                case: "three overrides, the last overlapping the first",
                targeted: &[&["c5"], &["m5.large"], &["c5.9xlarge"]],
                overlapping: Some(("c5.9xlarge", "c5")),
            },
            OverlapRow {
                case: "one override alone",
                targeted: &[&["c5.large"]],
                overlapping: None,
            },
        ];

        for OverlapRow {
            case,
            targeted,
            overlapping,
        } in rows
        {
            let built = overlapping_launch_template_overrides_detail(&ComputeResource {
                launch_template: Some(overrides(targeted)),
                ..resources("EC2")
            });
            let expected = overlapping.map(|(specific, wider)| {
                overlapping_target_instance_types_message(specific, wider)
            });
            assert_eq!(
                built, expected,
                "case {case:?}: expected {expected:?}, got {built:?}"
            );
        }
    }
}
