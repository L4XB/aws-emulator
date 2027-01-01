// SPDX-License-Identifier: CC0-1.0

//! What one `ModifyVerifiedAccessEndpoint` request changes about a stored Verified Access
//! endpoint: the record of that request its idempotency token is kept under, the ONE definition
//! of what applying it leaves behind, the one writer that applies it, and the one reading of a
//! stored endpoint every report of one answers with.
//!
//! "Modifies the configuration of the specified Amazon Web Services Verified Access endpoint"
//! (`ModifyVerifiedAccessEndpoint`) changes facts of an endpoint this store already holds: the
//! group it is attached to, its description and the members of the options block its own KIND
//! takes. So a modify writes the endpoint the create stored and
//! `DescribeVerifiedAccessEndpoints` reads it back, which is why the answer is the stored record
//! read through [`verified_access_endpoint_reported`] rather than the request echoed.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

/// A Verified Access endpoint whose configuration has just been changed and has not settled
/// yet: the `VerifiedAccessEndpointStatusCode` enum's `updating` member
/// (`smithy_query(query="shape",shape="VerifiedAccessEndpointStatusCode")`), which is the one
/// member of that catalog only a modification of an endpoint's configuration can produce.
pub const VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING: &str = "updating";

/// One port range of a Verified Access endpoint's options block, in the one comparable form a
/// recorded modification holds it in.
///
/// The request shape (`ModifyVerifiedAccessEndpointPortRange`) and the reported shape
/// (`VerifiedAccessEndpointPortRange`) declare the same two members, and neither generated
/// shape is comparable, so a recorded request keeps its ranges here — comparable, so a repeat
/// of one request can be told from a different request carrying the same idempotency token.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VerifiedAccessEndpointPortRangeSpec {
    /// "The start of the port range" (`ModifyVerifiedAccessEndpointPortRange$FromPort`).
    pub from_port: Option<i32>,
    /// "The end of the port range" (`ModifyVerifiedAccessEndpointPortRange$ToPort`).
    pub to_port: Option<i32>,
}

impl VerifiedAccessEndpointPortRangeSpec {
    /// This range as the REPORTED shape spells it, the one bridge between the two spellings so a
    /// range a request set round-trips member for member.
    pub fn reported(&self) -> crate::ops::types::VerifiedAccessEndpointPortRange {
        crate::ops::types::VerifiedAccessEndpointPortRange {
            from_port: self.from_port,
            to_port: self.to_port,
        }
    }
}

/// Every port range `ranges` carries, as the reported shape spells them — `None` for a request
/// block that carried no `PortRanges` member at all and so left the stored ranges as they were.
pub fn reported_verified_access_endpoint_port_ranges(
    ranges: Option<&[VerifiedAccessEndpointPortRangeSpec]>,
) -> Option<Vec<crate::ops::types::VerifiedAccessEndpointPortRange>> {
    ranges.map(|ranges| {
        ranges
            .iter()
            .map(VerifiedAccessEndpointPortRangeSpec::reported)
            .collect()
    })
}

/// The members one `ModifyVerifiedAccessEndpoint` options block carries, in the ONE form every
/// kind of block is held in.
///
/// The four request blocks the operation takes — `ModifyVerifiedAccessEndpointLoadBalancerOptions`,
/// `ModifyVerifiedAccessEndpointEniOptions`, `ModifyVerifiedAccessEndpointRdsOptions` and
/// `ModifyVerifiedAccessEndpointCidrOptions` — are the same members in different combinations,
/// so they are read into one shape here and applied to the block the endpoint's own KIND holds
/// ([`Self::applied_to`]). A member left `None` is one the request did not carry, so the stored
/// value stays as it was.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VerifiedAccessEndpointOptionsModification {
    /// "The IP protocol" (`$Protocol`) — a member of the load-balancer and network-interface
    /// blocks only.
    pub protocol: Option<String>,
    /// "The IP port number" (`$Port`), a member of every block but the CIDR one.
    pub port: Option<i32>,
    /// "The IDs of the subnets" (`$SubnetIds`), a member of the load-balancer and RDS blocks.
    pub subnet_ids: Option<Vec<String>>,
    /// "The RDS endpoint" (`ModifyVerifiedAccessEndpointRdsOptions$RdsEndpoint`), a member of
    /// the RDS block only.
    pub rds_endpoint: Option<String>,
    /// "The port ranges" (`$PortRanges`), a member of every block but the RDS one.
    pub port_ranges: Option<Vec<VerifiedAccessEndpointPortRangeSpec>>,
}

impl VerifiedAccessEndpointOptionsModification {
    /// Apply these members to the options block the endpoint `endpoint` holds for its own KIND.
    ///
    /// Which block that is comes from "The type of Amazon Web Services Verified Access endpoint"
    /// (`VerifiedAccessEndpoint$EndpointType`) the record carries, never from which block the
    /// request filled: the handler has already refused a block belonging to another kind, so the
    /// kind the stored record names is the block these members belong to. The members a block
    /// does not take can never be set for it — the modelled request shape carries no member for
    /// them — and the members only a CREATE takes (the load balancer, the network interface, the
    /// RDS resources, the CIDR) are left as the create stored them.
    pub fn applied_to(&self, endpoint: &mut crate::ops::types::VerifiedAccessEndpoint) {
        match endpoint.endpoint_type.as_deref() {
            Some(VERIFIED_ACCESS_ENDPOINT_TYPE_LOAD_BALANCER) => {
                let options = endpoint.load_balancer_options.get_or_insert_with(Default::default);
                if self.protocol.is_some() {
                    options.protocol = self.protocol.clone();
                }
                if self.port.is_some() {
                    options.port = self.port;
                }
                if self.subnet_ids.is_some() {
                    options.subnet_ids = self.subnet_ids.clone();
                }
                if let Some(ranges) =
                    reported_verified_access_endpoint_port_ranges(self.port_ranges.as_deref())
                {
                    options.port_ranges = Some(ranges);
                }
            }
            Some(VERIFIED_ACCESS_ENDPOINT_TYPE_NETWORK_INTERFACE) => {
                let options = endpoint
                    .network_interface_options
                    .get_or_insert_with(Default::default);
                if self.protocol.is_some() {
                    options.protocol = self.protocol.clone();
                }
                if self.port.is_some() {
                    options.port = self.port;
                }
                if let Some(ranges) =
                    reported_verified_access_endpoint_port_ranges(self.port_ranges.as_deref())
                {
                    options.port_ranges = Some(ranges);
                }
            }
            Some(VERIFIED_ACCESS_ENDPOINT_TYPE_RDS) => {
                let options = endpoint.rds_options.get_or_insert_with(Default::default);
                if self.port.is_some() {
                    options.port = self.port;
                }
                if self.subnet_ids.is_some() {
                    options.subnet_ids = self.subnet_ids.clone();
                }
                if self.rds_endpoint.is_some() {
                    options.rds_endpoint = self.rds_endpoint.clone();
                }
            }
            Some(VERIFIED_ACCESS_ENDPOINT_TYPE_CIDR) => {
                let options = endpoint.cidr_options.get_or_insert_with(Default::default);
                if let Some(ranges) =
                    reported_verified_access_endpoint_port_ranges(self.port_ranges.as_deref())
                {
                    options.port_ranges = Some(ranges);
                }
            }
            // An endpoint of a kind this store holds no options block for keeps what it has:
            // the modelled `VerifiedAccessEndpointType` catalog has exactly the four members
            // above, so this is a kind the model learned and this writer has not.
            _ => {}
        }
    }

    /// The caller-chosen bytes these members hold: the protocol, the subnet ids and the RDS
    /// endpoint the request named, and one stored range per entry of its `PortRanges` list.
    ///
    /// EVERY member a caller chooses the length of is counted, because the map these are
    /// recorded in has no record-count ceiling and leans on [`MAX_STORED_BYTES`] alone: a member
    /// left out would be text the store retains for the process's lifetime that its budget never
    /// saw.
    fn payload_bytes(&self) -> usize {
        self.subnet_ids
            .iter()
            .flatten()
            .fold(0usize, |total, subnet_id| {
                total.saturating_add(subnet_id.len())
            })
            .saturating_add(self.protocol.as_ref().map_or(0, String::len))
            .saturating_add(self.rds_endpoint.as_ref().map_or(0, String::len))
            .saturating_add(
                self.port_ranges
                    .iter()
                    .flatten()
                    .count()
                    .saturating_mul(::std::mem::size_of::<VerifiedAccessEndpointPortRangeSpec>()),
            )
    }
}

/// One `ModifyVerifiedAccessEndpoint` request, as the token it was given with recorded it: the
/// endpoint it modified and the members it set.
///
/// "A unique, case-sensitive token that you provide to ensure idempotency of your modification
/// request" (`ModifyVerifiedAccessEndpointRequest$ClientToken`) — so a repeat of one request
/// applies nothing further, while the SAME token carrying a DIFFERENT request is the mismatch
/// EC2 refuses ([`idempotent_parameter_mismatch`]) rather than a second modification. Telling
/// those two apart needs the REQUEST, which is why a recorded modification carries the members
/// it set and not just the endpoint it named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedAccessEndpointModification {
    /// The endpoint the request named.
    pub verified_access_endpoint_id: String,
    /// "The ID of the Verified Access group"
    /// (`ModifyVerifiedAccessEndpointRequest$VerifiedAccessGroupId`), or `None` when the request
    /// carried none and so left the endpoint on the group it was already attached to.
    pub verified_access_group_id: Option<String>,
    /// "A description for the Verified Access endpoint"
    /// (`ModifyVerifiedAccessEndpointRequest$Description`), or `None` when the request carried
    /// none and so left the stored description as it was.
    pub description: Option<String>,
    /// The members of the options block the request carried, or `None` when it carried no block
    /// and so left the endpoint's options as they were.
    pub options: Option<VerifiedAccessEndpointOptionsModification>,
}

impl VerifiedAccessEndpointModification {
    /// `record` as this modification leaves it: every member the request carried replaces the
    /// stored value, and every member it did not carry keeps it.
    ///
    /// The ONE definition of what a modification does to an endpoint, so the pre-check of the
    /// store's byte budget and
    /// [`ComAmazonawsEc2Amazonec2State::modify_verified_access_endpoint`]'s write cannot
    /// disagree about the record the call leaves behind. Neither `LastUpdatedTime`, the status
    /// nor the INSTANCE the endpoint reports is set here: the instant a modification was applied
    /// and the move the clock then owes are the store's to stamp, not figures a pre-check may
    /// invent, and the instance is read off the GROUP the endpoint ends up on, which only a
    /// writer holding the store can resolve.
    pub fn applied_to(
        &self,
        record: &VerifiedAccessEndpointRecord,
    ) -> VerifiedAccessEndpointRecord {
        let mut applied = record.clone();
        if let Some(group_id) = self.verified_access_group_id.clone() {
            applied.view.verified_access_group_id = Some(group_id);
        }
        if let Some(description) = self.description.clone() {
            applied.view.description = Some(description);
        }
        if let Some(options) = self.options.as_ref() {
            options.applied_to(&mut applied.view);
        }
        applied
    }
}

/// The caller-chosen bytes one recorded Verified Access endpoint modification holds for the
/// process's lifetime: EVERY string the record keeps — the ids the request named, the members it
/// set and the token the map is keyed by — over a fixed floor for the entry itself.
///
/// The ids are counted too, rather than taken on trust as the service's own: both arrive as text
/// off the request, so counting them is what makes the figure handed to
/// [`ComAmazonawsEc2Amazonec2State::would_exceed_stored_bytes_after_refund`] cover every byte the
/// token map retains.
///
/// The FLOOR is what lets [`MAX_STORED_BYTES`] bound how many modifications can be recorded, on
/// the terms [`verified_access_group_modification_payload_bytes`] states for that resource: a
/// client token is the caller's and may be a single byte, nothing reclaims a recorded
/// modification, and an endpoint may be modified any number of times, so this map has no
/// record-count ceiling the way a create's store has.
pub fn verified_access_endpoint_modification_payload_bytes(
    modification: &VerifiedAccessEndpointModification,
    client_token: &str,
) -> usize {
    ::std::mem::size_of::<VerifiedAccessEndpointModification>()
        .saturating_add(modification.verified_access_endpoint_id.len())
        .saturating_add(
            modification
                .verified_access_group_id
                .as_ref()
                .map_or(0, String::len),
        )
        .saturating_add(modification.description.as_ref().map_or(0, String::len))
        .saturating_add(
            modification
                .options
                .as_ref()
                .map_or(0, VerifiedAccessEndpointOptionsModification::payload_bytes),
        )
        .saturating_add(client_token.len())
}

/// One stored Verified Access endpoint as a REPORT of it reads: the record itself, with "A
/// description for the Amazon Web Services Verified Access endpoint"
/// (`VerifiedAccessEndpoint$Description`) no caller ever set read as empty text rather than as
/// an absent member.
///
/// The ONE reading of a stored endpoint, so the operations that report one — the delete's answer
/// and the modify's — cannot report the same stored record two ways. A create is NOT a report:
/// it echoes the request it was given.
pub fn verified_access_endpoint_reported(
    view: &crate::ops::types::VerifiedAccessEndpoint,
) -> crate::ops::types::VerifiedAccessEndpoint {
    let mut reported = view.clone();
    if reported.description.is_none() {
        reported.description = Some(String::new());
    }
    reported
}

impl ComAmazonawsEc2Amazonec2State {
    /// The modification the `ModifyVerifiedAccessEndpoint` `ClientToken` `token` named, or `None`
    /// when no modification has been made under it.
    pub fn verified_access_endpoint_modification_for_token(
        &self,
        token: &str,
    ) -> Option<&VerifiedAccessEndpointModification> {
        self.verified_access_endpoint_modification_client_tokens.get(token)
    }

    /// Apply `modification` to the endpoint it names as of `at`, record it under `client_token`
    /// when the request carried one, and answer the endpoint as it NOW stands — `None` when this
    /// store holds no endpoint under that id.
    ///
    /// The one way a stored endpoint's configuration is modified, so what the modify answers and
    /// what a later read of the same endpoint reports cannot differ: the view it hands back is
    /// the stored record itself, read through [`verified_access_endpoint_reported`] like every
    /// other report of an endpoint. A member the modification leaves `None` is one the request
    /// did not carry, so the stored value stays as it was; a member it carries replaces that
    /// value ([`VerifiedAccessEndpointModification::applied_to`]).
    ///
    /// Three facts the request does not carry are settled here. "The ID of the Amazon Web
    /// Services Verified Access instance" (`VerifiedAccessEndpoint$VerifiedAccessInstanceId`) is
    /// a copy of a fact the GROUP owns — an endpoint belongs to the instance its group belongs
    /// to, which is why a create reads it off the group rather than taking it from the request —
    /// so a modification that moves the endpoint to another group re-reads it here.
    /// "The last updated time" (`VerifiedAccessEndpoint$LastUpdatedTime`) is the instant this
    /// modification was applied. And the endpoint is left in the non-terminal
    /// [`VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING`] status with the move back to
    /// [`VERIFIED_ACCESS_ENDPOINT_STATUS_ACTIVE`] owed to the clock one [`TRANSITION_DELAY`]
    /// later, the arrangement a create's `pending` -> `active` move is made on and applied by
    /// the same [`Self::materialize_due_transitions`] — reconfiguring an endpoint is work the
    /// service reports as UNDER WAY rather than done.
    ///
    /// The caller-chosen bytes are re-charged across the write — the record this replaces is
    /// refunded and the record it becomes is charged — so a caller cannot grow the store past
    /// [`MAX_STORED_BYTES`] by modifying one endpoint repeatedly; a handler asks
    /// [`Self::would_exceed_stored_bytes_after_refund`] about that net change first. The
    /// `EndpointDomainPrefix` the generated endpoint domain carries is left OUT of both figures,
    /// for the reason [`Self::modify_verified_access_endpoint_policy`] gives: this call does not
    /// touch that name.
    pub fn modify_verified_access_endpoint(
        &mut self,
        modification: &VerifiedAccessEndpointModification,
        client_token: Option<&str>,
        at: SystemTime,
    ) -> Option<crate::ops::types::VerifiedAccessEndpoint> {
        let held = self
            .verified_access_endpoints
            .get(&modification.verified_access_endpoint_id)?;
        let refund = verified_access_endpoint_payload_bytes(held, None, None);
        let mut record = modification.applied_to(held);
        record.view.last_updated_time = Some(iso8601_utc(at));
        record.view.status = Some(crate::ops::types::VerifiedAccessEndpointStatus {
            code: Some(VERIFIED_ACCESS_ENDPOINT_STATUS_UPDATING.to_string()),
            message: None,
        });
        record.pending = Some(ClockTransition::starting_now(
            VERIFIED_ACCESS_ENDPOINT_STATUS_ACTIVE,
        ));
        if let Some(instance_id) = record
            .view
            .verified_access_group_id
            .as_deref()
            .and_then(|group_id| self.verified_access_groups.get(group_id))
            .and_then(|group| group.view.verified_access_instance_id.clone())
        {
            record.view.verified_access_instance_id = Some(instance_id);
        }
        let charge = verified_access_endpoint_payload_bytes(&record, None, None);
        let view = record.view.clone();
        self.verified_access_endpoints
            .insert(modification.verified_access_endpoint_id.clone(), record);
        self.release_stored_bytes(refund);
        self.add_stored_bytes(charge);
        if let Some(token) = client_token {
            self.add_stored_bytes(verified_access_endpoint_modification_payload_bytes(
                modification,
                token,
            ));
            self.verified_access_endpoint_modification_client_tokens
                .insert(token.to_string(), modification.clone());
        }
        Some(verified_access_endpoint_reported(&view))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One recorded modification carrying every member a caller chooses the length of.
    fn modification() -> VerifiedAccessEndpointModification {
        VerifiedAccessEndpointModification {
            verified_access_endpoint_id: "vae-0123456789abcdef0".to_string(),
            verified_access_group_id: Some("vagr-0123456789abcdef0".to_string()),
            description: Some("the reconfigured endpoint".to_string()),
            options: Some(VerifiedAccessEndpointOptionsModification {
                protocol: Some("tcp".to_string()),
                port: Some(443),
                subnet_ids: Some(vec!["subnet-0123456789abcdef0".to_string()]),
                rds_endpoint: Some("ledger.example.test".to_string()),
                port_ranges: Some(vec![VerifiedAccessEndpointPortRangeSpec {
                    from_port: Some(5000),
                    to_port: Some(5000),
                }]),
            }),
        }
    }

    /// Every member of a recorded modification a CALLER chooses the length of is charged against
    /// the store's byte budget: growing any one of them grows the figure the budget is asked
    /// about, so no caller-chosen text is retained for the process's lifetime outside
    /// [`MAX_STORED_BYTES`].
    #[test]
    fn every_caller_chosen_member_is_charged() {
        let token = "one-modification";
        let base = verified_access_endpoint_modification_payload_bytes(&modification(), token);

        // (the member, the modification with that member grown by the same text).
        let grown: Vec<(&str, VerifiedAccessEndpointModification)> = vec![
            ("verifiedAccessEndpointId", {
                let mut grown = modification();
                grown.verified_access_endpoint_id = "vae-0123456789abcdef0-and-more".to_string();
                grown
            }),
            ("verifiedAccessGroupId", {
                let mut grown = modification();
                grown.verified_access_group_id =
                    Some("vagr-0123456789abcdef0-and-more".to_string());
                grown
            }),
            ("description", {
                let mut grown = modification();
                grown.description = Some("the reconfigured endpoint, at length".to_string());
                grown
            }),
            ("protocol", {
                let mut grown = modification();
                if let Some(options) = grown.options.as_mut() {
                    options.protocol = Some("tcp-over-something-longer".to_string());
                }
                grown
            }),
            ("subnetIds", {
                let mut grown = modification();
                if let Some(options) = grown.options.as_mut() {
                    options.subnet_ids = Some(vec![
                        "subnet-0123456789abcdef0".to_string(),
                        "subnet-0123456789abcdef1".to_string(),
                    ]);
                }
                grown
            }),
            ("rdsEndpoint", {
                let mut grown = modification();
                if let Some(options) = grown.options.as_mut() {
                    options.rds_endpoint = Some("ledger-replica.example.test".to_string());
                }
                grown
            }),
            ("portRanges", {
                let mut grown = modification();
                if let Some(options) = grown.options.as_mut() {
                    options.port_ranges = Some(vec![
                        VerifiedAccessEndpointPortRangeSpec {
                            from_port: Some(5000),
                            to_port: Some(5000),
                        },
                        VerifiedAccessEndpointPortRangeSpec {
                            from_port: Some(6000),
                            to_port: Some(6000),
                        },
                    ]);
                }
                grown
            }),
        ];

        for (member, modification) in grown {
            let charged = verified_access_endpoint_modification_payload_bytes(&modification, token);
            assert!(
                charged > base,
                "case {member:?}: expected a larger {member} to be charged more than {base} \
                 bytes, got {charged}"
            );
        }

        // The token the record is keyed by is the caller's too.
        let longer_token = verified_access_endpoint_modification_payload_bytes(
            &modification(),
            "one-modification-with-a-longer-token",
        );
        assert!(
            longer_token > base,
            "case \"clientToken\": expected a longer token to be charged more than {base} bytes, \
             got {longer_token}"
        );
    }
}
