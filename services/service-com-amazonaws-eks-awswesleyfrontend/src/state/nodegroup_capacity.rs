// SPDX-License-Identifier: CC0-1.0

//! The capacity a managed node group runs on, in the services that own it.
//!
//! A managed node group is not a pool of nodes Amazon EKS keeps itself: it is an
//! Amazon EC2 Auto Scaling group that EKS creates and manages on the account's
//! behalf, launching from a launch template of its own — which is why a node
//! group REPORTS those resources ("the resources associated with the node group,
//! such as Auto Scaling groups and security groups for remote access",
//! `Nodegroup$resources`) and why a client scales or inspects its nodes through
//! them.
//!
//! So this service CREATES them where they live — the launch template and the
//! remote-access security group in Amazon EC2, the group in Amazon EC2 Auto
//! Scaling — over the same in-process callback every other cross-service reading
//! here goes through, and releases them when the node group goes. A node group
//! reports only what those services really hold: a resource one of them did not
//! create is not reported, rather than named with an id nothing would resolve.

use super::*;
// The two shapes a node group's `resources` member is made of. They are not among
// the types `super`'s own imports bring in, so this module names them itself.
use crate::ops::types::{AutoScalingGroup, NodegroupResources};

/// The resources of other services that a managed node group's capacity is made
/// of, as this service records them.
///
/// Empty for a node group whose capacity could not be created — an emulator with
/// no Amazon EC2 or no Auto Scaling mounted — which is the same silence every
/// other reading in this neighbourhood treats as nothing: the node group reports
/// no resource rather than one that does not exist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodegroupCapacity {
    /// The Auto Scaling groups that back the node group, by name — what
    /// `Nodegroup$resources.autoScalingGroups` reports. A managed node group is
    /// backed by exactly one, so this holds one name or none.
    pub auto_scaling_group_names: Vec<String>,
    /// The id of the launch template the Auto Scaling group launches from. Not
    /// reported by any member of `Nodegroup`: it is held so the delete can
    /// release it.
    pub launch_template_id: Option<String>,
    /// The security group Amazon EKS created for remote access to the nodes —
    /// `Nodegroup$resources.remoteAccessSecurityGroup` — which exists only for a
    /// node group whose `remoteAccess` asked for that access.
    pub remote_access_security_group_id: Option<String>,
    /// The instances the Auto Scaling group launched, as that group and Amazon
    /// EC2 reported them. Not reported by any member of `Nodegroup`: they are
    /// held because they are the cluster's NODES, which its Kubernetes API server
    /// reports ([`super::kubernetes_nodes`]). Empty for a node group whose
    /// capacity no such service created, so a cluster never reports a node no
    /// service holds.
    pub nodes: Vec<NodeInstance>,
}

impl NodegroupCapacity {
    /// This capacity as the modelled `NodegroupResources` shape, or `None` when
    /// there is nothing to report.
    pub fn to_nodegroup_resources(&self) -> Option<NodegroupResources> {
        if self.auto_scaling_group_names.is_empty()
            && self.remote_access_security_group_id.is_none()
        {
            return None;
        }
        Some(NodegroupResources {
            auto_scaling_groups: Some(
                self.auto_scaling_group_names
                    .iter()
                    .map(|name| AutoScalingGroup {
                        name: Some(name.clone()),
                    })
                    .collect(),
            ),
            remote_access_security_group: self.remote_access_security_group_id.clone(),
        })
    }
}

/// What a node group's capacity is created FROM: the node group's own identity
/// and the configuration its nodes launch under.
///
/// A plain borrowed struct rather than a long argument list, so the call reads as
/// the node group it provisions for.
#[derive(Debug, Clone, Copy)]
pub struct NodegroupCapacitySpec<'a> {
    /// The cluster the node group belongs to, which tags every resource created
    /// here as the cluster's.
    pub cluster_name: &'a str,
    /// The node group's own name.
    pub nodegroup_name: &'a str,
    /// The node group's stable derived id ([`derive_nodegroup_id`]), which makes
    /// every name minted here unique per node group without being drawn from the
    /// request.
    pub nodegroup_id: &'a str,
    /// The subnets the group launches nodes into: "the subnets to use for the
    /// Auto Scaling group that is created for your node group"
    /// (`CreateNodegroupRequest$subnets`).
    pub subnets: &'a [String],
    /// The VPC those subnets sit in, as EC2 reported it, for the security group
    /// created here. `None` when EC2 did not agree on one, in which case no
    /// group is created.
    pub vpc_id: Option<&'a str>,
    /// The sizes the group is created with, from the node group's effective
    /// `scalingConfig`.
    pub min_size: i32,
    /// See [`Self::min_size`].
    pub max_size: i32,
    /// See [`Self::min_size`].
    pub desired_size: i32,
    /// The instance types the node group may launch its nodes as, from its
    /// effective `instanceTypes`. Empty for a node group deployed with the
    /// caller's own launch template, which is what carries the type then
    /// (`Nodegroup$instanceTypes`); the first of them is the type the launch
    /// template created here states, and the whole list is what a group diversifying
    /// over them may choose from ([`nodegroup_mixed_instances_policy`]).
    pub instance_types: &'a [String],
    /// The node group's effective `capacityType` — "the capacity type of your
    /// managed node group" (`CreateNodegroupRequest$capacityType`) — which decides
    /// how the Auto Scaling group behind it allocates its capacity.
    pub capacity_type: &'a str,
    /// The EC2 key pair the nodes are launched with: "the Amazon EC2 SSH key name
    /// that provides access for SSH communication with the nodes"
    /// (`RemoteAccessConfig$ec2SshKey`). `None` when the node group asked for no
    /// remote access, which is also when no remote-access security group is
    /// created.
    pub ec2_ssh_key: Option<&'a str>,
    /// The node group's effective `amiType`, which decides the image its nodes
    /// boot ([`nodegroup_image_id`]).
    pub ami_type: &'a str,
}

/// The processor architecture, as Amazon EC2 names it, that nodes of a node group
/// with `ami_type` run.
///
/// Every published AMI type carries its architecture in its own name
/// (`smithy_query(query="shape",shape="AMITypes")`): one naming `ARM` runs 64-bit
/// Arm nodes, every other one runs 64-bit x86.
fn nodegroup_architecture(ami_type: &str) -> &'static str {
    if ami_type.contains("ARM") {
        "arm64"
    } else {
        "x86_64"
    }
}

/// The owner alias Amazon's own published images carry, which is how a client asks
/// for the images AWS publishes rather than its own ("The images available to you
/// include public images", `DescribeImages`).
const AMAZON_IMAGE_OWNER_ALIAS: &str = "amazon";

/// The `DescribeImages` filters this service asks the image catalog with.
const IMAGE_OWNER_ALIAS_FILTER: &str = "owner-alias";
const IMAGE_ARCHITECTURE_FILTER: &str = "architecture";
const IMAGE_STATE_FILTER: &str = "state";

/// The image state an instance can be launched from.
const IMAGE_STATE_AVAILABLE: &str = "available";

/// The image the nodes of a node group with `ami_type` boot, as the service that
/// OWNS images reports it — or `None` when Amazon EC2 reported no image the node
/// group's nodes could run.
///
/// A managed node group's launch template states the AMI its nodes boot: it is why
/// a node group reports a `releaseVersion` at all ("the AMI version of the Amazon
/// EKS optimized AMI to use with your node group",
/// `CreateNodegroupRequest$releaseVersion`) and why updating a node group's version
/// replaces that AMI. An Auto Scaling group is configured against the launch
/// parameters of the version it launches from, so a template stating no image backs
/// no node group at all.
///
/// The id is therefore TAKEN from Amazon EC2's own catalog rather than written here:
/// the newest build Amazon publishes for the architecture the node group's AMI type
/// names, which is the choice a client resolving an AMI by publisher makes
/// ("`creation_date` — the date and time the image was created", `DescribeImages`).
async fn nodegroup_image_id(
    ec2: &::aws_sdk_ec2::Client,
    nodegroup_name: &str,
    ami_type: &str,
) -> Option<String> {
    let filter = |name: &str, value: &str| {
        ::aws_sdk_ec2::types::Filter::builder()
            .name(name)
            .values(value)
            .build()
    };
    let described = ec2
        .describe_images()
        .filters(filter(
            IMAGE_OWNER_ALIAS_FILTER,
            AMAZON_IMAGE_OWNER_ALIAS,
        ))
        .filters(filter(
            IMAGE_ARCHITECTURE_FILTER,
            nodegroup_architecture(ami_type),
        ))
        .filters(filter(IMAGE_STATE_FILTER, IMAGE_STATE_AVAILABLE))
        .send()
        .await;
    match described {
        Ok(output) => output
            .images()
            .iter()
            .max_by_key(|image| image.creation_date().unwrap_or_default())
            .and_then(|image| image.image_id().map(str::to_string)),
        Err(error) => {
            ::tracing::warn!(
                nodegroup = %nodegroup_name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the image the node group's nodes run could not be resolved in EC2"
            );
            None
        }
    }
}

/// The tag Amazon EKS stamps on the capacity of a node group, naming the cluster
/// it belongs to. It sits in AWS's own `eks:` namespace, so no caller sets it.
pub const NODEGROUP_CLUSTER_NAME_TAG: &str = "eks:cluster-name";

/// The same, naming the node group itself.
pub const NODEGROUP_NAME_TAG: &str = "eks:nodegroup-name";

/// How many of a node group's instances this service records as the cluster's
/// nodes.
///
/// A node group's sizes come from the caller's `scalingConfig`, so the number of
/// instances its Auto Scaling group launches is caller-chosen; what THIS service
/// retains for them must not be. The ceiling is CHOSEN rather than published: it
/// is above the handful of nodes a cluster of this emulator is driven with, and it
/// bounds both the records held per node group and the one read-back this service
/// makes about them.
pub const MAX_RECORDED_NODES_PER_NODEGROUP: usize = 16;

/// The name of the Auto Scaling group that backs the node group
/// `nodegroup_name`, derived from the node group's own stable id so it is
/// distinct per node group and the same on every read.
pub fn nodegroup_auto_scaling_group_name(nodegroup_name: &str, nodegroup_id: &str) -> String {
    format!("eks-{nodegroup_name}-{nodegroup_id}")
}

/// The name of the launch template that group launches from.
pub fn nodegroup_launch_template_name(nodegroup_id: &str) -> String {
    format!("eks-{nodegroup_id}")
}

/// The name of the security group remote access to the node group's nodes is
/// authorised through.
pub fn nodegroup_remote_access_security_group_name(nodegroup_id: &str) -> String {
    format!("eks-remoteAccess-{nodegroup_id}")
}

/// Whether the Auto Scaling group of a managed node group rebalances its capacity:
/// Amazon EKS creates every managed node group's group with Capacity Rebalancing
/// on, so a node Amazon EC2 has marked for interruption is replaced before it goes
/// ("CapacityRebalance — indicates whether Capacity Rebalancing is enabled",
/// `AutoScalingGroup`).
const NODEGROUP_CAPACITY_REBALANCE: bool = true;

/// The member of the modelled `CapacityTypes` enum whose capacity is Spot
/// Instances ([`crate::ops::types::CAPACITY_TYPES_VALUES`]) — the one a managed
/// node group's Auto Scaling group spreads over Spot capacity pools for.
pub const SPOT_CAPACITY_TYPE: &str = "SPOT";

/// How a Spot node group's Auto Scaling group chooses the pools it launches Spot
/// Instances from: the strategy that weighs a pool's price AND its spare capacity
/// together, which is the one Amazon EKS configures a Spot managed node group with
/// (`InstancesDistribution$SpotAllocationStrategy`'s `price-capacity-optimized`).
const SPOT_ALLOCATION_STRATEGY: &str = "price-capacity-optimized";

/// How much of a Spot node group's capacity is On-Demand: none of it — neither a
/// base of On-Demand Instances nor a share of the capacity above that base — because
/// the node group's own capacity type says every node is a Spot Instance
/// (`InstancesDistribution$OnDemandBaseCapacity`,
/// `InstancesDistribution$OnDemandPercentageAboveBaseCapacity`).
const SPOT_ON_DEMAND_BASE_CAPACITY: i32 = 0;

/// See [`SPOT_ON_DEMAND_BASE_CAPACITY`].
const SPOT_ON_DEMAND_PERCENTAGE_ABOVE_BASE_CAPACITY: i32 = 0;

/// The mixed instances policy the Auto Scaling group of a node group running
/// `capacity_type` launches from, or `None` for a node group whose capacity is not
/// a mix of lifecycles and which therefore launches from `launch_template` directly.
///
/// A managed node group IS an Auto Scaling group, so WHERE its nodes' capacity comes
/// from is that group's configuration: a node group whose capacity type is Spot runs
/// a group whose instances distribution allocates every node from the Spot pools that
/// are cheapest for the capacity they have left ([`SPOT_ALLOCATION_STRATEGY`]) with no
/// On-Demand share at all, and whose launch template overrides name every instance
/// type the node group declares, because those are the types it may diversify its Spot
/// pools over ("the instance types ... used to launch EC2 instances",
/// `MixedInstancesPolicy$LaunchTemplate`). The launch template the overrides are
/// weighed on is the node group's own, so one group never launches from two.
///
/// A node group that declares no instance type — one deployed with the caller's own
/// launch template, which carries the type instead — states no override: there is no
/// type here to spread the pools over, and the policy still names the template the
/// group launches from.
fn nodegroup_mixed_instances_policy(
    capacity_type: &str,
    launch_template: ::aws_sdk_autoscaling::types::LaunchTemplateSpecification,
    instance_types: &[String],
) -> Option<::aws_sdk_autoscaling::types::MixedInstancesPolicy> {
    if capacity_type != SPOT_CAPACITY_TYPE {
        return None;
    }
    let overrides: Vec<::aws_sdk_autoscaling::types::LaunchTemplateOverrides> = instance_types
        .iter()
        .map(|instance_type| {
            ::aws_sdk_autoscaling::types::LaunchTemplateOverrides::builder()
                .instance_type(instance_type)
                .build()
        })
        .collect();
    Some(
        ::aws_sdk_autoscaling::types::MixedInstancesPolicy::builder()
            .launch_template(
                ::aws_sdk_autoscaling::types::LaunchTemplate::builder()
                    .launch_template_specification(launch_template)
                    .set_overrides((!overrides.is_empty()).then_some(overrides))
                    .build(),
            )
            .instances_distribution(
                ::aws_sdk_autoscaling::types::InstancesDistribution::builder()
                    .spot_allocation_strategy(SPOT_ALLOCATION_STRATEGY)
                    .on_demand_base_capacity(SPOT_ON_DEMAND_BASE_CAPACITY)
                    .on_demand_percentage_above_base_capacity(
                        SPOT_ON_DEMAND_PERCENTAGE_ABOVE_BASE_CAPACITY,
                    )
                    .build(),
            )
            .build(),
    )
}

/// Create the capacity a managed node group runs on, and report what was
/// created.
///
/// Called with NO lock on this service's store held: every step is a call out to
/// another service. A step whose service did not answer leaves its resource out
/// of the result and is reported in a warning — the node group itself still
/// exists, exactly as a cluster whose security group EC2 did not create still
/// exists ([`mint_cluster_security_group`]).
pub async fn provision_nodegroup_capacity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    spec: NodegroupCapacitySpec<'_>,
) -> NodegroupCapacity {
    let mut capacity = NodegroupCapacity::default();
    let Some(ec2_endpoint) = peer_endpoint("ec2", region) else {
        return capacity;
    };
    let ec2 = callback_client!(aws_sdk_ec2, ctx, ec2_endpoint, region);

    // The remote-access security group FIRST, because the launch template the
    // nodes come up under is what authorises them against it: it exists only for
    // a node group that asked for remote access.
    if let (Some(ssh_key), Some(vpc_id)) = (spec.ec2_ssh_key, spec.vpc_id) {
        let _ = ssh_key;
        let group_name = nodegroup_remote_access_security_group_name(spec.nodegroup_id);
        let created = ec2
            .create_security_group()
            .group_name(&group_name)
            .description(format!(
                "Security group for remote access to the nodes of node group {} of cluster {}",
                spec.nodegroup_name, spec.cluster_name
            ))
            .vpc_id(vpc_id)
            .send()
            .await;
        match created {
            Ok(output) => capacity.remote_access_security_group_id = output.group_id,
            Err(error) => ::tracing::warn!(
                nodegroup = %spec.nodegroup_name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the node group's remote-access security group could not be created in EC2"
            ),
        }
    }

    // The launch template the group launches its nodes from: the image those nodes
    // boot, the instance type and the key pair the node group was created with, and
    // the remote-access group when there is one.
    let mut data = ::aws_sdk_ec2::types::RequestLaunchTemplateData::builder();
    match nodegroup_image_id(&ec2, spec.nodegroup_name, spec.ami_type).await {
        Some(image_id) => data = data.image_id(image_id),
        // A template that states no image backs no Auto Scaling group — Amazon EC2
        // Auto Scaling reads the launch parameters when the group is configured — so
        // the node group gets no capacity at all, and the reason says so here rather
        // than only through the refusal that follows.
        None => ::tracing::warn!(
            nodegroup = %spec.nodegroup_name,
            ami_type = %spec.ami_type,
            "EC2 reported no image for the node group's nodes, so its launch template \
             states none and no Auto Scaling group is created for it"
        ),
    }
    if let Some(instance_type) = spec.instance_types.first() {
        data = data.instance_type(::aws_sdk_ec2::types::InstanceType::from(
            instance_type.as_str(),
        ));
    }
    if let Some(ssh_key) = spec.ec2_ssh_key {
        data = data.key_name(ssh_key);
    }
    if let Some(group_id) = capacity.remote_access_security_group_id.as_deref() {
        data = data.security_group_ids(group_id);
    }
    let template_name = nodegroup_launch_template_name(spec.nodegroup_id);
    let template = ec2
        .create_launch_template()
        .launch_template_name(&template_name)
        .launch_template_data(data.build())
        .send()
        .await;
    match template {
        Ok(output) => {
            capacity.launch_template_id = output
                .launch_template
                .and_then(|template| template.launch_template_id)
        }
        Err(error) => ::tracing::warn!(
            nodegroup = %spec.nodegroup_name,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the node group's launch template could not be created in EC2"
        ),
    }

    // And the group itself. It launches from the template above, so a node group
    // whose template was not created gets no group either: a group without a
    // launch source would launch nothing.
    let Some(launch_template_id) = capacity.launch_template_id.clone() else {
        return capacity;
    };
    let Some(autoscaling_endpoint) = peer_endpoint("autoscaling", region) else {
        return capacity;
    };
    let group_name = nodegroup_auto_scaling_group_name(spec.nodegroup_name, spec.nodegroup_id);
    let tags: Vec<::aws_sdk_autoscaling::types::Tag> = [
        (
            format!("{KUBERNETES_CLUSTER_TAG_PREFIX}{}", spec.cluster_name),
            KUBERNETES_CLUSTER_OWNED.to_string(),
        ),
        (
            NODEGROUP_CLUSTER_NAME_TAG.to_string(),
            spec.cluster_name.to_string(),
        ),
        (
            NODEGROUP_NAME_TAG.to_string(),
            spec.nodegroup_name.to_string(),
        ),
    ]
    .into_iter()
    .map(|(key, value)| {
        ::aws_sdk_autoscaling::types::Tag::builder()
            .key(key)
            .value(value)
            // The nodes the group launches carry the cluster's tags too: that is
            // how the in-cluster AWS cloud provider finds them.
            .propagate_at_launch(true)
            .build()
    })
    .collect();
    let launch_template_specification =
        ::aws_sdk_autoscaling::types::LaunchTemplateSpecification::builder()
            .launch_template_id(launch_template_id)
            .build();
    let mut create = callback_client!(aws_sdk_autoscaling, ctx, autoscaling_endpoint, region)
        .create_auto_scaling_group()
        .auto_scaling_group_name(&group_name)
        .min_size(spec.min_size)
        .max_size(spec.max_size)
        .desired_capacity(spec.desired_size)
        .vpc_zone_identifier(spec.subnets.join(","))
        // Amazon EKS enables Capacity Rebalancing on the group of every managed
        // node group, whatever it runs its capacity as: it is what replaces a node
        // Amazon EC2 has marked for interruption or degradation before that node
        // goes, so the group is created with it rather than left to the caller.
        .capacity_rebalance(NODEGROUP_CAPACITY_REBALANCE)
        .set_tags(Some(tags));
    // WHAT the group launches from. A group launches from ONE source, so a node
    // group whose capacity is allocated as a mix of lifecycles launches from the
    // mixed instances policy that states that mix — which carries the same launch
    // template — and every other one launches from the template directly.
    create = match nodegroup_mixed_instances_policy(
        spec.capacity_type,
        launch_template_specification.clone(),
        spec.instance_types,
    ) {
        Some(policy) => create.mixed_instances_policy(policy),
        None => create.launch_template(launch_template_specification),
    };
    let created = create.send().await;
    match created {
        Ok(_) => capacity.auto_scaling_group_names.push(group_name.clone()),
        Err(error) => ::tracing::warn!(
            nodegroup = %spec.nodegroup_name,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the node group's Auto Scaling group could not be created"
        ),
    }
    // The instances that group launched are the cluster's NODES, so they are read
    // back from the services that own them: a node this service reports is an
    // instance Amazon EC2 Auto Scaling and Amazon EC2 really hold.
    if !capacity.auto_scaling_group_names.is_empty() {
        capacity.nodes = launched_nodes(ctx.callback(), region, &group_name)
            .await
            .unwrap_or_default();
    }
    capacity
}

/// The sizes a node group's capacity is SET TO: the triple of its effective
/// `scalingConfig`, which is what the Auto Scaling group behind it is configured
/// with.
///
/// The same three numbers [`NodegroupCapacitySpec`] carries for a create, as a
/// value of their own, because a CHANGE to a node group carries nothing else about
/// its capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodegroupCapacitySizes {
    /// "The minimum number of nodes that the managed node group can scale in to"
    /// (`NodegroupScalingConfig$minSize`).
    pub min_size: i32,
    /// "The maximum number of nodes that the managed node group can scale out to"
    /// (`NodegroupScalingConfig$maxSize`).
    pub max_size: i32,
    /// "The current number of nodes that the managed node group should maintain"
    /// (`NodegroupScalingConfig$desiredSize`).
    pub desired_size: i32,
}

/// Set the capacity a managed node group already runs on to `sizes`, and report
/// the instances its Auto Scaling group holds afterwards — or `None` when nothing
/// was changed, in which case the nodes this service has recorded still stand.
///
/// A managed node group IS an Auto Scaling group, so the sizes a node group is
/// configured with are that group's own `MinSize`, `MaxSize` and `DesiredCapacity`
/// — "the current number of nodes that the managed node group should maintain"
/// (`NodegroupScalingConfig$desiredSize`) is a number only Amazon EC2 Auto Scaling
/// can maintain. A change to them is therefore made THERE, over the same in-process
/// callback the create went over, and the instances that group then holds are read
/// back from it: the cluster's nodes are the instances those services really hold at
/// the size the node group now runs at, never a count this service scaled on paper.
///
/// Called with NO lock on this service's store held, as
/// [`provision_nodegroup_capacity`] is, and reported in a warning when the service
/// that owns the group did not answer — the node group's own record is already
/// written, exactly as it is when a create's capacity could not be made.
pub async fn resize_nodegroup_capacity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    capacity: &NodegroupCapacity,
    sizes: NodegroupCapacitySizes,
) -> Option<Vec<NodeInstance>> {
    // A node group whose Auto Scaling group no service created has no capacity to
    // set: there is nothing to scale and nothing to read back.
    let group_name = capacity.auto_scaling_group_names.first()?;
    let endpoint = peer_endpoint("autoscaling", region)?;
    let updated = callback_client!(aws_sdk_autoscaling, ctx, endpoint, region)
        .update_auto_scaling_group()
        .auto_scaling_group_name(group_name)
        .min_size(sizes.min_size)
        .max_size(sizes.max_size)
        .desired_capacity(sizes.desired_size)
        .send()
        .await;
    if let Err(error) = updated {
        ::tracing::warn!(
            %group_name,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the node group's Auto Scaling group could not be set to its new sizes"
        );
        return None;
    }
    launched_nodes(ctx.callback(), region, group_name).await
}

/// How many node groups of ONE cluster a single request asks the services that own
/// their instances about.
///
/// CHOSEN rather than published, under the rule every bound of this service's data
/// plane follows: a cluster holds up to [`MAX_NODEGROUPS_PER_CLUSTER`] node groups, and
/// only one that has registered its nodes while this service holds no instance for it is
/// asked at all — a node group whose instances are recorded costs nothing — so this is
/// the backstop that keeps one request from asking an unbounded number of questions. A
/// node group this request did not reach is reached by the next one; nothing is lost,
/// and no instance changes, because what is recorded is what those services answered.
pub const MAX_NODEGROUPS_ASKED_PER_REQUEST: usize = 4;

/// Record, as nodes of the cluster keyed `key`, the instances the Auto Scaling groups of
/// its node groups hold where this service holds NONE for them.
///
/// A managed node group IS an Auto Scaling group and a cluster's nodes ARE that group's
/// instances ([`NodegroupCapacity::nodes`]), which this service reads back from the
/// services that own them when a node group's capacity is created and when a change to
/// the node group resizes it. Those are not the only instants such a group's membership
/// changes — a scaling policy, an autoscaler or a client acting on the group itself
/// launches instances for it too — and a read-back that answered nothing leaves this
/// service holding no instance for a group that holds one, which would report a cluster
/// with no node at all for as long as nothing else resized it. So a node group that has
/// registered its nodes and has no instance recorded is ASKED AGAIN, before an answer
/// that reports the cluster's nodes is decided.
///
/// Nothing is invented here: the instances are the ones Amazon EC2 Auto Scaling and
/// Amazon EC2 answer for ([`launched_nodes`]), a group that holds none leaves the node
/// group with none, and a service that did not answer leaves the record exactly as it
/// stood. Idempotent, so every later request changes nothing a caller sees once the
/// instances are recorded.
///
/// Call it with NO store of this service held: it awaits.
pub async fn register_missing_nodes(
    state: &::engine::ServiceState<ComAmazonawsEksAwswesleyfrontendState>,
    key: &(String, String),
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    // WHICH node groups to ask, read under the store's lock and decided before it is
    // RELEASED: every question below is a call out to another service, which this
    // store's guard is never held across.
    let asked: Vec<(String, String)> = {
        let store = state.lock();
        store
            .nodegroups
            .iter()
            .filter(|((region, cluster, _), _)| *region == key.0 && *cluster == key.1)
            .filter(|(_, nodegroup)| {
                nodegroup.nodes_are_registered() && nodegroup.capacity.nodes.is_empty()
            })
            .filter_map(|((_, _, nodegroup_name), nodegroup)| {
                nodegroup
                    .capacity
                    .auto_scaling_group_names
                    .first()
                    .map(|group_name| (nodegroup_name.clone(), group_name.clone()))
            })
            .take(MAX_NODEGROUPS_ASKED_PER_REQUEST)
            .collect()
    };
    for (nodegroup_name, group_name) in asked {
        let Some(nodes) = launched_nodes(callback, &key.0, &group_name).await else {
            continue;
        };
        if nodes.is_empty() {
            continue;
        }
        let mut store = state.lock();
        let Some(record) = store
            .nodegroups
            .get_mut(&(key.0.clone(), key.1.clone(), nodegroup_name))
        else {
            continue;
        };
        // Recorded only where this service STILL holds no instance for a node group
        // whose nodes are registered: the lock was released for the question above, so
        // a call that landed while it was out — a resize, a delete — has already written
        // what IT read, and that writing stands.
        if record.nodes_are_registered() && record.capacity.nodes.is_empty() {
            record.capacity.nodes = nodes;
        }
    }
}

/// The instances the Auto Scaling group `group_name` launched, as the two
/// services that own them report them: the group names its instances and the
/// Availability Zone and instance type each launched with, and Amazon EC2 names
/// each instance's private DNS name and address.
///
/// An instance neither service reports is not a node: the list is whatever they
/// answered. At most [`MAX_RECORDED_NODES_PER_NODEGROUP`] of them are taken, so a
/// node group whose caller-chosen sizes launched more does not grow this service's
/// state — nor the one read-back below — by a number the caller picked.
///
/// `None` when Amazon EC2 Auto Scaling could not be ASKED at all, which is not the
/// same answer as a group that holds no instance: a caller that scaled a node group
/// to no nodes is told the empty list, while a read that failed leaves whatever
/// this service already recorded standing rather than taking the cluster's nodes
/// away on a reading nobody made.
async fn launched_nodes(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    group_name: &str,
) -> Option<Vec<NodeInstance>> {
    let endpoint = peer_endpoint("autoscaling", region)?;
    let described = callback_client!(aws_sdk_autoscaling, callback = callback, endpoint, region)
        .describe_auto_scaling_groups()
        .auto_scaling_group_names(group_name)
        .send()
        .await;
    let groups = match described {
        Ok(output) => output.auto_scaling_groups,
        Err(error) => {
            ::tracing::warn!(
                %group_name,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the node group's launched instances could not be read from Auto Scaling"
            );
            return None;
        }
    };
    let mut nodes: Vec<NodeInstance> = groups
        .into_iter()
        .flatten()
        .flat_map(|group| group.instances.unwrap_or_default())
        // An instance the group is taking OUT is no node of the cluster any more
        // ([`stays_a_node`]), so a scale-in's nodes are the ones the group keeps.
        .filter(|instance| {
            stays_a_node(
                instance
                    .lifecycle_state
                    .as_ref()
                    .map_or("", ::aws_sdk_autoscaling::types::LifecycleState::as_str),
            )
        })
        .map(|instance| NodeInstance {
            instance_id: instance.instance_id.unwrap_or_default(),
            availability_zone: instance.availability_zone.unwrap_or_default(),
            instance_type: instance.instance_type.unwrap_or_default(),
            ..NodeInstance::default()
        })
        .filter(|node| !node.instance_id.is_empty())
        .take(MAX_RECORDED_NODES_PER_NODEGROUP)
        .collect();
    if nodes.is_empty() {
        return Some(nodes);
    }
    let Some(endpoint) = peer_endpoint("ec2", region) else {
        return Some(nodes);
    };
    let instance_ids: Vec<String> = nodes.iter().map(|node| node.instance_id.clone()).collect();
    let described = callback_client!(aws_sdk_ec2, callback = callback, endpoint, region)
        .describe_instances()
        .set_instance_ids(Some(instance_ids))
        .send()
        .await;
    match described {
        Ok(output) => {
            for instance in output
                .reservations
                .unwrap_or_default()
                .into_iter()
                .flat_map(|reservation| reservation.instances.unwrap_or_default())
            {
                let Some(id) = instance.instance_id.as_deref() else {
                    continue;
                };
                let Some(node) = nodes.iter_mut().find(|node| node.instance_id == id) else {
                    continue;
                };
                node.private_dns_name = instance.private_dns_name.clone().unwrap_or_default();
                node.private_ip_address =
                    instance.private_ip_address.clone().unwrap_or_default();
            }
        }
        Err(error) => ::tracing::warn!(
            %group_name,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the node group's instances could not be read from EC2"
        ),
    }
    Some(nodes)
}

/// Whether an instance the Auto Scaling group reports is still one of the cluster's
/// NODES, read off the lifecycle state that group reports it in.
///
/// An instance the group is taking OUT is not: a managed node group's scale-in
/// drains the node and deregisters it before the instance goes, so an instance in a
/// `Terminating` state, already `Terminated`, or being detached from the group has
/// left the cluster's node view — while one still coming UP (`Pending`) is a node
/// that is joining, which is what the cluster reports the instant the group launched
/// it, exactly as it does for the instances a create launched. Nor is an instance of
/// the group's WARM POOL, which is held "pre-initialized" beside the group rather
/// than in it (`DescribeWarmPool`), so it has registered with no cluster.
///
/// The states are `LifecycleState`'s own
/// (`smithy_query(query="shape",shape="LifecycleState")`): every state that names a
/// termination begins `Terminat`, the two that take an instance out of the group
/// without terminating it begin `Detach`, and every warm-pool state begins `Warmed:`.
fn stays_a_node(lifecycle_state: &str) -> bool {
    !(lifecycle_state.starts_with("Terminat")
        || lifecycle_state.starts_with("Detach")
        || lifecycle_state.starts_with("Warmed:"))
}

/// Release the capacity a deleted node group ran on.
///
/// Nothing holds any of it once the node group is gone, so the group is deleted
/// with its instances ("specifies that the group is to be deleted along with all
/// instances associated with the group", `DeleteAutoScalingGroup$ForceDelete`),
/// then the template it launched from and the security group that authorised
/// remote access to it. A resource another service would not delete is reported
/// rather than refused: the node group has already left this service's state, and
/// `DeleteNodegroup` has no failure to answer the caller with for a resource of
/// another service.
pub async fn release_nodegroup_capacity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    capacity: &NodegroupCapacity,
) {
    if capacity == &NodegroupCapacity::default() {
        return;
    }
    if let Some(endpoint) = peer_endpoint("autoscaling", region) {
        let autoscaling = callback_client!(aws_sdk_autoscaling, ctx, endpoint, region);
        for group_name in &capacity.auto_scaling_group_names {
            let released = autoscaling
                .delete_auto_scaling_group()
                .auto_scaling_group_name(group_name)
                .force_delete(true)
                .send()
                .await;
            if let Err(error) = released {
                ::tracing::warn!(
                    %group_name,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the node group's Auto Scaling group could not be deleted"
                );
            }
        }
    }
    let Some(endpoint) = peer_endpoint("ec2", region) else {
        return;
    };
    let ec2 = callback_client!(aws_sdk_ec2, ctx, endpoint, region);
    if let Some(launch_template_id) = capacity.launch_template_id.as_deref() {
        let released = ec2
            .delete_launch_template()
            .launch_template_id(launch_template_id)
            .send()
            .await;
        if let Err(error) = released {
            ::tracing::warn!(
                %launch_template_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the node group's launch template could not be deleted from EC2"
            );
        }
    }
    if let Some(group_id) = capacity.remote_access_security_group_id.as_deref() {
        let released = ec2.delete_security_group().group_id(group_id).send().await;
        if let Err(error) = released {
            ::tracing::warn!(
                %group_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the node group's remote-access security group could not be deleted from EC2"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every state Amazon EC2 Auto Scaling reports an instance of a group in
    /// (`smithy_query(query="shape",shape="LifecycleState")` on the Auto Scaling
    /// model), with whether an instance in it is still one of the cluster's nodes:
    /// one on its way OUT of the group is not, nor is one held in its warm pool, and
    /// every other state — coming up, in service, parked, quarantined, having its
    /// root volume replaced — is.
    const LIFECYCLE_STATES: &[(&str, bool)] = &[
        ("Pending", true),
        ("Pending:Wait", true),
        ("Pending:Proceed", true),
        ("Quarantined", true),
        ("InService", true),
        ("Terminating", false),
        ("Terminating:Wait", false),
        ("Terminating:Proceed", false),
        ("Terminating:Retained", false),
        ("Terminated", false),
        ("Detaching", false),
        ("Detached", false),
        ("EnteringStandby", true),
        ("Standby", true),
        ("ReplacingRootVolume", true),
        ("ReplacingRootVolume:Wait", true),
        ("ReplacingRootVolume:Proceed", true),
        ("RootVolumeReplaced", true),
        ("Warmed:Pending", false),
        ("Warmed:Pending:Wait", false),
        ("Warmed:Pending:Proceed", false),
        ("Warmed:Pending:Retained", false),
        ("Warmed:Terminating", false),
        ("Warmed:Terminating:Wait", false),
        ("Warmed:Terminating:Proceed", false),
        ("Warmed:Terminating:Retained", false),
        ("Warmed:Terminated", false),
        ("Warmed:Stopped", false),
        ("Warmed:Running", false),
        ("Warmed:Hibernated", false),
    ];

    /// An instance the group is taking out of service, or holding in its warm pool,
    /// is no node of the cluster; one in any other state is. Read over the WHOLE
    /// published catalog, so a state no scale-in of this emulator happens to produce
    /// is decided too.
    #[test]
    fn only_an_instance_on_its_way_out_of_the_group_stops_being_a_node() {
        for (state, stays) in LIFECYCLE_STATES {
            let actual = stays_a_node(state);
            assert_eq!(
                actual, *stays,
                "case {state:?}: expected stays_a_node to be {stays}, got {actual}"
            );
        }
    }

    /// A state the group reported nothing for says nothing about an instance
    /// leaving, so the instance is read as a node of the cluster — the reading every
    /// state but a departure gets.
    #[test]
    fn an_instance_reported_in_no_state_is_still_a_node() {
        let actual = stays_a_node("");
        assert!(
            actual,
            "case \"no lifecycle state\": expected stays_a_node to be true, got {actual}"
        );
    }
}
