// SPDX-License-Identifier: CC0-1.0

//! WHERE the client that asked sits in the address space, which is what an IP-BASED routing
//! group is answered by.
//!
//! `CidrRoutingConfig` links a record set "to a CIDR location": it names a collection — the
//! one that "contains authoritative IP information mapping blocks to one or multiple
//! locations" (`ChangeCidrCollection`) — and one `LocationName` inside it, and "a
//! `LocationName` with an asterisk '*' can be used to create a default CIDR record". So every
//! member of such a group stands for a set of address BLOCKS, and the query carries an address
//! of its own: the client subnet a resolver passed on (RFC 7871 § 6), or the pair
//! `TestDNSAnswer`'s `EDNS0ClientSubnetIP`/`EDNS0ClientSubnetMask` names for a simulated
//! query. Answering the group is finding the location whose blocks HOLD that subnet, which is
//! what this module is.
//!
//! Three rules, and each of them is read off that mapping:
//!
//! * a location covers a client subnet when one of its blocks CONTAINS the subnet — so a
//!   subnet narrower than a block, every address of which lies inside it, is covered by that
//!   block, while a WIDER subnet reaching outside the block is not covered by it at all,
//!   however much of the block it overlaps;
//! * the covering block with the LONGEST prefix decides, which is how any routing table over
//!   address blocks is read: the most specific block that holds an address is the one that
//!   says where it is;
//! * a query no location covers — one from a subnet outside every block, and one that states
//!   no client subnet at all — is answered by the group's DEFAULT member
//!   ([`DEFAULT_LOCATION`]), and by no record at all when the group holds none, which is the
//!   "no answer" a group with no member for the querier gives.
//!
//! Nothing here is contacted: a block is text the control plane stored, read as a number and
//! compared against the subnet the query carried, through the maintained `ipnet` reader this
//! service already reads a stored block with ([`super::cidr_prefix`]).

use ::std::collections::BTreeSet;

use ::ipnet::IpNet;

use crate::ops::types::shared_types::ResourceRecordSet;

use super::{ComAmazonawsRoute53Awsdnsv20130401State, StoredCidrCollection};

/// The `LocationName` of the member a query no location of the collection covers is answered
/// from.
///
/// `CidrRoutingConfig`'s own documentation: "A `LocationName` with an asterisk '*' can be used
/// to create a default CIDR record. `CollectionId` is still required for default record."
pub const DEFAULT_LOCATION: &str = "*";

/// The member of an IP-based group a query from `subnet` is answered from: the one whose
/// location holds that subnet in its most specific block, and the group's default member
/// ([`DEFAULT_LOCATION`]) when no location holds it.
///
/// `None` when the group holds neither a covering location nor a default member — the query
/// is then answered with no record data at all, which is the NODATA answer the name the group
/// stands at gives.
///
/// Two locations whose most specific covering blocks are equally specific are answered by the
/// FIRST of them in the order the zone holds the group in, which is `SetIdentifier` order, as
/// every other policy's tie is.
#[must_use]
pub fn answering_member<'a>(
    store: &ComAmazonawsRoute53Awsdnsv20130401State,
    group: &[&'a ResourceRecordSet],
    subnet: Option<IpNet>,
) -> Option<&'a ResourceRecordSet> {
    let mut covering: Option<(u8, &'a ResourceRecordSet)> = None;
    if let Some(subnet) = subnet {
        for record in group.iter().copied() {
            let Some(config) = record.cidr_routing_config.as_ref() else {
                continue;
            };
            if config.location_name == DEFAULT_LOCATION {
                continue;
            }
            let Some(collection) = store.cidr_collections.get(&config.collection_id) else {
                continue;
            };
            let Some(bits) = covering_prefix(collection, &config.location_name, subnet) else {
                continue;
            };
            if covering.is_none_or(|(covered, _)| bits > covered) {
                covering = Some((bits, record));
            }
        }
    }
    covering
        .map(|(_, record)| record)
        .or_else(|| default_member(group))
}

/// The group's DEFAULT member, if it holds one.
fn default_member<'a>(group: &[&'a ResourceRecordSet]) -> Option<&'a ResourceRecordSet> {
    group.iter().copied().find(|record| {
        record
            .cidr_routing_config
            .as_ref()
            .is_some_and(|config| config.location_name == DEFAULT_LOCATION)
    })
}

/// How specifically `location`'s blocks cover `subnet`: the prefix length of the most specific
/// block of that location holding it, and `None` when none of them holds it.
///
/// One pass over the blocks the location holds, which the collection's own quota bounds
/// ([`super::MAX_CIDR_BLOCKS_PER_COLLECTION`]), so one answer costs a bounded walk whatever
/// the account's collections hold.
fn covering_prefix(
    collection: &StoredCidrCollection,
    location: &str,
    subnet: IpNet,
) -> Option<u8> {
    let blocks: &BTreeSet<String> = collection.locations.get(location)?;
    blocks
        .iter()
        .filter_map(|block| block.parse::<IpNet>().ok())
        .filter(|block| block.contains(&subnet))
        .map(|block| block.prefix_len())
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::shared_types::CidrRoutingConfig;

    /// A collection holding one location with one block.
    fn collection(location: &str, blocks: &[&str]) -> StoredCidrCollection {
        StoredCidrCollection {
            id: "9c1f1c1a-0000-4000-8000-00000000000a".to_string(),
            name: "coverage".to_string(),
            caller_reference: "coverage".to_string(),
            version: 1,
            locations: [(
                location.to_string(),
                blocks.iter().map(|block| (*block).to_string()).collect(),
            )]
            .into_iter()
            .collect(),
        }
    }

    #[test]
    fn a_location_covers_a_subnet_its_block_contains_and_no_wider_one() {
        // The rule: a block covers a client subnet it CONTAINS, so a subnet equal to the
        // block or narrower than it is covered and a wider one is not — whatever the
        // address family. The rows span the containment direction on both sides of the
        // block's own prefix, both families, a subnet of another block of the same family,
        // and the two bounds /0 and the family width.
        let rows: &[(&str, &str, &str, Option<u8>)] = &[
            ("the block itself", "100.64.10.0/24", "100.64.10.0/24", Some(24)),
            ("a host inside it", "100.64.10.0/24", "100.64.10.77/32", Some(24)),
            ("a narrower subnet", "100.64.10.0/24", "100.64.10.64/26", Some(24)),
            ("a wider subnet around it", "100.64.10.0/24", "100.64.0.0/16", None),
            ("the whole space", "100.64.10.0/24", "0.0.0.0/0", None),
            ("another block entirely", "100.64.10.0/24", "198.51.100.0/24", None),
            ("an IPv6 subnet against an IPv4 block", "100.64.10.0/24", "2001:db8::/48", None),
            ("an IPv6 block holding it", "2001:db8::/32", "2001:db8:1::/48", Some(32)),
            ("an IPv6 block held by it", "2001:db8::/32", "2001:db8::/16", None),
            ("a block covering everything", "0.0.0.0/0", "203.0.113.0/24", Some(0)),
            ("a single-address block", "203.0.113.7/32", "203.0.113.7/32", Some(32)),
        ];
        for (case, block, subnet, expected) in rows {
            let held = collection("lab", &[block]);
            let subnet = subnet
                .parse::<IpNet>()
                .expect("the case's own subnet must parse");
            let covered = covering_prefix(&held, "lab", subnet);
            assert_eq!(
                covered, *expected,
                "case {case:?}: block {block:?} against subnet {subnet:?}: expected \
                 {expected:?}, got {covered:?}"
            );
        }
    }

    #[test]
    fn the_most_specific_covering_block_of_a_location_decides() {
        // Several blocks of one location cover the subnet: the longest prefix is the answer,
        // whatever order the collection holds them in.
        let held = collection("lab", &["10.0.0.0/8", "10.1.0.0/16", "10.1.2.0/24"]);
        let subnet = "10.1.2.128/25".parse::<IpNet>().expect("the subnet parses");
        assert_eq!(
            covering_prefix(&held, "lab", subnet),
            Some(24),
            "the most specific covering block decides, got {:?}",
            covering_prefix(&held, "lab", subnet)
        );
        // And a location the collection does not hold covers nothing.
        assert_eq!(
            covering_prefix(&held, "elsewhere", subnet),
            None,
            "a location the collection holds no blocks for covers nothing"
        );
    }

    /// One member of an IP-based group, bound to `location` of `collection_id`.
    fn member(set_identifier: &str, collection_id: &str, location: &str) -> ResourceRecordSet {
        ResourceRecordSet {
            name: "span.example.com.".to_string(),
            r#type: "A".to_string(),
            set_identifier: Some(set_identifier.to_string()),
            cidr_routing_config: Some(CidrRoutingConfig {
                collection_id: collection_id.to_string(),
                location_name: location.to_string(),
            }),
            ..Default::default()
        }
    }

    /// One row of the group table: the case, the client subnet the query states, the member
    /// that answers it in a group holding a DEFAULT member, and the member that answers it in
    /// a group holding none.
    type GroupRow = (&'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>);

    #[test]
    fn a_group_answers_the_covering_location_then_the_default_then_nothing() {
        // The rule over a GROUP: the covering location answers, the default answers a subnet
        // no location covers (and a query that states none), and a group with no default
        // answers nothing at all.
        let mut store = ComAmazonawsRoute53Awsdnsv20130401State::default();
        let collection_id = "9c1f1c1a-0000-4000-8000-00000000000a".to_string();
        let mut held = collection("east", &["100.64.10.0/24"]);
        held.locations.insert(
            "west".to_string(),
            ["198.51.100.0/24".to_string()].into_iter().collect(),
        );
        store.cidr_collections.insert(collection_id.clone(), held);

        let east = member("east", &collection_id, "east");
        let west = member("west", &collection_id, "west");
        let default = member("default", &collection_id, DEFAULT_LOCATION);
        let with_default: Vec<&ResourceRecordSet> = vec![&east, &west, &default];
        let without_default: Vec<&ResourceRecordSet> = vec![&east, &west];

        let rows: &[GroupRow] = &[
            // (case, client subnet, answer with a default in the group, answer without one)
            ("a subnet inside the east block", Some("100.64.10.0/24"), Some("east"), Some("east")),
            ("a host inside the east block", Some("100.64.10.77/32"), Some("east"), Some("east")),
            ("a subnet wider than the block", Some("100.64.0.0/16"), Some("default"), None),
            ("a subnet in the west block", Some("198.51.100.128/25"), Some("west"), Some("west")),
            ("a subnet in no location", Some("203.0.113.0/24"), Some("default"), None),
            ("no client subnet at all", None, Some("default"), None),
        ];
        for (case, subnet, with, without) in rows {
            let subnet = subnet.map(|subnet| {
                subnet
                    .parse::<IpNet>()
                    .expect("the case's own subnet must parse")
            });
            for (group, expected, label) in [
                (&with_default, *with, "with a default member"),
                (&without_default, *without, "without a default member"),
            ] {
                let answered = answering_member(&store, group, subnet);
                let answered = answered.and_then(|record| record.set_identifier.as_deref());
                assert_eq!(
                    answered, expected,
                    "case {case:?} {label}: expected the member {expected:?}, got {answered:?}"
                );
            }
        }
    }
}
