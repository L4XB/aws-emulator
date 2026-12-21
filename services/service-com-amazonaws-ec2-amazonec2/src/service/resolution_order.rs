// SPDX-License-Identifier: CC0-1.0

//! The ORDER an operation resolves the resource its call is OF in, where EC2 resolves it ahead
//! of reporting a `@required` member the request left out.
//!
//! ## The rule this implements
//!
//! A refusal states the FIRST thing the service found wrong, and WHICH of two faults it finds
//! first is part of the contract: a client probing whether a resource is still there has to
//! read "that resource is gone" rather than "your request was malformed", or it fixes a
//! parameter that was never the problem. EC2's recorded refusal of a route search naming a
//! transit gateway route table the account does not hold, sent with no filter at all, is the
//! route table's own `InvalidRouteTableID.NotFound` — so that operation resolves its route
//! table BEFORE it answers for the absent `Filters` member, and both members being `@required`
//! the divergence is one of ORDER rather than of which members a request must carry.
//!
//! The PAGE SIZE is the other member that order is recorded over: the read of an IPAM pool's
//! allocations, sent for a pool the account does not hold AND with a `MaxResults` outside the
//! range its member publishes, is refused with the pool's own `InvalidIpamPoolId.NotFound` — so
//! that read resolves the pool it is OF before it answers for the page size it was asked for,
//! and a caller that fixes the page size is not met by a second, different refusal.
//!
//! ## Where it falls in the sequence
//!
//! In front of dispatch, beside the gates that decide a fact of the REQUEST rather than of one
//! operation's input ([`super::authorization`], [`super::injected_faults`]), because that is
//! the only place where both halves of the order are reachable at once: the framework's own
//! reader refuses an absent `@required` member while it builds the input, so by the time a
//! handler runs there is nothing left to resolve first. The gate reads the request and this
//! service's store and answers the resolution's own refusal; it writes nothing of its own, and
//! the refusal it answers is worded by the SAME `crate::state` constructors the handler answers
//! with, so the two cannot drift apart.
//!
//! ## What it costs a request it is not about
//!
//! One comparison of the routing key for every operation but the one named here, and for that
//! one a single pass over the request's form fields; the store is read only once the request is
//! known to be one the framework would refuse for the absent member.

use aws_smithy_runtime_api::http::Request as RtRequest;
use smithy_server_runtime::Refused;

use crate::scaffolded::Scaffolded;

/// The operation whose recorded refusal resolves its route table ahead of the absent-member
/// report: `SearchTransitGatewayRoutes`, whose `TransitGatewayRouteTableId` and `Filters` are
/// both `@required`
/// (`smithy_query(query="operation",operation="SearchTransitGatewayRoutes")`).
const SEARCH_TRANSIT_GATEWAY_ROUTES: &str = "SearchTransitGatewayRoutes";

/// The form-field prefix ec2Query flattens that operation's `Filters` list into: the member's
/// own wire name followed by the index separator, as a client writes `Filter.1.Name=…`.
const FILTER_FIELD_PREFIX: &str = "Filter.";

/// The field a client sends the route table this search is of under, as the ec2Query wire
/// spells the member. Matched without regard to case, the way this front door reads every
/// request key.
const ROUTE_TABLE_FIELD: &str = "TransitGatewayRouteTableId";

/// The field carrying the `DryRun` flag, whose own verdict this gate never stands in front of.
const DRY_RUN_FIELD: &str = "DryRun";

/// The operation whose recorded refusal resolves the pool it reads the allocations of ahead of
/// the page size it was asked for: `GetIpamPoolAllocations`, whose `MaxResults` publishes the
/// range 1000..100000
/// (`smithy_query(query="operation",operation="GetIpamPoolAllocations")`), so a request asking
/// for a smaller page is one the framework's walk refuses before the handler runs.
const GET_IPAM_POOL_ALLOCATIONS: &str = "GetIpamPoolAllocations";

/// The field a client sends the pool that read is of under, as the ec2Query wire spells the
/// member. Matched without regard to case, the way this front door reads every request key.
const IPAM_POOL_FIELD: &str = "IpamPoolId";

/// The field a client sends that read's page size under, matched the same way: the member whose
/// published `@range` is what the framework's walk refuses ahead of the handler, and so the only
/// refusal this gate stands in front of.
const MAX_RESULTS_FIELD: &str = "MaxResults";

/// The refusal the resolution this request's operation makes FIRST answers, or `None` when
/// nothing about this request needs resolving ahead of the framework's own reader — which is
/// every request but one naming [`SEARCH_TRANSIT_GATEWAY_ROUTES`] with no filter at all.
///
/// `operation` is the operation's own name, which is the routing key the request named and only
/// for a key the routing table serves, so nothing here can be reached by a value the body chose.
pub fn order_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    operation: &str,
    req: &RtRequest,
) -> Option<Refused> {
    if operation != SEARCH_TRANSIT_GATEWAY_ROUTES && operation != GET_IPAM_POOL_ALLOCATIONS {
        return None;
    }
    // The one reading of an ec2Query parameter list this front door's gates share, under the
    // bound they all read it with ([`super::request_parameters`]).
    let fields: Vec<(String, String)> = super::request_parameters::request_parameters(
        req,
        super::request_parameters::MAX_PARAMETERS_READ,
    )
    .map(|(name, value)| (name.into_owned(), value.into_owned()))
    .collect();
    let field = |wanted: &str| {
        fields
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.as_str())
    };
    // "Checks whether you have the required permissions for the action, without actually making
    // the request" (`DryRun`): the flag's verdict is about the CALLER, and each of these
    // operations answers it from its own place in its own sequence, so a dry run is left to the
    // handler whichever operation this is.
    if field(DRY_RUN_FIELD).is_some_and(|value| value.eq_ignore_ascii_case("true")) {
        return None;
    }
    if operation == GET_IPAM_POOL_ALLOCATIONS {
        // ONLY the refusal the framework's walk would give ahead of the handler is pre-empted
        // here: a request whose page size is one this read serves (or that names none at all) is
        // read by the handler itself, which resolves every member of it in its own order, so
        // this gate changes the order of nothing else the request may be wrong about.
        let (smallest, largest) = crate::state::IPAM_POOL_ALLOCATION_PAGE_SIZE_RANGE;
        let page_size = field(MAX_RESULTS_FIELD).and_then(|value| value.trim().parse::<i64>().ok());
        if !page_size.is_some_and(|size| {
            size < i64::from(smallest) || size > i64::from(largest)
        }) {
            return None;
        }
        // A pool the request did not really carry is the member IT is refused for — the
        // absent-member sentence this operation's surface words — so there is nothing to
        // resolve ahead of that refusal.
        let ipam_pool_id = field(IPAM_POOL_FIELD).filter(|value| !value.is_empty())?;
        return refused(unresolved_ipam_pool(engine, ipam_pool_id)?);
    }
    // A request that carries a filter is one the framework's reader builds, so the operation
    // itself resolves everything in its own order and there is nothing to answer here. The name
    // is percent-decoded caller text of any shape, so the prefix is compared over BYTES: a
    // character boundary inside the prefix's width is not an index this may take.
    if fields.iter().any(|(name, _)| {
        name.as_bytes()
            .get(..FILTER_FIELD_PREFIX.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(FILTER_FIELD_PREFIX.as_bytes()))
    }) {
        return None;
    }
    // A route table the request did not really carry is the member IT is refused for — the
    // absent-member sentence this operation's surface words — so there is nothing to resolve
    // ahead of that refusal.
    let route_table_id = field(ROUTE_TABLE_FIELD).filter(|value| !value.is_empty())?;
    refused(unresolved_route_table(engine, route_table_id)?)
}

/// The refusal resolving `route_table_id` gives, or `None` when it resolves.
///
/// The crate's ONE resolution of a request-named route table
/// ([`crate::state::require_known_transit_gateway_route_table`]) — the FORM of the id and then
/// whether the account holds a table under it — which is the very resolution the operation's own
/// handler makes, so the answer given here and the answer given there cannot drift apart.
fn unresolved_route_table<Eng: Send + Sync + 'static>(
    engine: &Eng,
    route_table_id: &str,
) -> Option<Scaffolded<()>> {
    let handle = crate::state::service_state(engine)?;
    let mut store = handle.lock();
    // A move the clock already made due was owed whether or not anybody called, so it is
    // applied before this read, exactly as the handler applies it.
    store.materialize_due_transitions();
    crate::state::require_known_transit_gateway_route_table(&store, route_table_id).err()
}

/// The refusal resolving `ipam_pool_id` gives, or `None` when it resolves.
///
/// The crate's ONE resolution of a request-named IPAM pool
/// ([`crate::state::require_known_ipam_pool`]) — the FORM of the id and then whether the account
/// holds a pool under it — which is the very resolution the operation's own handler makes, so
/// the answer given here and the answer given there cannot drift apart.
fn unresolved_ipam_pool<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ipam_pool_id: &str,
) -> Option<Scaffolded<()>> {
    let handle = crate::state::service_state(engine)?;
    let mut store = handle.lock();
    // A move the clock already made due was owed whether or not anybody called, so it is
    // applied before this read, exactly as the handler applies it.
    store.materialize_due_transitions();
    crate::state::require_known_ipam_pool(&store, ipam_pool_id).err()
}

/// `refusal` as the code and the sentence the caller is answered with.
///
/// Only this service's own coded refusals can be stated this way, which is every refusal the
/// resolution above answers; anything else keeps the framework's own rendering rather than
/// being restated here.
fn refused(refusal: Scaffolded<()>) -> Option<Refused> {
    match refusal {
        Scaffolded::ServiceError(error) => Some(Refused {
            code: error.code.to_string(),
            message: error.message,
        }),
        _ => None,
    }
}
