// SPDX-License-Identifier: CC0-1.0

//! The features the capacity of a launch type OTHER than Fargate's provides nothing for — the
//! EXTERNAL (on-premises) launch type, and the instances Amazon ECS provisions and operates for
//! a cluster — and the one feature only the latter serves.
//!
//! [`super::fargate_features`] states the same thing for Fargate: a launch type is reported in
//! `TaskDefinition$compatibilities` ("Amazon ECS validates the task definition parameters with
//! those supported by the launch type") only when the revision declares nothing that launch
//! type's capacity cannot serve, so every arm of that derivation reads a rule stated once, off
//! the member's own documentation:
//!
//! * GPU SHARING. `ResourceRequirement$sharingStrategy` is "the strategy that the container uses
//!   to share a GPU with other containers", and its own doc names where it is served: "You can
//!   use GPU sharing with tasks that run on Amazon EC2 instances or Amazon ECS Managed
//!   Instances. Task definitions that require `EXTERNAL` compatibility don't support GPU
//!   sharing."
//! * An AMAZON EFS FILE SYSTEM. A task reaches one over the file system's mount targets, which
//!   are addresses in the VPC the task's capacity runs in; the external launch type places on
//!   machines of the caller's own premises, which are in no such VPC. RECORDED behaviour: a
//!   revision mounting an Amazon EFS file system reports the caller's own Amazon EC2 capacity
//!   and not the external launch type.
//! * The APP MESH PROXY. `ProxyConfiguration` is "the configuration details for the App Mesh
//!   proxy", whose traffic redirection a container-network-interface plugin configures on the
//!   instance the task is created on — the member's own doc states the agent and `ecs-init`
//!   versions a container instance needs "for tasks hosted on Amazon EC2 instances". RECORDED
//!   behaviour: a revision carrying one is not validated against the instances Amazon ECS
//!   provisions and operates.
//! * TRUSTED EXECUTION, the one feature that narrows a revision TO that capacity:
//!   `TaskDefinition$trustedExecutionConfiguration`'s own note — "Trusted execution is supported
//!   only for Amazon ECS Managed Instances" — so a revision that sets it is validated against
//!   that capacity alone, whatever else it declares, and a registration that REQUIRES any OTHER
//!   launch type while asking for it is refused ([`trusted_execution_violation`]).
//!
//! Each reading is a free function over the members it weighs, beside the record method the
//! derivation calls, so the same rule can be read off a registration's own request — and where
//! Amazon ECS REFUSES such a registration outright, the sentence it states is the one both halves
//! of the rule read ([`launch_type_unsupported_member_message`]).

use super::*;

/// The launch type whose tasks run on machines of the caller's own premises, as `Compatibility`
/// spells it.
pub const LAUNCH_TYPE_EXTERNAL: &str = "EXTERNAL";

/// The word a refusal names that launch type by, which is not the value the member carries:
/// RECORDED wording of the registration refusal below, as the Fargate half of the same sentence
/// names Fargate ([`fargate_unsupported_member_message`]).
const EXTERNAL_LAUNCH_TYPE_WORD: &str = "External";

/// The member a GPU requirement asks for a SHARE of a device through, as the API spells it.
pub const SHARING_STRATEGY_MEMBER: &str = "sharingStrategy";

/// `ClientException$message` for a registration that REQUIRES a launch type and declares a member
/// that launch type's capacity provides nothing for: the launch type as the sentence names it and
/// the MEMBER at fault, with nothing else of the request — the member is the one thing the caller
/// has to take out.
///
/// The ONE place this service words that condition, whichever launch type earns it
/// ([`fargate_unsupported_member_message`] is the same sentence for Fargate), so the two cannot
/// come to word one condition differently.
pub fn launch_type_unsupported_member_message(launch_type: &str, member: &str) -> String {
    format!("{launch_type} compatible task definitions do not support {member}")
}

/// `ClientException$message` for a registration that REQUIRES a launch type and asks for a
/// FEATURE that launch type's capacity serves nothing of: the launch type as the sentence names
/// it and the feature as Amazon ECS spells it, with nothing else of the request.
///
/// The second sentence this API states for a launch type that cannot serve what a revision asks
/// for, beside [`launch_type_unsupported_member_message`]: this one is worded for a feature of
/// the TASK — what the capacity would have to provide — rather than for the member it is asked
/// for in. The ONE place this service words that condition, whichever launch type and whichever
/// feature earns it ([`fargate_gpu_unsupported_message`],
/// [`ephemeral_storage_launch_type_violation`]).
pub fn launch_type_unsupported_feature_message(launch_type: &str, feature: &str) -> String {
    format!("Tasks using the {launch_type} launch type do not support {feature}.")
}

/// The feature a task-level `ephemeralStorage` asks for, as the refusal above spells it — the
/// structure's own shape name.
pub const EPHEMERAL_STORAGE_FEATURE: &str = "EphemeralStorage";

/// The launch types whose capacity serves no expanded ephemeral storage, each paired with the
/// word the refusal above names it by.
///
/// `RegisterTaskDefinition$ephemeralStorage` is "the amount of ephemeral storage to allocate for
/// the task. This parameter is used to expand the total amount of ephemeral storage available,
/// beyond the default amount, for tasks hosted on FARGATE" — the storage is presented by the
/// capacity Amazon ECS owns, so it is Fargate's to expand. A task placed on a machine of the
/// caller's own, or of the caller's own premises, takes its ephemeral storage from that
/// machine's disk, which this member does not size: those are the two launch types here, in the
/// order `Compatibility` declares them. The capacity Amazon ECS provisions and operates is not
/// among them — RECORDED behaviour: a registration pinned to it and asking for the storage is
/// accepted, and the stored revision reports the launch types its own parameters support.
const EPHEMERAL_STORAGE_UNSUPPORTED_LAUNCH_TYPES: [(&str, &str); 2] = [
    (DEFAULT_LAUNCH_TYPE, EC2_LAUNCH_TYPE_WORD),
    (LAUNCH_TYPE_EXTERNAL, EXTERNAL_LAUNCH_TYPE_WORD),
];

/// The refusal a registration earns for asking for ephemeral storage on a launch type that
/// serves none of it, or `None` when it asks for none or requires only launch types that serve
/// it.
///
/// What the registration REQUIRED is what is weighed, the same reading every other rule of this
/// module takes: `requiresCompatibilities` is "the task launch type that Amazon ECS validates
/// the task definition against", so a registration that names a launch type the storage is not
/// served on ([`EPHEMERAL_STORAGE_UNSUPPORTED_LAUNCH_TYPES`]) asks Amazon ECS to validate the
/// revision against capacity that could never present it, and the sentence names the first such
/// entry — the first one the caller has to change. A registration that requires nothing at all
/// is accepted and reports the launch types its own parameters support
/// ([`TaskDefinitionRecord::compatibilities`]).
///
/// Whatever SIZE the structure asks for: the member's presence is what asks for the storage.
/// The range that size is held to is the member's own, whatever launch type runs the task
/// ([`ephemeral_storage_violation`]).
pub fn ephemeral_storage_launch_type_violation(
    requires_compatibilities: &[String],
    storage: Option<&EphemeralStorage>,
) -> Option<String> {
    storage?;
    requires_compatibilities.iter().find_map(|required| {
        EPHEMERAL_STORAGE_UNSUPPORTED_LAUNCH_TYPES
            .into_iter()
            .find(|(launch_type, _)| launch_type == required)
            .map(|(_, word)| {
                launch_type_unsupported_feature_message(word, EPHEMERAL_STORAGE_FEATURE)
            })
    })
}

/// The word that sentence names Fargate by, which is not the value `Compatibility` carries for it
/// ([`LAUNCH_TYPE_FARGATE`]) — read where the Fargate half of the same sentence is worded
/// ([`fargate_unsupported_member_message`]).
pub const FARGATE_LAUNCH_TYPE_WORD: &str = "Fargate";

/// The word that sentence names the caller's OWN Amazon EC2 capacity by, which is the value
/// `Compatibility` carries for it ([`DEFAULT_LAUNCH_TYPE`]) spelled as the API spells the service.
const EC2_LAUNCH_TYPE_WORD: &str = "EC2";

/// The member a revision declares the ISOLATION its tasks run under in, as the API spells it.
pub const TRUSTED_EXECUTION_MEMBER: &str = "trustedExecutionConfiguration";

/// The launch types whose capacity serves NO trusted execution, each paired with the word the
/// refusal above names it by.
///
/// `TrustedExecutionConfiguration`'s own note — "Trusted execution is supported only for Amazon
/// ECS Managed Instances" — names ONE launch type of `Compatibility`
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#Compatibility")`: `EC2`, `FARGATE`,
/// `EXTERNAL`, `MANAGED_INSTANCES`) that serves it, so these are the other three: the isolation is
/// a property of the MACHINE a task runs on — a sandbox of the Nitro System the instance provides
/// — which neither capacity Amazon ECS owns nor a machine of the caller's own presents to a task
/// of this API. Listed in the order that enum declares them.
const TRUSTED_EXECUTION_UNSUPPORTED_LAUNCH_TYPES: [(&str, &str); 3] = [
    (DEFAULT_LAUNCH_TYPE, EC2_LAUNCH_TYPE_WORD),
    (LAUNCH_TYPE_FARGATE, FARGATE_LAUNCH_TYPE_WORD),
    (LAUNCH_TYPE_EXTERNAL, EXTERNAL_LAUNCH_TYPE_WORD),
];

/// The refusal a registration earns for asking for trusted execution on a launch type it is not
/// served on, or `None` when it asks for none or requires only the launch type that serves it.
///
/// What the registration REQUIRED is what is weighed: `requiresCompatibilities` is "the task
/// launch type that Amazon ECS validates the task definition against", so a registration that
/// names the launch types the isolation is not served on
/// ([`TRUSTED_EXECUTION_UNSUPPORTED_LAUNCH_TYPES`])
/// asks Amazon ECS to validate the revision against capacity that could never run it, and the
/// sentence names the first such entry — the first one the caller has to change — beside the
/// MEMBER at fault. A registration that requires nothing at all, or requires the capacity Amazon
/// ECS provisions and operates, is accepted and reports the launch types its own parameters
/// support ([`TaskDefinitionRecord::compatibilities`], which narrows such a revision TO that
/// capacity) — the same rule read the other way
/// ([`TaskDefinitionRecord::needs_trusted_execution`]), so the launch types a revision admits and
/// the registrations Amazon ECS accepts cannot disagree.
///
/// Whichever `isolationMode` the configuration names: the member's PRESENCE is what asks for the
/// isolation, which is the reading the derivation takes of it too.
pub fn trusted_execution_violation(
    requires_compatibilities: &[String],
    configuration: Option<&TrustedExecutionConfiguration>,
) -> Option<String> {
    configuration?;
    requires_compatibilities.iter().find_map(|required| {
        TRUSTED_EXECUTION_UNSUPPORTED_LAUNCH_TYPES
            .into_iter()
            .find(|(launch_type, _)| launch_type == required)
            .map(|(_, word)| {
                launch_type_unsupported_member_message(word, TRUSTED_EXECUTION_MEMBER)
            })
    })
}

/// The refusal a registration that requires the EXTERNAL launch type earns for asking its
/// containers to SHARE a GPU, or `None` when it requires another launch type or shares none.
///
/// `ResourceRequirement$sharingStrategy`: "Task definitions that require `EXTERNAL` compatibility
/// don't support GPU sharing" — the same rule the derived compatibilities of a stored revision
/// are filtered by ([`TaskDefinitionRecord::needs_capacity_external_lacks`]), read off the
/// registration instead, so the launch types a revision admits and the registrations Amazon ECS
/// accepts cannot disagree.
///
/// What the registration REQUIRED is what is weighed: `requiresCompatibilities` is "the task
/// launch type that Amazon ECS validates the task definition against", so a registration that
/// named that launch type nowhere is accepted and reports the launch types its own parameters
/// support.
pub fn external_feature_violation(
    requires_compatibilities: &[String],
    containers: &[ContainerDefinition],
) -> Option<String> {
    let requires_external = requires_compatibilities
        .iter()
        .any(|compatibility| compatibility == LAUNCH_TYPE_EXTERNAL);
    (requires_external && shares_a_gpu(containers)).then(|| {
        launch_type_unsupported_member_message(EXTERNAL_LAUNCH_TYPE_WORD, SHARING_STRATEGY_MEMBER)
    })
}

/// Whether any container of the list SHARES a GPU with the other containers of its task — a
/// `resourceRequirements` entry that names a sharing strategy, of which the API models one
/// (`smithy_query(query="shape", shape="com.amazonaws.ecs#SharingStrategy")`: `nvidiaMps`,
/// NVIDIA Multi-Process Service).
///
/// The strategy's PRESENCE is what asks for the feature: "For a GPU resource requirement,
/// specify either `value` or `sharingStrategy`, but not both. If you don't specify a sharing
/// strategy, the container has exclusive use of each GPU that Amazon ECS assigns to it" — so a
/// requirement that names none shares nothing.
pub fn shares_a_gpu(containers: &[ContainerDefinition]) -> bool {
    containers.iter().any(|container| {
        container
            .resource_requirements
            .iter()
            .flatten()
            .any(shares_a_gpu_requirement)
    })
}

/// `ClientException$message` for a registration whose parameters NO launch type supports.
///
/// `TaskDefinition$compatibilities` is "the task launch types the task definition was validated
/// against", and a revision validated against none could be placed on no capacity at all — so
/// Amazon ECS stores no such revision. RECORDED wording: one fixed sentence, naming neither the
/// member that ruled the launch types out nor the launch types themselves.
pub const NO_COMPATIBLE_LAUNCH_TYPE_MESSAGE: &str =
    "Task definition is not compatible with any supported launch type.";

impl TaskDefinitionRecord {
    /// Whether this stored revision declares a feature the EXTERNAL launch type's capacity
    /// provides nothing for (see the module docs), so that launch type is one it was never
    /// validated against ([`TaskDefinitionRecord::compatibilities`]).
    pub fn needs_capacity_external_lacks(&self) -> bool {
        shares_a_gpu(&self.container_definitions) || mounts_an_efs_file_system(&self.volumes)
    }

    /// Whether this stored revision declares a feature the instances Amazon ECS provisions and
    /// operates provide nothing for (see the module docs), read where that launch type is
    /// derived ([`TaskDefinitionRecord::admits_managed_instances`]).
    pub fn needs_capacity_managed_instances_lacks(&self) -> bool {
        self.proxy_configuration.is_some()
    }

    /// Whether this stored revision asks for the ISOLATION only the instances Amazon ECS
    /// provisions and operates serve — "Trusted execution is supported only for Amazon ECS
    /// Managed Instances" — so no other launch type is one it was validated against.
    ///
    /// The configuration's PRESENCE is what asks for it: `TrustedExecutionConfiguration` is set
    /// "when you register a task definition", and its required `isolationMode` names HOW the
    /// task is isolated rather than whether it is, so every value of that member is a revision
    /// Amazon ECS runs on that capacity alone.
    pub fn needs_trusted_execution(&self) -> bool {
        self.trusted_execution_configuration.is_some()
    }

    /// The refusal a REGISTRATION of this revision earns when its parameters are supported by no
    /// launch type at all, or `None` when at least one launch type supports them.
    ///
    /// Read off the derivation itself ([`TaskDefinitionRecord::compatibilities`]), so the launch
    /// types a stored revision reports and the registrations Amazon ECS accepts cannot disagree:
    /// every revision this store holds reports at least one launch type, and a registration whose
    /// members rule every one of them out is refused
    /// ([`NO_COMPATIBLE_LAUNCH_TYPE_MESSAGE`]).
    pub fn launch_type_support_violation(&self) -> Option<&'static str> {
        self.compatibilities()
            .is_empty()
            .then_some(NO_COMPATIBLE_LAUNCH_TYPE_MESSAGE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        EFSVolumeConfiguration, NvidiaMpsAllocation, ResourceRequirement, SharingStrategy,
    };

    /// A container reserving `kind` with the sharing strategy `shared` where one is asked for.
    fn reserving(kind: &str, value: Option<&str>, shared: bool) -> ContainerDefinition {
        ContainerDefinition {
            name: Some("app".to_string()),
            resource_requirements: Some(vec![ResourceRequirement {
                r#type: kind.to_string(),
                value: value.map(str::to_string),
                sharing_strategy: shared.then_some(SharingStrategy::nvidiaMps(
                    NvidiaMpsAllocation {
                        memory: 1024,
                        max_compute_percent: Some(50),
                    },
                )),
            }]),
            ..ContainerDefinition::default()
        }
    }

    /// RULE: a container SHARES a GPU exactly when its resource requirement names a sharing
    /// strategy — not when it reserves GPUs exclusively, and not when it reserves another
    /// resource.
    #[test]
    fn sharing_a_gpu_is_the_strategy_the_requirement_names() {
        // (case, the container list, shares a GPU)
        let rows: &[(&str, Vec<ContainerDefinition>, bool)] = &[
            (
                "no resource requirements",
                vec![ContainerDefinition {
                    name: Some("app".to_string()),
                    ..ContainerDefinition::default()
                }],
                false,
            ),
            (
                "one GPU held exclusively",
                vec![reserving("GPU", Some("1"), false)],
                false,
            ),
            (
                "every GPU on the instance, held exclusively",
                vec![reserving("GPU", Some("ALL"), false)],
                false,
            ),
            (
                "a shared GPU",
                vec![reserving("GPU", None, true)],
                true,
            ),
            (
                "a shared GPU on the SECOND container",
                vec![
                    reserving("GPU", Some("1"), false),
                    reserving("GPU", None, true),
                ],
                true,
            ),
            (
                "an inference accelerator",
                vec![reserving("InferenceAccelerator", Some("device1"), false)],
                false,
            ),
            (
                "a Neuron device",
                vec![reserving("NeuronDevice", Some("ALL"), false)],
                false,
            ),
        ];
        for (case, containers, expected) in rows {
            let actual = shares_a_gpu(containers);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: the readings the two launch types' arms take are each about the features named in
    /// the module docs and nothing else.
    #[test]
    fn each_launch_type_reads_the_features_its_capacity_lacks() {
        /// A revision in `bridge` whose containers are `containers` and volumes are `volumes`.
        fn revision(containers: Vec<ContainerDefinition>, volumes: Vec<Volume>) -> TaskDefinitionRecord {
            TaskDefinitionRecord {
                arn: "arn:aws:ecs:us-west-2:000000000000:task-definition/launchtypes:1".to_string(),
                family: "launchtypes".to_string(),
                revision: 1,
                status: TASK_DEFINITION_ACTIVE.to_string(),
                container_definitions: containers,
                network_mode: NETWORK_MODE_BRIDGE.to_string(),
                declared_network_mode: None,
                cpu: None,
                memory: None,
                volumes,
                placement_constraints: Vec::new(),
                requires_compatibilities: Vec::new(),
                task_role_arn: None,
                execution_role_arn: None,
                pid_mode: None,
                ipc_mode: None,
                proxy_configuration: None,
                ephemeral_storage: None,
                runtime_platform: None,
                enable_fault_injection: None,
                trusted_execution_configuration: None,
                tags: Vec::new(),
                registered_by: "arn:aws:iam::000000000000:user/emulator".to_string(),
                registered_at: reported_instant(::std::time::UNIX_EPOCH),
                deregistered_at: None,
                delete_requested_at: None,
            }
        }

        let plain = ContainerDefinition {
            name: Some("app".to_string()),
            ..ContainerDefinition::default()
        };
        let efs = Volume {
            name: Some("shared".to_string()),
            efs_volume_configuration: Some(EFSVolumeConfiguration {
                file_system_id: "fs-0123456789abcdef0".to_string(),
                ..EFSVolumeConfiguration::default()
            }),
            ..Volume::default()
        };

        let bare = revision(vec![plain.clone()], Vec::new());
        assert!(
            !bare.needs_capacity_external_lacks()
                && !bare.needs_capacity_managed_instances_lacks()
                && !bare.needs_trusted_execution(),
            "case \"a revision declaring none of the features\": expected every reading to be \
             false, got {:?}",
            (
                bare.needs_capacity_external_lacks(),
                bare.needs_capacity_managed_instances_lacks(),
                bare.needs_trusted_execution(),
            )
        );

        let sharing = revision(vec![reserving("GPU", None, true)], Vec::new());
        assert!(
            sharing.needs_capacity_external_lacks() && !sharing.needs_capacity_managed_instances_lacks(),
            "case \"a shared GPU\": expected the external launch type alone to be ruled out, got \
             {:?}",
            (
                sharing.needs_capacity_external_lacks(),
                sharing.needs_capacity_managed_instances_lacks(),
            )
        );

        let mounted = revision(vec![plain.clone()], vec![efs]);
        assert!(
            mounted.needs_capacity_external_lacks() && !mounted.needs_capacity_managed_instances_lacks(),
            "case \"an Amazon EFS volume\": expected the external launch type alone to be ruled \
             out, got {:?}",
            (
                mounted.needs_capacity_external_lacks(),
                mounted.needs_capacity_managed_instances_lacks(),
            )
        );

        let proxied = TaskDefinitionRecord {
            proxy_configuration: Some(ProxyConfiguration {
                r#type: crate::ops::types::PROXY_CONFIGURATION_TYPE_VALUES
                    .first()
                    .map(|proxy| (*proxy).to_string()),
                container_name: "envoy".to_string(),
                properties: None,
            }),
            ..revision(vec![plain.clone()], Vec::new())
        };
        assert!(
            proxied.needs_capacity_managed_instances_lacks() && !proxied.needs_capacity_external_lacks(),
            "case \"an App Mesh proxy\": expected the managed instances alone to be ruled out, \
             got {:?}",
            (
                proxied.needs_capacity_external_lacks(),
                proxied.needs_capacity_managed_instances_lacks(),
            )
        );

        for isolation in crate::ops::types::ISOLATION_MODE_VALUES {
            let isolated = TaskDefinitionRecord {
                trusted_execution_configuration: Some(TrustedExecutionConfiguration {
                    isolation_mode: (*isolation).to_string(),
                    attestation_policy: None,
                }),
                ..revision(vec![plain.clone()], Vec::new())
            };
            assert!(
                isolated.needs_trusted_execution(),
                "case {isolation:?}: expected the revision to ask for trusted execution, got false"
            );
        }
    }

    /// RULE: a registration is refused for asking for trusted execution while REQUIRING a launch
    /// type whose capacity serves none of it, whichever isolation mode it names, and accepted when
    /// it requires only the capacity that serves it or requires nothing at all.
    #[test]
    fn trusted_execution_is_refused_on_every_launch_type_but_managed_instances() {
        // The launch types come from `Compatibility`
        // (`smithy_query(query="shape", shape="com.amazonaws.ecs#Compatibility")`) and the
        // isolation modes from `IsolationMode` (`crate::ops::types::ISOLATION_MODE_VALUES`), so
        // every published value of both is a row — including `ISOLATED_SANDBOX` and
        // `CONFIDENTIAL_SANDBOX`, which no recording of this rule names.
        // (case, what the registration requires, the word the refusal names, or None when accepted)
        let rows: &[(&str, Vec<&str>, Option<&str>)] = &[
            ("requires nothing at all", Vec::new(), None),
            (
                "requires the capacity Amazon ECS provisions and operates",
                vec![LAUNCH_TYPE_MANAGED_INSTANCES],
                None,
            ),
            ("requires Fargate", vec![LAUNCH_TYPE_FARGATE], Some("Fargate")),
            (
                "requires the caller's own Amazon EC2 capacity",
                vec![DEFAULT_LAUNCH_TYPE],
                Some("EC2"),
            ),
            (
                "requires the machines of the caller's own premises",
                vec![LAUNCH_TYPE_EXTERNAL],
                Some("External"),
            ),
            (
                "requires that capacity beside the one that serves it",
                vec![LAUNCH_TYPE_MANAGED_INSTANCES, LAUNCH_TYPE_FARGATE],
                Some("Fargate"),
            ),
            (
                "requires two launch types that serve none of it",
                vec![LAUNCH_TYPE_EXTERNAL, DEFAULT_LAUNCH_TYPE],
                Some("External"),
            ),
        ];
        for (case, required, word) in rows {
            let required: Vec<String> = required.iter().map(|value| (*value).to_string()).collect();
            for mode in crate::ops::types::ISOLATION_MODE_VALUES {
                let configuration = TrustedExecutionConfiguration {
                    isolation_mode: (*mode).to_string(),
                    attestation_policy: None,
                };
                let expected = word.map(|word| {
                    launch_type_unsupported_member_message(word, TRUSTED_EXECUTION_MEMBER)
                });
                let actual = trusted_execution_violation(&required, Some(&configuration));
                assert_eq!(
                    actual, expected,
                    "case {case:?} with isolation {mode:?}: expected {expected:?}, got {actual:?}"
                );
            }
            // And a registration asking for no isolation at all is accepted whatever it requires.
            let actual = trusted_execution_violation(&required, None);
            assert_eq!(
                actual, None,
                "case {case:?} with no isolation at all: expected no refusal, got {actual:?}"
            );
        }
    }

    /// RULE: a registration is refused for asking for task-level ephemeral storage while
    /// REQUIRING a launch type whose capacity presents none of it, whatever size it asks for,
    /// and accepted when every launch type it requires serves it.
    ///
    /// The rows differ along what the rule generalises over: WHICH launch types the
    /// registration requires — every published value of `Compatibility`, alone and paired —
    /// and, beside them, the size the member asks for and a registration that asks for none.
    #[test]
    fn ephemeral_storage_is_refused_on_the_launch_types_that_present_none() {
        // (case, what the registration requires, the word the refusal names, or None when
        // accepted)
        let rows: &[(&str, &[&str], Option<&str>)] = &[
            ("requires nothing at all", &[], None),
            ("requires Fargate", &[LAUNCH_TYPE_FARGATE], None),
            (
                "requires the capacity Amazon ECS provisions and operates",
                &[LAUNCH_TYPE_MANAGED_INSTANCES],
                None,
            ),
            (
                "requires the caller's own Amazon EC2 capacity",
                &[DEFAULT_LAUNCH_TYPE],
                Some("EC2"),
            ),
            (
                "requires the machines of the caller's own premises",
                &[LAUNCH_TYPE_EXTERNAL],
                Some("External"),
            ),
            (
                "requires the caller's own capacity beside the one that presents it",
                &[LAUNCH_TYPE_FARGATE, DEFAULT_LAUNCH_TYPE],
                Some("EC2"),
            ),
            (
                "requires two launch types that present none of it",
                &[LAUNCH_TYPE_EXTERNAL, DEFAULT_LAUNCH_TYPE],
                Some("External"),
            ),
        ];
        // The published bounds of the size the member admits, and one amount between them: the
        // size is not what the rule turns on.
        let (min, max) = EPHEMERAL_STORAGE_SIZE_RANGE_GIB;
        for (case, required, word) in rows {
            let required: Vec<String> = required.iter().map(|value| (*value).to_string()).collect();
            for size in [min, (min + max) / 2, max] {
                let storage = EphemeralStorage { size_in_gi_b: size };
                let expected = word.map(|word| {
                    launch_type_unsupported_feature_message(word, EPHEMERAL_STORAGE_FEATURE)
                });
                let actual = ephemeral_storage_launch_type_violation(&required, Some(&storage));
                assert_eq!(
                    actual, expected,
                    "case {case:?} with {size} GiB: expected {expected:?}, got {actual:?}"
                );
            }
            // And a registration asking for no storage at all is accepted whatever it requires.
            let actual = ephemeral_storage_launch_type_violation(&required, None);
            assert_eq!(
                actual, None,
                "case {case:?} with no ephemeral storage: expected no refusal, got {actual:?}"
            );
        }
    }
}
