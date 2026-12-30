// SPDX-License-Identifier: CC0-1.0

//! The load balancers ANOTHER Amazon Web Services service puts in this account on the
//! account's behalf, and the one seam it creates and releases them through.
//!
//! Some load balancers of an account are not created by a `CreateLoadBalancer` call at all:
//! a service that manages ingress for a workload of the account creates them itself, under
//! the role the account passed it, and reports only their ARNs — "for the current state of a
//! resource, describe it with the corresponding Amazon Web Services service (Elastic Load
//! Balancing, Amazon EC2, or Amazon Web Services Certificate Manager)". So the resource those
//! ARNs name has to be a load balancer THIS service holds: `DescribeLoadBalancers` is what
//! answers for it, and a second copy of it kept by the managing service would be a resource no
//! reader of this store can see.
//!
//! This is therefore the writer seam such a service goes through, exactly as
//! [`super::service_interfaces`] is the one the node interfaces of a load balancer are written
//! to the EC2 inventory through: the id, the ARN, the published name, the address this
//! emulator serves it at and the state the clock owes it are derived HERE, by the service that
//! owns load balancers, so a managed load balancer differs from a caller's own only in who
//! asked for it.
//!
//! What the managing service supplies is what its own configuration decides: the name, the
//! Region, the scheme, the subnets, the security groups, the address family, and the one
//! listener the managed load balancer answers on.
//!
//! LOCKING. This takes THIS store's lock for the one write and drops it before returning, and
//! takes the EC2 inventory's under it for the node interfaces ([`super::service_interfaces`]),
//! which is the order this service already uses. The managing service calls in with no guard
//! of its own store held, so no cycle exists.

use ::std::time::SystemTime;

use ::smithy_server_runtime::OperationContext;

use crate::ops::types::{Action, FixedResponseActionConfig};

use super::{
    load_balancer_active_at, load_balancer_family, load_balancer_type_code, mint_load_balancer,
    open_load_balancer_endpoint, release_load_balancer_interfaces, ListenerRecord,
    LoadBalancerRecord, LOAD_BALANCER_QUOTA, SERVICE_NAMESPACE,
};

use super::service_managed_listener_rules::forward_action;

/// The `LoadBalancerState$Code` a load balancer that has just been created is in, before the
/// clock owes it `active` ([`load_balancer_active_at`]).
const PROVISIONING_STATE: &str = "provisioning";

/// The `Type` of the load balancers this seam creates, from the modelled `LoadBalancerTypeEnum`:
/// a service that manages host-based ingress for a workload manages APPLICATION Load Balancers.
pub const SERVICE_MANAGED_LOAD_BALANCER_TYPE: &str = "application";

/// The `Action$Type` of the default action such a load balancer's listener carries, from the
/// modelled `ActionTypeEnum`: the listener routes by RULE — one per workload the managing
/// service put behind it — so a request matching none of them is answered by the listener
/// itself rather than forwarded anywhere.
const FIXED_RESPONSE_ACTION: &str = "fixed-response";

/// The status that default action answers with: a request whose host matches no rule of the
/// listener addresses a workload the load balancer routes to none of, which HTTP states as the
/// target not being found.
const UNMATCHED_HOST_STATUS: &str = "404";

/// The media type it answers with, which `FixedResponseActionConfig$ContentType` lists first of
/// the ones a fixed response may carry.
const UNMATCHED_HOST_CONTENT_TYPE: &str = "text/plain";

/// What a managing service asks this seam for: ONE load balancer and the one listener it
/// answers on, as that service's own configuration settles them.
#[derive(Debug, Clone)]
pub struct ServiceManagedLoadBalancerSpec {
    /// The `Name` the load balancer is held under, which its ARN and its published name carry.
    /// The managing service derives it from the resource it manages the load balancer FOR, so
    /// two of them never collide.
    pub name: String,
    /// The Region the load balancer is created in.
    pub region: String,
    /// `internet-facing` or `internal`, as the managed resource's own scheme states it.
    pub scheme: String,
    /// The subnets the load balancer is attached to.
    pub subnets: Vec<String>,
    /// The security groups attached to it.
    pub security_groups: Vec<String>,
    /// Its `IpAddressType`.
    pub ip_address_type: String,
    /// The port its one listener accepts connections on.
    pub listener_port: i32,
    /// The protocol that listener speaks.
    pub listener_protocol: String,
    /// The `Type` of load balancer to create, from the modelled `LoadBalancerTypeEnum`:
    /// [`SERVICE_MANAGED_LOAD_BALANCER_TYPE`] for a service that routes by host, and the
    /// family the managed resource's own configuration names where it names one.
    pub lb_type: String,
    /// The target group the one listener forwards to BY DEFAULT, as this seam minted its
    /// ARN ([`provision_service_managed_target_group`]).
    ///
    /// `None` for a managing service that routes every request by RULE: the listener then
    /// answers a request matching none of its rules itself ([`unmatched_host_action`])
    /// rather than forwarding it anywhere.
    pub default_target_group_arn: Option<String>,
}

/// What a managing service asks for when it puts a FURTHER listener on a load balancer this
/// seam already created for it — the load balancer's own first listener coming with it.
#[derive(Debug, Clone)]
pub struct ServiceManagedListenerSpec {
    /// The load balancer the listener goes on, as this service minted its ARN.
    pub load_balancer_arn: String,
    /// The port it accepts connections on.
    pub port: i32,
    /// The protocol it speaks.
    pub protocol: String,
    /// The target group it forwards to by default, exactly as
    /// [`ServiceManagedLoadBalancerSpec::default_target_group_arn`].
    pub default_target_group_arn: Option<String>,
}

/// What the account now holds for such a request: the two ARNs the managing service reports,
/// and the groups the load balancer ended up attached to.
#[derive(Debug, Clone)]
pub struct ServiceManagedLoadBalancer {
    pub load_balancer_arn: String,
    /// The listener on it, and `None` where none could be held (a store already holding this
    /// load balancer's quota of listeners) — the managing service then reports no listener
    /// rather than an ARN nothing resolves.
    pub listener_arn: Option<String>,
    pub security_groups: Vec<String>,
}

/// Create the load balancer and listener `spec` asks for, and answer what the account holds
/// for them — or `None` when this store could take neither (no Elastic Load Balancing is
/// mounted, or the store already holds its quota of load balancers), in which case the
/// managing service reports no infrastructure rather than an ARN nothing resolves.
///
/// IDEMPOTENT over the name: a spec naming a load balancer this store already holds answers
/// with that load balancer, exactly as `CreateLoadBalancer` answers a repeat of itself, so a
/// managing service that asks twice does not end up with two.
pub async fn provision_service_managed_load_balancer<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    spec: &ServiceManagedLoadBalancerSpec,
    now: SystemTime,
) -> Option<ServiceManagedLoadBalancer> {
    let state = super::service_state(engine)?;
    let family = load_balancer_family(&spec.lb_type);
    // The ADDRESS this load balancer answers on, opened BEFORE the store is locked because
    // opening a socket is asynchronous — the same order `CreateLoadBalancer` opens one in, and
    // for the same reason: every load balancer of this emulator is reached at a socket of the
    // emulator's own. A provision this call goes on to abandon drops the handle, which closes
    // the port again.
    //
    // The address the call that MADE this provision due reached the emulator at travels with it,
    // exactly as that create's does: a socket the core bound on every address of the machine
    // names none of them, so the address to publish is the one a caller reached this emulator at
    // ([`open_load_balancer_endpoint`]).
    let reached =
        ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(ctx.parts());
    let endpoint =
        open_load_balancer_endpoint(engine, ctx.callback().clone(), reached.as_deref()).await;
    // The zone a name of this emulator's own may sit in ([`super::announced_zone`]).
    let zone = super::announced_zone(ctx);

    let mut guard = state.lock();
    guard.settle(now);

    // The load balancer this name already stands for, if any: the managing service asked for
    // one it has already been given.
    if let Some(arn) = guard.name_to_lb_arn.get(&spec.name).cloned() {
        let held = guard.load_balancers.get(&arn)?;
        return Some(ServiceManagedLoadBalancer {
            load_balancer_arn: arn,
            listener_arn: held.listener_arns.first().cloned(),
            security_groups: held.security_groups.clone(),
        });
    }
    // The store's own bound, enforced before the insert, exactly as the create enforces it:
    // past it this account holds no further load balancer, whoever asked for one.
    if guard.load_balancers.len() >= LOAD_BALANCER_QUOTA {
        return None;
    }

    let record = LoadBalancerRecord {
        // The identity is the MINT's ([`super::mint_load_balancer`]): the id, the ARN that
        // carries it, the name this load balancer publishes, the address this emulator serves it
        // at and the node interfaces it holds in the account's EC2 inventory are all derived
        // there, so a managed load balancer carries exactly what a caller's own does.
        arn: String::new(),
        id: String::new(),
        dns_name: String::new(),
        published_host: String::new(),
        served_authority: String::new(),
        network_interface_ids: Vec::new(),
        name: spec.name.clone(),
        region: spec.region.clone(),
        created_time: now,
        scheme: Some(spec.scheme.clone()),
        // Which zone each subnet is in is the EC2 inventory's answer, read through this service's
        // own reading of a load balancer's placement ([`super::availability_zone_records`]) so a
        // managed load balancer reports its zones exactly as a caller's own does.
        availability_zones: super::availability_zone_records(
            &spec.subnets,
            &[],
            &spec.region,
            subnet_facts(engine, &spec.subnets).as_deref(),
            &Default::default(),
        ),
        // The VPC the subnets belong to is EC2's answer, read off the inventory that holds them;
        // it is left unreported rather than invented where there is no inventory to ask.
        vpc_id: vpc_of_subnets(engine, &spec.subnets),
        state_code: PROVISIONING_STATE.to_string(),
        active_at: load_balancer_active_at(now),
        lb_type: spec.lb_type.clone(),
        security_groups: spec.security_groups.clone(),
        ip_address_type: spec.ip_address_type.clone(),
        customer_owned_ipv4_pool: None,
        enforce_security_group_inbound_rules_on_private_link_traffic: None,
        enable_prefix_for_ipv6_source_nat: None,
        ipv4_ipam_pool_id: None,
        capacity_reservation_modified_at: None,
        attributes: ::std::collections::HashMap::new(),
        tags: ::std::collections::HashMap::new(),
        listener_arns: Vec::new(),
    };
    let arn = mint_load_balancer(engine, &mut guard, record, family, endpoint, &zone);

    // The ONE listener the managed load balancer answers on. A listener that terminates TLS
    // negotiates every handshake under a security policy, which is this service's own default
    // ([`ListenerRecord::settle_security_policy`]); its ARN is named under the load balancer it
    // is on, as every listener of this service is. It presents NO certificate: the certificate a
    // managing service's listener presents is one that service holds in AWS Certificate Manager,
    // and a certificate is issued there only against published proof of domain control — so no
    // managing service can hand this seam one, and the spec carries no member for it.
    let listener_arn = insert_managed_listener(
        &mut guard,
        &arn,
        spec.listener_port,
        &spec.listener_protocol,
        spec.default_target_group_arn.as_deref(),
        now,
    );

    let held = guard.load_balancers.get(&arn)?;
    Some(ServiceManagedLoadBalancer {
        load_balancer_arn: arn.clone(),
        listener_arn,
        security_groups: held.security_groups.clone(),
    })
}

/// Put a FURTHER listener on the load balancer `spec` names, and answer its ARN — or `None`
/// when this store could not take it (no Elastic Load Balancing is mounted, it holds no such
/// load balancer, or that load balancer already holds its quota of listeners), in which case
/// the managing service reports no listener rather than an ARN nothing resolves.
///
/// IDEMPOTENT over the PORT: a spec naming a port the load balancer already answers on
/// answers with the listener already on it, so a managing service that reconciles its
/// listeners on every pass does not end up with two on one port.
pub fn provision_service_managed_listener<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    spec: &ServiceManagedListenerSpec,
    now: SystemTime,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let mut guard = state.lock();
    let listener_arns = guard
        .load_balancers
        .get(&spec.load_balancer_arn)
        .map(|held| held.listener_arns.clone())?;
    if let Some(held) = listener_arns.iter().find(|listener_arn| {
        guard
            .listeners
            .get(*listener_arn)
            .is_some_and(|listener| listener.port == Some(spec.port))
    }) {
        return Some(held.clone());
    }
    // The load balancer's own bound on listeners, enforced before the insert exactly as
    // `CreateListener` enforces it: past it this load balancer answers on no further port,
    // whoever asked for one.
    if listener_arns.len() >= super::LISTENERS_PER_LOAD_BALANCER {
        return None;
    }
    insert_managed_listener(
        &mut guard,
        &spec.load_balancer_arn,
        spec.port,
        &spec.protocol,
        spec.default_target_group_arn.as_deref(),
        now,
    )
}

/// Insert one listener on the load balancer `load_balancer_arn`, under the ARN this service
/// names a listener of that load balancer by, and answer that ARN.
///
/// The one place a managed listener is minted, so the load balancer's own first listener and
/// every further one a managing service adds carry the same identity, the same default
/// security policy and the same default action.
fn insert_managed_listener(
    guard: &mut super::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State,
    load_balancer_arn: &str,
    port: i32,
    protocol: &str,
    default_target_group_arn: Option<&str>,
    now: SystemTime,
) -> Option<String> {
    let (load_balancer_id, load_balancer_name, lb_type, region) = guard
        .load_balancers
        .get(load_balancer_arn)
        .map(|held| {
            (
                held.id.clone(),
                held.name.clone(),
                held.lb_type.clone(),
                held.region.clone(),
            )
        })?;
    let listener_id = guard.mint_id();
    let default_rule_id = guard.mint_id();
    let listener_arn = ::emulator_server::emulator_arn(
        SERVICE_NAMESPACE,
        &region,
        &format!(
            "listener/{}/{load_balancer_name}/{load_balancer_id}/{listener_id}",
            load_balancer_type_code(&lb_type),
        ),
    );
    let mut listener = ListenerRecord {
        arn: listener_arn.clone(),
        load_balancer_arn: load_balancer_arn.to_string(),
        port: Some(port),
        protocol: Some(protocol.to_string()),
        default_actions: vec![match default_target_group_arn {
            Some(target_group_arn) => forward_action(target_group_arn),
            None => unmatched_host_action(),
        }],
        default_rule_id,
        ..ListenerRecord::default()
    };
    listener.settle_security_policy();
    guard.listeners.insert(listener_arn.clone(), listener);
    if let Some(held) = guard.load_balancers.get_mut(load_balancer_arn) {
        held.listener_arns.push(listener_arn.clone());
    }
    // A load balancer routes to every target group an action of its listeners forwards to, so
    // the association that target group reports follows this listener — and with it the start
    // of its health checks, exactly as `CreateListener` records it.
    if let Some(target_group_arn) = default_target_group_arn {
        guard.associate_target_group(target_group_arn, load_balancer_arn, now);
    }
    Some(listener_arn)
}

/// Write `attributes` onto the load balancer `load_balancer_arn` names, as the managing
/// service's own configuration states them, and answer whether this store held it.
///
/// A managing service that configures a property of the load balancers it manages configures
/// a LOAD BALANCER ATTRIBUTE — "the changes are applied to each load balancer the gateway
/// manages" — and that attribute is the one `DescribeLoadBalancerAttributes` reports, since
/// "for the current state of a resource, describe it with the corresponding Amazon Web
/// Services service". So the write lands in the same collection a `ModifyLoadBalancerAttributes`
/// caller writes into, and every key is held to the SAME catalog that write is held to
/// ([`super::load_balancer_attribute`]): an attribute this service defines none of, one this
/// load balancer's family does not carry, a value outside the attribute's own domain, and a
/// value other than the one the attribute is fixed at are each left unwritten rather than
/// stored as a value no caller could have set.
///
/// IDEMPOTENT: a pair the collection already carries is written again to the same value, so a
/// managing service that reconciles its load balancers on every pass moves nothing.
pub fn set_service_managed_load_balancer_attributes<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    load_balancer_arn: &str,
    attributes: &[(String, String)],
) -> bool {
    let Some(state) = super::service_state(engine) else {
        return false;
    };
    let mut guard = state.lock();
    let Some(held) = guard.load_balancers.get_mut(load_balancer_arn) else {
        return false;
    };
    for (key, value) in attributes {
        let Some(spec) = super::load_balancer_attribute(key) else {
            continue;
        };
        if !spec.applies_to(held) {
            continue;
        }
        if spec
            .fixed_for(held)
            .is_some_and(|fixed| &fixed != value)
        {
            continue;
        }
        if spec
            .domain
            .check(super::AttributeOwner::LoadBalancer, key, value)
            .is_err()
        {
            continue;
        }
        held.attributes.insert(key.clone(), value.clone());
    }
    true
}

/// Release the load balancer `load_balancer_arn` names, with its listeners and its node
/// interfaces — the exact reverse of the provision above, for a managing service whose
/// workload no longer uses it.
///
/// Answers whether this store held it.
pub fn release_service_managed_load_balancer<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    load_balancer_arn: &str,
    now: SystemTime,
) -> bool {
    let Some(state) = super::service_state(engine) else {
        return false;
    };
    let mut guard = state.lock();
    let held = guard.load_balancers.get(load_balancer_arn).cloned();
    let Some(held) = held else {
        return false;
    };
    // The interfaces carry the load balancer's traffic, so they do not outlive it
    // ([`release_load_balancer_interfaces`]).
    release_load_balancer_interfaces(engine, &held.network_interface_ids);
    for listener_arn in &held.listener_arns {
        guard.remove_listener(listener_arn, now);
    }
    guard.remove_load_balancer(load_balancer_arn)
}

/// The default action of a managed load balancer's listener: the fixed response a request
/// matching no rule of it is answered with.
fn unmatched_host_action() -> Action {
    Action {
        r#type: FIXED_RESPONSE_ACTION.to_string(),
        fixed_response_config: Some(FixedResponseActionConfig {
            message_body: None,
            status_code: UNMATCHED_HOST_STATUS.to_string(),
            content_type: Some(UNMATCHED_HOST_CONTENT_TYPE.to_string()),
        }),
        ..Action::default()
    }
}

/// What the EC2 inventory holds about each of `subnets`, for the zones the placement above
/// reports — `None` on an engine with no such inventory, where the placement is reported
/// against the Region alone.
fn subnet_facts<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    subnets: &[String],
) -> Option<Vec<super::network::SubnetFacts>> {
    let state = ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine)?;
    let store = state.lock();
    Some(
        subnets
            .iter()
            .filter_map(|subnet_id| {
                let held = store.subnets.get(subnet_id.as_str())?;
                Some(super::network::SubnetFacts {
                    subnet_id: subnet_id.clone(),
                    vpc_id: held.vpc_id.clone(),
                    availability_zone: held.availability_zone.clone(),
                    // The ranges the subnet holds, as far as this reading needs them: the
                    // zone is what the placement above reports, and an address family the
                    // subnet does not carry is not read off this list by anything here.
                    cidrs: held
                        .cidr_block
                        .iter()
                        .filter_map(|block| block.parse().ok())
                        .collect(),
                })
            })
            .collect(),
    )
}

/// The VPC the subnets a managed load balancer is placed in belong to, as the EC2 inventory
/// holds it — `None` where there is no inventory to ask or it holds none of them, which is a
/// load balancer this emulator reports no `VpcId` for rather than one in an invented network.
fn vpc_of_subnets<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    subnets: &[String],
) -> Option<String> {
    let state = ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine)?;
    let store = state.lock();
    subnets.iter().find_map(|subnet| {
        store
            .subnets
            .get(subnet.as_str())
            .and_then(|held| held.vpc_id.clone())
    })
}
