// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 INSTANCES a managed compute environment PROVISIONS, launched where Amazon
//! EC2 holds them so the container agent on each of them registers it into the environment's
//! Amazon ECS cluster.
//!
//! # The rule
//!
//! The capacity of a MANAGED compute environment whose compute type is Amazon EC2 is INSTANCES
//! of this account: `ComputeResource$minvCpus` is "the minimum number of vCPUs that a compute
//! environment should maintain", `ComputeResource$desiredvCpus` is "the desired number of vCPUS
//! in the compute environment. Batch modifies this value between the minimum and maximum values
//! based on job queue demand" and `ComputeResource$maxvCpus` is "the maximum number of vCPUs
//! that a compute environment can support" — so the vCPUs an environment is holding at an
//! instant are machines it has LAUNCHED, and `DescribeComputeEnvironments` points a caller at
//! the environment's own cluster for them ("determine the `ecsClusterArn` that you launch your
//! Amazon ECS container instances into"). A machine launched into that cluster registers as a
//! container instance of it — "the EC2 launch type runs your tasks on Amazon EC2 instances
//! registered to your cluster" — so a client reading the cluster through
//! `ListContainerInstances`/`DescribeContainerInstances` finds the capacity behind a VALID
//! environment, and the memory and CPU those registrations report are the machines'.
//!
//! Nothing here invents an instance. The machines are Amazon EC2's resources, so they are
//! LAUNCHED there, through that service's own `RunInstances` over this emulator's in-process
//! callback — the same hop the cluster behind the environment is created over
//! ([`super::ecs_cluster`]) — and what this store keeps is the instance ids that service
//! answered with. The registration itself is made by nothing of this service's: the agent runs
//! ON the machine and reads the cluster out of its own configuration, which is why what the
//! launch carries is the documented agent configuration ("echo ECS_CLUSTER=<cluster> >>
//! /etc/ecs/ecs.config") appended to the user data the environment's launch template already
//! carried, and why the capacity appears in Amazon ECS once the machine is up rather than when
//! this service asks for it.
//!
//! # What is launched
//!
//! WHICH type: `ComputeResource$instanceTypes` — "the instances types that can be launched. You
//! can specify instance families to launch any instance type within those families (for example,
//! `c5` or `p3`), or you can specify specific sizes within a family (such as `c5.8xlarge`)",
//! with `default_x86_64` choosing "x86 based instance types (from the `m6i`, `c6i`, `r6i`, and
//! `c7i` instance families) that matches the resource demands of the job queue",
//! `default_arm64` the ARM families beside them, and `optimal` "semantically equivalent to
//! `default_x86_64`". So an entry naming a size is launched as that size, an entry naming a
//! family or a bundle is matched to the demand ([`matched_instance_type`]), and the catalog
//! those sizes are read from is Amazon EC2's own.
//!
//! HOW MANY: as many as the vCPUs the environment is holding need, which is one for a target
//! the chosen type covers on its own. The count is bounded by
//! [`MAX_INSTANCES_PER_COMPUTE_ENVIRONMENT`], this emulator's own bound on the machines one
//! environment may hold.
//!
//! WHICH image: `ComputeResource$imageId` is "the Amazon Machine Image (AMI) ID used for
//! instances launched in the compute environment. This parameter is overridden by the
//! `imageIdOverride` member of the `Ec2Configuration` structure", and an environment naming
//! neither runs what Amazon ECS vends for the purpose — "Amazon ECS vends both x86 and ARM
//! versions of the Amazon ECS-optimized Amazon Linux 2023 AMI" — named through the public
//! Systems Manager parameter that resolves to its current build, so the launch names no AMI id
//! this service made up.
//!
//! WHERE: the environment's own `subnets`, `securityGroupIds`, `ec2KeyPair`, `instanceRole` and
//! `tags`, plus the `launchTemplate` it names, which Amazon EC2 overlays onto the launch
//! itself. The groups are the one parameter the two SOURCES share — "one or more security groups
//! must be specified, either in `securityGroupIds` or using a launch template referenced in
//! `launchTemplate`" (`ComputeResource$securityGroupIds`) — so the launch carries the UNION of
//! them ([`launched_security_group_ids`]), a machine coming up behind every group either source
//! names.
//!
//! # What the clock owes, and what a call does
//!
//! The capacity is reconciled wherever the environment's own records change — a creation, a
//! scale-out or scale-in the clock materialised, a removal — so the machines one environment
//! holds follow the vCPUs it is holding and never a figure a read invented
//! ([`ComAmazonawsBatchAwsbatchv20160810State::reconcile_managed_instances`]). The work is
//! QUEUED under this store's lock and drained by the caller once that lock is released
//! ([`settle_managed_instances`]), the shape every cross-service delivery in this crate
//! follows. The queue is a ring bounded by [`MAX_PENDING_INSTANCE_CALLS`], and a launch Amazon
//! EC2 refuses is attempted again at most [`MAX_REFUSED_LAUNCHES`] times, so an environment
//! whose launch can never succeed stops asking.

use super::*;

/// The `instanceTypes` entry that asks AWS Batch to choose an x86 type, and its documented
/// synonym: "`optimal` Semantically equivalent to `default_x86_64`"
/// (`ComputeResource$instanceTypes`).
const BUNDLE_X86_64: &str = "default_x86_64";
const BUNDLE_OPTIMAL: &str = "optimal";

/// The entry that asks for an ARM type instead.
const BUNDLE_ARM64: &str = "default_arm64";

/// The families the x86 bundle chooses from: "`default_x86_64` to choose x86 based instance
/// types (from the `m6i`, `c6i`, `r6i`, and `c7i` instance families) that matches the resource
/// demands of the job queue" (`ComputeResource$instanceTypes`).
const X86_64_BUNDLE_FAMILIES: [&str; 4] = ["m6i", "c6i", "r6i", "c7i"];

/// And the ones the ARM bundle chooses from: "`default_arm64` to choose ARM based instance
/// types (from the `m6g`, `c6g`, `r6g`, and `c7g` instance families)" (the same member).
const ARM64_BUNDLE_FAMILIES: [&str; 4] = ["m6g", "c6g", "r6g", "c7g"];

/// The public Systems Manager parameters the current build of the Amazon ECS-optimized Amazon
/// Linux 2023 AMI is published under, per processor architecture: "Amazon ECS vends both x86
/// and ARM versions of the Amazon ECS-optimized Amazon Linux 2023 AMI"
/// (`ComputeResource$imageId`), and "the Systems Manager parameter will resolve to an AMI ID on
/// launch" (`RunInstancesRequest$ImageId`) — so the launch names the parameter and Amazon EC2
/// resolves it, rather than this service naming an AMI id of its own.
const ECS_OPTIMIZED_IMAGE_X86_64: &str =
    "resolve:ssm:/aws/service/ecs/optimized-ami/amazon-linux-2023/recommended/image_id";
const ECS_OPTIMIZED_IMAGE_ARM64: &str =
    "resolve:ssm:/aws/service/ecs/optimized-ami/amazon-linux-2023/arm64/recommended/image_id";

/// The `ArchitectureValues` value of an ARM instance type, as Amazon EC2's catalog reports a
/// type's `architecture`.
const ARCHITECTURE_ARM64: &str = "arm64";

/// How many machines ONE compute environment may hold.
///
/// This emulator's OWN bound, not a limit AWS publishes: `maxvCpus` can name a capacity of
/// thousands of vCPUs, and each machine behind it is a record in another service's store, so
/// the count one environment launches is capped here. An environment asking for more capacity
/// than this many of the largest type it may launch holds what these machines offer.
pub const MAX_INSTANCES_PER_COMPUTE_ENVIRONMENT: i32 = 8;

/// How many instance calls this store holds undelivered.
///
/// This store's OWN bound, the twin of [`MAX_PENDING_ECS_CLUSTERS`]: an environment queues a
/// launch when its capacity grows and a termination when it shrinks, the environments are
/// capped ([`limits::MAX_COMPUTE_ENVIRONMENTS`]), and the queue is a ring, so the oldest
/// undelivered call is dropped before a new one is queued rather than letting the queue grow.
const MAX_PENDING_INSTANCE_CALLS: usize = 4 * limits::MAX_COMPUTE_ENVIRONMENTS;

/// How many of them ONE drain delivers, under [`MAX_PUBLISHED_PER_DRAIN`]'s rule: what a drain
/// leaves behind keeps the clock pump awake, so nothing is dropped — it is delivered a tick
/// later.
const MAX_INSTANCE_CALLS_PER_DRAIN: usize = 25;

/// How many launches Amazon EC2 may refuse an environment before this service stops asking.
///
/// This emulator's own bound. A launch is refused for a reason a later attempt would meet again
/// — a subnet, a security group or an instance profile the account does not hold — so an
/// environment whose launch cannot succeed would otherwise ask once per reconciliation for as
/// long as it exists. A handful of attempts, so a refusal from one busy moment costs the
/// environment nothing.
const MAX_REFUSED_LAUNCHES: u32 = 3;

/// The configuration line a launch carries to put the machine's agent into the environment's
/// cluster: the documented way to join one ("echo ECS_CLUSTER=<cluster> >>
/// /etc/ecs/ecs.config", Amazon ECS Developer Guide), which is what the agent reads its cluster
/// out of when the machine comes up.
fn agent_cluster_configuration(cluster_name: &str) -> String {
    format!("echo ECS_CLUSTER={cluster_name} >> /etc/ecs/ecs.config\n")
}

/// The shell the user data of a launch that carries a program opens with, for a launch whose
/// launch template carried no program of its own.
const USER_DATA_SHEBANG: &str = "#!/bin/bash\n";

/// The device index of an instance's PRIMARY network interface, which is where a launch template
/// version that declares its interfaces declares the groups of the instance itself — read from
/// the service that owns interfaces rather than written down here.
const PRIMARY_INTERFACE_DEVICE_INDEX: i32 =
    ::service_com_amazonaws_ec2_amazonec2::state::PRIMARY_NETWORK_INTERFACE_DEVICE_INDEX;

/// ONE Amazon EC2 instance this service launched for a compute environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedInstance {
    /// The instance as Amazon EC2 keys one, which is the id that service answered the launch
    /// with — and what the container instance of the cluster reports as its `ec2InstanceId`.
    pub ec2_instance_id: String,
    /// The vCPUs the machine runs with, as the catalog publishes them for its type: what this
    /// machine contributes to the capacity the environment is holding.
    pub vcpus: i32,
    /// The memory the machine runs with, in MiB, as the same catalog publishes it — the memory
    /// of the HOST a container of this environment's jobs runs on
    /// ([`ComAmazonawsBatchAwsbatchv20160810State::placement_machine_memory_mib`]).
    pub memory_mib: i64,
}

/// Which launch template version a launch reads, as the environment's `launchTemplate` names
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchTemplateReference {
    pub launch_template_id: Option<String>,
    pub launch_template_name: Option<String>,
    pub version: Option<String>,
}

/// What ONE launch asks Amazon EC2 for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceLaunch {
    /// The type each machine is launched as, and the vCPUs and memory one of them runs with.
    pub instance_type: String,
    pub vcpus_per_instance: i32,
    pub memory_mib_per_instance: i64,
    /// How many machines this launch asks for.
    pub count: i32,
    /// The image they boot ([`ECS_OPTIMIZED_IMAGE_X86_64`]).
    pub image_id: String,
    /// The subnet of the environment they are placed in.
    pub subnet_id: Option<String>,
    /// The groups they come up behind, the key pair they admit and the instance profile they
    /// run as, as the environment's compute resources state them. The groups are the
    /// environment's OWN: the ones its launch template declares are read at launch and combined
    /// with these ([`launched_security_group_ids`]).
    pub security_group_ids: Vec<String>,
    pub key_name: Option<String>,
    pub instance_profile: Option<String>,
    /// The launch template the environment names, which Amazon EC2 overlays onto the launch.
    pub launch_template: Option<LaunchTemplateReference>,
    /// The cluster the agent on each machine is configured with
    /// ([`agent_cluster_configuration`]).
    pub cluster_name: String,
    /// "Key-value pair tags to be applied to EC2 resources that are launched in the compute
    /// environment" (`ComputeResource$tags`), in key order.
    pub tags: Vec<(String, String)>,
}

/// WHERE one machine of an environment is placed, and what it runs as: the subnet, the
/// security groups and the instance profile a launch carries, read from whichever
/// configuration OWNS the environment's capacity ([`launch_placement`]).
struct LaunchPlacement {
    subnet_id: Option<String>,
    security_group_ids: Vec<String>,
    instance_profile: Option<String>,
}

/// What ONE compute environment still owes Amazon EC2 for its capacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstanceCall {
    /// Launch the machines this environment's capacity needs. Boxed, because what a launch
    /// states is far larger than a list of machines to give back.
    Launch(Box<InstanceLaunch>),
    /// Give these machines back: the environment has scaled in, or is gone.
    Terminate(Vec<String>),
}

/// ONE call this store owes Amazon EC2 for a compute environment's capacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingInstanceCall {
    /// What is owed.
    pub call: InstanceCall,
    /// The environment the machines belong to, which is where the launched ids are recorded.
    pub compute_environment_name: String,
    /// The Region whose Amazon EC2 holds them — the Region the environment was created in.
    pub region: String,
}

/// The instance type an environment offering `stated` types launches for a capacity of
/// `vcpus`, with the vCPUs and the memory one machine of that type runs with.
///
/// An entry naming a SIZE (`c5.8xlarge`) is that type; an entry naming a FAMILY (`c5`) or one of
/// the bundles ([`BUNDLE_X86_64`], [`BUNDLE_ARM64`], [`BUNDLE_OPTIMAL`]) offers every size of
/// the families it names, and the size chosen from the offered ones is the SMALLEST that covers
/// the capacity on its own — "that matches the resource demands of the job queue" — falling back
/// to the largest offered size when none covers it, which is then launched as many times as the
/// capacity needs. Bare-metal sizes are not offered for a family or a bundle: a whole machine of
/// the family is not a size Batch picks for a demand, though an environment naming one
/// explicitly is launched as it.
///
/// `None` when nothing the environment states names a type Amazon EC2's catalog publishes, in
/// which case nothing is launched rather than a type being invented.
fn matched_instance_type(stated: &[String], vcpus: i32) -> Option<(String, i32, i64)> {
    let mut best: Option<(String, i32, i64)> = None;
    for candidate in candidate_instance_types(stated) {
        let Some(record) = ::service_com_amazonaws_ec2_amazonec2::state::instance_type_record(
            &candidate,
        ) else {
            continue;
        };
        let offered = record.default_vcpus.max(1);
        best = Some(match best {
            None => (candidate, offered, record.memory_mib),
            Some((held, held_vcpus, held_memory)) => {
                if better_fit(offered, held_vcpus, vcpus) {
                    (candidate, offered, record.memory_mib)
                } else {
                    (held, held_vcpus, held_memory)
                }
            }
        });
    }
    best
}

/// Whether a type offering `offered` vCPUs is a better fit for a capacity of `vcpus` than one
/// offering `held`: the smallest size that covers the capacity on its own, and otherwise the
/// largest size there is.
///
/// Two sizes that fit equally well keep the one read FIRST, which is the first entry the
/// environment stated and, inside a bundle, the first family the bundle names — the
/// general-purpose one, which is "a balance of cost-effectiveness and performance"
/// (`ComputeResource$instanceTypes`) rather than either extreme.
fn better_fit(offered: i32, held: i32, vcpus: i32) -> bool {
    match (offered >= vcpus, held >= vcpus) {
        (true, true) => offered < held,
        (true, false) => true,
        (false, true) => false,
        (false, false) => offered > held,
    }
}

/// How many `instanceTypes` entries one environment's capacity is matched over, and how many
/// candidate types those entries may offer between them.
///
/// This emulator's OWN bounds, not limits AWS publishes: `ComputeResource$instanceTypes` is a
/// caller-filled list and each entry naming a FAMILY offers every size of it, so the work a
/// match costs is the caller's list times the catalog. A handful of entries covers every
/// published form of the member (a bundle, a family, a size), and the candidate ceiling is far
/// above the sizes of the four families a bundle names, so neither bound is reached by a
/// request that states what the member is for.
const MAX_MATCHED_INSTANCE_TYPE_ENTRIES: usize = 16;
const MAX_INSTANCE_TYPE_CANDIDATES: usize = 256;

/// The types the `instanceTypes` entries `stated` offer, in the order they are read, bounded by
/// [`MAX_MATCHED_INSTANCE_TYPE_ENTRIES`] and [`MAX_INSTANCE_TYPE_CANDIDATES`].
pub(super) fn candidate_instance_types(stated: &[String]) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    for entry in stated.iter().take(MAX_MATCHED_INSTANCE_TYPE_ENTRIES) {
        if candidates.len() >= MAX_INSTANCE_TYPE_CANDIDATES {
            break;
        }
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let families: &[&str] = if entry.eq_ignore_ascii_case(BUNDLE_X86_64)
            || entry.eq_ignore_ascii_case(BUNDLE_OPTIMAL)
        {
            &X86_64_BUNDLE_FAMILIES
        } else if entry.eq_ignore_ascii_case(BUNDLE_ARM64) {
            &ARM64_BUNDLE_FAMILIES
        } else if entry.contains('.') {
            // A size of a family: the type itself, exactly as the environment stated it.
            candidates.push(entry.to_string());
            continue;
        } else {
            candidates.extend(sizes_of_family(entry));
            continue;
        };
        for family in families {
            candidates.extend(sizes_of_family(family));
        }
    }
    candidates.truncate(MAX_INSTANCE_TYPE_CANDIDATES);
    candidates
}

/// Every size of the family `family` Amazon EC2 offers, bare metal aside (see
/// [`matched_instance_type`]), read out of that service's own catalog so a size this emulator
/// does not publish is never launched.
fn sizes_of_family(family: &str) -> Vec<String> {
    ::service_com_amazonaws_ec2_amazonec2::state::offered_instance_types()
        .iter()
        .filter(|offered| {
            offered
                .split_once('.')
                .is_some_and(|(named, _)| named.eq_ignore_ascii_case(family))
        })
        .filter(|offered| {
            ::service_com_amazonaws_ec2_amazonec2::state::instance_type_record(offered)
                .is_some_and(|record| !record.bare_metal)
        })
        .map(|offered| (*offered).to_string())
        .collect()
}

impl ComputeEnvironment {
    /// Whether this environment's capacity is machines this service LAUNCHES into an Amazon ECS
    /// cluster: a managed environment of an Amazon EC2 compute type
    /// ([`Self::provisions_instances`]) that Batch orchestrates with Amazon ECS and already
    /// holds a cluster for, that is not on its way out, and whose capacity has a NETWORK to be
    /// launched into ([`Self::states_a_launch_network`]).
    fn launches_instances(&self) -> bool {
        self.provisions_instances()
            && self.orchestrated_with_ecs()
            && self.ecs_cluster_name.is_some()
            && self.status != STATUS_DELETING
            && self.states_a_launch_network()
    }

    /// Whether the configuration that owns this environment's capacity names a subnet its
    /// machines are launched into.
    ///
    /// Where AWS Batch manages the machines itself the member is required of the create, so an
    /// environment that reached the store states them. The capacity the Amazon ECS Managed
    /// Instances provider owns is named by the provider instead ([`launch_placement`]), and an
    /// environment holding no provider at all — one created with nothing but its compute type
    /// and `maxvCpus` — names nowhere for a machine to come up, so none is launched for it.
    fn states_a_launch_network(&self) -> bool {
        let Some(resources) = self.compute_resources.as_ref() else {
            return false;
        };
        if resources.r#type != CR_TYPE_ECS_MANAGED_INSTANCES {
            return true;
        }
        resources
            .managed_instances_provider
            .as_ref()
            .is_some_and(|provider| {
                provider
                    .instance_launch_template
                    .network_configuration
                    .subnets
                    .iter()
                    .any(|subnet| !subnet.trim().is_empty())
            })
    }

    /// The vCPUs this environment is holding capacity for right now: what it has scaled out to
    /// (`desiredvCpus`), never below the minimum it maintains (`minvCpus`) and never above the
    /// maximum it can support (`maxvCpus`).
    ///
    /// Zero for an environment that provisions no machines at all and for a `DISABLED` one —
    /// "Batch doesn't scale out" an environment whose state is `DISABLED`
    /// (`ComputeEnvironmentDetail$state`) — so such an environment holds no machines.
    fn held_vcpus(&self) -> i32 {
        if !self.launches_instances() || self.state != STATE_ENABLED {
            return 0;
        }
        let Some(resources) = self.compute_resources.as_ref() else {
            return 0;
        };
        let maintained = resources.minv_cpus.unwrap_or_default().max(0);
        let desired = resources.desiredv_cpus.unwrap_or_default().max(0);
        let ceiling = resources.maxv_cpus.max(maintained);
        desired.max(maintained).min(ceiling.max(0))
    }

    /// The memory ONE machine of this environment has, in MiB — or `None` for an environment
    /// holding no machine, where nothing is known about a host.
    ///
    /// The figure is read off a machine this environment HOLDS
    /// ([`ManagedInstance::memory_mib`]), which is the same figure the container instances of its
    /// cluster register their resources from; every machine of one environment is launched as one
    /// type, so the first of them answers for all. An environment Amazon EC2 has launched nothing
    /// for publishes nothing: no machine of its is there to have a memory.
    pub(super) fn machine_memory_mib(&self) -> Option<i64> {
        self.managed_instances
            .first()
            .map(|instance| instance.memory_mib)
            .filter(|memory| *memory > 0)
    }

    /// The vCPUs ONE machine this environment holds runs with, or `None` while it holds none —
    /// what the machines it already has cover of the capacity it is holding, read without the
    /// catalog ([`Self::instance_launch`] is what consults that).
    fn held_machine_vcpus(&self) -> Option<i32> {
        self.managed_instances
            .first()
            .map(|instance| instance.vcpus)
            .filter(|vcpus| *vcpus > 0)
    }

    /// How many machines of `per_instance` vCPUs a capacity of `vcpus` needs, under the bound on
    /// the machines one environment may hold ([`MAX_INSTANCES_PER_COMPUTE_ENVIRONMENT`]).
    fn machines_for(vcpus: i32, per_instance: i32) -> i32 {
        let per_instance = per_instance.max(1);
        vcpus
            .saturating_add(per_instance.saturating_sub(1))
            .saturating_div(per_instance)
            .clamp(1, MAX_INSTANCES_PER_COMPUTE_ENVIRONMENT)
    }

    /// The launch that would give this environment a capacity of `vcpus`, or `None` when
    /// nothing it states names a type Amazon EC2 publishes.
    fn instance_launch(&self, vcpus: i32) -> Option<InstanceLaunch> {
        let resources = self.compute_resources.as_ref()?;
        let stated = match eligible_instance_types(resources) {
            EligibleInstanceTypes::Offered(stated) => stated,
            // The capacity is constrained to types that do not exist, so there is nothing to
            // launch it as.
            EligibleInstanceTypes::SatisfiedByNothing => return None,
        };
        let (instance_type, vcpus_per_instance, memory_mib_per_instance) =
            matched_instance_type(&stated, vcpus)?;
        let count = Self::machines_for(vcpus, vcpus_per_instance);
        let mut tags: Vec<(String, String)> = resources
            .tags
            .iter()
            .flatten()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        tags.sort();
        let placement = launch_placement(resources);
        Some(InstanceLaunch {
            image_id: launch_image_id(resources, &instance_type),
            instance_type,
            vcpus_per_instance,
            memory_mib_per_instance,
            count,
            // "The VPC subnets where the compute resources are launched"
            // (`ComputeResource$subnets`), and for capacity the Managed Instances provider owns
            // the subnets ITS launch template names: one machine is placed in one of them, the
            // first the environment states ([`launch_placement`]).
            subnet_id: placement.subnet_id,
            security_group_ids: placement.security_group_ids,
            key_name: resources
                .ec2_key_pair
                .clone()
                .filter(|pair| !pair.is_empty()),
            instance_profile: placement.instance_profile,
            launch_template: resources.launch_template.as_ref().map(|template| {
                LaunchTemplateReference {
                    launch_template_id: template
                        .launch_template_id
                        .clone()
                        .filter(|id| !id.is_empty()),
                    launch_template_name: template
                        .launch_template_name
                        .clone()
                        .filter(|name| !name.is_empty()),
                    version: template.version.clone().filter(|version| !version.is_empty()),
                }
            }),
            cluster_name: self.ecs_cluster_name.clone().unwrap_or_default(),
            tags,
        })
    }
}

/// WHERE the machines of an environment stating `resources` are placed, and WHAT they run as.
///
/// Two sources, one per kind of capacity. Where AWS Batch manages the machines itself they are
/// the compute resources' own members — `ComputeResource$subnets` ("the VPC subnets where the
/// compute resources are launched"), `securityGroupIds` and `instanceRole` ("the Amazon ECS
/// instance profile applied to Amazon EC2 instances in a compute environment"). Where the
/// Amazon ECS Managed Instances provider owns them they are ITS launch template's:
/// `ManagedInstancesNetworkConfiguration` is "the network configuration for the managed
/// instances … the VPC subnets and security groups where instances are launched" and
/// `InstanceLaunchTemplate$ec2InstanceProfileArn` is "the Amazon Resource Name (ARN) of the
/// Amazon EC2 instance profile for the managed instances"
/// (`smithy_query(query="shape", shape="InstanceLaunchTemplate,ManagedInstancesNetworkConfiguration")`),
/// which is why such an environment states no `subnets` of its own at all
/// ([`compute_resource_subnets_detail`]).
fn launch_placement(resources: &ComputeResource) -> LaunchPlacement {
    let stated = |value: &str| (!value.trim().is_empty()).then(|| value.to_string());
    if resources.r#type == CR_TYPE_ECS_MANAGED_INSTANCES {
        if let Some(provider) = resources.managed_instances_provider.as_ref() {
            let template = &provider.instance_launch_template;
            return LaunchPlacement {
                subnet_id: template
                    .network_configuration
                    .subnets
                    .iter()
                    .find(|subnet| !subnet.trim().is_empty())
                    .cloned(),
                security_group_ids: template
                    .network_configuration
                    .security_groups
                    .iter()
                    .filter(|group| !group.trim().is_empty())
                    .cloned()
                    .collect(),
                instance_profile: stated(&template.ec2_instance_profile_arn),
            };
        }
    }
    LaunchPlacement {
        subnet_id: resources
            .subnets
            .iter()
            .flatten()
            .find(|subnet| !subnet.trim().is_empty())
            .cloned(),
        security_group_ids: resources
            .security_group_ids
            .iter()
            .flatten()
            .filter(|group| !group.trim().is_empty())
            .cloned()
            .collect(),
        instance_profile: resources
            .instance_role
            .as_deref()
            .and_then(stated),
    }
}

/// How long ONE `allowedInstanceTypes` entry may be before this service stops reading it.
///
/// This emulator's OWN bound, the companion of [`MAX_MATCHED_INSTANCE_TYPE_ENTRIES`]: the entry
/// is a caller-filled pattern matched against every type Amazon EC2's catalog publishes, so what
/// one request may make a later reconciliation cost is bounded by the entry's LENGTH as well as
/// by how many entries it states. Far above the longest instance-type name any catalog publishes
/// (`dl2q.24xlarge` and its kind), so no entry naming a type, a family or a wildcard over one
/// reaches it.
const MAX_ALLOWED_INSTANCE_TYPE_PATTERN_BYTES: usize = 64;

/// What the instance types an environment stating `resources` may be launched as come to, as
/// [`matched_instance_type`] reads them.
enum EligibleInstanceTypes {
    /// The entries to match a demand over: what the environment or its provider offers.
    Offered(Vec<String>),
    /// The capacity is CONSTRAINED to types that do not exist: the provider stated
    /// `allowedInstanceTypes` and no published type satisfies any entry of it, so there is
    /// nothing the capacity may be launched as and nothing is launched.
    SatisfiedByNothing,
}

/// The instance types an environment stating `resources` may be launched as.
///
/// `ComputeResource$instanceTypes` is what an environment whose machines AWS Batch manages
/// offers. Where the Amazon ECS Managed Instances provider owns the capacity the member belongs
/// to the provider instead: `InstanceLaunchTemplate$instanceRequirements` is "the instance type
/// requirements for the capacity provider. Use this to constrain which Amazon EC2 instance types
/// Amazon ECS can launch. If not specified, all available instance types are eligible"
/// (`smithy_query(query="shape", shape="InstanceLaunchTemplate")`). So:
///
/// * a provider that states no requirements, or requirements naming no `allowedInstanceTypes`,
///   constrains nothing and offers the same unconstrained set AWS Batch itself chooses a size
///   from for a demand ([`BUNDLE_X86_64`], the bundle `optimal` is "semantically equivalent
///   to");
/// * a provider that states them offers the published types its entries name, with an entry
///   carrying a wild card expanded over Amazon EC2's own catalog ([`types_matching_pattern`]);
/// * and a provider whose entries name nothing the catalog publishes has constrained its
///   capacity to types that do not exist, which is NOT the unconstrained set: nothing satisfies
///   it, so nothing is launched ([`EligibleInstanceTypes::SatisfiedByNothing`]).
fn eligible_instance_types(resources: &ComputeResource) -> EligibleInstanceTypes {
    let stated: Vec<String> = resources
        .instance_types
        .iter()
        .flatten()
        .filter(|entry| !entry.trim().is_empty())
        .cloned()
        .collect();
    if !stated.is_empty() || resources.r#type != CR_TYPE_ECS_MANAGED_INSTANCES {
        return EligibleInstanceTypes::Offered(stated);
    }
    let constrained: Vec<&String> = resources
        .managed_instances_provider
        .as_ref()
        .and_then(|provider| {
            provider
                .instance_launch_template
                .instance_requirements
                .as_ref()
        })
        .and_then(|requirements| requirements.allowed_instance_types.as_ref())
        .into_iter()
        .flatten()
        .filter(|entry| !entry.trim().is_empty())
        .take(MAX_MATCHED_INSTANCE_TYPE_ENTRIES)
        .collect();
    if constrained.is_empty() {
        return EligibleInstanceTypes::Offered(vec![BUNDLE_X86_64.to_string()]);
    }
    let mut allowed: Vec<String> = Vec::new();
    for entry in constrained {
        let entry = entry.trim();
        // A pattern longer than any name the catalog publishes matches none of them, so it is
        // not read at all ([`MAX_ALLOWED_INSTANCE_TYPE_PATTERN_BYTES`]).
        if entry.len() > MAX_ALLOWED_INSTANCE_TYPE_PATTERN_BYTES {
            continue;
        }
        if allowed.len() >= MAX_INSTANCE_TYPE_CANDIDATES {
            break;
        }
        allowed.extend(types_matching_pattern(entry));
    }
    if allowed.is_empty() {
        return EligibleInstanceTypes::SatisfiedByNothing;
    }
    EligibleInstanceTypes::Offered(allowed)
}

/// The instance types Amazon EC2's own catalog publishes that `pattern` names: the type itself
/// where the entry names one, and every published type it matches where the entry carries a wild
/// card.
///
/// The catalog is read from the service that owns it, so what is answered are types that really
/// exist and are named as that catalog names them. The match is the tree's ONE wildcard walk
/// ([`::service_common::iam_authorization::wildcard_match`], case-sensitive as an instance type
/// is written), the same one the sibling `allowedInstanceTypes` member is matched through, so
/// `*` (any run of characters) and `?` (any one character) mean here what they mean there.
///
/// What one expansion costs is bounded by constants, not by the request: the catalog is the
/// modelled `InstanceType` enum, whose length this emulator fixes; one entry's pattern is at
/// most [`MAX_ALLOWED_INSTANCE_TYPE_PATTERN_BYTES`] long and the walk's cost is the product of
/// the two lengths; the types answered are capped at [`MAX_INSTANCE_TYPE_CANDIDATES`]; and the
/// entries expanded at all are capped at [`MAX_MATCHED_INSTANCE_TYPE_ENTRIES`]
/// ([`eligible_instance_types`]).
fn types_matching_pattern(pattern: &str) -> Vec<String> {
    if !pattern.contains(['*', '?']) {
        return vec![pattern.to_string()];
    }
    ::service_com_amazonaws_ec2_amazonec2::state::offered_instance_types()
        .iter()
        .filter(|offered| {
            ::service_common::iam_authorization::wildcard_match(pattern, offered, true)
        })
        .take(MAX_INSTANCE_TYPE_CANDIDATES)
        .map(|offered| (*offered).to_string())
        .collect()
}

/// The image the machines of an environment stating `resources` boot, for a machine of
/// `instance_type`: the `imageIdOverride` of its `ec2Configuration` where one is stated — that
/// member "overrides" `imageId` — else the environment's own `imageId`, else what Amazon ECS
/// vends for the architecture the type runs ([`ECS_OPTIMIZED_IMAGE_X86_64`]).
fn launch_image_id(resources: &ComputeResource, instance_type: &str) -> String {
    if let Some(overridden) = resources
        .ec2_configuration
        .iter()
        .flatten()
        .find_map(|configuration| {
            configuration
                .image_id_override
                .clone()
                .filter(|image| !image.is_empty())
        })
    {
        return overridden;
    }
    if let Some(image) = resources
        .image_id
        .clone()
        .filter(|image| !image.is_empty())
    {
        return image;
    }
    let arm = ::service_com_amazonaws_ec2_amazonec2::state::instance_type_record(instance_type)
        .is_some_and(|record| record.architecture == ARCHITECTURE_ARM64);
    if arm {
        ECS_OPTIMIZED_IMAGE_ARM64.to_string()
    } else {
        ECS_OPTIMIZED_IMAGE_X86_64.to_string()
    }
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// Bring the machines every compute environment holds into line with the vCPUs it is
    /// holding capacity for ([`ComputeEnvironment::held_vcpus`]), queueing whatever that owes
    /// Amazon EC2.
    ///
    /// Called where the environments' own records CHANGE — a creation, and the pass that
    /// materialises what the clock owes, which is where a scale-out and a scale-in are
    /// recorded — so what an environment holds follows the capacity it has scaled to. Nothing
    /// is queued for an environment that already holds the machines its capacity needs, so a
    /// second call at one instant queues nothing: two readers at one instant see one set of
    /// machines.
    ///
    /// Costs one walk of the compute environments ([`limits::MAX_COMPUTE_ENVIRONMENTS`]), plus
    /// one reading of Amazon EC2's instance-type catalog per environment whose capacity has
    /// changed.
    pub fn reconcile_managed_instances(&mut self) {
        let names: Vec<String> = self.compute_environments.keys().cloned().collect();
        for name in names {
            self.reconcile_one_environment(&name);
        }
    }

    /// The same for ONE environment: what it holds against what it is holding capacity for.
    ///
    /// The machines it ALREADY holds answer the question on their own — one environment's
    /// machines are all of one type, so the count its capacity needs follows from their own
    /// vCPUs ([`ComputeEnvironment::held_machine_vcpus`]) — and Amazon EC2's instance-type
    /// catalog is consulted only where a LAUNCH is owed, which is the reason a reconciliation
    /// that changes nothing costs no match at all.
    fn reconcile_one_environment(&mut self, name: &str) {
        let Some(environment) = self.compute_environments.get(name) else {
            return;
        };
        let region = arn_region(&environment.arn)
            .unwrap_or(DEFAULT_REGION)
            .to_string();
        let target = environment.held_vcpus();
        let held: Vec<String> = environment
            .managed_instances
            .iter()
            .map(|instance| instance.ec2_instance_id.clone())
            .collect();
        let holding = i32::try_from(held.len()).unwrap_or(i32::MAX);
        let requested = environment.managed_instances_requested.max(holding);
        let refused = environment.refused_instance_launches;
        if target <= 0 {
            // Nothing is holding capacity here any more, so the machines go back to Amazon EC2.
            if held.is_empty() && requested == 0 {
                return;
            }
            if !held.is_empty() {
                self.queue_instance_call(PendingInstanceCall {
                    call: InstanceCall::Terminate(held),
                    compute_environment_name: name.to_string(),
                    region,
                });
            }
            if let Some(environment) = self.compute_environments.get_mut(name) {
                environment.managed_instances.clear();
                environment.managed_instances_requested = 0;
            }
            return;
        }
        // What the machines it holds already cover, decided without the catalog: the steady
        // state, where a reconciliation has nothing to do.
        if let Some(per_instance) = environment.held_machine_vcpus() {
            let needed = ComputeEnvironment::machines_for(target, per_instance);
            if needed >= requested {
                if needed == requested || refused >= MAX_REFUSED_LAUNCHES {
                    return;
                }
            } else {
                let kept = usize::try_from(needed).unwrap_or_default();
                if kept < held.len() {
                    let extra: Vec<String> = held[kept..].to_vec();
                    self.queue_instance_call(PendingInstanceCall {
                        call: InstanceCall::Terminate(extra),
                        compute_environment_name: name.to_string(),
                        region,
                    });
                }
                if let Some(environment) = self.compute_environments.get_mut(name) {
                    environment.managed_instances.truncate(kept);
                    environment.managed_instances_requested = needed;
                }
                return;
            }
        } else if requested > 0 && refused >= MAX_REFUSED_LAUNCHES {
            // A launch is out, or every attempt at one has been refused: nothing more is asked
            // for, and nothing is matched for it either.
            return;
        }
        let Some(launch) = environment.instance_launch(target) else {
            return;
        };
        let needed = launch.count;
        if needed > requested {
            if refused >= MAX_REFUSED_LAUNCHES {
                return;
            }
            let asking = InstanceLaunch {
                count: needed - requested,
                ..launch
            };
            self.queue_instance_call(PendingInstanceCall {
                call: InstanceCall::Launch(Box::new(asking)),
                compute_environment_name: name.to_string(),
                region,
            });
            if let Some(environment) = self.compute_environments.get_mut(name) {
                environment.managed_instances_requested = needed;
            }
            return;
        }
        if holding > needed {
            let kept = usize::try_from(needed).unwrap_or_default();
            let extra: Vec<String> = held[kept..].to_vec();
            self.queue_instance_call(PendingInstanceCall {
                call: InstanceCall::Terminate(extra),
                compute_environment_name: name.to_string(),
                region,
            });
            if let Some(environment) = self.compute_environments.get_mut(name) {
                environment.managed_instances.truncate(kept);
                environment.managed_instances_requested = needed;
            }
        }
    }

    /// Queue the return of every machine an environment whose removal has just fallen due was
    /// holding: the environment is gone, so the capacity behind it is given back. Nothing is
    /// queued for an environment that held none.
    pub(super) fn queue_managed_instance_release(&mut self, environment: &ComputeEnvironment) {
        if environment.managed_instances.is_empty() {
            return;
        }
        let region = arn_region(&environment.arn)
            .unwrap_or(DEFAULT_REGION)
            .to_string();
        let released: Vec<String> = environment
            .managed_instances
            .iter()
            .map(|instance| instance.ec2_instance_id.clone())
            .collect();
        self.queue_instance_call(PendingInstanceCall {
            call: InstanceCall::Terminate(released),
            compute_environment_name: environment.name.clone(),
            region,
        });
    }

    /// Put one call on the ring, dropping the oldest undelivered one at the bound.
    fn queue_instance_call(&mut self, call: PendingInstanceCall) {
        while self.pending_instance_calls.len() >= MAX_PENDING_INSTANCE_CALLS {
            self.pending_instance_calls.pop_front();
        }
        self.pending_instance_calls.push_back(call);
    }

    /// Take at most [`MAX_INSTANCE_CALLS_PER_DRAIN`] of the calls not yet delivered, oldest
    /// first.
    ///
    /// Taking the records out under the lock is what stops two concurrent requests from making
    /// the same call twice.
    pub fn take_pending_instance_calls(&mut self) -> Vec<PendingInstanceCall> {
        let taking = MAX_INSTANCE_CALLS_PER_DRAIN.min(self.pending_instance_calls.len());
        self.pending_instance_calls.drain(..taking).collect()
    }

    /// Whether this store still owes Amazon EC2 a call, which is what keeps the clock pump
    /// awake until the capacity an environment is holding really exists.
    pub(super) fn has_pending_instance_calls(&self) -> bool {
        !self.pending_instance_calls.is_empty()
    }

    /// Record the machines Amazon EC2 answered a launch with against the environment they were
    /// launched for.
    ///
    /// Written only while that environment is still holding capacity for machines of this
    /// launch: an environment that has scaled back in while the launch was in flight holds the
    /// ids all the same, so the reconciliation that follows gives the extra ones back rather
    /// than leaving machines nothing accounts for.
    fn record_launched_instances(&mut self, name: &str, launched: Vec<ManagedInstance>) {
        if let Some(environment) = self.compute_environments.get_mut(name) {
            for instance in launched {
                if environment
                    .managed_instances
                    .iter()
                    .any(|held| held.ec2_instance_id == instance.ec2_instance_id)
                {
                    continue;
                }
                environment.managed_instances.push(instance);
            }
            environment.managed_instances_requested = environment
                .managed_instances_requested
                .max(i32::try_from(environment.managed_instances.len()).unwrap_or(i32::MAX));
            // A launch that was served says the environment's launch is one Amazon EC2 can
            // make, so the refusals it had counted no longer hold it back.
            environment.refused_instance_launches = 0;
        }
    }

    /// The memory of the MACHINE the container of the job `id` runs on, in MiB — or `None` when
    /// this service holds no machine for it.
    ///
    /// A container does not run on a machine of its own: it runs on the HOST its task was placed
    /// on, and what that host's kernel publishes about its memory is the machine's own figure
    /// rather than the limit the container runs under ("the memory hard limit (in MiB) present
    /// to the container", `ResourceRequirement$type` `MEMORY`, is a ceiling the runtime enforces
    /// on the container, not a smaller machine). So the figure is the one the catalog publishes
    /// for the machines of the environment the job is placed on
    /// ([`ComputeEnvironment::machine_memory_mib`]) — and `None` for an environment that
    /// provisions no machine at all, where nothing is known about a host and nothing is
    /// published for one.
    pub(super) fn placement_machine_memory_mib(&self, id: &str) -> Option<i64> {
        self.placement_environment(id)?.machine_memory_mib()
    }

    /// Record that Amazon EC2 launched NONE of the `count` machines a launch asked for: the
    /// environment is holding capacity for machines that do not exist, so what it asked for is
    /// given back and the refusal counted ([`MAX_REFUSED_LAUNCHES`]).
    fn record_refused_launch(&mut self, name: &str, count: i32) {
        if let Some(environment) = self.compute_environments.get_mut(name) {
            environment.managed_instances_requested = environment
                .managed_instances_requested
                .saturating_sub(count)
                .max(i32::try_from(environment.managed_instances.len()).unwrap_or(i32::MAX));
            environment.refused_instance_launches =
                environment.refused_instance_launches.saturating_add(1);
        }
    }
}

/// Make every instance call this store has queued and nothing has made yet.
///
/// Called by the publisher once this store's lock is released, so no guard is held across the
/// in-process request — and after the clusters are settled ([`settle_backing_clusters`]), so
/// the cluster a machine's agent is configured with is already held where Amazon ECS holds one.
/// BEST EFFORT, as every cross-service delivery in this tree is: an emulator with no Amazon EC2
/// mounted to ask, and a launch that service refuses, are reported in tracing and the
/// operation's own result stands — with no instance recorded, so nothing claims a machine that
/// is not there.
pub(super) async fn settle_managed_instances(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    state: &::engine::ServiceState<ComAmazonawsBatchAwsbatchv20160810State>,
) {
    // The guard is taken and dropped inside this statement: the records are moved out here so
    // no call is made twice, and no lock is held across an await.
    let calls = state.lock().take_pending_instance_calls();
    for pending in calls {
        let client = ec2_client(callback, &pending.region);
        match pending.call {
            InstanceCall::Launch(launch) => {
                let launched = run_instances(&client, &launch).await;
                let mut store = state.lock();
                if launched.is_empty() {
                    store.record_refused_launch(&pending.compute_environment_name, launch.count);
                } else {
                    store.record_launched_instances(
                        &pending.compute_environment_name,
                        launched,
                    );
                }
            }
            InstanceCall::Terminate(instance_ids) => {
                if let Err(error) = client
                    .terminate_instances()
                    .set_instance_ids(Some(instance_ids))
                    .send()
                    .await
                {
                    ::tracing::warn!(
                        environment = %pending.compute_environment_name,
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "the Amazon EC2 instances a Batch compute environment released could \
                         not be terminated"
                    );
                }
            }
        }
    }
}

/// Ask Amazon EC2 for the machines `launch` describes, and answer the ones it launched.
///
/// A launch that service refused — and a call that reached no Amazon EC2 at all — contributes
/// NO machines: this service reports the capacity Amazon EC2 really provisioned, so an
/// environment whose instances could not be launched holds none rather than records of machines
/// that do not exist.
async fn run_instances(
    client: &::aws_sdk_ec2::Client,
    launch: &InstanceLaunch,
) -> Vec<ManagedInstance> {
    // What the environment's launch template declares, read ONCE: the program its machines come
    // up with and the security groups it places them behind, both of which this launch carries
    // itself ([`agent_user_data`], [`launched_security_group_ids`]).
    let template = template_launch_parameters(client, launch).await;
    let user_data = agent_user_data(template.user_data, &launch.cluster_name);
    let security_group_ids =
        launched_security_group_ids(&launch.security_group_ids, &template.security_group_ids);
    let mut request = client
        .run_instances()
        .image_id(&launch.image_id)
        .instance_type(::aws_sdk_ec2::types::InstanceType::from(
            launch.instance_type.as_str(),
        ))
        .min_count(launch.count)
        .max_count(launch.count)
        .user_data(user_data);
    if let Some(subnet_id) = launch.subnet_id.as_deref() {
        request = request.subnet_id(subnet_id);
    }
    if !security_group_ids.is_empty() {
        request = request.set_security_group_ids(Some(security_group_ids));
    }
    if let Some(key_name) = launch.key_name.as_deref() {
        request = request.key_name(key_name);
    }
    if let Some(profile) = launch.instance_profile.as_deref() {
        // "The Amazon ECS instance profile applied to Amazon EC2 instances in a compute
        // environment" (`ComputeResource$instanceRole`), which the member's own doc says may be
        // named by its short name or its full ARN — the two forms
        // `IamInstanceProfileSpecification` carries, so the ARN form travels as the ARN and
        // anything else as the name.
        let mut specification = ::aws_sdk_ec2::types::IamInstanceProfileSpecification::builder();
        if profile.starts_with("arn:") {
            specification = specification.arn(profile);
        } else {
            specification = specification.name(profile);
        }
        request = request.iam_instance_profile(specification.build());
    }
    if let Some(template) = launch.launch_template.as_ref() {
        request = request.launch_template(
            ::aws_sdk_ec2::types::LaunchTemplateSpecification::builder()
                .set_launch_template_id(template.launch_template_id.clone())
                .set_launch_template_name(template.launch_template_name.clone())
                .set_version(template.version.clone())
                .build(),
        );
    }
    if !launch.tags.is_empty() {
        let mut specification = ::aws_sdk_ec2::types::TagSpecification::builder()
            .resource_type(::aws_sdk_ec2::types::ResourceType::Instance);
        for (key, value) in &launch.tags {
            specification = specification.tags(
                ::aws_sdk_ec2::types::Tag::builder()
                    .key(key)
                    .value(value)
                    .build(),
            );
        }
        request = request.tag_specifications(specification.build());
    }
    match request.send().await {
        Ok(answered) => answered
            .instances()
            .iter()
            .filter_map(|instance| instance.instance_id())
            .map(|instance_id| ManagedInstance {
                ec2_instance_id: instance_id.to_string(),
                vcpus: launch.vcpus_per_instance,
                memory_mib: launch.memory_mib_per_instance,
            })
            .collect(),
        Err(error) => {
            ::tracing::warn!(
                instance_type = %launch.instance_type,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "Amazon EC2 launched no instances for a Batch compute environment, so the \
                 cluster behind it reports no container instance"
            );
            Vec::new()
        }
    }
}

/// The user data `launch`'s machines come up with: the program the environment's launch
/// template already `carried`, with the agent's cluster configuration appended to it
/// ([`agent_cluster_configuration`]), base64 as a launch carries one ("user data must be
/// base64-encoded", `RunInstancesRequest$UserData`).
///
/// The template's own user data is read from the service that HOLDS the template, through its
/// own `DescribeLaunchTemplateVersions` ([`template_launch_parameters`]), so what a machine runs
/// is the document that template carries and not a copy of it this service keeps. It is carried
/// on the launch rather than left to the template because the launch states user data of its
/// own, which Amazon EC2 takes over the template's — so a template whose program configures the
/// agent (the reserved memory it withholds, the attributes it registers) keeps configuring it,
/// and the cluster line is appended after it, where the agent reads the configuration a line
/// appended last is in force in.
fn agent_user_data(carried: Option<String>, cluster_name: &str) -> String {
    use ::base64::Engine as _;

    ::base64::engine::general_purpose::STANDARD
        .encode(composed_user_data(carried, cluster_name))
}

/// The security groups a launch applies to its machines: the ones the environment's compute
/// resources state (`environment`) COMBINED with the ones its launch template declares
/// (`template`).
///
/// "The Amazon EC2 security groups that are associated with instances launched in the compute
/// environment. One or more security groups must be specified, either in `securityGroupIds` or
/// using a launch template referenced in `launchTemplate`"
/// (`ComputeResource$securityGroupIds`): the two members are two SOURCES of one instance's
/// groups, and a machine launched for the environment comes up behind every group either source
/// names — so the two lists are UNIONED rather than one replacing the other, which is what the
/// recorded behaviour of a managed environment whose template declares groups of its own shows.
/// The environment's own are carried first and a group both sources name is carried once: the
/// groups of an instance are one set.
///
/// The combined set travels on the LAUNCH because Amazon EC2 takes a launch's own
/// `SecurityGroupIds` OVER the template's ("any additional parameters that you specify for the
/// new instance overwrite the corresponding parameters included in the launch template",
/// `RunInstancesRequest$LaunchTemplate`) — so a launch naming the environment's groups alone
/// would leave the template's off the instance and off its primary network interface entirely.
fn launched_security_group_ids(environment: &[String], template: &[String]) -> Vec<String> {
    let mut combined: Vec<String> = Vec::new();
    let mut held: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
    for group_id in environment.iter().chain(template) {
        if group_id.is_empty() || !held.insert(group_id.as_str()) {
            continue;
        }
        combined.push(group_id.clone());
    }
    combined
}

/// The program a launch carries, for `carried` user data of the environment's launch template
/// and the cluster its machines join.
///
/// A template carrying a PROGRAM keeps it whole and the configuration line is appended after
/// it; a template carrying configuration lines and no program is run as the program it reads
/// as; a template carrying nothing leaves the configuration line as the whole program.
fn composed_user_data(carried: Option<String>, cluster_name: &str) -> String {
    let mut program = match carried {
        Some(carried) if carried.starts_with("#!") => carried,
        Some(carried) if !carried.trim().is_empty() => format!("{USER_DATA_SHEBANG}{carried}"),
        _ => USER_DATA_SHEBANG.to_string(),
    };
    if !program.ends_with('\n') {
        program.push('\n');
    }
    program.push_str(&agent_cluster_configuration(cluster_name));
    program
}

/// What the launch template version a launch reads declares, of the parameters the launch has to
/// carry ITSELF rather than leave to Amazon EC2's overlay of that template: the user data its
/// machines come up with and the security groups they are placed behind.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct TemplateLaunchParameters {
    /// The program the version's `UserData` carries, as the machine would see it, and `None` for
    /// a version carrying none.
    user_data: Option<String>,
    /// The security groups the version declares for the instance a launch from it creates, as
    /// ids ([`template_security_group_ids`]).
    security_group_ids: Vec<String>,
}

/// Read them off the launch template version `launch` names — EMPTY for a launch that names no
/// template at all, and for a template or version Amazon EC2 does not hold, where nothing is
/// known about what the template declares.
async fn template_launch_parameters(
    client: &::aws_sdk_ec2::Client,
    launch: &InstanceLaunch,
) -> TemplateLaunchParameters {
    let Some(data) = launch_template_version_data(client, launch).await else {
        return TemplateLaunchParameters::default();
    };
    TemplateLaunchParameters {
        user_data: template_user_data(&data),
        security_group_ids: template_security_group_ids(&data),
    }
}

/// The security groups one launch template version declares for the instance a launch from it
/// creates, as ids.
///
/// A version names them in ONE of two places, never both: its own `SecurityGroupIds`, or the
/// `Groups` of the network interfaces it declares — "if you specify a network interface, you must
/// specify any security groups as part of the network interface instead of using this parameter"
/// (`RequestLaunchTemplateData$SecurityGroupIds`). An instance's groups are the ones applied to
/// its PRIMARY interface, the entry at device index 0 — "the primary network interface has a
/// device index of 0" — which is the index an entry naming none takes. So a version declaring
/// interfaces is read THERE and one declaring none is read off its own member.
///
/// A version naming its groups by NAME (`SecurityGroups`, "[Default VPC] The names of the
/// security groups") names no id to carry, and Amazon EC2's own overlay of the template is what
/// applies those.
fn template_security_group_ids(
    data: &::aws_sdk_ec2::types::ResponseLaunchTemplateData,
) -> Vec<String> {
    let declared = data.network_interfaces();
    if !declared.is_empty() {
        return declared
            .iter()
            .find(|interface| {
                interface.device_index().unwrap_or(PRIMARY_INTERFACE_DEVICE_INDEX)
                    == PRIMARY_INTERFACE_DEVICE_INDEX
            })
            .map(|interface| named_group_ids(interface.groups()))
            .unwrap_or_default();
    }
    named_group_ids(data.security_group_ids())
}

/// The entries of a declared group list that name a group: a reference with no text names
/// nothing, so it is not carried as one.
fn named_group_ids(declared: &[String]) -> Vec<String> {
    declared
        .iter()
        .filter(|group_id| !group_id.is_empty())
        .cloned()
        .collect()
}

/// The user data one launch template version carries, as the machine would see it, or `None` for
/// a version carrying none at all.
fn template_user_data(
    data: &::aws_sdk_ec2::types::ResponseLaunchTemplateData,
) -> Option<String> {
    use ::base64::Engine as _;

    let raw = data.user_data().filter(|user_data| !user_data.is_empty())?;
    // The stored document is base64 as the launch carried it; one that is not base64 of valid
    // text is read as it stands, which is what a template created with plain text carries.
    let packed: String = raw.chars().filter(|value| !value.is_whitespace()).collect();
    match ::base64::engine::general_purpose::STANDARD.decode(packed.as_bytes()) {
        Ok(bytes) => Some(String::from_utf8(bytes).unwrap_or_else(|_| raw.to_string())),
        Err(_) => Some(raw.to_string()),
    }
}

/// The launch template version data this launch reads, as the service that HOLDS the template
/// answers it — `None` for a launch that names no template and for a template that service does
/// not hold.
async fn launch_template_version_data(
    client: &::aws_sdk_ec2::Client,
    launch: &InstanceLaunch,
) -> Option<::aws_sdk_ec2::types::ResponseLaunchTemplateData> {
    let template = launch.launch_template.as_ref()?;
    let mut request = client
        .describe_launch_template_versions()
        .set_launch_template_id(template.launch_template_id.clone())
        .set_launch_template_name(template.launch_template_name.clone());
    // "A value of `$Latest` uses the latest version of the launch template. A value of
    // `$Default` uses the default version" (`LaunchTemplateSpecification$Version`), and a
    // launch that names no version reads the template's default — the same resolution the
    // launch itself makes, so the document read here is the document that launch overlays.
    if let Some(version) = template.version.clone() {
        request = request.versions(version);
    }
    let described = match request.send().await {
        Ok(described) => described,
        Err(error) => {
            ::tracing::debug!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the launch template of a Batch compute environment could not be read, so its \
                 instances come up with the agent configuration alone"
            );
            return None;
        }
    };
    described
        .launch_template_versions()
        .first()
        .and_then(|version| version.launch_template_data())
        .cloned()
}

/// An Amazon EC2 client over the in-process callback into this same emulator, configured the
/// way every callback client in this crate is ([`ecs_client`]).
pub(super) fn ec2_client(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_ec2::Client {
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: what an Amazon ECS Managed Instances provider's `allowedInstanceTypes` leaves
    /// eligible — the published types its entries name, the unconstrained set where it states
    /// none, and NOTHING where its entries name nothing the catalog publishes.
    #[test]
    fn the_providers_allowed_types_decide_what_the_capacity_may_be_launched_as() {
        use crate::ops::types::{
            InstanceLaunchTemplate, InstanceRequirementsRequest, ManagedInstancesProvider,
            ManagedInstancesNetworkConfiguration,
        };
        /// The compute resources of a Managed Instances environment whose provider allows
        /// `allowed`, and `None` for one stating no `instanceRequirements` at all.
        fn resources(allowed: Option<&[&str]>) -> ComputeResource {
            let mut template = InstanceLaunchTemplate {
                ec2_instance_profile_arn: "arn:aws:iam::000000000000:instance-profile/p"
                    .to_string(),
                network_configuration: ManagedInstancesNetworkConfiguration {
                    subnets: vec!["subnet-0".to_string()],
                    security_groups: vec!["sg-0".to_string()],
                },
                ..InstanceLaunchTemplate::default()
            };
            if let Some(allowed) = allowed {
                template.instance_requirements = Some(InstanceRequirementsRequest {
                    allowed_instance_types: Some(
                        allowed.iter().map(|entry| (*entry).to_string()).collect(),
                    ),
                });
            }
            ComputeResource {
                r#type: CR_TYPE_ECS_MANAGED_INSTANCES.to_string(),
                maxv_cpus: 16,
                managed_instances_provider: Some(ManagedInstancesProvider {
                    infrastructure_role_arn: "arn:aws:iam::000000000000:role/r".to_string(),
                    instance_launch_template: template,
                    ..ManagedInstancesProvider::default()
                }),
                ..ComputeResource::default()
            }
        }

        /// One row: what the provider allows, and the types that leaves eligible — `None` for a
        /// constraint no published type satisfies.
        struct Row {
            case: &'static str,
            allowed: Option<&'static [&'static str]>,
            eligible: Option<&'static [&'static str]>,
        }

        // Rows differ along the FORM of the entries: none at all, a named size, a wild card over
        // a family, a wild card opening the name, the one-character wild card the sibling member
        // documents, and entries no published type satisfies.
        let rows: &[Row] = &[
            Row {
                case: "a provider stating no requirements",
                allowed: None,
                eligible: Some(&[BUNDLE_X86_64]),
            },
            Row {
                case: "a provider stating requirements with no entries",
                allowed: Some(&[]),
                eligible: Some(&[BUNDLE_X86_64]),
            },
            Row {
                case: "one named size",
                allowed: Some(&["c5.large"]),
                eligible: Some(&["c5.large"]),
            },
            Row {
                case: "two named sizes",
                allowed: Some(&["c5.large", "m5.xlarge"]),
                eligible: Some(&["c5.large", "m5.xlarge"]),
            },
            Row {
                case: "a wild card over one family's sizes",
                allowed: Some(&["c5.m*"]),
                eligible: Some(&["c5.metal"]),
            },
            Row {
                case: "a wild card that opens the name",
                allowed: Some(&["*6g.metal"]),
                eligible: Some(&["c6g.metal", "m6g.metal", "r6g.metal"]),
            },
            Row {
                // One character, so a family whose name is longer than one character past the
                // letter (`c5a`, `c6i`) is NOT eligible under it.
                case: "the one-character wild card",
                allowed: Some(&["c?.metal"]),
                eligible: Some(&["c5.metal"]),
            },
            Row {
                case: "an entry no published type satisfies",
                allowed: Some(&["zz9.*"]),
                eligible: None,
            },
        ];
        for Row {
            case,
            allowed,
            eligible: expected,
        } in rows
        {
            let eligible = eligible_instance_types(&resources(*allowed));
            match (&eligible, expected) {
                (EligibleInstanceTypes::Offered(offered), Some(expected)) => {
                    assert_eq!(
                        offered, expected,
                        "case {case}: expected {expected:?}, got {offered:?}"
                    );
                }
                (EligibleInstanceTypes::SatisfiedByNothing, None) => {}
                (EligibleInstanceTypes::Offered(offered), None) => panic!(
                    "case {case}: expected a constraint nothing satisfies, got {offered:?}"
                ),
                (EligibleInstanceTypes::SatisfiedByNothing, Some(expected)) => {
                    panic!("case {case}: expected {expected:?}, got nothing eligible")
                }
            }
        }

        // And one more, whose entry is longer than any name the catalog publishes, so it is not
        // read at all and nothing is left eligible ([`MAX_ALLOWED_INSTANCE_TYPE_PATTERN_BYTES`]).
        let overlong = "z".repeat(MAX_ALLOWED_INSTANCE_TYPE_PATTERN_BYTES + 1);
        let eligible = eligible_instance_types(&resources(Some(&[overlong.as_str()])));
        assert!(
            matches!(eligible, EligibleInstanceTypes::SatisfiedByNothing),
            "case an entry longer than any published name: expected a constraint nothing \
             satisfies"
        );
    }

    /// RULE: the type an environment launches is the one its `instanceTypes` offers that
    /// matches the capacity it is holding — a stated SIZE as it stands, and the smallest size
    /// of a stated FAMILY or bundle that covers the capacity on its own, falling back to the
    /// largest offered size — and the machines launched are as many as that type's vCPUs need
    /// to cover it.
    #[test]
    fn the_type_and_the_count_follow_the_capacity_the_environment_holds() {
        /// One row: what the environment states, the capacity it is holding, and the type and
        /// count that capacity is launched as.
        struct Row {
            case: &'static str,
            stated: &'static [&'static str],
            vcpus: i32,
            instance_type: &'static str,
            count: i32,
        }
        // The rows differ along what `instanceTypes` states (a size, a family, each documented
        // bundle, several entries, nothing this emulator publishes) and along the capacity,
        // including one far above what any single machine of the family offers.
        const ROWS: &[Row] = &[
            Row {
                case: "a size of a family is launched as that size",
                stated: &["c5.4xlarge"],
                vcpus: 2,
                instance_type: "c5.4xlarge",
                count: 1,
            },
            Row {
                case: "a size smaller than the capacity is launched as many times as it takes",
                stated: &["c5.large"],
                vcpus: 5,
                instance_type: "c5.large",
                count: 3,
            },
            Row {
                case: "a family offers the smallest size that covers the capacity",
                stated: &["m6i"],
                vcpus: 4,
                instance_type: "m6i.xlarge",
                count: 1,
            },
            Row {
                case: "the x86 bundle chooses from its own families",
                stated: &[BUNDLE_X86_64],
                vcpus: 2,
                instance_type: "m6i.large",
                count: 1,
            },
            Row {
                case: "optimal is the same bundle",
                stated: &[BUNDLE_OPTIMAL],
                vcpus: 2,
                instance_type: "m6i.large",
                count: 1,
            },
            Row {
                case: "the ARM bundle chooses an ARM family",
                stated: &[BUNDLE_ARM64],
                vcpus: 2,
                instance_type: "m6g.large",
                count: 1,
            },
            Row {
                case: "two stated sizes offer the one that covers the capacity",
                stated: &["c5.large", "c5.2xlarge"],
                vcpus: 7,
                instance_type: "c5.2xlarge",
                count: 1,
            },
            Row {
                case: "an entry naming no type this emulator publishes offers nothing",
                stated: &["no.suchtype"],
                vcpus: 2,
                instance_type: "",
                count: 0,
            },
        ];
        for row in ROWS {
            let stated: Vec<String> = row.stated.iter().map(|entry| entry.to_string()).collect();
            let matched = matched_instance_type(&stated, row.vcpus);
            let Some((instance_type, per_instance, _memory)) = matched else {
                assert!(
                    row.instance_type.is_empty(),
                    "case {:?}: expected the type {:?}, got nothing",
                    row.case,
                    row.instance_type
                );
                continue;
            };
            assert_eq!(
                instance_type, row.instance_type,
                "case {:?}: expected a capacity of {} vCPUs to be launched as {:?}, got {:?}",
                row.case, row.vcpus, row.instance_type, instance_type
            );
            let count = row
                .vcpus
                .saturating_add(per_instance - 1)
                .saturating_div(per_instance)
                .clamp(1, MAX_INSTANCES_PER_COMPUTE_ENVIRONMENT);
            assert_eq!(
                count, row.count,
                "case {:?}: expected {} machines of {instance_type} ({per_instance} vCPUs each) \
                 for a capacity of {} vCPUs, got {count}",
                row.case, row.count, row.vcpus
            );
        }
    }

    /// RULE: the user data a launch carries is the launch template's own program with the
    /// agent's cluster configuration appended after it, so a template that configures the agent
    /// keeps configuring it and the cluster line is the last word.
    #[test]
    fn the_cluster_configuration_is_appended_to_the_programs_the_template_carried() {
        /// One row: the user data the template carried, and what the composed program has to
        /// hold.
        struct Row {
            case: &'static str,
            carried: Option<&'static str>,
            opens_with: &'static str,
        }
        const ROWS: &[Row] = &[
            Row {
                case: "a template carrying no user data at all",
                carried: None,
                opens_with: USER_DATA_SHEBANG,
            },
            Row {
                case: "a template carrying a shell program",
                carried: Some("#!/bin/bash\necho ECS_RESERVED_MEMORY=256 >> /etc/ecs/ecs.config"),
                opens_with: "#!/bin/bash\n",
            },
            Row {
                case: "a template carrying configuration lines and no program",
                carried: Some("ECS_RESERVED_MEMORY=256\n"),
                opens_with: USER_DATA_SHEBANG,
            },
        ];
        for row in ROWS {
            let composed = composed_user_data(row.carried.map(str::to_string), "a-cluster");
            assert!(
                composed.starts_with(row.opens_with),
                "case {:?}: expected the program to open with {:?}, got {composed:?}",
                row.case,
                row.opens_with
            );
            assert!(
                composed.ends_with(&agent_cluster_configuration("a-cluster")),
                "case {:?}: expected the agent's cluster configuration last, got {composed:?}",
                row.case
            );
            if let Some(carried) = row.carried {
                assert!(
                    composed.contains(carried.trim()),
                    "case {:?}: expected the template's own program to be kept, got \
                     {composed:?}",
                    row.case
                );
            }
        }
    }

    /// RULE: the groups a launch applies are the UNION of the ones the environment's compute
    /// resources state and the ones its launch template declares — neither source replaces the
    /// other, a group both name is applied once, and a reference with no text names nothing.
    #[test]
    fn the_groups_of_a_launch_are_both_sources_combined() {
        /// One row: what each source names, and the groups the launch applies.
        struct Row {
            case: &'static str,
            environment: &'static [&'static str],
            template: &'static [&'static str],
            applied: &'static [&'static str],
        }
        // The rows differ along which sources name groups, how many each names, whether the two
        // overlap, and whether a named reference carries any text at all.
        const ROWS: &[Row] = &[
            Row {
                case: "only the environment names groups",
                environment: &["sg-environment"],
                template: &[],
                applied: &["sg-environment"],
            },
            Row {
                case: "only the launch template names groups",
                environment: &[],
                template: &["sg-template"],
                applied: &["sg-template"],
            },
            Row {
                case: "both name one group each",
                environment: &["sg-environment"],
                template: &["sg-template"],
                applied: &["sg-environment", "sg-template"],
            },
            Row {
                case: "both name several groups",
                environment: &["sg-env-a", "sg-env-b"],
                template: &["sg-tpl-a", "sg-tpl-b", "sg-tpl-c"],
                applied: &["sg-env-a", "sg-env-b", "sg-tpl-a", "sg-tpl-b", "sg-tpl-c"],
            },
            Row {
                case: "a group both sources name is applied once",
                environment: &["sg-shared", "sg-env"],
                template: &["sg-shared", "sg-tpl"],
                applied: &["sg-shared", "sg-env", "sg-tpl"],
            },
            Row {
                case: "a reference with no text names nothing",
                environment: &["", "sg-environment"],
                template: &["", "sg-template"],
                applied: &["sg-environment", "sg-template"],
            },
            Row {
                case: "neither source names a group",
                environment: &[],
                template: &[],
                applied: &[],
            },
        ];
        for row in ROWS {
            let environment: Vec<String> =
                row.environment.iter().map(|id| (*id).to_string()).collect();
            let template: Vec<String> = row.template.iter().map(|id| (*id).to_string()).collect();
            let applied = launched_security_group_ids(&environment, &template);
            assert_eq!(
                applied, row.applied,
                "case {:?}: expected the launch to apply {:?}, got {applied:?}",
                row.case, row.applied
            );
        }
    }

    /// RULE: the groups a launch template version declares are read where that version declares
    /// them — the `Groups` of its PRIMARY network interface when it declares interfaces, and its
    /// own `SecurityGroupIds` when it declares none — while a version naming its groups by name
    /// declares no id for a launch to carry.
    #[test]
    fn a_templates_groups_are_read_where_the_version_declares_them() {
        use ::aws_sdk_ec2::types::{
            LaunchTemplateInstanceNetworkInterfaceSpecification, ResponseLaunchTemplateData,
        };

        /// One interface a version declares: its device index and the groups on it.
        fn interface(
            device_index: Option<i32>,
            groups: &[&str],
        ) -> LaunchTemplateInstanceNetworkInterfaceSpecification {
            let mut built = LaunchTemplateInstanceNetworkInterfaceSpecification::builder()
                .set_device_index(device_index);
            for group_id in groups {
                built = built.groups(*group_id);
            }
            built.build()
        }

        /// One row: the version as the template service answers it, and the ids it declares.
        struct Row {
            case: &'static str,
            data: ResponseLaunchTemplateData,
            declared: Vec<String>,
        }
        let rows = vec![
            Row {
                case: "a version declaring its groups on its own member",
                data: ResponseLaunchTemplateData::builder()
                    .security_group_ids("sg-template-a")
                    .security_group_ids("sg-template-b")
                    .build(),
                declared: vec!["sg-template-a".to_string(), "sg-template-b".to_string()],
            },
            Row {
                case: "a version declaring nothing at all",
                data: ResponseLaunchTemplateData::builder().build(),
                declared: Vec::new(),
            },
            Row {
                case: "a version naming its groups by name alone",
                data: ResponseLaunchTemplateData::builder()
                    .security_groups("a-group-name")
                    .build(),
                declared: Vec::new(),
            },
            Row {
                case: "a version declaring its groups on its primary interface",
                data: ResponseLaunchTemplateData::builder()
                    .network_interfaces(interface(
                        Some(PRIMARY_INTERFACE_DEVICE_INDEX),
                        &["sg-primary"],
                    ))
                    .build(),
                declared: vec!["sg-primary".to_string()],
            },
            Row {
                case: "an interface that names no position is the primary one",
                data: ResponseLaunchTemplateData::builder()
                    .network_interfaces(interface(None, &["sg-unpositioned"]))
                    .build(),
                declared: vec!["sg-unpositioned".to_string()],
            },
            Row {
                case: "the groups of a secondary interface are not the instance's",
                data: ResponseLaunchTemplateData::builder()
                    .network_interfaces(interface(Some(1), &["sg-secondary"]))
                    .network_interfaces(interface(
                        Some(PRIMARY_INTERFACE_DEVICE_INDEX),
                        &["sg-primary"],
                    ))
                    .build(),
                declared: vec!["sg-primary".to_string()],
            },
            Row {
                case: "a version declaring only secondary interfaces declares no group",
                data: ResponseLaunchTemplateData::builder()
                    .network_interfaces(interface(Some(1), &["sg-secondary"]))
                    .build(),
                declared: Vec::new(),
            },
            Row {
                case: "an interface declares the groups over the version's own member",
                data: ResponseLaunchTemplateData::builder()
                    .security_group_ids("sg-member")
                    .network_interfaces(interface(
                        Some(PRIMARY_INTERFACE_DEVICE_INDEX),
                        &["sg-primary"],
                    ))
                    .build(),
                declared: vec!["sg-primary".to_string()],
            },
        ];
        for row in &rows {
            let declared = template_security_group_ids(&row.data);
            assert_eq!(
                declared, row.declared,
                "case {:?}: expected the version to declare {:?}, got {declared:?}",
                row.case, row.declared
            );
        }
    }
}
