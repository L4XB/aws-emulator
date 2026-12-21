// SPDX-License-Identifier: CC0-1.0

//! The resources a global network reaches THROUGH a registered transit gateway, as the
//! service that owns them holds them.
//!
//! A transit gateway is not a resource of this service: it is Amazon EC2's. A client creates
//! it with `ec2:CreateTransitGateway` and then registers it with a global network
//! (`RegisterTransitGateway`), and from then on the gateway AND EVERYTHING THAT HANGS OFF IT
//! are part of that global network's network-resource inventory — "Network Manager gets this
//! information by describing the resource using its Describe API call" (`smithy_query
//! shape=NetworkResource` member=Definition). So the records reported here are the ones Amazon
//! EC2 holds, read from THAT service's own store
//! ([`::service_com_amazonaws_ec2_amazonec2::state::service_state`]) rather than from a second
//! copy kept beside the registration — the same way the services of this tree that report
//! another service's resource reach it.
//!
//! What hangs off a transit gateway is every Amazon VPC resource whose own record names it:
//! its ATTACHMENTS ([`TRANSIT_GATEWAY_ATTACHMENT_TYPE`]), its ROUTE TABLES
//! ([`TRANSIT_GATEWAY_ROUTE_TABLE_TYPE`]), the CONNECT PEERS built on its Connect attachments
//! ([`TRANSIT_GATEWAY_CONNECT_PEER_TYPE`]) and the VPN CONNECTIONS terminating on it
//! ([`VPN_CONNECTION_TYPE`]) — five of the six Amazon VPC types
//! `GetNetworkResourcesRequest$ResourceType` enumerates, the gateway itself included. The
//! sixth, a CUSTOMER GATEWAY ([`CUSTOMER_GATEWAY_KIND`]), names no transit gateway of its
//! own, so it hangs off none: a registration is what puts the account and Region its gateway
//! sits in inside the global network, and every customer gateway Amazon EC2 holds there is
//! discovered with it ([`discovered_customer_gateway`]) — which is how a client sees the
//! gateway it is about to associate before any association exists. The customer gateway
//! ASSOCIATION a client later makes with a device reports the same gateway out of the tie this
//! service holds ([`ComAmazonawsNetworkmanagerNetworkmanagerState::network_resources_of`]), and
//! the reader lists the one gateway once ([`merged_inventory`]).
//!
//! Nothing is cached and nothing is stored here: the registration this service holds is the
//! only record it keeps, and every read resolves it against Amazon EC2 again, so a resource
//! that service no longer holds stops being reported at once and one whose tags changed
//! reports the tags it now carries. A registration no gateway of that store answers
//! contributes NOTHING, rather than a record this service made up for it.
//!
//! The same read also answers what a ROUTE ANALYSIS needs of those resources — which route
//! table each attachment is associated with, and what each of those tables routes — so the
//! analysis and the inventory cannot disagree about the routing a global network reaches
//! through its registrations ([`RegisteredGatewayInventory`]).

use super::*;

use ::std::time::Instant;

/// The service that OWNS a transit gateway and everything hanging off it, reached the way
/// every other cross-service read of this tree reaches the store it reports from.
use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
/// See [`ec2_types`].
use ::service_com_amazonaws_ec2_amazonec2::state as ec2_state;

/// One registration of this global network, as the inventory resolves it: the ARN it was
/// registered under, and the Region and gateway id that ARN names.
#[derive(Debug, Clone)]
pub struct RegisteredGateway {
    /// The ARN the registration carries, which is what the resource reports as its
    /// `RegisteredGatewayArn`.
    pub arn: String,
    /// The Region the ARN names, which is the Region the gateway sits in.
    pub region: String,
    /// The gateway id the ARN names.
    pub id: String,
}

impl ComAmazonawsNetworkmanagerNetworkmanagerState {
    /// The transit gateways registered with `global_network_id` whose registration has
    /// SETTLED as of `now`, each with the Region and id its ARN names.
    ///
    /// A registration still `PENDING` ([`TransitGatewayRegistrationRecord::state_at`]) has
    /// not taken effect yet, so the resources reached through it are not part of the
    /// inventory until it reads `AVAILABLE`: a client that polls the inventory after
    /// registering sees the gateway appear when the registration does.
    ///
    /// An ARN that names no Region, or no gateway, is left out: there is nothing to resolve
    /// it against (see [`registered_gateway_resources`]).
    pub fn registered_gateways_of(
        &self,
        global_network_id: &str,
        now: SystemTime,
    ) -> Vec<RegisteredGateway> {
        self.transit_gateway_registrations
            .values()
            .filter(|record| {
                record.global_network_id == global_network_id
                    && record.state_at(now) == STATE_AVAILABLE
            })
            .filter_map(|record| {
                let region =
                    ec2_resource_region(&record.transit_gateway_arn, TRANSIT_GATEWAY_TYPE)?;
                Some(RegisteredGateway {
                    arn: record.transit_gateway_arn.clone(),
                    region: region.to_string(),
                    id: arn_resource_id(&record.transit_gateway_arn).to_string(),
                })
            })
            .collect()
    }
}

/// Whether the service that OWNS transit gateway Connect peers holds the peer `peer_id`.
///
/// A Connect peer is created by `ec2:CreateTransitGatewayConnectPeer` and is that service's
/// record, exactly as a transit gateway is, so whether one EXISTS is answered by reading THAT
/// store ([`ec2_state::service_state`]) and never by a second copy kept here: a peer that
/// service no longer holds stops existing for this one at once. A peer whose deletion has
/// already been asked for is on its way out and counts as held by nobody
/// ([`ec2_state::transit_gateway_connect_peer_is_deleting`]), the same reading the inventory
/// of a registered gateway makes of the peers hanging off it.
///
/// FAIL-CLOSED, like [`registered_gateway_inventory`]: when the store that owns Connect peers
/// cannot be reached, no peer can be shown to exist, so nothing is tied to one.
///
/// `peer_id` is the ID that store holds the peer under — the one a caller's ARN names
/// ([`arn_resource_id`]) — and that id is the whole question asked here: WHICH global network
/// can reach a peer that exists, and so whether the Region and account its ARN carries are
/// ones a registration of that global network could have created it in, is the caller's own
/// precondition ([`ComAmazonawsNetworkmanagerNetworkmanagerState::carries_transit_gateway_in`])
/// and is judged there rather than twice.
pub fn holds_transit_gateway_connect_peer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    peer_id: &str,
) -> bool {
    let Some(state) = ec2_state::service_state(engine) else {
        // At `warn`: a tie to a Connect peer cannot be judged when the store that owns
        // Connect peers is unavailable, and that IS why the peer reads as missing.
        ::tracing::warn!(
            "the store that owns transit gateway Connect peers is unavailable, so no peer can \
             be shown to exist"
        );
        return false;
    };
    let held = state.lock();
    held.transit_gateway_connect_peers
        .get(peer_id)
        .is_some_and(|record| !ec2_state::transit_gateway_connect_peer_is_deleting(&record.view))
}

/// One route of one route table of a registered transit gateway, as the service that owns the
/// table answers it: the prefix it matches, the state it is in, and the attachments it is
/// carried over.
///
/// The three facts a routing PATH through that gateway is decided by (see
/// [`RegisteredGatewayInventory::route_towards`]), and nothing else: a route this service
/// never stores is read from that table's own answer every time it is needed.
#[derive(Debug, Clone)]
pub struct GatewayRoute {
    /// The prefix the route matches, as the table names it.
    pub destination_cidr_block: String,
    /// The route's state, a member of the owning service's `TransitGatewayRouteState`
    /// (`active`, `blackhole`).
    pub state: String,
    /// The attachments the route is carried over, by attachment id.
    pub attachment_ids: Vec<String>,
}

/// Everything a global network reaches through its registered transit gateways, as the
/// services that own those resources held them at ONE instant.
///
/// One read answers both of the questions this service asks of them, so the two cannot
/// disagree: the network-resource inventory reports [`Self::resources`], and a route analysis
/// walks the associations and routes beside them ([`Self::route_table_of`],
/// [`Self::route_towards`]).
#[derive(Debug, Default, Clone)]
pub struct RegisteredGatewayInventory {
    /// The network resources reached through the registrations, keyed by
    /// [`network_resource_key`] so they merge into the global network's inventory in the same
    /// order every other resource of it is listed in.
    pub resources: BTreeMap<String, NetworkResource>,
    /// The route table each attachment whose association is IN FORCE belongs to, by
    /// attachment id — "You can associate only one route table with an attachment"
    /// (`AssociateTransitGatewayRouteTable`), so at most one per attachment.
    pub associated_route_tables: BTreeMap<String, String>,
    /// The routes each of those route tables holds, by route table id.
    pub route_tables: BTreeMap<String, Vec<GatewayRoute>>,
}

impl RegisteredGatewayInventory {
    /// The resources as a reader of the inventory lists them: one entry per resource, keyed
    /// by [`network_resource_key`].
    pub fn into_resources(self) -> Vec<(String, NetworkResource)> {
        self.resources.into_iter().collect()
    }

    /// The resource of type `resource_type` with the id `resource_id`, or `None` where the
    /// registrations reach none.
    pub fn resource(&self, resource_type: &str, resource_id: &str) -> Option<&NetworkResource> {
        self.resources
            .get(&network_resource_key(resource_type, resource_id))
    }

    /// The route table the attachment `attachment_id` is associated with, or `None` for one
    /// whose association is not in force — an attachment with no route table of its own
    /// carries traffic nowhere ([`REASON_TRANSIT_GATEWAY_ATTACHMENT_STABLE_ROUTE_TABLE_NOT_FOUND`]).
    pub fn route_table_of(&self, attachment_id: &str) -> Option<&str> {
        self.associated_route_tables
            .get(attachment_id)
            .map(String::as_str)
    }

    /// The route the route table `route_table_id` sends traffic for `destination` over, where
    /// `destination` is the address the analysis is run towards and `towards_attachment` the
    /// attachment it is run towards.
    ///
    /// A route table forwards one address over its MOST SPECIFIC route whose prefix holds it
    /// — the longest-prefix match every IP router makes — so an address is answered by that
    /// one route and by no other. An analysis that names no address at all names its
    /// destination only by attachment, so the table's most specific route REACHING that
    /// attachment is the one it would be forwarded over.
    pub fn route_towards(
        &self,
        route_table_id: &str,
        destination: Option<&str>,
        towards_attachment: Option<&str>,
    ) -> Option<&GatewayRoute> {
        let held = self.route_tables.get(route_table_id)?;
        let selects = |route: &GatewayRoute| match destination.and_then(prefix) {
            Some(address) => prefix(&route.destination_cidr_block)
                .is_some_and(|block| block.contains(&address)),
            None => towards_attachment
                .is_some_and(|attachment| route.attachment_ids.iter().any(|held| held == attachment)),
        };
        held.iter()
            .filter(|route| selects(route))
            .max_by_key(|route| {
                prefix(&route.destination_cidr_block).map_or(0, |block| block.prefix_len())
            })
    }
}

/// The network resources the registrations `gateways` reach, as of `now` — the inventory half
/// of [`registered_gateway_inventory`], for the readers that report the resources themselves.
pub fn registered_gateway_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    gateways: &[RegisteredGateway],
    now: SystemTime,
) -> Vec<(String, NetworkResource)> {
    registered_gateway_inventory(engine, gateways, now).into_resources()
}

/// Everything the registrations `gateways` reach, as the services that own it hold it at
/// `now`.
///
/// One entry per resource those services still hold a record for, typed as the Amazon VPC
/// resource type it is: its id and ARN as the owning service spells them, the account it says
/// owns the gateway they hang off, the Region the registration's ARN names, the tags it holds
/// for them, and `Definition` the JSON of its own description of each ([`gateway_definition`]
/// and its siblings). `RegisteredGatewayArn` is the ARN the registration was made under, which
/// is what makes every one of them reachable through the `RegisteredGatewayArn` filter of a
/// read.
///
/// FAIL-CLOSED: a gateway that store does not hold contributes nothing, so a gateway this
/// service cannot show to exist is never reported as a resource of the global network, and
/// neither is anything that would hang off it. The customer gateways a registration covers hang
/// off no gateway and are that store's OWN records, so they are reported out of it whatever it
/// holds for the gateway itself ([`discovered_customer_gateways`]). This writes nothing, to
/// either store.
pub fn registered_gateway_inventory<Eng: Send + Sync + 'static>(
    engine: &Eng,
    gateways: &[RegisteredGateway],
    now: SystemTime,
) -> RegisteredGatewayInventory {
    let mut inventory = RegisteredGatewayInventory::default();
    if gateways.is_empty() {
        return inventory;
    }
    let Some(state) = ec2_state::service_state(engine) else {
        // At `warn`: the inventory of a global network that holds registrations cannot
        // report them when the store that owns transit gateways cannot be reached, and that
        // IS why a registered gateway is missing from the answer.
        ::tracing::warn!(
            "the store that owns transit gateways is unavailable, so the gateways registered \
             with a global network are not reported"
        );
        return inventory;
    };
    let held = state.lock();
    // The owning service's own clock: Amazon EC2 owes a resource it answered in a transient
    // state the move to its terminal one, and materialises it on its own next call, so a read
    // taken before that call reports the state that move is owed AT rather than the one the
    // record still carries.
    let settled = Instant::now();
    for registration in gateways {
        reached_through(&held, registration, now, settled, &mut inventory);
    }
    // The customer gateways the registrations cover hang off no gateway of their own, so they
    // are discovered beside what the gateways reach rather than through one of them.
    discovered_customer_gateways(&held, gateways, settled, &mut inventory);
    inventory
}

/// Merge everything the registration `registration` reaches into `inventory`.
///
/// Everything whose own record names this gateway: the gateway, its attachments, its route
/// tables with the routes each holds, the Connect peers of its Connect attachments, and the
/// VPN connections terminating on it. A gateway the owning store does not hold reaches
/// nothing at all. The customer gateways the registration covers name no gateway, so they are
/// not reached here ([`discovered_customer_gateways`]).
fn reached_through(
    held: &ec2_state::ComAmazonawsEc2Amazonec2State,
    registration: &RegisteredGateway,
    now: SystemTime,
    settled: Instant,
    inventory: &mut RegisteredGatewayInventory,
) {
    let Some(gateway) = held.transit_gateways.get(&registration.id) else {
        return;
    };
    let state_owed = held
        .transit_gateway_available_at
        .get(&registration.id)
        .is_some_and(|due| settled >= *due);
    let account = gateway
        .owner_id
        .clone()
        .unwrap_or_else(|| ::engine::emulator_account_id().to_string());
    inventory.resources.insert(
        network_resource_key(TRANSIT_GATEWAY_TYPE, &registration.id),
        gateway_resource(gateway, state_owed, registration, now),
    );

    // The attachments of this gateway, each with the route table association it has: the
    // association is what decides which table carries the attachment's traffic, so it is read
    // here, beside the attachment it belongs to.
    let mut attachments: BTreeSet<String> = BTreeSet::new();
    for attachment_id in held.transit_gateway_attachments_of(&registration.id) {
        let Some(record) = held.transit_gateway_attachments.get(attachment_id) else {
            continue;
        };
        attachments.insert(attachment_id.to_string());
        let state = reported_state(record.view.state(), record.pending.as_ref(), settled);
        let association = held.transit_gateway_route_table_association_of_attachment(attachment_id);
        let association_state = association.map(|association| {
            reported_state(
                Some(association.state.as_str()),
                association.pending.as_ref(),
                settled,
            )
        });
        if let (Some(association), Some(state)) = (association, association_state.as_ref()) {
            // "The state of the route table association is not associated"
            // (`RouteAnalysisCompletionReasonCode$TRANSIT_GATEWAY_ATTACHMENT_STABLE_ROUTE_TABLE_NOT_FOUND`):
            // an association still being made carries nothing yet, so the attachment has no
            // route table until it is in force.
            if state.as_deref() == Some(ec2_state::TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED) {
                inventory.associated_route_tables.insert(
                    attachment_id.to_string(),
                    association.transit_gateway_route_table_id.clone(),
                );
            }
        }
        let definition = attachment_definition(
            attachment_id,
            record,
            state.as_deref(),
            association,
            association_state.flatten().as_deref(),
            &account,
        );
        inventory.resources.insert(
            network_resource_key(TRANSIT_GATEWAY_ATTACHMENT_TYPE, attachment_id),
            reached_resource(
                TRANSIT_GATEWAY_ATTACHMENT_TYPE,
                attachment_id,
                registration,
                &account,
                record.view.tags().map(Vec::as_slice).unwrap_or_default(),
                definition,
                now,
            ),
        );
    }

    // The route tables of this gateway, each with the routes it holds — that table's own
    // answer to "what is in this route table", so a route reported here is one the owning
    // service reports too.
    for (route_table_id, route_table) in held
        .transit_gateway_route_tables
        .iter()
        .filter(|(_, table)| table.transit_gateway_id.as_deref() == Some(registration.id.as_str()))
    {
        inventory.route_tables.insert(
            route_table_id.clone(),
            held.transit_gateway_route_set(route_table_id)
                .into_iter()
                .map(|(destination, route)| GatewayRoute {
                    destination_cidr_block: destination,
                    state: route.state.unwrap_or_default(),
                    attachment_ids: route
                        .transit_gateway_attachments
                        .iter()
                        .flatten()
                        .filter_map(|attachment| attachment.transit_gateway_attachment_id.clone())
                        .collect(),
                })
                .collect(),
        );
        // A table a create answered `pending` is owed `available`; the DEFAULT table of a
        // gateway comes up with the gateway itself, so the instant owed to it is the
        // gateway's.
        let table_owed = held
            .transit_gateway_route_table_available_at
            .get(route_table_id)
            .or_else(|| held.transit_gateway_available_at.get(&registration.id))
            .is_some_and(|due| settled >= *due);
        inventory.resources.insert(
            network_resource_key(TRANSIT_GATEWAY_ROUTE_TABLE_TYPE, route_table_id),
            reached_resource(
                TRANSIT_GATEWAY_ROUTE_TABLE_TYPE,
                route_table_id,
                registration,
                &account,
                route_table.tags.as_deref().unwrap_or_default(),
                route_table_definition(route_table_id, route_table, table_owed),
                now,
            ),
        );
    }

    // The Connect peers built on this gateway's Connect attachments: a peer names the
    // attachment it is carried over ("Creates a Connect peer for a specified transit gateway
    // Connect attachment"), which is how it is resolved to the gateway.
    for (peer_id, record) in held.transit_gateway_connect_peers.iter().filter(|(_, peer)| {
        peer.view
            .transit_gateway_attachment_id
            .as_deref()
            .is_some_and(|attachment_id| attachments.contains(attachment_id))
            && !ec2_state::transit_gateway_connect_peer_is_deleting(&peer.view)
    }) {
        let state = reported_state(record.view.state.as_deref(), record.pending.as_ref(), settled);
        inventory.resources.insert(
            network_resource_key(TRANSIT_GATEWAY_CONNECT_PEER_TYPE, peer_id),
            reached_resource(
                TRANSIT_GATEWAY_CONNECT_PEER_TYPE,
                peer_id,
                registration,
                &account,
                record.view.tags.as_deref().unwrap_or_default(),
                connect_peer_definition(peer_id, &record.view, state.as_deref()),
                now,
            ),
        );
    }

    // The VPN connections terminating on this gateway, which name it themselves
    // (`VpnConnection$TransitGatewayId`). One the owning service reports `deleted` terminates
    // on nothing any more, so it is not reached through the registration.
    for (vpn_connection_id, record) in held.vpn_connections.iter().filter(|(_, connection)| {
        connection.view.transit_gateway_id.as_deref() == Some(registration.id.as_str())
            && connection.state() != ec2_state::VPN_STATE_DELETED
    }) {
        let state = reported_state(record.view.state.as_deref(), record.pending.as_ref(), settled);
        inventory.resources.insert(
            network_resource_key(VPN_CONNECTION_TYPE, vpn_connection_id),
            reached_resource(
                VPN_CONNECTION_TYPE,
                vpn_connection_id,
                registration,
                &account,
                record.view.tags.as_deref().unwrap_or_default(),
                vpn_connection_definition(vpn_connection_id, &record.view, state.as_deref()),
                now,
            ),
        );
    }
}

/// Merge the CUSTOMER GATEWAYS the registrations `gateways` cover into `inventory`.
///
/// A customer gateway is Amazon EC2's record of a device the CUSTOMER operates: it names no
/// transit gateway at all, so it hangs off none and is reached through none
/// ([`reached_through`]). What a live registration brings into a global network is the account
/// and Region its ARN names, and every customer gateway the owning store holds there is part of
/// that global network's inventory until the last registration goes — which is why these are
/// resolved per REGISTRATION and not per gateway record: whether that service still holds the
/// gateway a registration names bears on the gateway and on what hangs off it, not on the
/// customer's own devices, and every entry here IS a record that service answers for.
///
/// A gateway it reports [`ec2_state::VPN_STATE_DELETED`] is the record of one that is gone, so
/// it is reported no more — the same reading the VPN connections of a gateway are selected by.
/// Where two registrations cover the same gateway, the first of them states it: a resource is
/// listed once, and its ARN reads the same either way.
fn discovered_customer_gateways(
    held: &ec2_state::ComAmazonawsEc2Amazonec2State,
    gateways: &[RegisteredGateway],
    settled: Instant,
    inventory: &mut RegisteredGatewayInventory,
) {
    for registration in gateways {
        for customer_gateway_id in held
            .customer_gateways
            .iter()
            .filter(|(_, gateway)| {
                reported_state(
                    gateway.view.state.as_deref(),
                    gateway.pending.as_ref(),
                    settled,
                )
                .as_deref()
                    != Some(ec2_state::VPN_STATE_DELETED)
            })
            .map(|(customer_gateway_id, _)| customer_gateway_id)
        {
            inventory
                .resources
                .entry(network_resource_key(
                    CUSTOMER_GATEWAY_KIND,
                    customer_gateway_id,
                ))
                .or_insert_with(|| {
                    discovered_customer_gateway(customer_gateway_id, registration)
                });
        }
    }
}

/// The modelled `NetworkResource` for the customer gateway `customer_gateway_id` the
/// registration `registration` covers: its type, its id and its ARN, beside the registration it
/// is discovered through and the account and Region that registration's ARN names.
///
/// Those three reference members are what make a discovered gateway reachable through the
/// `RegisteredGatewayArn`, `AccountId` and `AwsRegion` filters of a read, which select on the
/// member the answer itself reports. What the gateway's own record holds — the customer device's
/// outside address, its ASN, its name, its tags — is NOT reported: a recorded listing of a
/// customer gateway carries its `ResourceArn`, `ResourceId` and `ResourceType` and no
/// description of the device at all, the same three members the gateway an ASSOCIATION reports
/// carries ([`ComAmazonawsNetworkmanagerNetworkmanagerState::network_resources_of`]). The ARN is
/// the one Amazon VPC publishes for that id in the partition, Region and account the
/// registration's own ARN names ([`reached_resource_arn`]).
fn discovered_customer_gateway(
    customer_gateway_id: &str,
    registration: &RegisteredGateway,
) -> NetworkResource {
    NetworkResource {
        registered_gateway_arn: Some(registration.arn.clone()),
        aws_region: Some(registration.region.clone()),
        account_id: Some(
            arn_account_id(&registration.arn)
                .unwrap_or(::engine::emulator_account_id())
                .to_string(),
        ),
        resource_type: Some(CUSTOMER_GATEWAY_KIND.to_string()),
        resource_id: Some(customer_gateway_id.to_string()),
        resource_arn: Some(reached_resource_arn(
            &registration.arn,
            CUSTOMER_GATEWAY_KIND,
            customer_gateway_id,
        )),
        ..NetworkResource::default()
    }
}

/// The WHOLE network-resource inventory of one global network: the resources it holds itself
/// (`held`) merged with the ones it reaches through its registrations (`reached`), as one
/// listing in [`network_resource_key`] order holding one entry per resource.
///
/// A resource BOTH halves report is ONE resource of the global network and is listed, and
/// counted, once: a customer gateway sits in the account a registration covers and may carry an
/// association with a device of the same global network, and either way the global network holds
/// that one gateway. Its entry is what the two halves together know of it
/// ([`stated_by_both`]), so a client polling across an association sees one record gain members
/// rather than two records, or one that loses them.
pub fn merged_inventory(
    held: Vec<(String, NetworkResource)>,
    reached: Vec<(String, NetworkResource)>,
) -> Vec<(String, NetworkResource)> {
    let mut merged: BTreeMap<String, NetworkResource> = held.into_iter().collect();
    for (key, resource) in reached {
        match merged.remove(&key) {
            Some(stated) => merged.insert(key, stated_by_both(stated, resource)),
            None => merged.insert(key, resource),
        };
    }
    merged.into_iter().collect()
}

/// One network resource as the two halves of the inventory together state it: every member the
/// half this service holds the tie for (`held`) states, and for each member it states none, the
/// one the half resolved against the service that OWNS the resource (`reached`) states.
///
/// The tie's own members win because they are what this service was ASKED to hold — the ARN a
/// client named a gateway by, and the metadata stored under it — while everything only the
/// owning service knows (the Region, the owning account, the registration it is reached through,
/// its description and its tags) comes from the half that read that service.
fn stated_by_both(held: NetworkResource, reached: NetworkResource) -> NetworkResource {
    NetworkResource {
        registered_gateway_arn: held
            .registered_gateway_arn
            .or(reached.registered_gateway_arn),
        core_network_id: held.core_network_id.or(reached.core_network_id),
        aws_region: held.aws_region.or(reached.aws_region),
        account_id: held.account_id.or(reached.account_id),
        resource_type: held.resource_type.or(reached.resource_type),
        resource_id: held.resource_id.or(reached.resource_id),
        resource_arn: held.resource_arn.or(reached.resource_arn),
        definition: held.definition.or(reached.definition),
        definition_timestamp: held.definition_timestamp.or(reached.definition_timestamp),
        tags: held.tags.or(reached.tags),
        metadata: held.metadata.or(reached.metadata),
    }
}

/// The state the owning service REPORTS for a record as of `settled`: the state the clock owes
/// it where that move has already fallen due, and the state the record still carries
/// otherwise.
///
/// The one reading of an owed move this module makes, so every kind reached through a
/// registration is reported in the state its own describe would report rather than in the one
/// its record happens to still hold. Nothing is written: the move stays owed until the owning
/// service's own next call materialises it.
fn reported_state(
    held: Option<&str>,
    pending: Option<&ec2_state::PendingStateMove>,
    settled: Instant,
) -> Option<String> {
    match pending.filter(|move_owed| settled >= move_owed.due_at) {
        Some(move_owed) => Some(move_owed.to.clone()),
        None => held.map(str::to_string),
    }
}

/// The modelled `NetworkResource` for one resource reached through `registration`, as of
/// `now`.
///
/// Every member comes from the record the owning service holds or from the registration this
/// service holds: the type and id that service spells, the ARN of that id in the partition,
/// Region and account the registration's own ARN names ([`reached_resource_arn`]), the account
/// that owns the gateway it hangs off, the Region the registration names, and the tags it
/// holds. `CoreNetworkId` is absent: a resource reached through a registration hangs off the
/// GLOBAL network, not off a core network.
fn reached_resource(
    resource_type: &str,
    resource_id: &str,
    registration: &RegisteredGateway,
    account_id: &str,
    tags: &[ec2_types::Tag],
    definition: Option<String>,
    now: SystemTime,
) -> NetworkResource {
    NetworkResource {
        registered_gateway_arn: Some(registration.arn.clone()),
        core_network_id: None,
        aws_region: Some(registration.region.clone()),
        account_id: Some(account_id.to_string()),
        resource_type: Some(resource_type.to_string()),
        resource_id: Some(resource_id.to_string()),
        resource_arn: Some(reached_resource_arn(
            &registration.arn,
            resource_type,
            resource_id,
        )),
        definition,
        // "The time that the resource definition was retrieved"
        // (`smithy_query shape=NetworkResource`): the definition is that store's description
        // as this call read it, so the instant is this call's.
        definition_timestamp: Some(epoch_seconds(now)),
        tags: Some(reached_tags(tags)),
        metadata: None,
    }
}

/// The ARN of the resource `resource_type`/`resource_id` that hangs off the transit gateway
/// `gateway_arn` names.
///
/// Everything hanging off a gateway sits in the same partition, Region and account as the
/// gateway itself, and every Amazon VPC ARN reads
/// `arn:<partition>:ec2:<region>:<account>:<type>/<id>` (`smithy_query shape=VpcArn`), so the
/// ARN is that gateway's with its own resource segment in place. The gateway's ARN is the one
/// the REGISTRATION carries and is known to read that way
/// ([`ComAmazonawsNetworkmanagerNetworkmanagerState::registered_gateways_of`] resolves its
/// Region before the registration reaches this module); a string without a resource segment at
/// all would leave nothing to replace, so the ARN is then the type and id alone rather than a
/// gateway's ARN with another resource's id.
fn reached_resource_arn(gateway_arn: &str, resource_type: &str, resource_id: &str) -> String {
    match gateway_arn.rsplit_once(':') {
        Some((prefix, _)) => format!("{prefix}:{resource_type}/{resource_id}"),
        None => format!("{resource_type}/{resource_id}"),
    }
}

/// The tags of a resource reached through a registration, as the modelled `TagList` of this
/// service carries them, in the order the owning service holds them.
fn reached_tags(tags: &[ec2_types::Tag]) -> Vec<Tag> {
    tags.iter()
        .map(|tag| Tag {
            key: tag.key.clone(),
            value: tag.value.clone(),
        })
        .collect()
}

/// The gateway's tags as the modelled `TagList` of this service carries them, in the order
/// Amazon EC2 holds them.
fn gateway_tags(gateway: &ec2_types::TransitGateway) -> Vec<Tag> {
    reached_tags(gateway.tags.as_deref().unwrap_or_default())
}

/// The modelled `NetworkResource` for the registered gateway `gateway`, as of `now`.
///
/// Every member comes from the record Amazon EC2 holds or from the registration this service
/// holds: the id and ARN that service spells, the owning account it reports (a gateway may be
/// owned by another account of the organization, which is why it is not this emulator's own),
/// the Region the registration's ARN names, and the tags it holds. `CoreNetworkId` is absent:
/// a registered gateway hangs off the GLOBAL network, not off a core network.
fn gateway_resource(
    gateway: &ec2_types::TransitGateway,
    state_owed: bool,
    registration: &RegisteredGateway,
    now: SystemTime,
) -> NetworkResource {
    NetworkResource {
        registered_gateway_arn: Some(registration.arn.clone()),
        core_network_id: None,
        aws_region: Some(registration.region.clone()),
        account_id: Some(
            gateway
                .owner_id
                .clone()
                .unwrap_or_else(|| ::engine::emulator_account_id().to_string()),
        ),
        resource_type: Some(TRANSIT_GATEWAY_TYPE.to_string()),
        resource_id: Some(
            gateway
                .transit_gateway_id
                .clone()
                .unwrap_or_else(|| registration.id.clone()),
        ),
        resource_arn: Some(
            gateway
                .transit_gateway_arn
                .clone()
                .unwrap_or_else(|| registration.arn.clone()),
        ),
        definition: gateway_definition(gateway, state_owed),
        // "The time that the resource definition was retrieved"
        // (`smithy_query shape=NetworkResource`): the definition is that store's description
        // as this call read it, so the instant is this call's.
        definition_timestamp: Some(epoch_seconds(now)),
        tags: Some(gateway_tags(gateway)),
        metadata: None,
    }
}

/// A description under construction: the members of one resource as the service that OWNS it
/// names them, in the order its own model declares them, each under the lower-camel spelling
/// that service's wire carries it under, and a member it holds nothing for left out.
///
/// "Information about the resource, in JSON format. Network Manager gets this information by
/// describing the resource using its Describe API call" (`smithy_query shape=NetworkResource`
/// member=Definition), so a definition holds what the owning service holds about the resource
/// and nothing this service decided — which is why every definition below is built through
/// this one writer rather than through this service's own PascalCase codec.
#[derive(Debug, Default)]
struct Described(::serde_json::Map<String, ::serde_json::Value>);

impl Described {
    /// Hold `value` under `key`, or nothing at all where the record holds none.
    fn put(&mut self, key: &str, value: Option<impl Into<::serde_json::Value>>) {
        if let Some(value) = value {
            self.0.insert(key.to_string(), value.into());
        }
    }

    /// The description as the JSON a `Definition` carries, or `None` where the codec could
    /// not render it.
    fn json(self) -> Option<String> {
        ::serde_json::to_string(&::serde_json::Value::Object(self.0)).ok()
    }
}

/// The tags of a resource as its own description states them: the list the owning service
/// holds, the EMPTY one included, because a description states a resource with no tags as an
/// empty list rather than as a missing member.
fn described_tags(tags: &[ec2_types::Tag]) -> ::serde_json::Value {
    ::serde_json::Value::Array(
        tags.iter()
            .map(|tag| {
                ::serde_json::json!({
                    "key": tag.key.clone().unwrap_or_default(),
                    "value": tag.value.clone().unwrap_or_default(),
                })
            })
            .collect(),
    )
}

/// The JSON a `NetworkResource$Definition` carries for one ATTACHMENT of a registered transit
/// gateway: Amazon EC2's own description of it, member for member as
/// `DescribeTransitGatewayAttachments` reports an attachment of any kind — the attachment and
/// the gateway it is on, the resource it attaches with that resource's type and owner, the
/// state it is in and the route table association it has.
///
/// Like [`gateway_definition`], the creation time is not part of the description: the one
/// instant this inventory reports for a resource is `NetworkResource$DefinitionTimestamp`, the
/// instant the definition was retrieved.
fn attachment_definition(
    attachment_id: &str,
    record: &ec2_state::TransitGatewayAttachmentRecord,
    state: Option<&str>,
    association: Option<&ec2_state::TransitGatewayRouteTableAssociationRecord>,
    association_state: Option<&str>,
    gateway_account_id: &str,
) -> Option<String> {
    let mut described = Described::default();
    described.put("transitGatewayAttachmentId", Some(attachment_id.to_string()));
    described.put(
        "transitGatewayId",
        record.view.transit_gateway_id().map(str::to_string),
    );
    // "The ID of the Amazon Web Services account that owns the transit gateway"
    // (`TransitGatewayAttachment$TransitGatewayOwnerId`), read off the attachment for the one
    // kind that records it and off the gateway for every other, so the two reports of one
    // gateway's owner cannot disagree.
    described.put(
        "transitGatewayOwnerId",
        Some(
            record
                .view
                .transit_gateway_owner_id()
                .unwrap_or(gateway_account_id)
                .to_string(),
        ),
    );
    described.put(
        "resourceOwnerId",
        record.view.resource_owner_id().map(str::to_string),
    );
    described.put(
        "resourceType",
        Some(record.view.resource_type().to_string()),
    );
    described.put("resourceId", record.view.resource_id().map(str::to_string));
    described.put("state", state.map(str::to_string));
    described.put(
        "association",
        association.map(|association| {
            let mut stated = Described::default();
            stated.put(
                "transitGatewayRouteTableId",
                Some(association.transit_gateway_route_table_id.clone()),
            );
            stated.put("state", association_state.map(str::to_string));
            ::serde_json::Value::Object(stated.0)
        }),
    );
    described.put(
        "tags",
        Some(described_tags(
            record.view.tags().map(Vec::as_slice).unwrap_or_default(),
        )),
    );
    described.json()
}

/// The JSON a `NetworkResource$Definition` carries for one ROUTE TABLE of a registered transit
/// gateway: Amazon EC2's own description of it, member for member as
/// `DescribeTransitGatewayRouteTables` reports one. `state_owed` says whether the `available`
/// move its clock owes the table has fallen due, which is the state its own describe would
/// report.
fn route_table_definition(
    route_table_id: &str,
    route_table: &ec2_types::TransitGatewayRouteTable,
    state_owed: bool,
) -> Option<String> {
    let mut described = Described::default();
    described.put(
        "transitGatewayRouteTableId",
        Some(route_table_id.to_string()),
    );
    described.put("transitGatewayId", route_table.transit_gateway_id.clone());
    described.put(
        "state",
        route_table.state.clone().map(|state| {
            if state_owed && state == ec2_state::TRANSIT_GATEWAY_ROUTE_TABLE_STATE_PENDING {
                ec2_state::TRANSIT_GATEWAY_ROUTE_TABLE_STATE_AVAILABLE.to_string()
            } else {
                state
            }
        }),
    );
    described.put(
        "defaultAssociationRouteTable",
        route_table.default_association_route_table,
    );
    described.put(
        "defaultPropagationRouteTable",
        route_table.default_propagation_route_table,
    );
    described.put(
        "tags",
        Some(described_tags(
            route_table.tags.as_deref().unwrap_or_default(),
        )),
    );
    described.json()
}

/// The JSON a `NetworkResource$Definition` carries for one CONNECT PEER of a registered
/// transit gateway: Amazon EC2's own description of it, member for member as
/// `DescribeTransitGatewayConnectPeers` reports one, the peering's own configuration included.
fn connect_peer_definition(
    peer_id: &str,
    peer: &ec2_types::TransitGatewayConnectPeer,
    state: Option<&str>,
) -> Option<String> {
    let mut described = Described::default();
    described.put(
        "transitGatewayAttachmentId",
        peer.transit_gateway_attachment_id.clone(),
    );
    described.put("transitGatewayConnectPeerId", Some(peer_id.to_string()));
    described.put("state", state.map(str::to_string));
    described.put(
        "connectPeerConfiguration",
        peer.connect_peer_configuration.as_ref().map(|configuration| {
            let mut stated = Described::default();
            stated.put(
                "transitGatewayAddress",
                configuration.transit_gateway_address.clone(),
            );
            stated.put("peerAddress", configuration.peer_address.clone());
            stated.put(
                "insideCidrBlocks",
                Some(::serde_json::json!(configuration
                    .inside_cidr_blocks
                    .clone()
                    .unwrap_or_default())),
            );
            stated.put("protocol", configuration.protocol.clone());
            stated.put(
                "bgpConfigurations",
                Some(::serde_json::Value::Array(
                    configuration
                        .bgp_configurations
                        .iter()
                        .flatten()
                        .map(|bgp| {
                            let mut peering = Described::default();
                            peering.put("transitGatewayAsn", bgp.transit_gateway_asn);
                            peering.put("peerAsn", bgp.peer_asn);
                            peering
                                .put("transitGatewayAddress", bgp.transit_gateway_address.clone());
                            peering.put("peerAddress", bgp.peer_address.clone());
                            peering.put("bgpStatus", bgp.bgp_status.clone());
                            ::serde_json::Value::Object(peering.0)
                        })
                        .collect(),
                )),
            );
            ::serde_json::Value::Object(stated.0)
        }),
    );
    described.put(
        "tags",
        Some(described_tags(peer.tags.as_deref().unwrap_or_default())),
    );
    described.json()
}

/// The JSON a `NetworkResource$Definition` carries for one VPN CONNECTION terminating on a
/// registered transit gateway: Amazon EC2's own description of it, member for member as
/// `DescribeVpnConnections` reports one, MINUS the device configuration — "The results include
/// information from the corresponding Describe call for the resource, minus any sensitive
/// information such as pre-shared keys" (`smithy_query query="doc"
/// shape="GetNetworkResources"`), and that configuration is where a connection's pre-shared
/// keys are.
fn vpn_connection_definition(
    vpn_connection_id: &str,
    connection: &ec2_types::VpnConnection,
    state: Option<&str>,
) -> Option<String> {
    let mut described = Described::default();
    described.put("vpnConnectionId", Some(vpn_connection_id.to_string()));
    described.put("state", state.map(str::to_string));
    described.put("customerGatewayId", connection.customer_gateway_id.clone());
    described.put("category", connection.category.clone());
    described.put("vpnGatewayId", connection.vpn_gateway_id.clone());
    described.put("transitGatewayId", connection.transit_gateway_id.clone());
    described.put("coreNetworkArn", connection.core_network_arn.clone());
    described.put(
        "coreNetworkAttachmentArn",
        connection.core_network_attachment_arn.clone(),
    );
    described.put(
        "gatewayAssociationState",
        connection.gateway_association_state.clone(),
    );
    described.put("type", connection.r#type.clone());
    described.put(
        "routes",
        Some(::serde_json::Value::Array(
            connection
                .routes
                .iter()
                .flatten()
                .map(|route| {
                    let mut stated = Described::default();
                    stated.put(
                        "destinationCidrBlock",
                        route.destination_cidr_block.clone(),
                    );
                    stated.put("source", route.source.clone());
                    stated.put("state", route.state.clone());
                    ::serde_json::Value::Object(stated.0)
                })
                .collect(),
        )),
    );
    described.put(
        "tags",
        Some(described_tags(connection.tags.as_deref().unwrap_or_default())),
    );
    described.json()
}

/// The JSON a `NetworkResource$Definition` carries for a registered transit gateway: Amazon
/// EC2's own description of it, member for member as that service names the members of a
/// transit gateway.
///
/// "Information about the resource, in JSON format. Network Manager gets this information by
/// describing the resource using its Describe API call" (`smithy_query shape=NetworkResource`
/// member=Definition), so the definition holds what that service holds about this gateway and
/// nothing this service decided: a member it leaves out is left out here too, and every key is
/// the OWNING service's member name in the lower-camel spelling that service's own wire
/// carries it under (`smithy_query shape=TransitGateway,TransitGatewayOptions`:
/// `TransitGatewayId` is `transitGatewayId`), NOT this service's PascalCase. A list member is
/// rendered as the list the gateway holds, the empty one included, because the description
/// states a gateway with no CIDR blocks as an empty set rather than as a missing member. The
/// gateway's creation time is NOT part of that description: the one instant this inventory
/// reports for a resource is `NetworkResource$DefinitionTimestamp`, the instant the definition
/// was retrieved. `state_owed` says whether the `available` move its clock owes the gateway has
/// fallen due, which is the state its own describe would report.
///
/// The members are rendered in the order Amazon EC2's model declares them, which is the order
/// its description lists them in.
fn gateway_definition(gateway: &ec2_types::TransitGateway, state_owed: bool) -> Option<String> {
    let mut described = Described::default();
    described.put("transitGatewayId", gateway.transit_gateway_id.clone());
    described.put("transitGatewayArn", gateway.transit_gateway_arn.clone());
    described.put(
        "state",
        gateway.state.clone().map(|state| {
            if state_owed
                && matches!(
                    state.as_str(),
                    ec2_state::TRANSIT_GATEWAY_STATE_PENDING
                        | ec2_state::TRANSIT_GATEWAY_STATE_MODIFYING
                )
            {
                ec2_state::TRANSIT_GATEWAY_STATE_AVAILABLE.to_string()
            } else {
                state
            }
        }),
    );
    described.put("ownerId", gateway.owner_id.clone());
    described.put("description", gateway.description.clone());
    described.put(
        "options",
        gateway.options.as_ref().map(|options| {
            let mut stated = Described::default();
            stated.put("amazonSideAsn", options.amazon_side_asn);
            stated.put(
                "transitGatewayCidrBlocks",
                Some(::serde_json::json!(options
                    .transit_gateway_cidr_blocks
                    .clone()
                    .unwrap_or_default())),
            );
            for (key, value) in [
                (
                    "autoAcceptSharedAttachments",
                    options.auto_accept_shared_attachments.clone(),
                ),
                (
                    "defaultRouteTableAssociation",
                    options.default_route_table_association.clone(),
                ),
                (
                    "associationDefaultRouteTableId",
                    options.association_default_route_table_id.clone(),
                ),
                (
                    "defaultRouteTablePropagation",
                    options.default_route_table_propagation.clone(),
                ),
                (
                    "propagationDefaultRouteTableId",
                    options.propagation_default_route_table_id.clone(),
                ),
                ("vpnEcmpSupport", options.vpn_ecmp_support.clone()),
                ("dnsSupport", options.dns_support.clone()),
                (
                    "securityGroupReferencingSupport",
                    options.security_group_referencing_support.clone(),
                ),
                ("multicastSupport", options.multicast_support.clone()),
            ] {
                stated.put(key, value);
            }
            stated.put(
                "encryptionSupport",
                options.encryption_support.as_ref().map(|support| {
                    let mut reported = Described::default();
                    reported.put("encryptionState", support.encryption_state.clone());
                    reported.put("stateMessage", support.state_message.clone());
                    ::serde_json::Value::Object(reported.0)
                }),
            );
            ::serde_json::Value::Object(stated.0)
        }),
    );
    described.put(
        "tags",
        Some(described_tags(gateway.tags.as_deref().unwrap_or_default())),
    );
    described.json()
}
