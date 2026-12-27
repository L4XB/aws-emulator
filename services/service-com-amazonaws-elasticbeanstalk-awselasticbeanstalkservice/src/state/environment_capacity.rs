// SPDX-License-Identifier: CC0-1.0

//! The CAPACITY an environment runs on, in the services that own it.
//!
//! "Launches an environment for the specified application using the specified
//! configuration" (`CreateEnvironment`): the environment is not a pool of
//! instances Elastic Beanstalk keeps itself. It is an Amazon EC2 Auto Scaling
//! group that Elastic Beanstalk creates on the account's behalf, launching from
//! an Amazon EC2 launch template of its own — which is why
//! `DescribeEnvironmentResources` REPORTS those resources ("the
//! `AutoScalingGroups` used by this environment", "the Amazon EC2 launch
//! templates in use by this environment", "the Amazon EC2 instances used by this
//! environment") and why a client reads an environment's scaling configuration
//! and its instances through them.
//!
//! So this module CREATES them where they live — the launch template in Amazon
//! EC2, the group in Amazon EC2 Auto Scaling — over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), the seam every other
//! cross-service call of this emulator goes through, and releases them when the
//! environment is terminated. The instance ids an environment reports are
//! therefore the ids Amazon EC2 MINTED for the instances that group launched: a
//! client that goes from the environment to `ec2:DescribeInstances` resolves
//! them, and the scaling configuration a client reads out of Auto Scaling is the
//! one the environment's options put in force.
//!
//! Nothing here holds this service's store: the spec is read off the record
//! under the handler's own guard ([`EnvironmentCapacitySpec`]), the calls are
//! awaited with no guard held, and what they answered is written back in one
//! pass ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::record_environment_capacity`]).

use super::*;

use ::service_com_amazonaws_ec2_amazonec2::ops::types::{
    LaunchTemplateIamInstanceProfileSpecificationRequest, LaunchTemplateTagSpecificationRequest,
    RequestLaunchTemplateData, Tag as Ec2Tag,
};
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

/// The resource type a launch template's `TagSpecifications` names for the
/// instances launched from it — `ResourceType$instance`.
const LAUNCH_TEMPLATE_INSTANCE_RESOURCE_TYPE: &str = "instance";

/// The tag Amazon EC2 carries the NAME of a resource under, which is what a
/// console shows for an instance. Elastic Beanstalk sets it to the environment's
/// own name on every instance it launches.
const NAME_TAG: &str = "Name";

/// The tags Elastic Beanstalk itself puts on the instances of an environment,
/// naming the environment they belong to — the pair a client attributes an
/// instance to its environment by.
const ENVIRONMENT_NAME_TAG: &str = "elasticbeanstalk:environment-name";
/// See [`ENVIRONMENT_NAME_TAG`].
const ENVIRONMENT_ID_TAG: &str = "elasticbeanstalk:environment-id";

/// The tags Amazon CloudFormation puts on every resource of a stack, naming the
/// stack and the resource's logical id in it. Elastic Beanstalk provisions an
/// environment's resources THROUGH such a stack
/// ([`environment_stack_name`]), so the instances its group launches carry them
/// — which is how a client attributes an instance to the stack that launched it.
const STACK_NAME_TAG: &str = "aws:cloudformation:stack-name";
/// See [`STACK_NAME_TAG`].
const STACK_LOGICAL_ID_TAG: &str = "aws:cloudformation:logical-id";

/// How many of the account's default subnets one environment's group is placed
/// across. A Region publishes one default subnet per Availability Zone, and a
/// group spread over all of them is what a default-VPC environment gets; the
/// bound is CHOSEN, and keeps the `VPCZoneIdentifier` one request builds from
/// growing with the Region's zone count.
const MAX_DEFAULT_SUBNETS: usize = 6;

/// The most instances one environment's Auto Scaling group is created for:
/// [`MAX_ENVIRONMENT_INSTANCES`], the bound this emulator holds one
/// environment's instances to, as the group's sizes are stated in.
///
/// The sizes come out of option values a caller chose, and the group created
/// from them is what MINTS instance records in Amazon EC2, so the ceiling is
/// applied HERE — before the create — rather than to what the read-back reports.
const MAX_GROUP_INSTANCES: i32 = MAX_ENVIRONMENT_INSTANCES as i32;
// The bound is small and this crate states it as a count of instances, so the two
// spellings cannot disagree about it.
const _: () = assert!(
    MAX_ENVIRONMENT_INSTANCES < i32::MAX as usize,
    "the group's sizes state MAX_ENVIRONMENT_INSTANCES"
);

/// The options of the `aws:ec2:instances` namespace that make up the group's
/// SPOT purchase: whether it buys Spot capacity at all, how much of its capacity
/// stays On-Demand at the base and above it, and the most it pays for a Spot
/// unit. The names the published option reference gives them.
const OPTION_ENABLE_SPOT: &str = "EnableSpot";
/// See [`OPTION_ENABLE_SPOT`].
const OPTION_SPOT_MAX_PRICE: &str = "SpotMaxPrice";
/// See [`OPTION_ENABLE_SPOT`].
const OPTION_SPOT_ON_DEMAND_BASE: &str = "SpotFleetOnDemandBase";
/// See [`OPTION_ENABLE_SPOT`].
const OPTION_SPOT_ON_DEMAND_ABOVE_BASE: &str = "SpotFleetOnDemandAboveBasePercentage";

/// `SpotFleetOnDemandBase`'s documented default: "the minimum number of On-Demand
/// Instances that your Auto Scaling group provisions before considering Spot
/// Instances" is none, so a group that buys Spot capacity starts buying it at
/// once.
const DEFAULT_SPOT_ON_DEMAND_BASE: i32 = 0;

/// `SpotFleetOnDemandAboveBasePercentage`'s documented default for an
/// environment with Spot ENABLED: none of the capacity beyond the base is
/// On-Demand, so the whole of it is Spot. Stated explicitly on the group, because
/// the distribution a group that states none falls back to is Amazon EC2 Auto
/// Scaling's own rather than this option's.
const DEFAULT_SPOT_ON_DEMAND_ABOVE_BASE: i32 = 0;

/// The machine-image family an environment's platform version runs, as the name
/// pattern Amazon publishes its builds under.
///
/// Elastic Beanstalk's managed platform versions run Amazon Linux, named by the
/// branch the version belongs to ([`SolutionStack::operating_system`]), and the
/// AMI an environment's instances come up from is the newest build Amazon
/// publishes of that family for the instances' processor architecture. The
/// patterns are the published image NAMES of those families (`al2023-ami-<build>
/// -kernel-<kernel>-<architecture>` and
/// `amzn2-ami-hvm-<build>-<architecture>-gp2`, the names
/// `ec2:DescribeImages` reports), so the image an environment runs is one Amazon
/// EC2 really holds and reports `available`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformImageFamily {
    /// Amazon Linux 2023, the generation Elastic Beanstalk's current branches
    /// run — and what a branch naming no operating system this service can read
    /// is taken to run.
    AmazonLinux2023,
    /// Amazon Linux 2, the previous generation.
    AmazonLinux2,
}

impl PlatformImageFamily {
    /// The family of the platform version named by `solution_stack_name` /
    /// `platform_arn`, read off that version's own operating system.
    #[must_use]
    pub fn of_platform(
        region: &str,
        solution_stack_name: Option<&str>,
        platform_arn: Option<&str>,
    ) -> Self {
        let operating_system = named_platform_version(region, solution_stack_name, platform_arn)
            .and_then(|stack| stack.stack.operating_system());
        match operating_system {
            Some(("Amazon Linux", Some("2"))) => Self::AmazonLinux2,
            _ => Self::AmazonLinux2023,
        }
    }

    /// The `name` filter that selects this family's published builds for
    /// `architecture`.
    ///
    /// The minimal variants are left out: a leading build number (`2023.…`,
    /// `2.0.…`) is what every full build's name carries after the family token,
    /// where a minimal one carries `minimal` there.
    #[must_use]
    fn image_name_pattern(self, architecture: &str) -> String {
        match self {
            Self::AmazonLinux2023 => format!("al2023-ami-2*-{architecture}"),
            Self::AmazonLinux2 => format!("amzn2-ami-hvm-2*-{architecture}-gp2"),
        }
    }
}

/// Everything the capacity of ONE environment is created from, read off the
/// stored environment under the handler's own guard.
///
/// A value rather than a long argument list, so the provisioning below reads as
/// the environment it provisions for and holds no reference into the store.
#[derive(Debug, Clone)]
pub struct EnvironmentCapacitySpec {
    /// The Region the environment was launched in, which is the Region its
    /// resources are created in.
    pub region: String,
    /// The environment's own id and name.
    pub environment_id: String,
    /// See [`Self::environment_id`].
    pub environment_name: String,
    /// The Auto Scaling group this environment's inventory already names
    /// ([`EnvironmentResources::auto_scaling_group`]), which is the name the
    /// group is created under — so the group `DescribeEnvironmentResources`
    /// reports is the group Auto Scaling holds.
    pub group_name: String,
    /// The name the environment's launch template is created under, from the
    /// same stack ([`STACK_RESOURCE_LAUNCH_TEMPLATE`]).
    pub launch_template_name: String,
    /// The stack the environment's resources belong to, which tags every
    /// instance the group launches.
    pub stack_name: String,
    /// The group's sizes, from `aws:autoscaling:asg` / `MinSize` and `MaxSize`
    /// — a `SingleInstance` environment IS one instance, so its group is
    /// bounded at one.
    pub min_size: i32,
    /// See [`Self::min_size`].
    pub max_size: i32,
    /// See [`Self::min_size`].
    pub desired_capacity: i32,
    /// The machine-image family the environment's platform version runs.
    pub image_family: PlatformImageFamily,
    /// The AMI the configuration NAMES (`aws:autoscaling:launchconfiguration` /
    /// `ImageId`), when it names one: a caller that pinned an image runs that
    /// image instead of the platform's own.
    pub image_id: Option<String>,
    /// The instance type the environment runs
    /// ([`environment_instance_type`]), and the whole list its group may launch
    /// (`aws:ec2:instances` / `InstanceTypes`).
    pub instance_type: String,
    /// See [`Self::instance_type`].
    pub instance_types: Vec<String>,
    /// `aws:autoscaling:launchconfiguration` / `EC2KeyName`, when set.
    pub key_name: Option<String>,
    /// Explicit profile the environment associates with its EC2 instances.
    pub instance_profile: Option<String>,
    /// The security groups the instances come up in
    /// (`aws:autoscaling:launchconfiguration` / `SecurityGroups`), as the
    /// configuration names them.
    pub security_groups: Vec<String>,
    /// `aws:ec2:vpc` / `Subnets`, when the configuration names them; empty
    /// leaves the group in the account's default subnets.
    pub subnets: Vec<String>,
    /// The environment's own tags, which Elastic Beanstalk applies to the
    /// resources it creates for it.
    pub tags: Vec<(String, String)>,
    /// `aws:autoscaling:launchconfiguration` /
    /// `LaunchTemplateTagPropagationEnabled`: with it on, the environment's tags
    /// are declared on the LAUNCH TEMPLATE as well, so every instance launched
    /// from it carries them whoever launched it.
    pub propagate_template_tags: bool,
    /// `aws:ec2:instances` / `EnableSpot` and the distribution options beside
    /// it, which together are the group's mixed instances policy.
    pub spot_enabled: bool,
    /// See [`Self::spot_enabled`].
    pub spot_max_price: Option<String>,
    /// See [`Self::spot_enabled`].
    pub on_demand_base: Option<i32>,
    /// See [`Self::spot_enabled`].
    pub on_demand_above_base: Option<i32>,
    /// `aws:autoscaling:asg` / `EnableCapacityRebalancing`, which the group
    /// either does or does not.
    pub capacity_rebalance: bool,
}

/// What the provisioning CREATED, as the services that own those resources
/// reported them.
///
/// Empty for an environment whose capacity could not be created — an emulator
/// with no Amazon EC2 or no Auto Scaling mounted — which is the silence every
/// other cross-service reading here treats as nothing: the inventory keeps what
/// it already held rather than being emptied on a reading nobody made.
#[derive(Debug, Clone, Default)]
pub struct ProvisionedCapacity {
    /// The id Amazon EC2 minted for the environment's launch template.
    pub launch_template_id: Option<String>,
    /// The ids Amazon EC2 minted for the instances the group launched.
    pub instance_ids: Vec<String>,
    /// The AMI those instances came up from, as Amazon EC2 reports it — the
    /// value the deployed configuration's `ImageId` then carries.
    pub image_id: Option<String>,
}

impl ProvisionedCapacity {
    /// Whether anything at all was created, which is what decides whether the
    /// stored inventory is rewritten.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.launch_template_id.is_none() && self.instance_ids.is_empty()
    }
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// What the capacity of the environment `environment_id` is created from, or
    /// `None` for an environment this store holds no record (or no inventory)
    /// for.
    ///
    /// A pure READ of the stored record: everything it carries comes off that
    /// record and the configuration options it was launched with, so the
    /// provisioning below is derived from the environment rather than from the
    /// request a second time.
    pub fn environment_capacity_spec(
        &self,
        environment_id: &str,
    ) -> Option<EnvironmentCapacitySpec> {
        let environment = self.environments.get(environment_id)?;
        let resources = environment.resources.as_ref()?;
        let settings = environment.option_settings.as_slice();
        let load_balanced = is_load_balanced(settings);
        // Every one of the three sizes is held inside `1..=`[`MAX_ENVIRONMENT_INSTANCES`],
        // the bound this emulator keeps one environment's instances to: the
        // option values are a caller's, and a group created from them is what
        // MINTS instance records in the peer services, so a request asking for
        // the published maximum (`MAX_PUBLISHED_ASG_SIZE`) materialises the
        // bounded number here rather than that many instances. The minimum
        // already comes through [`instance_count`]'s own clamp; the maximum is
        // held to the same ceiling.
        let min_size = i32::try_from(instance_count(load_balanced, settings))
            .unwrap_or(1)
            .clamp(1, MAX_GROUP_INSTANCES);
        // "Maximum number of instances you want running", which the minimum may
        // not exceed: a `SingleInstance` environment IS one instance, so its
        // group is bounded at one whatever the option says.
        let max_size = if load_balanced {
            option_value(settings, NAMESPACE_AUTOSCALING_ASG, OPTION_MAX_SIZE)
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(DEFAULT_MAX_SIZE)
                .clamp(min_size, MAX_GROUP_INSTANCES.max(min_size))
        } else {
            min_size
        };
        let stack_name = environment_stack_name(environment_id);
        Some(EnvironmentCapacitySpec {
            region: environment.region.clone(),
            environment_id: environment.environment_id.clone(),
            environment_name: environment.environment_name.clone(),
            group_name: resources.auto_scaling_group.clone(),
            launch_template_name: format!("{stack_name}-{STACK_RESOURCE_LAUNCH_TEMPLATE}"),
            stack_name,
            min_size,
            max_size,
            desired_capacity: min_size,
            image_family: PlatformImageFamily::of_platform(
                &environment.region,
                environment.solution_stack_name.as_deref(),
                environment.platform_arn.as_deref(),
            ),
            image_id: stated_option(settings, NAMESPACE_LAUNCH_CONFIGURATION, OPTION_IMAGE_ID),
            instance_profile: associated_instance_profile(settings),
            instance_type: environment_instance_type(settings),
            instance_types: listed_option(settings, NAMESPACE_EC2_INSTANCES, OPTION_INSTANCE_TYPES),
            key_name: stated_option(
                settings,
                NAMESPACE_LAUNCH_CONFIGURATION,
                super::ec2_resource_options::OPTION_EC2_KEY_NAME,
            ),
            security_groups: listed_option(
                settings,
                NAMESPACE_LAUNCH_CONFIGURATION,
                OPTION_SECURITY_GROUPS,
            ),
            subnets: listed_option(settings, NAMESPACE_EC2_VPC, OPTION_SUBNETS),
            tags: environment
                .tags
                .iter()
                .filter_map(|tag| Some((tag.key.clone()?, tag.value.clone().unwrap_or_default())))
                .collect(),
            propagate_template_tags: option_is_on(
                settings,
                NAMESPACE_LAUNCH_CONFIGURATION,
                OPTION_LAUNCH_TEMPLATE_TAG_PROPAGATION_ENABLED,
            ),
            spot_enabled: option_is_on(settings, NAMESPACE_EC2_INSTANCES, OPTION_ENABLE_SPOT),
            spot_max_price: stated_option(settings, NAMESPACE_EC2_INSTANCES, OPTION_SPOT_MAX_PRICE),
            on_demand_base: numeric_option(
                settings,
                NAMESPACE_EC2_INSTANCES,
                OPTION_SPOT_ON_DEMAND_BASE,
            ),
            on_demand_above_base: numeric_option(
                settings,
                NAMESPACE_EC2_INSTANCES,
                OPTION_SPOT_ON_DEMAND_ABOVE_BASE,
            ),
            capacity_rebalance: option_is_on(
                settings,
                NAMESPACE_AUTOSCALING_ASG,
                OPTION_ENABLE_CAPACITY_REBALANCING,
            ),
        })
    }

    /// Record what the provisioning created on the environment `environment_id`:
    /// the launch template Amazon EC2 minted, the instances its group launched,
    /// and the AMI they came up from as the DEPLOYED value of
    /// `aws:autoscaling:launchconfiguration` / `ImageId`.
    ///
    /// "Once an environment is running, its deployed configuration carries the
    /// image its instances run": the option has no value until the platform's
    /// AMI is resolved, and this is where that resolution lands, so
    /// `DescribeConfigurationSettings` reports the image Amazon EC2 really
    /// launched rather than an empty value. A configuration that NAMED an image
    /// already carries the caller's own value, which is left exactly as the
    /// caller set it.
    ///
    /// A provisioning that created nothing changes nothing
    /// ([`ProvisionedCapacity::is_empty`]).
    pub fn record_environment_capacity(
        &mut self,
        environment_id: &str,
        provisioned: &ProvisionedCapacity,
    ) {
        if provisioned.is_empty() {
            return;
        }
        let Some(environment) = self.environments.get_mut(environment_id) else {
            return;
        };
        if let Some(resources) = environment.resources.as_mut() {
            if let Some(launch_template_id) = provisioned.launch_template_id.clone() {
                resources.launch_template_id = launch_template_id;
            }
            if !provisioned.instance_ids.is_empty() {
                resources.instances = provisioned.instance_ids.clone();
            }
        }
        let Some(image_id) = provisioned.image_id.as_deref() else {
            return;
        };
        let already_set = option_value(
            &environment.option_settings,
            NAMESPACE_LAUNCH_CONFIGURATION,
            OPTION_IMAGE_ID,
        )
        .is_some_and(|value| !value.trim().is_empty());
        if already_set {
            return;
        }
        environment.option_settings = merge_option_settings(
            &environment.option_settings,
            &[ConfigurationOptionSetting {
                namespace: Some(NAMESPACE_LAUNCH_CONFIGURATION.to_string()),
                option_name: Some(OPTION_IMAGE_ID.to_string()),
                value: Some(image_id.to_string()),
                resource_name: None,
            }],
        );
    }
}

/// The value the option `namespace` / `option_name` states, with the empty one
/// read as "not stated".
fn stated_option(
    settings: &[ConfigurationOptionSetting],
    namespace: &str,
    option_name: &str,
) -> Option<String> {
    option_value(settings, namespace, option_name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

/// The entries of a comma-separated option value, each trimmed, with the empty
/// ones dropped.
fn listed_option(
    settings: &[ConfigurationOptionSetting],
    namespace: &str,
    option_name: &str,
) -> Vec<String> {
    option_value(settings, namespace, option_name)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// Whether a BOOLEAN option is on, which is the value `true` and nothing else
/// ([`BOOLEAN_TRUE`]).
fn option_is_on(
    settings: &[ConfigurationOptionSetting],
    namespace: &str,
    option_name: &str,
) -> bool {
    stated_option(settings, namespace, option_name)
        .is_some_and(|value| value.eq_ignore_ascii_case(BOOLEAN_TRUE))
}

/// The number a numeric option states, and `None` for one stating no number.
fn numeric_option(
    settings: &[ConfigurationOptionSetting],
    namespace: &str,
    option_name: &str,
) -> Option<i32> {
    stated_option(settings, namespace, option_name)?.parse().ok()
}

/// CREATE the capacity `spec` describes and report what the owning services
/// answered.
///
/// Two halves, each addressed to the service that OWNS the resource: the launch
/// template is written through Amazon EC2's own writer for one, and the group is
/// created by Amazon EC2 Auto Scaling's own operation over the in-process
/// callback, which is what launches the instances.
///
/// Called with NO lock on this service's store held. A half whose service did not
/// answer leaves its resource out of the result and is reported in a warning — the
/// environment itself still exists, exactly as it does when a launch could not
/// publish its log groups.
pub async fn provision_environment_capacity<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    spec: &EnvironmentCapacitySpec,
) -> ProvisionedCapacity {
    let mut provisioned = ProvisionedCapacity::default();

    // WHERE the group places its instances: the subnets the configuration names,
    // else the account's own default subnets — which is the network an
    // environment that names no VPC comes up in.
    let subnets = if spec.subnets.is_empty() {
        default_subnets(engine, &spec.region)
    } else {
        spec.subnets.clone()
    };

    // WHAT those instances run: the image the configuration pinned, else the
    // newest build Amazon publishes of the platform's own family for the
    // architecture the instance type runs on — read out of Amazon EC2, so the
    // AMI an environment reports is one that service holds and reports
    // `available`.
    let image_id = match spec.image_id.clone() {
        Some(image_id) => Some(image_id),
        None => platform_image_id(engine, spec),
    };

    provisioned.launch_template_id = insert_launch_template(engine, spec, image_id.as_deref());

    // And the group itself. It launches from that template, so an environment
    // whose template was not created gets no group either: a group without a
    // launch source would launch nothing.
    let Some(launch_template_id) = provisioned.launch_template_id.clone() else {
        return provisioned;
    };
    let Some(autoscaling_endpoint) = peer_endpoint("autoscaling", &spec.region) else {
        return provisioned;
    };
    let autoscaling = autoscaling_client(ctx, &autoscaling_endpoint, &spec.region);
    let launch_template = ::aws_sdk_autoscaling::types::LaunchTemplateSpecification::builder()
        .launch_template_id(&launch_template_id)
        .build();
    let mut created = autoscaling
        .create_auto_scaling_group()
        .auto_scaling_group_name(&spec.group_name)
        .min_size(spec.min_size)
        .max_size(spec.max_size)
        .desired_capacity(spec.desired_capacity)
        .capacity_rebalance(spec.capacity_rebalance)
        .set_tags(Some(group_tags(spec)));
    if !subnets.is_empty() {
        created = created.vpc_zone_identifier(subnets.join(","));
    }
    // "EnableSpot: enable Spot Instance requests for your environment": a group
    // that buys Spot capacity launches through a MIXED INSTANCES POLICY, which
    // is where the distribution between On-Demand and Spot lives; one that does
    // not launches from the template directly.
    created = match spot_policy(spec, &launch_template) {
        Some(policy) => created.mixed_instances_policy(policy),
        None => created.launch_template(launch_template),
    };
    if let Err(error) = created.send().await {
        ::tracing::warn!(
            environment = %spec.environment_name,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the environment's Auto Scaling group could not be created"
        );
        return provisioned;
    }

    // The instances that group launched are the environment's OWN, so they are
    // read back from the services that hold them: an id this service reports is
    // an id Amazon EC2 minted.
    provisioned.instance_ids = group_instance_ids(&autoscaling, &spec.group_name).await;
    provisioned.image_id = image_id;
    provisioned
}

/// Write the environment's LAUNCH TEMPLATE into Amazon EC2's own store and
/// answer the `LaunchTemplateId` that service minted, or `None` when it wrote
/// none.
///
/// The template is a resource of the service that owns launch templates, so it
/// goes in through THAT service's own writer
/// ([`ec2::ComAmazonawsEc2Amazonec2State::insert_launch_template`], the one
/// `CreateLaunchTemplate` uses, which mints the id and enforces that service's
/// own ceilings) — the same seam Amazon EC2 Auto Scaling writes an instance of a
/// group through. Nothing of the id is derived here.
///
/// `image_id` is the AMI the instances come up from; a template that states none
/// backs no group — Auto Scaling reads the launch parameters when the group is
/// configured — so the reason is recorded here rather than only through the
/// launch that then places nothing.
fn insert_launch_template<Eng: Send + Sync + 'static>(
    engine: &Eng,
    spec: &EnvironmentCapacitySpec,
    image_id: Option<&str>,
) -> Option<String> {
    if image_id.is_none() {
        ::tracing::warn!(
            environment = %spec.environment_name,
            "Amazon EC2 publishes no image for the environment's platform, so its launch \
             template states none"
        );
    }
    // "You can name a security group by id or by name": an id names the group
    // outright, where a name is resolved inside the VPC the instance comes up in
    // — which are the launch template's two separate members.
    let (ids, names): (Vec<String>, Vec<String>) = spec
        .security_groups
        .iter()
        .cloned()
        .partition(|group| {
            group.starts_with(super::ec2_resource_options::SECURITY_GROUP_ID_PREFIX)
        });
    // "Determines whether the environment's tags are propagated to the instances
    // its launch template launches": with the option on, the tags are declared ON
    // the template, so an instance launched from it carries them whoever launched
    // it.
    let tag_specifications = (spec.propagate_template_tags && !spec.tags.is_empty()).then(|| {
        vec![LaunchTemplateTagSpecificationRequest {
            resource_type: Some(LAUNCH_TEMPLATE_INSTANCE_RESOURCE_TYPE.to_string()),
            tags: Some(ec2_tags(&spec.tags)),
        }]
    });
    let data = RequestLaunchTemplateData {
        image_id: image_id.map(ToString::to_string),
        instance_type: Some(spec.instance_type.clone()),
        key_name: spec.key_name.clone(),
        iam_instance_profile: spec.instance_profile.as_deref().map(profile_spec),
        security_group_ids: (!ids.is_empty()).then_some(ids),
        security_groups: (!names.is_empty()).then_some(names),
        tag_specifications,
        ..RequestLaunchTemplateData::default()
    };
    let state = ec2::service_state(engine)?;
    let mut store = state.lock();
    let written = store.insert_launch_template(ec2::LaunchTemplateSpec {
        name: spec.launch_template_name.clone(),
        created_by: ::service_common::caller_principal::ambient_user_arn(),
        create_time: ::std::time::SystemTime::now(),
        tags: ec2_tags(&spec.tags),
        operator: None,
        version_description: None,
        data,
    });
    if written.is_none() {
        ::tracing::warn!(
            environment = %spec.environment_name,
            "Amazon EC2 stored no launch template for the environment, so no Auto Scaling \
             group is created for it"
        );
    }
    written
}

/// The environment's tags as Amazon EC2's own tag shape.
fn ec2_tags(tags: &[(String, String)]) -> Vec<Ec2Tag> {
    tags.iter()
        .map(|(key, value)| Ec2Tag {
            key: Some(key.clone()),
            value: Some(value.clone()),
        })
        .collect()
}

/// What a termination has to RELEASE in the services that own those resources,
/// read off the environment's inventory while this service's store is held.
///
/// The read and the release are separate on purpose: the inventory is this
/// service's record, so it is taken under the handler's own guard, while the
/// release reaches Auto Scaling and Amazon EC2 and therefore happens with that
/// guard given back ([`release_environment_capacity`]). Every call that
/// terminates an environment — `TerminateEnvironment`, and the forced
/// `DeleteApplication` that "will terminate running environments before deleting
/// the application" — releases through this one record, so no path can take an
/// environment down in this service and leave its group and instances running in
/// theirs.
#[derive(Debug, Clone)]
pub struct ReleasedCapacity {
    /// The Region the environment's resources live in.
    pub region: String,
    /// The Auto Scaling group that launches its instances.
    pub group_name: String,
    /// The Amazon EC2 launch template that group launches them from.
    pub launch_template_id: String,
}

impl ReleasedCapacity {
    /// What terminating `environment` releases, or `None` for an environment
    /// with no inventory at all — one whose launch provisioned none, and one the
    /// clock has already terminated — which has no capacity to release.
    #[must_use]
    pub fn of(environment: &Environment) -> Option<Self> {
        environment.resources.as_ref().map(|resources| Self {
            region: environment.region.clone(),
            group_name: resources.auto_scaling_group.clone(),
            launch_template_id: resources.launch_template_id.clone(),
        })
    }

    /// Release it in the services that own those resources. Called with NO lock
    /// on this service's store held, as the provisioning is.
    pub async fn release<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) {
        release_environment_capacity(
            engine,
            ctx,
            &self.region,
            &self.group_name,
            &self.launch_template_id,
        )
        .await;
    }
}

/// RELEASE the capacity of an environment that is being terminated: the group
/// goes, which terminates the instances it holds, and the launch template goes
/// with it.
///
/// "Terminates the specified environment": the resources Elastic Beanstalk
/// created for it are deleted where they live, so a client watching Amazon EC2
/// sees the instances shut down and a client watching Auto Scaling sees the
/// group go. Called with NO lock on this service's store held, as the
/// provisioning is.
pub async fn release_environment_capacity<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    group_name: &str,
    launch_template_id: &str,
) {
    if let Some(endpoint) = peer_endpoint("autoscaling", region) {
        let deleted = autoscaling_client(ctx, &endpoint, region)
            .delete_auto_scaling_group()
            .auto_scaling_group_name(group_name)
            // "Specifies that the group is to be deleted along with all
            // instances associated with the group, without waiting for all
            // instances to be terminated": terminating the environment
            // terminates its instances, so the delete does not wait for a
            // scale-in first.
            .force_delete(true)
            .send()
            .await;
        if let Err(error) = deleted {
            ::tracing::warn!(
                %group_name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the environment's Auto Scaling group could not be deleted"
            );
        }
    }
    if launch_template_id.is_empty() {
        return;
    }
    // The template goes out through the same writer it came in by: Amazon EC2's
    // own, which gives back the bytes the record held
    // ([`ec2::ComAmazonawsEc2Amazonec2State::remove_launch_template`]). An id
    // that service holds nothing for releases nothing.
    let Some(state) = ec2::service_state(engine) else {
        return;
    };
    if state
        .lock()
        .remove_launch_template(launch_template_id)
        .is_none()
    {
        ::tracing::warn!(
            %launch_template_id,
            "Amazon EC2 held no launch template of that id to release"
        );
    }
}

/// The tags the environment's group carries, every one of them propagated to the
/// instances it launches.
///
/// Elastic Beanstalk applies the environment's own tags to the resources it
/// creates for it, and adds the ones it sets itself: the environment's name and
/// id, the `Name` a console shows, and the stack the resources belong to with
/// the group's logical id in it. "Determines whether the tag is added to new
/// instances as they are launched in the group" (`Tag$PropagateAtLaunch`) is
/// what carries them onto the instances.
fn group_tags(spec: &EnvironmentCapacitySpec) -> Vec<::aws_sdk_autoscaling::types::Tag> {
    let mut tags: Vec<(String, String)> = vec![
        (NAME_TAG.to_string(), spec.environment_name.clone()),
        (
            ENVIRONMENT_NAME_TAG.to_string(),
            spec.environment_name.clone(),
        ),
        (ENVIRONMENT_ID_TAG.to_string(), spec.environment_id.clone()),
        (STACK_NAME_TAG.to_string(), spec.stack_name.clone()),
        (
            STACK_LOGICAL_ID_TAG.to_string(),
            STACK_RESOURCE_AUTO_SCALING_GROUP.to_string(),
        ),
    ];
    // The environment's own tags last, so a caller that tagged its environment
    // with one of the names above sees its own value on the instance.
    tags.extend(spec.tags.iter().cloned());
    tags.into_iter()
        .map(|(key, value)| {
            ::aws_sdk_autoscaling::types::Tag::builder()
                .key(key)
                .value(value)
                .propagate_at_launch(true)
                .build()
        })
        .collect()
}

/// The MIXED INSTANCES POLICY an environment that buys Spot capacity launches
/// through, or `None` for one that does not.
///
/// The policy launches from the environment's own template, overridden with each
/// type its group may launch (`aws:ec2:instances` / `InstanceTypes`), and
/// distributes the capacity the way the Spot options state: how much of it is
/// On-Demand at the base and above it, and the most the group pays for a Spot
/// unit.
fn spot_policy(
    spec: &EnvironmentCapacitySpec,
    launch_template: &::aws_sdk_autoscaling::types::LaunchTemplateSpecification,
) -> Option<::aws_sdk_autoscaling::types::MixedInstancesPolicy> {
    if !spec.spot_enabled {
        return None;
    }
    let mut template = ::aws_sdk_autoscaling::types::LaunchTemplate::builder()
        .launch_template_specification(launch_template.clone());
    for instance_type in &spec.instance_types {
        template = template.overrides(
            ::aws_sdk_autoscaling::types::LaunchTemplateOverrides::builder()
                .instance_type(instance_type)
                .build(),
        );
    }
    let mut distribution = ::aws_sdk_autoscaling::types::InstancesDistribution::builder()
        // Both numbers are stated whether or not the configuration names them:
        // their documented defaults are this option set's
        // ([`DEFAULT_SPOT_ON_DEMAND_BASE`],
        // [`DEFAULT_SPOT_ON_DEMAND_ABOVE_BASE`]) and not the distribution a
        // group that states none falls back to.
        .on_demand_base_capacity(spec.on_demand_base.unwrap_or(DEFAULT_SPOT_ON_DEMAND_BASE))
        .on_demand_percentage_above_base_capacity(
            spec.on_demand_above_base
                .unwrap_or(DEFAULT_SPOT_ON_DEMAND_ABOVE_BASE),
        );
    if let Some(max_price) = spec.spot_max_price.as_deref() {
        distribution = distribution.spot_max_price(max_price);
    }
    Some(
        ::aws_sdk_autoscaling::types::MixedInstancesPolicy::builder()
            .launch_template(template.build())
            .instances_distribution(distribution.build())
            .build(),
    )
}

/// The ids of the instances the Auto Scaling group `group_name` holds, as that
/// service reports them.
///
/// Whatever it answered: a group it holds none of answers the empty list, and a
/// call it did not answer at all leaves the list empty too — in which case the
/// inventory keeps the instances it already held
/// ([`ProvisionedCapacity::is_empty`]).
async fn group_instance_ids(
    autoscaling: &::aws_sdk_autoscaling::Client,
    group_name: &str,
) -> Vec<String> {
    let described = autoscaling
        .describe_auto_scaling_groups()
        .auto_scaling_group_names(group_name)
        .send()
        .await;
    match described {
        Ok(output) => output
            .auto_scaling_groups
            .into_iter()
            .flatten()
            .flat_map(|group| group.instances.unwrap_or_default())
            .filter_map(|instance| instance.instance_id)
            .take(MAX_ENVIRONMENT_INSTANCES)
            .collect(),
        Err(error) => {
            ::tracing::warn!(
                %group_name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the environment's instances could not be read from Auto Scaling"
            );
            Vec::new()
        }
    }
}

/// The account's own default subnets in this Region, read out of Amazon EC2's
/// own store — the network an environment that names no VPC comes up in.
///
/// "When you create an AWS account, we create a default VPC for you in each AWS
/// Region", with "a default subnet in each Availability Zone" (Amazon VPC User
/// Guide, "Default VPCs"): the network has been owed since the account existed,
/// so it is materialised through the ONE writer Amazon EC2 has for it
/// ([`ec2::ComAmazonawsEc2Amazonec2State::ensure_default_network`], which is
/// idempotent per Region and which that service's own reporting operations call),
/// and the subnets are that VPC's own — never values derived here.
///
/// Empty for a Region outside the catalog, and on an engine carrying no Amazon
/// EC2 store at all, in which case the group is created without a
/// `VPCZoneIdentifier`.
fn default_subnets<Eng: Send + Sync + 'static>(engine: &Eng, region: &str) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return Vec::new();
    };
    let mut store = state.lock();
    let Some(vpc_id) = store.ensure_default_network(region) else {
        return Vec::new();
    };
    store
        .subnets
        .iter()
        .filter(|(_, subnet)| {
            subnet.vpc_id.as_deref() == Some(vpc_id.as_str())
                && subnet.default_for_az == Some(true)
        })
        .map(|(subnet_id, _)| subnet_id.clone())
        .take(MAX_DEFAULT_SUBNETS)
        .collect()
}

/// The AMI the environment's platform version runs: the NEWEST build Amazon
/// publishes of that platform's image family
/// ([`PlatformImageFamily::image_name_pattern`]) for the architecture the
/// environment's instance type runs on.
///
/// Read out of Amazon EC2's own image catalog — the service that OWNS images —
/// so the AMI an environment reports is one that service holds and reports
/// `available`, matched with that service's own filter-pattern reader
/// ([`ec2::filter_value_matches`]) rather than a second reading of a `*` written
/// here. `None` when it publishes none, in which case the launch template states
/// no image rather than one nothing would resolve.
fn platform_image_id<Eng: Send + Sync + 'static>(
    engine: &Eng,
    spec: &EnvironmentCapacitySpec,
) -> Option<String> {
    // The architecture is a fact of the instance type's own name, read the way
    // the service that owns instance types reads it.
    let architecture = ec2::architecture_for(&spec.instance_type);
    let pattern = spec.image_family.image_name_pattern(&architecture);
    let state = ec2::service_state(engine)?;
    let store = state.lock();
    // "The newest `CreationDate` of the images matching a name pattern" is the
    // family's current build, which is the image Elastic Beanstalk launches a
    // new environment from.
    store
        .images
        .values()
        .filter(|image| {
            image.state.as_deref() == Some(ec2::IMAGE_STATE_AVAILABLE)
                && image.architecture.as_deref() == Some(architecture.as_str())
                && image
                    .name
                    .as_deref()
                    .is_some_and(|name| ec2::filter_value_matches(&pattern, name))
        })
        .max_by(|left, right| {
            left.creation_date
                .as_deref()
                .unwrap_or_default()
                .cmp(right.creation_date.as_deref().unwrap_or_default())
        })
        .and_then(|image| image.image_id.clone())
}

/// The endpoint the in-process callback reaches `service` in `region` at, or
/// `None` when `region` is not a Region LABEL.
///
/// The Region a request is signed for is CALLER-SUPPLIED text, and here it ends
/// up in an endpoint URL's authority rather than in a response, so it is read as
/// a Region label (`service_common::arn::region_label`) instead of being
/// interpolated as given: a value carrying a host or path delimiter would name
/// an authority the caller chose rather than the peer service this emulator
/// asks. `None` means there is no peer to ask, and nothing is provisioned.
pub(super) fn peer_endpoint(service: &str, region: &str) -> Option<String> {
    let region = ::service_common::arn::region_label(region)?;
    Some(format!("https://{service}.{region}.amazonaws.com"))
}

/// An AWS SDK client over the in-process callback into this same emulator — the
/// framework's documented seam for calling another emulated service, built once
/// for every client this service makes ([`super::callback_client`]).
use super::callback_client::callback_client;

/// Preserve the environment's identifier when handing the profile to EC2.
fn profile_spec(value: &str) -> LaunchTemplateIamInstanceProfileSpecificationRequest {
    let mut profile = LaunchTemplateIamInstanceProfileSpecificationRequest::default();
    if value.starts_with("arn:") {
        profile.arn = Some(value.to_owned());
    } else {
        profile.name = Some(value.to_owned());
    }
    profile
}

/// The Amazon EC2 Auto Scaling client this service creates the environment's
/// group with. See [`callback_client`].
pub(super) fn autoscaling_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    endpoint: &str,
    region: &str,
) -> ::aws_sdk_autoscaling::Client {
    callback_client!(aws_sdk_autoscaling, ctx, endpoint, region)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_profile_uses_exactly_one_ec2_identifier() {
        let named = profile_spec("web");
        assert_eq!(named.name.as_deref(), Some("web"));
        assert_eq!(named.arn, None);
        let id = "arn:aws:iam::123456789012:instance-profile/app/web";
        let qualified = profile_spec(id);
        assert_eq!(qualified.arn.as_deref(), Some(id));
        assert_eq!(qualified.name, None);
    }

    /// RULE: the image family an environment runs is read off its platform
    /// version's own operating system.
    #[test]
    fn the_image_family_follows_the_platforms_operating_system() {
        // The rows span the generations the published catalog names, plus a
        // platform identifier it publishes nothing for.
        let cases: &[(Option<&str>, PlatformImageFamily)] = &[
            (
                Some("64bit Amazon Linux 2023 v4.6.3 running Python 3.13"),
                PlatformImageFamily::AmazonLinux2023,
            ),
            (None, PlatformImageFamily::AmazonLinux2023),
            (
                Some("not a solution stack this service publishes"),
                PlatformImageFamily::AmazonLinux2023,
            ),
        ];
        for (solution_stack_name, expected) in cases {
            let family = PlatformImageFamily::of_platform("us-west-2", *solution_stack_name, None);
            assert_eq!(
                family, *expected,
                "case {solution_stack_name:?}: expected {expected:?}, got {family:?}"
            );
        }
    }

    /// RULE: the name pattern an image family is resolved by selects that
    /// family's full builds for the architecture asked for.
    #[test]
    fn the_image_name_pattern_names_the_family_and_the_architecture() {
        let cases: &[(PlatformImageFamily, &str, &str)] = &[
            (
                PlatformImageFamily::AmazonLinux2023,
                "x86_64",
                "al2023-ami-2*-x86_64",
            ),
            (
                PlatformImageFamily::AmazonLinux2023,
                "arm64",
                "al2023-ami-2*-arm64",
            ),
            (
                PlatformImageFamily::AmazonLinux2,
                "x86_64",
                "amzn2-ami-hvm-2*-x86_64-gp2",
            ),
        ];
        for (family, architecture, expected) in cases {
            let pattern = family.image_name_pattern(architecture);
            assert_eq!(
                pattern, *expected,
                "case {family:?}/{architecture}: expected {expected}, got {pattern}"
            );
        }
    }
}
