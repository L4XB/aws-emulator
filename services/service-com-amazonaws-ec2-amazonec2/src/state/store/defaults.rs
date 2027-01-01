// SPDX-License-Identifier: CC0-1.0

use super::*;

/// A fresh account's EC2 state: the ambient network AWS gives it — the default VPC, that
/// VPC's per-zone default subnets and its default security group — plus the public images
/// Amazon publishes and the public Amazon FPGA Images published under an owner alias, and
/// nothing else.
impl Default for ComAmazonawsEc2Amazonec2State {
    fn default() -> Self {
        let mut state = Self {
            // Nothing decides a packet crossing a firewall endpoint until the service is
            // mounted on an engine that vends the register.
            endpoint_packet_filters: None,
            // ... and nothing of a guest has an API endpoint to address until this service has
            // served a request to one
            // ([`ComAmazonawsEc2Amazonec2State::record_emulator_endpoint`]).
            emulator_endpoint: None,
            traffic_mirror_filters: BTreeMap::new(),
            traffic_mirror_filter_client_tokens: HashMap::new(),
            // A fresh account holds no metric category either: one exists only once
            // `CreateMetricCategory` has minted it.
            metric_categories: BTreeMap::new(),
            metric_category_client_tokens: HashMap::new(),
            traffic_mirror_filter_rule_client_tokens: HashMap::new(),
            traffic_mirror_sessions: BTreeMap::new(),
            traffic_mirror_session_client_tokens: HashMap::new(),
            traffic_mirror_targets: BTreeMap::new(),
            traffic_mirror_target_client_tokens: HashMap::new(),
            reservations: HashMap::new(),
            reservation_order: Vec::new(),
            instances: HashMap::new(),
            // A fresh account holds no instance, so no boot of one has generated an
            // Administrator password either.
            windows_password_data: BTreeMap::new(),
            // A fresh account holds no instance, so this store's clock has moved none.
            applied_instance_moves: VecDeque::new(),
            // A fresh account holds no EC2-Classic instance, so nothing is linked to a
            // ClassicLink-enabled VPC either.
            classic_link_instances: BTreeMap::new(),
            // A fresh account has enabled no VPC for ClassicLink either.
            classic_link_enabled_vpcs: BTreeSet::new(),
            // Nor enabled ClassicLink DNS support for one.
            classic_link_dns_enabled_vpcs: BTreeSet::new(),
            client_tokens: HashMap::new(),
            assigned_private_ips: ::std::collections::HashMap::new(),
            stored_bytes: 0,
            issued_instance_identifiers: BTreeSet::new(),
            next_reservation: 0,
            next_private_ip: 0,
            vpcs: BTreeMap::new(),
            // No VPC, so no Region holds one yet; `insert_vpc` records each VPC's Region.
            vpc_regions: BTreeMap::new(),
            vpc_available_at: BTreeMap::new(),
            vpc_cidr_disassociated_at: BTreeMap::new(),
            vpc_cidr_associated_at: BTreeMap::new(),
            vpc_attributes: BTreeMap::new(),
            // A fresh account has requested no VPC peering connection.
            vpc_peering_connections: BTreeMap::new(),
            dhcp_options: BTreeMap::new(),
            default_dhcp_options_ids: BTreeMap::new(),
            default_vpc_ids: BTreeMap::new(),
            subnets: BTreeMap::new(),
            subnet_available_at: BTreeMap::new(),
            subnet_ipv6_associated_at: BTreeMap::new(),
            subnet_ipv6_disassociated_at: BTreeMap::new(),
            // A fresh account has reserved no part of any subnet's CIDR range.
            subnet_cidr_reservations: BTreeMap::new(),
            carrier_gateways: BTreeMap::new(),
            carrier_gateway_available_at: BTreeMap::new(),
            carrier_gateway_client_tokens: HashMap::new(),
            // A fresh account has created no network ACL of its own, so no `ClientToken` has
            // minted one.
            network_acl_client_tokens: HashMap::new(),
            route_table_client_tokens: HashMap::new(),
            // A fresh account has associated no route table with a gateway, so the clock owes
            // no association a move.
            route_table_association_moves: BTreeMap::new(),
            // A fresh account monitors nothing, so it holds no flow log.
            flow_logs: BTreeMap::new(),
            flow_log_delivery: FlowLogDeliveryPublisher::default(),
            flow_log_capture: FlowLogCapture::default(),
            // No clock drives this store's guest boots until a path that makes one owed starts
            // it, and no store a guest's programs call is attached until then either.
            guest_boot_clock: crate::state::instance_boots::clock::GuestBootClock::default(),
            guest_object_stores: None,
            flow_log_client_tokens: HashMap::new(),
            verified_access_trust_providers: BTreeMap::new(),
            verified_access_trust_provider_client_tokens: HashMap::new(),
            verified_access_trust_provider_deletions: VecDeque::new(),
            verified_access_trust_provider_attachment_client_tokens: HashMap::new(),
            verified_access_trust_provider_modification_client_tokens: HashMap::new(),
            // A fresh account has created no Verified Access instance, no group on one and
            // no endpoint on a group.
            verified_access_instances: BTreeMap::new(),
            verified_access_instance_client_tokens: HashMap::new(),
            verified_access_instance_modification_client_tokens: HashMap::new(),
            // Nothing has configured logging on an instance of a fresh account, so every
            // instance reads back with `default_verified_access_logs`.
            verified_access_instance_logging_configurations: BTreeMap::new(),
            verified_access_instance_logging_client_tokens: HashMap::new(),
            verified_access_instance_deletions: VecDeque::new(),
            verified_access_groups: BTreeMap::new(),
            verified_access_group_client_tokens: HashMap::new(),
            verified_access_group_modification_client_tokens: HashMap::new(),
            verified_access_group_policy_client_tokens: HashMap::new(),
            verified_access_group_deletions: VecDeque::new(),
            verified_access_endpoints: BTreeMap::new(),
            verified_access_endpoint_client_tokens: HashMap::new(),
            verified_access_endpoint_delete_at: BTreeMap::new(),
            verified_access_endpoint_deletions: VecDeque::new(),
            verified_access_endpoint_policy_client_tokens: HashMap::new(),
            verified_access_endpoint_modification_client_tokens: HashMap::new(),
            local_gateway_route_table_virtual_interface_group_associations: BTreeMap::new(),
            local_gateway_route_table_vpc_associations: BTreeMap::new(),
            // A local gateway route table lives on an Outpost, which no EC2 call creates.
            local_gateway_route_tables: BTreeMap::new(),
            local_gateway_virtual_interface_groups: BTreeMap::new(),
            local_gateway_virtual_interface_group_available_at: BTreeMap::new(),
            // A local gateway virtual interface comes with an Outpost, which no EC2 call
            // creates either, so the account holds none and none owes a move.
            local_gateway_virtual_interfaces: BTreeMap::new(),
            local_gateway_virtual_interface_available_at: BTreeMap::new(),
            // A local gateway is part of an Outpost rack, which no EC2 call creates.
            local_gateways: BTreeMap::new(),
            // An Outpost LAG comes with a second-generation Outposts rack, which no EC2 call
            // racks either.
            outpost_lags: BTreeMap::new(),
            service_link_virtual_interfaces: BTreeMap::new(),
            // A fresh account has created no Client VPN endpoint, so it holds none and no
            // target network is associated with one either.
            client_vpn_endpoints: BTreeMap::new(),
            client_vpn_endpoint_moves: BTreeMap::new(),
            client_vpn_target_networks: BTreeMap::new(),
            // No endpoint, so no route table of one holds a route either.
            client_vpn_routes: BTreeMap::new(),
            // No endpoint, so no client has connected to one either.
            client_vpn_connections: BTreeMap::new(),
            // No endpoint, so no authorization rule grants access through one either.
            client_vpn_authorization_rules: BTreeMap::new(),
            // No endpoint, so no endpoint has an authorization policy either.
            client_vpn_authorization_policies: BTreeMap::new(),
            // No endpoint, so no endpoint has a client certificate revocation list either.
            client_vpn_certificate_revocation_lists: BTreeMap::new(),
            client_vpn_route_client_tokens: HashMap::new(),
            client_vpn_authorization_rule_client_tokens: HashMap::new(),
            client_vpn_authorization_policy_client_tokens: HashMap::new(),
            client_vpn_target_network_client_tokens: HashMap::new(),
            client_vpn_endpoint_client_tokens: HashMap::new(),
            // A fresh account has associated no IAM role with an ACM certificate, so no
            // certificate bundle has been uploaded for an enclave either.
            enclave_certificate_iam_roles: BTreeMap::new(),
            // A fresh account has bought nothing, so it holds no Reserved Instances and has
            // asked for no modification of one.
            reserved_instances: BTreeMap::new(),
            reserved_instances_activations: HashMap::new(),
            reserved_instances_modifications: BTreeMap::new(),
            reserved_instances_modification_client_tokens: HashMap::new(),
            // A fresh account has put nothing up for sale in the Reserved Instance
            // Marketplace, so it holds no listing either.
            reserved_instances_listings: BTreeMap::new(),
            reserved_instances_listing_client_tokens: HashMap::new(),
            // A fresh account's Regions have no Scheduled Instance capacity set aside for
            // them, so a schedule search is answered with nothing to report.
            scheduled_instance_capacity: BTreeMap::new(),
            // And has bought no schedule on it either, so a describe of its Scheduled
            // Instances reports an empty set.
            scheduled_instances: BTreeMap::new(),
            network_insights_access_scopes: BTreeMap::new(),
            network_insights_access_scope_contents: BTreeMap::new(),
            network_insights_access_scope_client_tokens: HashMap::new(),
            network_insights_access_scope_analyses: BTreeMap::new(),
            network_insights_access_scope_analysis_client_tokens: HashMap::new(),
            // A fresh account has asked for no reachability analysis, so it holds neither a
            // path to analyze nor an analysis of one.
            network_insights_paths: BTreeMap::new(),
            network_insights_analyses: BTreeMap::new(),
            network_insights_analysis_client_tokens: HashMap::new(),
            images: BTreeMap::new(),
            // This store has spent no identifier on an AMI until it publishes Amazon's own
            // catalog below, which is what records the ones it spends.
            issued_image_identifiers: BTreeSet::new(),
            image_uefi_data: BTreeMap::new(),
            // The images a fresh account holds are the catalog Amazon publishes below, which
            // is published in every Region and so is held by no Region in particular: an AMI
            // gets an entry here only when a request creates one in the Region it was signed
            // for.
            image_regions: BTreeMap::new(),
            // A fresh account has shared no AMI of its own with anybody by name.
            image_launch_permissions: BTreeMap::new(),
            // Nothing has had to name the root snapshot of an AMI this store holds no image
            // for yet.
            unseen_image_root_snapshots: BTreeMap::new(),
            // A fresh account has copied no AMI, so no image owes a move and no token names
            // one.
            image_available_at: BTreeMap::new(),
            image_client_tokens: HashMap::new(),
            images_in_recycle_bin: BTreeMap::new(),
            security_groups: BTreeMap::new(),
            // A fresh account holds no security group, so no group has an update to its own
            // rule limit in flight.
            security_group_max_rules_updates: BTreeMap::new(),
            // A fresh account holds exactly the network ACLs its VPCs come with, which
            // `insert_vpc` writes as each VPC is stored — including the default VPC the
            // default network below seeds.
            network_acls: BTreeMap::new(),
            // Nothing in AWS gives an account an internet gateway until something asks for
            // one, so a fresh account holds none; a fresh account's route tables are exactly
            // the main table of every VPC `insert_vpc` stored.
            internet_gateways: BTreeMap::new(),
            // Nor an egress-only internet gateway: its create is the only thing that makes
            // one, and no token names a gateway that create has not minted yet.
            egress_only_internet_gateways: BTreeMap::new(),
            egress_only_internet_gateway_client_tokens: HashMap::new(),
            route_tables: BTreeMap::new(),
            network_interfaces: BTreeMap::new(),
            network_interfaces_by_instance: BTreeMap::new(),
            network_interface_client_tokens: HashMap::new(),
            // Nothing is owed on an account that holds no interface, let alone on an
            // attachment of one.
            network_interface_attachment_move_at: BTreeMap::new(),
            // A fresh account has granted nothing over an interface it does not have yet.
            network_interface_permissions: BTreeMap::new(),
            // A fresh account runs no instance as an IAM instance profile.
            iam_instance_profile_associations: BTreeMap::new(),
            iam_instance_profile_association_by_instance: BTreeMap::new(),
            iam_instance_profile_association_due_at: BTreeMap::new(),
            security_group_rules: BTreeMap::new(),
            // A fresh account has deleted nothing, so no security-group rule is orphaned.
            orphaned_security_group_rule_tags: BTreeMap::new(),
            // A fresh account has associated no security group with a second VPC.
            security_group_vpc_associations: BTreeMap::new(),
            launch_templates: BTreeMap::new(),
            launch_template_client_tokens: HashMap::new(),
            launch_template_version_client_tokens: HashMap::new(),
            // Nor has it modified one, so no token names a default version it moved.
            launch_template_modification_client_tokens: HashMap::new(),
            id_counter: 0,
            volumes: BTreeMap::new(),
            volume_client_tokens: HashMap::new(),
            snapshots: BTreeMap::new(),
            // A fresh account has shared no snapshot, so no snapshot carries a create volume
            // permission beyond its owner's implicit one.
            snapshot_create_volume_permissions: BTreeMap::new(),
            // A fresh account has archived no snapshot, so no snapshot has a tiering action.
            snapshot_tiering: BTreeMap::new(),
            // A fresh account has locked no snapshot, so no snapshot is held by a lock.
            snapshot_locks: BTreeMap::new(),
            // A fresh account has deleted no snapshot, so the Recycle Bin is keeping none.
            snapshots_in_recycle_bin: BTreeMap::new(),
            import_snapshot_tasks: BTreeMap::new(),
            import_snapshot_task_client_tokens: HashMap::new(),
            import_snapshot_conversions: BTreeMap::new(),
            instance_event_windows: BTreeMap::new(),
            volume_modifications: BTreeMap::new(),
            secondary_networks: BTreeMap::new(),
            secondary_network_client_tokens: HashMap::new(),
            secondary_network_delete_client_tokens: HashMap::new(),
            // A fresh account has brought no address range of its own.
            byoip_cidrs: BTreeMap::new(),
            public_ipv4_pools: BTreeMap::new(),
            ipv6_pools: BTreeMap::new(),
            coip_pools: BTreeMap::new(),
            capacity_blocks: BTreeMap::new(),
            fleets: BTreeMap::new(),
            capacity_reservations: BTreeMap::new(),
            interruptible_allocation_client_tokens: HashMap::new(),
            capacity_reservation_client_tokens: HashMap::new(),
            capacity_reservation_move_client_tokens: HashMap::new(),
            capacity_reservation_cancellation_quotes: BTreeMap::new(),
            capacity_reservation_cancellation_quote_client_tokens: HashMap::new(),
            application_status: BTreeMap::new(),
            instance_status_reports: BTreeMap::new(),
            sql_ha_registrations: BTreeMap::new(),
            application_status_checks: BTreeMap::new(),
            application_status_check_client_tokens: HashMap::new(),
            fast_launch_images: BTreeMap::new(),
            fast_snapshot_restores: BTreeMap::new(),
            store_image_tasks: BTreeMap::new(),
            addresses: BTreeMap::new(),
            next_elastic_ip: 0,
            // An account that has released no address has none to recover.
            recoverable_addresses: VecDeque::new(),
            address_ptr_records: BTreeMap::new(),
            route_servers: BTreeMap::new(),
            route_server_client_tokens: HashMap::new(),
            address_transfers: BTreeMap::new(),
            transit_gateways: BTreeMap::new(),
            transit_gateway_available_at: BTreeMap::new(),
            // A fresh account has deleted no transit gateway, so the clock owes none of them
            // its removal.
            transit_gateway_delete_at: BTreeMap::new(),
            transit_gateway_route_tables: BTreeMap::new(),
            transit_gateway_route_table_available_at: BTreeMap::new(),
            // A fresh account has deleted no transit gateway route table either, so the clock
            // owes none of them its move to the terminal `deleted`.
            transit_gateway_route_table_delete_at: BTreeMap::new(),
            transit_gateway_default_route_table: BTreeMap::new(),
            transit_gateway_propagations: BTreeMap::new(),
            transit_gateway_associations: BTreeMap::new(),
            vpn_gateways: BTreeMap::new(),
            transit_gateway_prefix_list_references: BTreeMap::new(),
            transit_gateway_routes: BTreeMap::new(),
            dedicated_hosts: BTreeMap::new(),
            dedicated_host_client_tokens: HashMap::new(),
            // A fresh account has purchased no Dedicated Host reservation.
            host_reservations: BTreeMap::new(),
            host_reservation_client_tokens: HashMap::new(),
            vpc_endpoint_connections: BTreeMap::new(),
            ipams: BTreeMap::new(),
            ipam_create_complete_at: BTreeMap::new(),
            ipam_modify_complete_at: BTreeMap::new(),
            ipam_resource_discoveries: BTreeMap::new(),
            ipam_resource_discovery_associations: BTreeMap::new(),
            ipam_resource_discovery_association_complete_at: BTreeMap::new(),
            ipam_resource_discovery_association_removal_at: BTreeMap::new(),
            ipam_resource_discovery_association_client_tokens: HashMap::new(),
            ipam_resource_discovery_create_complete_at: BTreeMap::new(),
            ipam_resource_discovery_modify_complete_at: BTreeMap::new(),
            ipam_resource_discovery_delete_complete_at: BTreeMap::new(),
            ipam_resource_discovery_client_tokens: HashMap::new(),
            ipam_client_tokens: HashMap::new(),
            instance_event_tag_registrations: BTreeMap::new(),
            route_server_endpoints: BTreeMap::new(),
            route_server_endpoint_available_at: BTreeMap::new(),
            route_server_endpoint_deleted_at: BTreeMap::new(),
            route_server_endpoint_client_tokens: HashMap::new(),
            route_server_peers: BTreeMap::new(),
            route_server_peer_available_at: BTreeMap::new(),
            route_server_peer_deleted_at: BTreeMap::new(),
            route_server_associations: BTreeMap::new(),
            route_server_propagations: BTreeMap::new(),
            allowed_images_settings: BTreeMap::new(),
            // The public AFI catalog is written in below
            // ([`ComAmazonawsEc2Amazonec2State::insert_published_fpga_images`]), after the
            // store exists to mint its ids from; a fresh account has created no AFI of its
            // own, so no token names one either.
            fpga_images: BTreeMap::new(),
            fpga_image_client_tokens: HashMap::new(),
            volumes_in_recycle_bin: BTreeMap::new(),
            image_usage_reports: BTreeMap::new(),
            image_usage_report_available_at: BTreeMap::new(),
            image_usage_report_client_tokens: HashMap::new(),
            // A fresh account has created no flex cost allocation policy, so no token names
            // one either, and nothing is associated with one.
            flex_cost_allocation_policies: BTreeMap::new(),
            flex_cost_allocation_policy_client_tokens: HashMap::new(),
            flex_cost_allocation_policy_association_client_tokens: HashMap::new(),
            flex_cost_allocation_policy_associations: BTreeMap::new(),
            export_tasks: BTreeMap::new(),
            bundle_tasks: BTreeMap::new(),
            secondary_subnets: BTreeMap::new(),
            secondary_subnet_delete_complete_at: BTreeMap::new(),
            secondary_subnet_create_complete_at: BTreeMap::new(),
            secondary_subnet_client_tokens: BTreeMap::new(),
            secondary_interfaces: BTreeMap::new(),
            capacity_reservation_billing_requests: BTreeMap::new(),
            vpc_endpoint_connection_moves: BTreeMap::new(),
            vpc_endpoint_services: BTreeMap::new(),
            vpc_endpoints: BTreeMap::new(),
            vpc_endpoint_moves: BTreeMap::new(),
            // Nothing has created an interface endpoint, so no service has a private hosted zone
            // in any VPC of this account.
            vpc_endpoint_private_dns_zones: BTreeMap::new(),
            vpc_endpoint_client_tokens: HashMap::new(),
            vpc_endpoint_service_client_tokens: HashMap::new(),
            vpc_endpoint_service_private_dns_verified_at: BTreeMap::new(),
            vpc_endpoint_service_permissions: BTreeMap::new(),
            vpc_endpoint_connection_notifications: BTreeMap::new(),
            vpc_endpoint_associations: BTreeMap::new(),
            customer_gateways: BTreeMap::new(),
            vpn_connections: BTreeMap::new(),
            // A fresh account has created no VPN concentrator.
            vpn_concentrators: BTreeMap::new(),
            vpn_concentrator_available_at: BTreeMap::new(),
            // And so has been issued no concentrator id to remember either, nor forgotten one.
            released_vpn_concentrator_identifiers: ::std::collections::BTreeSet::new(),
            released_vpn_concentrator_identifier_floor: 0,
            transit_gateway_attachments: BTreeMap::new(),
            transit_gateway_attachment_nat_configurations: BTreeMap::new(),
            transit_gateway_attachment_nat_settle_at: BTreeMap::new(),
            transit_gateway_multicast_domains: BTreeMap::new(),
            // A fresh account holds no multicast domain, so no group is registered in one
            // either.
            transit_gateway_multicast_group_registrations: BTreeMap::new(),
            transit_gateway_route_table_announcements: BTreeMap::new(),
            transit_gateway_connect_peers: BTreeMap::new(),
            transit_gateway_policy_tables: BTreeMap::new(),
            // A fresh account has created no policy table, so none is being deleted either.
            transit_gateway_policy_table_delete_at: BTreeMap::new(),
            transit_gateway_metering_policies: BTreeMap::new(),
            transit_gateway_metering_policy_moves: BTreeMap::new(),
            // A fresh account holds no metering policy, so no policy holds an entry either.
            transit_gateway_metering_policy_entries: BTreeMap::new(),
            ipam_pools: BTreeMap::new(),
            // A fresh account has brought no ASN of its own to IPAM, so nothing is
            // associated with any of its address ranges either.
            byoasns: BTreeMap::new(),
            asn_association_moves: BTreeMap::new(),
            ipam_policies: BTreeMap::new(),
            // A fresh account holds no policy, so none of them is enabled either.
            enabled_ipam_policy: None,
            // Nor does any policy hold an allocation rule: a created policy starts with none.
            ipam_policy_allocation_rules: BTreeMap::new(),
            ipam_policy_client_tokens: HashMap::new(),
            ipam_scopes: BTreeMap::new(),
            ipam_scope_create_complete_at: BTreeMap::new(),
            ipam_scope_delete_at: BTreeMap::new(),
            ipam_scope_client_tokens: HashMap::new(),
            // A fresh account has asked no IPAM for a verification token, so none is minted,
            // none is on its way out and no `ClientToken` has minted one.
            ipam_verification_tokens: BTreeMap::new(),
            ipam_verification_token_create_complete_at: BTreeMap::new(),
            ipam_verification_token_client_tokens: HashMap::new(),
            ipam_pool_create_complete_at: BTreeMap::new(),
            ipam_pool_delete_complete_at: BTreeMap::new(),
            ipam_pool_client_tokens: HashMap::new(),
            // Nothing has provisioned a CIDR to a pool or deleted an IPAM yet.
            ipam_pool_cidrs: BTreeMap::new(),
            // Nothing has allocated a CIDR out of a pool either, so no `ClientToken` has
            // minted an allocation.
            ipam_pool_allocations: BTreeMap::new(),
            ipam_resource_cidr_settings: BTreeMap::new(),
            ipam_pool_allocation_client_tokens: HashMap::new(),
            ipam_delete_at: BTreeMap::new(),
            // Nothing has created a prefix list resolver or a target against one yet.
            ipam_prefix_list_resolvers: BTreeMap::new(),
            ipam_prefix_list_resolver_rules: BTreeMap::new(),
            ipam_prefix_list_resolver_create_complete_at: BTreeMap::new(),
            ipam_prefix_list_resolver_modify_complete_at: BTreeMap::new(),
            ipam_prefix_list_resolver_delete_complete_at: BTreeMap::new(),
            ipam_prefix_list_resolver_client_tokens: HashMap::new(),
            ipam_prefix_list_resolver_versions: BTreeMap::new(),
            // A fresh account holds no resolver, so no version of one has snapshotted a CIDR.
            ipam_prefix_list_resolver_version_entries: BTreeMap::new(),
            ipam_prefix_list_resolver_targets: BTreeMap::new(),
            ipam_prefix_list_resolver_target_create_complete_at: BTreeMap::new(),
            ipam_prefix_list_resolver_target_modify_complete_at: BTreeMap::new(),
            ipam_prefix_list_resolver_target_delete_complete_at: BTreeMap::new(),
            ipam_prefix_list_resolver_target_client_tokens: HashMap::new(),
            ipam_internet_registry_associations: BTreeMap::new(),
            ipam_internet_registry_association_client_tokens: HashMap::new(),
            // Nor has anything enabled one, so no token names an enable of one either.
            ipam_internet_registry_association_enable_client_tokens: HashMap::new(),
            ipam_routing_policy_registration_deltas: BTreeMap::new(),
            ipam_routing_policy_registration_delta_client_tokens: HashMap::new(),
            vpc_block_public_access_exclusions: BTreeMap::new(),
            // A fresh account has modified no Region's VPC BPA options, so every Region
            // reports the default state and the `off` mode without a record of its own.
            vpc_block_public_access_options: BTreeMap::new(),
            // A fresh account has opted in to no zone group, so every Local Zone AWS
            // publishes reports `not-opted-in` and is withheld from a describe that did not
            // ask for every zone.
            opted_in_zone_groups: BTreeSet::new(),
            // A fresh account holds no instance, so there is no endorsement key to report.
            instance_endorsement_keys: BTreeMap::new(),
            import_image_tasks: BTreeMap::new(),
            // A fresh account has started no export image task, so it has none to report and
            // none to cancel.
            export_image_tasks: BTreeMap::new(),
            export_image_task_client_tokens: HashMap::new(),
            import_image_task_client_tokens: HashMap::new(),
            // A fresh account has cancelled no import task, so the clock owes none of them
            // its `deleted` state.
            import_task_deleted_at: BTreeMap::new(),
            // A fresh account has started no conversion task, so it has none to cancel and
            // the clock owes none of them its `cancelled` state.
            conversion_tasks: BTreeMap::new(),
            conversion_task_cancelled_at: BTreeMap::new(),
            nat_gateways: BTreeMap::new(),
            nat_gateway_address_transitions: BTreeMap::new(),
            nat_gateway_moves: BTreeMap::new(),
            // A fresh account is unassigning no NAT gateway address, so none is draining.
            nat_gateway_address_drains: BTreeMap::new(),
            // A fresh account holds no NAT gateway, so no series is running and no clock
            // advances one.
            nat_gateway_metrics: NatGatewayMetricPublisher::default(),
            nat_gateway_client_tokens: HashMap::new(),
            capacity_reservation_fleets: BTreeMap::new(),
            capacity_reservation_fleet_client_tokens: HashMap::new(),
            spot_instance_requests: BTreeMap::new(),
            spot_instance_request_client_tokens: HashMap::new(),
            // A fresh account holds no Spot Fleet request until `RequestSpotFleet` mints
            // one, and no token names one.
            spot_fleet_requests: BTreeMap::new(),
            spot_fleet_request_client_tokens: HashMap::new(),
            fleet_client_tokens: HashMap::new(),
            placement_groups: BTreeMap::new(),
            // A fresh account holds no key pair until `CreateKeyPair` mints one.
            key_pairs: BTreeMap::new(),
            replace_root_volume_tasks: BTreeMap::new(),
            replace_root_volume_task_client_tokens: HashMap::new(),
            // A fresh account has started no Mac modification task, and no token names one.
            mac_modification_tasks: BTreeMap::new(),
            mac_modification_task_client_tokens: HashMap::new(),
            // A fresh account has enabled no Infrastructure Performance metric
            // subscription.
            network_performance_subscriptions: BTreeMap::new(),
            // "Public sharing is not blocked" is where an account that has never called
            // `EnableSnapshotBlockPublicAccess` sits.
            snapshot_block_public_access: SNAPSHOT_BLOCK_PUBLIC_ACCESS_UNBLOCKED,
            // An account that has never called `ModifyManagedResourceVisibility` has its
            // managed resources `visible`: a Describe reports one until the account asks for
            // managed resources to be hidden.
            managed_resource_default_visibility: MANAGED_RESOURCE_VISIBILITY_VISIBLE,
            // No Region has block public access for AMIs turned on until an enable reaches
            // it there, so a fresh account holds the empty map.
            image_block_public_access: BTreeMap::new(),
            // No Region has the integration with AWS Organizations turned on until an enable
            // reaches it there, and "no feature is enabled by default"
            // (`EnableAwsOrganizationsManagement`), so a fresh account holds the empty map.
            aws_organizations_integration: BTreeMap::new(),
            // An account that has never called `ModifyInstanceMetadataDefaults` has no
            // account-level IMDS default at all: every setting is absent, which is what
            // `AccountInstanceMetadataDefaults::default()` is.
            instance_metadata_defaults: AccountInstanceMetadataDefaults::default(),
            // A fresh account has no Spot Instance data feed: one is created by
            // `CreateSpotDatafeedSubscription` and by nothing else.
            spot_datafeed_subscription: None,
            // No Region has EBS encryption by default turned on until something enables
            // it there, so a fresh account holds the empty set.
            ebs_encryption_by_default_regions: BTreeSet::new(),
            // "By default, access to the EC2 serial console is disabled for your account"
            // (`GetSerialConsoleAccessStatus`), so a fresh account has it off until
            // `EnableSerialConsoleAccess` turns it on.
            serial_console_access_enabled: false,
            // An organization that has never called
            // `EnableReachabilityAnalyzerOrganizationSharing` has no trust relationship
            // between Reachability Analyzer and Organizations.
            reachability_analyzer_organization_sharing: false,
            // An account that has never called `ModifyDefaultCreditSpecification` has set
            // no family's default anywhere, so every family is reported at AWS's own
            // default for it and the map starts empty.
            default_credit_specifications: BTreeMap::new(),
            // An account that has never called `EnableCapacityManager` has Capacity
            // Manager `disabled`, no Organizations access and no ingestion at all, which
            // is what `CapacityManagerSettings::default()` is.
            capacity_manager: CapacityManagerSettings::default(),
            // A fresh account holds no Capacity Manager data export configuration until
            // `CreateCapacityManagerDataExport` makes one.
            capacity_manager_data_exports: BTreeMap::new(),
            capacity_manager_data_export_client_tokens: HashMap::new(),
            // An account that has never called `UpdateCapacityManagerMonitoredTagKeys`
            // monitors no tag key at all, so Capacity Manager includes no tag dimension in
            // its capacity metric data.
            capacity_manager_monitored_tag_keys: BTreeMap::new(),
            // No principal has overridden its ID format settings yet, so every one of
            // them follows the root user, which follows `DEFAULT_USE_LONG_IDS`.
            id_format_overrides: BTreeMap::new(),
            // A fresh account holds no EC2 Instance Connect Endpoint until
            // `CreateInstanceConnectEndpoint` mints one, and no token names one.
            instance_connect_endpoints: BTreeMap::new(),
            instance_connect_endpoint_client_tokens: HashMap::new(),
            // A fresh account holds no managed prefix list until
            // `CreateManagedPrefixList` mints one, and no token names one. The Amazon Web
            // Services service prefix lists of a Region are NOT here: they are derived from
            // the Region (see `service_prefix_lists_in_region`).
            managed_prefix_lists: BTreeMap::new(),
            managed_prefix_list_client_tokens: HashMap::new(),
            // A fresh account has asked for no declarative-policies account status report
            // until `StartDeclarativePoliciesReport` starts one.
            declarative_policies_reports: BTreeMap::new(),
            // No disable has been served for a fresh account, so no token names one.
            capacity_manager_disable_client_tokens: BTreeSet::new(),
            // A fresh account holds no instance, so nothing has published an `AWS/EC2` series
            // yet and no clock samples one.
            instance_metric_periods: BTreeMap::new(),
            instance_metric_clock_until: None,
            instance_metric_clock: None,
        };
        // The ambient default network of [`DEFAULT_REGION`], so a request signed for the
        // emulator's own Region finds it without this store ever writing on a read. Every
        // OTHER Region's ambient network is materialised by the same one call the first
        // time the account asks in that Region — see
        // [`ComAmazonawsEc2Amazonec2State::ensure_default_network`].
        state.ensure_default_network(DEFAULT_REGION);
        // After the resources of the default VPC, so the ids those are minted with do not
        // depend on how many images the published catalog holds.
        state.insert_published_images();
        // The public AFI catalog, after the images for the same reason: the ids a published
        // AFI is minted with do not depend on how many images the catalog holds.
        state.insert_published_fpga_images();
        state
    }
}
