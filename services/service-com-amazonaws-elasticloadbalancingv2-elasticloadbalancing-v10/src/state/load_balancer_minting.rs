// SPDX-License-Identifier: CC0-1.0

//! The MINT of one load balancer: the values this service derives for every load balancer it
//! holds, whoever asked for it.
//!
//! A load balancer's identity is not in the request. Its id, the ARN that carries that id, the
//! name it publishes, the address this emulator serves it at and the node interfaces it holds in
//! the account's EC2 inventory are all this service's own, and they are derived HERE — once — so
//! the two callers that create a load balancer cannot derive them differently:
//!
//! * `CreateLoadBalancer`, the caller's own create;
//! * [`super::service_managed_load_balancers`], the seam another Amazon Web Services service
//!   creates one through on the account's behalf.
//!
//! What each caller brings is the CONFIGURATION — the name, the scheme, the subnets, the
//! security groups, the address family, the tags — and the socket it opened for the load
//! balancer before taking this store's lock. What it gets back is the ARN the account now holds
//! that load balancer under.

use ::std::time::SystemTime;

use super::{
    load_balancer_dns_name, load_balancer_type_code, ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State,
    LoadBalancerEndpoint, LoadBalancerFamily, LoadBalancerRecord, SERVICE_NAMESPACE,
};

/// Hold `candidate` in `store` as a load balancer of the account, and answer the ARN it is held
/// under.
///
/// `endpoint` is the socket the caller opened for it ([`super::open_load_balancer_endpoint`]),
/// and `zone` the zone a name of this emulator's own may sit in
/// ([`super::announced_zone`]) — both settled before this store's lock was taken, because
/// opening a socket is asynchronous.
///
/// The caller is responsible for the ONE thing this cannot decide: whether the account may hold a
/// further load balancer at all ([`super::LOAD_BALANCER_QUOTA`]) and whether the name is free,
/// which the two creates answer differently — the caller's own with the modelled quota and
/// duplicate-name errors, the service seam by making no load balancer.
pub fn mint_load_balancer<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    store: &mut ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State,
    mut candidate: LoadBalancerRecord,
    family: LoadBalancerFamily,
    endpoint: Option<LoadBalancerEndpoint>,
    zone: &str,
) -> String {
    let id = store.mint_id();
    let type_code = load_balancer_type_code(&candidate.lb_type);
    candidate.arn = ::emulator_server::emulator_arn(
        SERVICE_NAMESPACE,
        &candidate.region,
        &format!("loadbalancer/{type_code}/{}/{id}", candidate.name),
    );
    // The value this load balancer PUBLISHES as its `DNSName` ("the public DNS name of the load
    // balancer"), which is the one value a client is handed to reach it by. WHICH of the two
    // values that is follows from WHO its clients are ([`super::reached_only_from_inside`], and
    // [`super::load_balancer_endpoint`] states the reading in full):
    //
    // * a load balancer every client of which is one INSIDE the emulated network — an internal
    //   one, whose nodes "have only private IP addresses", so it "can route requests only from
    //   clients with access to the VPC for the load balancer" — publishes the NAME Elastic Load
    //   Balancing's own form gives a load balancer of this FAMILY and SCHEME
    //   ([`load_balancer_dns_name`]), because that is the value the member carries and every
    //   client of it resolves the names this emulator publishes ([`super::published_names`]);
    // * one whose clients are OUTSIDE this process publishes the `host:port` of the socket
    //   opened for it ([`super::LoadBalancerEndpoint::authority`]): such a client resolves no
    //   name of this emulator's, and a value it cannot reach is the one thing the address a
    //   client is handed must never be.
    //
    // A load balancer this emulator could open no socket for publishes the NAME either way:
    // there is no address of this process to hand out. The name is kept beside the published
    // value in both cases, and it is what every resolver of this emulator answers with this load
    // balancer's nodes and what its listeners serve a request addressed to
    // ([`crate::service::data_plane`]).
    let published = load_balancer_dns_name(
        &candidate.name,
        candidate.scheme.as_deref(),
        family,
        &store.dns_id(family, &id),
        &candidate.region,
        zone,
    );
    candidate.published_host = published.clone();
    let publishes_its_name = super::reached_only_from_inside(candidate.scheme.as_deref());
    candidate.dns_name = match &endpoint {
        Some(endpoint) if !publishes_its_name => endpoint.authority().to_string(),
        _ => published.clone(),
    };
    // The address this emulator SERVES it at, which is the address a NAME of this emulator's own
    // resolves to: the address the core BOUND the socket on, and nothing at all for an engine
    // that vends no listeners. It is the core's own reading rather than the published spelling,
    // because a resolver answers an address this machine is reached at and never a host some
    // caller stated ([`super::LoadBalancerEndpoint::dialable_authority`]).
    candidate.served_authority = endpoint
        .as_ref()
        .map(|endpoint| endpoint.dialable_authority().to_string())
        .unwrap_or_default();
    candidate.id = id;
    // A load balancer is reached at an ADDRESS inside each subnet it is attached to, and those
    // addresses belong to elastic network interfaces of the account's EC2 inventory: one
    // service-managed interface per subnet, placed where every reader of that inventory sees it
    // ([`super::service_interfaces`]).
    candidate.network_interface_ids = super::place_load_balancer_interfaces(engine, &candidate);

    store
        .name_to_lb_arn
        .insert(candidate.name.clone(), candidate.arn.clone());
    let arn = candidate.arn.clone();
    store.load_balancers.insert(arn.clone(), candidate);
    // The socket now has a load balancer to serve, and its handle is held for as long as that
    // load balancer is: dropping it closes the port. The address it answers on was recorded as
    // one this emulator serves when the socket was opened, so a client of the emulator's own
    // that dials exactly what the control plane answered reaches this load balancer.
    if let Some(endpoint) = endpoint {
        endpoint.serves(&arn);
        // A client of this emulator dials exactly the value the control plane PUBLISHED, so a
        // load balancer that publishes its NAME is recorded at that name as well as at the
        // socket's own address — on the port the scheme such a client speaks implies, since a
        // name carries none ([`super::LoadBalancerEndpoint::answering_as`]).
        if publishes_its_name {
            endpoint.answering_as(&published);
        }
        store.load_balancer_endpoints.insert(arn.clone(), endpoint);
    }
    arn
}

/// The instant a load balancer minted at `now` is owed its move to `active`
/// ([`super::SETTLE_AFTER`]) — the one reading of that span, so a load balancer the caller
/// created and one a service created reach `active` alike.
pub fn load_balancer_active_at(now: SystemTime) -> SystemTime {
    now + super::SETTLE_AFTER
}
